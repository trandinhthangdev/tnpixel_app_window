// Minimal i18n layer. All UI strings live here so adding a language later
// only means adding another dictionary and picking it from the OS locale.

const en = {
  tagline: "Compress and convert images. 100% offline.",
  dropTitle: "Drop images or folders here",
  dropHint: "JPG, PNG, WebP and BMP are supported",
  addImages: "Add images",
  addFolder: "Add folder",
  addMore: "Add more",
  clear: "Clear",
  show: "Show",
  remove: "Remove",
  filesCount: "{n} files",
  imagesFilter: "Images",
  alreadyOptimized: "Already optimized",
  failed: "Failed",
  settings: "Settings",
  format: "Output format",
  fmtOriginal: "Keep original format",
  quality: "Quality",
  qualityHint: "Lower quality means a smaller file.",
  pngNote: "PNG is lossless: the quality slider does not apply.",
  resize: "Resize",
  noResize: "Keep original size",
  maxSide: "Longest side {n} px",
  saveTo: "Save to",
  nextToOriginal: "Next to the original (adds -slim)",
  change: "Change",
  reset: "Reset",
  privacy: "Your images never leave this computer.",
  saved: "Saved",
  compressing: "Compressing…",
  compressN: "Compress {n} files",
  done: "Done",
  dropOverlay: "Drop to add",
} as const;

type Key = keyof typeof en;

const dictionaries: Record<string, Record<Key, string>> = { en };

function pickLocale(): string {
  const lang = (navigator.language || "en").split("-")[0].toLowerCase();
  return lang in dictionaries ? lang : "en";
}

const dict = dictionaries[pickLocale()];

export function t(key: Key, vars?: Record<string, string | number>): string {
  let s: string = dict[key] ?? en[key];
  if (vars) {
    for (const [k, v] of Object.entries(vars)) s = s.replace(`{${k}}`, String(v));
  }
  return s;
}
