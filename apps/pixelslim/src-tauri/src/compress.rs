use image::{DynamicImage, ImageDecoder, ImageReader, imageops::FilterType};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use tauri::ipc::Channel;

const SUPPORTED: [&str; 5] = ["jpg", "jpeg", "png", "webp", "bmp"];

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileInfo {
    pub path: String,
    pub name: String,
    pub size: u64,
}

#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum OutputFormat {
    Original,
    Jpeg,
    Png,
    Webp,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct CompressOptions {
    pub format: OutputFormat,
    /// 1..=100, applies to JPEG and WebP.
    pub quality: u8,
    /// Longest side limit in pixels; None keeps the original size.
    pub max_dimension: Option<u32>,
    /// None = save next to the original with a "-slim" suffix.
    pub output_dir: Option<String>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase", tag = "kind")]
pub enum ProgressEvent {
    /// One file finished (successfully or not).
    File {
        path: String,
        status: Status,
        original_size: u64,
        new_size: u64,
        output_path: Option<String>,
        message: Option<String>,
    },
    Done,
}

#[derive(Serialize, Clone, Copy)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Ok,
    /// The result was not smaller, so the original was left as is.
    Skipped,
    Error,
}

fn is_supported(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| SUPPORTED.contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

fn collect(path: &Path, out: &mut Vec<PathBuf>, depth: u32) {
    if path.is_dir() {
        if depth > 8 {
            return;
        }
        if let Ok(rd) = fs::read_dir(path) {
            let mut entries: Vec<_> = rd.flatten().map(|e| e.path()).collect();
            entries.sort();
            for p in entries {
                collect(&p, out, depth + 1);
            }
        }
    } else if is_supported(path) {
        out.push(path.to_path_buf());
    }
}

pub fn scan_paths(paths: Vec<String>) -> Vec<FileInfo> {
    let mut files = Vec::new();
    for p in &paths {
        collect(Path::new(p), &mut files, 0);
    }
    files
        .into_iter()
        .filter_map(|p| {
            let size = fs::metadata(&p).ok()?.len();
            Some(FileInfo {
                name: p.file_name()?.to_string_lossy().into_owned(),
                path: p.to_string_lossy().into_owned(),
                size,
            })
        })
        .collect()
}

pub fn compress_batch(paths: Vec<String>, options: CompressOptions, channel: Channel<ProgressEvent>) {
    paths.par_iter().for_each(|p| {
        let original_size = fs::metadata(p).map(|m| m.len()).unwrap_or(0);
        let event = match compress_one(Path::new(p), &options) {
            Ok(Outcome { output, new_size }) => ProgressEvent::File {
                path: p.clone(),
                status: Status::Ok,
                original_size,
                new_size,
                output_path: Some(output.to_string_lossy().into_owned()),
                message: None,
            },
            Err(Failure::NotSmaller) => ProgressEvent::File {
                path: p.clone(),
                status: Status::Skipped,
                original_size,
                new_size: original_size,
                output_path: None,
                message: Some("Already optimized".into()),
            },
            Err(Failure::Other(msg)) => ProgressEvent::File {
                path: p.clone(),
                status: Status::Error,
                original_size,
                new_size: 0,
                output_path: None,
                message: Some(msg),
            },
        };
        let _ = channel.send(event);
    });
    let _ = channel.send(ProgressEvent::Done);
}

struct Outcome {
    output: PathBuf,
    new_size: u64,
}

enum Failure {
    NotSmaller,
    Other(String),
}

impl<E: std::fmt::Display> From<E> for Failure {
    fn from(e: E) -> Self {
        Failure::Other(e.to_string())
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Fmt {
    Jpeg,
    Png,
    Webp,
}

impl Fmt {
    fn ext(self) -> &'static str {
        match self {
            Fmt::Jpeg => "jpg",
            Fmt::Png => "png",
            Fmt::Webp => "webp",
        }
    }
}

fn source_format(path: &Path) -> Fmt {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .as_deref()
    {
        Some("jpg") | Some("jpeg") => Fmt::Jpeg,
        Some("webp") => Fmt::Webp,
        // PNG and BMP both end up as PNG when kept "original".
        _ => Fmt::Png,
    }
}

fn compress_one(path: &Path, opts: &CompressOptions) -> Result<Outcome, Failure> {
    let src_fmt = source_format(path);
    let target = match opts.format {
        OutputFormat::Original => src_fmt,
        OutputFormat::Jpeg => Fmt::Jpeg,
        OutputFormat::Png => Fmt::Png,
        OutputFormat::Webp => Fmt::Webp,
    };

    let original_size = fs::metadata(path)?.len();

    // Decode and honour EXIF orientation, since re-encoding drops the metadata.
    let mut decoder = ImageReader::open(path)?.with_guessed_format()?.into_decoder()?;
    let orientation = decoder.orientation()?;
    let mut img = DynamicImage::from_decoder(decoder)?;
    img.apply_orientation(orientation);

    if let Some(max) = opts.max_dimension {
        if max > 0 && (img.width() > max || img.height() > max) {
            img = img.resize(max, max, FilterType::Lanczos3);
        }
    }

    let quality = opts.quality.clamp(1, 100);
    let bytes = match target {
        Fmt::Jpeg => encode_jpeg(&img, quality)?,
        Fmt::Png => encode_png(&img)?,
        Fmt::Webp => encode_webp(&img, quality)?,
    };

    // If nothing changes except the bytes and they are not smaller, keep the original.
    let resized = opts.max_dimension.is_some();
    if target == src_fmt && !resized && bytes.len() as u64 >= original_size {
        return Err(Failure::NotSmaller);
    }

    let output = output_path(path, target, opts.output_dir.as_deref())?;
    fs::write(&output, &bytes)?;
    Ok(Outcome {
        output,
        new_size: bytes.len() as u64,
    })
}

fn encode_jpeg(img: &DynamicImage, quality: u8) -> Result<Vec<u8>, Failure> {
    // JPEG has no alpha: flatten onto white.
    let rgb = if img.color().has_alpha() {
        let rgba = img.to_rgba8();
        let mut out = image::RgbImage::new(rgba.width(), rgba.height());
        for (x, y, p) in rgba.enumerate_pixels() {
            let a = p[3] as u32;
            let blend = |c: u8| ((c as u32 * a + 255 * (255 - a)) / 255) as u8;
            out.put_pixel(x, y, image::Rgb([blend(p[0]), blend(p[1]), blend(p[2])]));
        }
        out
    } else {
        img.to_rgb8()
    };

    let mut buf = Vec::new();
    let mut enc = jpeg_encoder::Encoder::new(&mut buf, quality);
    enc.set_progressive(true);
    enc.set_optimized_huffman_tables(true);
    let (w, h) = (
        u16::try_from(rgb.width()).map_err(|_| "Image too large for JPEG")?,
        u16::try_from(rgb.height()).map_err(|_| "Image too large for JPEG")?,
    );
    enc.encode(rgb.as_raw(), w, h, jpeg_encoder::ColorType::Rgb)?;
    Ok(buf)
}

fn encode_png(img: &DynamicImage) -> Result<Vec<u8>, Failure> {
    let mut raw = Vec::new();
    let rgba = img.to_rgba8();
    image::codecs::png::PngEncoder::new(&mut raw).write_image_rgba(&rgba)?;
    let mut options = oxipng::Options::from_preset(3);
    options.strip = oxipng::StripChunks::Safe;
    Ok(oxipng::optimize_from_memory(&raw, &options)?)
}

fn encode_webp(img: &DynamicImage, quality: u8) -> Result<Vec<u8>, Failure> {
    let rgba = DynamicImage::ImageRgba8(img.to_rgba8());
    let encoder = webp::Encoder::from_image(&rgba).map_err(|e| Failure::Other(e.to_string()))?;
    Ok(encoder.encode(quality as f32).to_vec())
}

trait PngWrite {
    fn write_image_rgba(self, img: &image::RgbaImage) -> Result<(), image::ImageError>;
}

impl<W: std::io::Write> PngWrite for image::codecs::png::PngEncoder<W> {
    fn write_image_rgba(self, img: &image::RgbaImage) -> Result<(), image::ImageError> {
        use image::ImageEncoder;
        self.write_image(
            img.as_raw(),
            img.width(),
            img.height(),
            image::ExtendedColorType::Rgba8,
        )
    }
}

/// Never overwrite an existing file, including the original.
fn output_path(src: &Path, fmt: Fmt, dir: Option<&str>) -> Result<PathBuf, Failure> {
    let stem = src
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "image".into());
    let (folder, suffix) = match dir {
        Some(d) => {
            fs::create_dir_all(d)?;
            (PathBuf::from(d), "")
        }
        None => (src.parent().unwrap_or(Path::new(".")).to_path_buf(), "-slim"),
    };

    let mut candidate = folder.join(format!("{stem}{suffix}.{}", fmt.ext()));
    let mut n = 1;
    while candidate.exists() {
        candidate = folder.join(format!("{stem}{suffix}-{n}.{}", fmt.ext()));
        n += 1;
    }
    Ok(candidate)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opts(format: OutputFormat, dir: &Path, max: Option<u32>) -> CompressOptions {
        CompressOptions {
            format,
            quality: 70,
            max_dimension: max,
            output_dir: Some(dir.to_string_lossy().into_owned()),
        }
    }

    fn sample(dir: &Path) -> PathBuf {
        // Noisy gradient so the JPEG has something to compress.
        let img = image::RgbImage::from_fn(400, 300, |x, y| {
            image::Rgb([(x % 256) as u8, (y % 256) as u8, ((x * y) % 251) as u8])
        });
        let p = dir.join("sample.png");
        img.save(&p).unwrap();
        p
    }

    #[test]
    fn converts_and_resizes() {
        let tmp = std::env::temp_dir().join(format!("pixelslim-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let src = sample(&tmp);
        let out = tmp.join("out");

        let jpg = compress_one(&src, &opts(OutputFormat::Jpeg, &out, None)).ok().unwrap();
        assert!(jpg.output.extension().unwrap() == "jpg");
        assert!(jpg.new_size < fs::metadata(&src).unwrap().len());

        let webp = compress_one(&src, &opts(OutputFormat::Webp, &out, Some(200))).ok().unwrap();
        let decoded = image::open(&webp.output).unwrap();
        assert_eq!(decoded.width(), 200);
        assert_eq!(decoded.height(), 150);

        // Running again must not overwrite the earlier output.
        let jpg2 = compress_one(&src, &opts(OutputFormat::Jpeg, &out, None)).ok().unwrap();
        assert_ne!(jpg.output, jpg2.output);

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn optimized_png_is_skipped_when_not_smaller() {
        let tmp = std::env::temp_dir().join(format!("pixelslim-skip-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let src = sample(&tmp);
        let out = tmp.join("out");
        // First pass optimizes; feeding the result again should be skipped.
        let first = compress_one(&src, &opts(OutputFormat::Png, &out, None)).ok().unwrap();
        let second = compress_one(&first.output, &opts(OutputFormat::Original, &out, None));
        assert!(matches!(second, Err(Failure::NotSmaller)));
        let _ = fs::remove_dir_all(&tmp);
    }
}
