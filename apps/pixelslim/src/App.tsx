import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Channel, invoke } from "@tauri-apps/api/core";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open } from "@tauri-apps/plugin-dialog";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { t } from "./i18n";
import "./App.css";

type Format = "original" | "jpeg" | "png" | "webp";
type Status = "pending" | "ok" | "skipped" | "error";

interface FileInfo {
  path: string;
  name: string;
  size: number;
}

interface Row extends FileInfo {
  status: Status;
  newSize?: number;
  outputPath?: string;
  message?: string;
}

type ProgressEvent =
  | {
      kind: "file";
      path: string;
      status: "ok" | "skipped" | "error";
      originalSize: number;
      newSize: number;
      outputPath: string | null;
      message: string | null;
    }
  | { kind: "done" };

const SIZE_PRESETS = [0, 3840, 2560, 1920, 1280, 800];

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  const units = ["KB", "MB", "GB"];
  let v = bytes / 1024;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  return `${v.toFixed(v >= 100 ? 0 : 1)} ${units[i]}`;
}

export default function App() {
  const [rows, setRows] = useState<Row[]>([]);
  const [format, setFormat] = useState<Format>("original");
  const [quality, setQuality] = useState(80);
  const [maxDim, setMaxDim] = useState(0);
  const [outputDir, setOutputDir] = useState<string | null>(null);
  const [running, setRunning] = useState(false);
  const [dragging, setDragging] = useState(false);
  const runningRef = useRef(false);
  runningRef.current = running;

  const addPaths = useCallback(async (paths: string[]) => {
    if (runningRef.current || paths.length === 0) return;
    const found = await invoke<FileInfo[]>("scan_paths", { paths });
    setRows((prev) => {
      const known = new Set(prev.map((r) => r.path));
      const added = found
        .filter((f) => !known.has(f.path))
        .map<Row>((f) => ({ ...f, status: "pending" }));
      return [...prev, ...added];
    });
  }, []);

  // Drag & drop of files/folders onto the window.
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    getCurrentWebview()
      .onDragDropEvent((e) => {
        const p = e.payload;
        if (p.type === "enter" || p.type === "over") setDragging(true);
        else if (p.type === "leave") setDragging(false);
        else if (p.type === "drop") {
          setDragging(false);
          void addPaths(p.paths);
        }
      })
      .then((fn) => (unlisten = fn));
    return () => unlisten?.();
  }, [addPaths]);

  const pickFiles = async () => {
    const sel = await open({
      multiple: true,
      filters: [
        { name: t("imagesFilter"), extensions: ["jpg", "jpeg", "png", "webp", "bmp"] },
      ],
    });
    if (sel) await addPaths(Array.isArray(sel) ? sel : [sel]);
  };

  const pickFolder = async () => {
    const sel = await open({ directory: true });
    if (typeof sel === "string") await addPaths([sel]);
  };

  const pickOutput = async () => {
    const sel = await open({ directory: true });
    if (typeof sel === "string") setOutputDir(sel);
  };

  const start = async () => {
    const targets = rows.filter((r) => r.status === "pending" || r.status === "error");
    if (targets.length === 0) return;
    setRunning(true);
    setRows((prev) =>
      prev.map((r) => (r.status === "error" ? { ...r, status: "pending", message: undefined } : r)),
    );

    const channel = new Channel<ProgressEvent>();
    channel.onmessage = (ev) => {
      if (ev.kind === "done") return;
      setRows((prev) =>
        prev.map((r) =>
          r.path === ev.path
            ? {
                ...r,
                status: ev.status,
                newSize: ev.newSize,
                outputPath: ev.outputPath ?? undefined,
                message: ev.message ?? undefined,
              }
            : r,
        ),
      );
    };

    try {
      await invoke("compress_files", {
        paths: targets.map((r) => r.path),
        options: {
          format,
          quality,
          maxDimension: maxDim > 0 ? maxDim : null,
          outputDir,
        },
        onEvent: channel,
      });
    } finally {
      setRunning(false);
    }
  };

  const stats = useMemo(() => {
    const done = rows.filter((r) => r.status === "ok" || r.status === "skipped");
    const before = done.reduce((s, r) => s + r.size, 0);
    const after = done.reduce((s, r) => s + (r.newSize ?? r.size), 0);
    return { count: done.length, saved: Math.max(0, before - after), before };
  }, [rows]);

  const pending = rows.filter((r) => r.status === "pending" || r.status === "error").length;
  const showQuality = format === "jpeg" || format === "webp" || format === "original";
  const allDone = rows.length > 0 && pending === 0 && !running;

  return (
    <main className={`app ${dragging ? "dragging" : ""}`}>
      <header className="topbar">
        <h1>PixelSlim</h1>
        <p>{t("tagline")}</p>
      </header>

      <section className="content">
        <div className="list">
          {rows.length === 0 ? (
            <div className="empty">
              <div className="empty-icon">🖼️</div>
              <h2>{t("dropTitle")}</h2>
              <p>{t("dropHint")}</p>
              <div className="btn-row">
                <button className="btn primary" onClick={pickFiles}>
                  {t("addImages")}
                </button>
                <button className="btn" onClick={pickFolder}>
                  {t("addFolder")}
                </button>
              </div>
            </div>
          ) : (
            <>
              <div className="list-head">
                <span>
                  {t("filesCount", { n: rows.length })}
                </span>
                <span className="spacer" />
                <button className="link" disabled={running} onClick={pickFiles}>
                  {t("addMore")}
                </button>
                <button className="link" disabled={running} onClick={() => setRows([])}>
                  {t("clear")}
                </button>
              </div>
              <ul>
                {rows.map((r) => (
                  <li key={r.path} className={r.status}>
                    <div className="name" title={r.path}>
                      {r.name}
                    </div>
                    <div className="sizes">
                      {r.status === "ok" && r.newSize !== undefined ? (
                        <>
                          <span className="old">{formatBytes(r.size)}</span>
                          <span>→</span>
                          <strong>{formatBytes(r.newSize)}</strong>
                          <span className="badge good">
                            −{Math.round((1 - r.newSize / r.size) * 100)}%
                          </span>
                        </>
                      ) : r.status === "skipped" ? (
                        <>
                          <span>{formatBytes(r.size)}</span>
                          <span className="badge">{t("alreadyOptimized")}</span>
                        </>
                      ) : r.status === "error" ? (
                        <span className="badge bad" title={r.message}>
                          {t("failed")}
                        </span>
                      ) : (
                        <span>{formatBytes(r.size)}</span>
                      )}
                    </div>
                    <div className="actions">
                      {r.outputPath && (
                        <button
                          className="link"
                          onClick={() => revealItemInDir(r.outputPath!)}
                        >
                          {t("show")}
                        </button>
                      )}
                      {!running && r.status === "pending" && (
                        <button
                          className="link"
                          aria-label={t("remove")}
                          onClick={() => setRows((p) => p.filter((x) => x.path !== r.path))}
                        >
                          ✕
                        </button>
                      )}
                    </div>
                  </li>
                ))}
              </ul>
            </>
          )}
        </div>

        <aside className="panel">
          <h3>{t("settings")}</h3>

          <label className="field">
            <span>{t("format")}</span>
            <select value={format} onChange={(e) => setFormat(e.target.value as Format)}>
              <option value="original">{t("fmtOriginal")}</option>
              <option value="jpeg">JPEG</option>
              <option value="png">PNG</option>
              <option value="webp">WebP</option>
            </select>
          </label>

          {showQuality && (
            <label className="field">
              <span>
                {t("quality")}: <strong>{quality}</strong>
              </span>
              <input
                type="range"
                min={30}
                max={100}
                value={quality}
                onChange={(e) => setQuality(Number(e.target.value))}
              />
              <small>{t("qualityHint")}</small>
            </label>
          )}

          {format === "png" && <small className="note">{t("pngNote")}</small>}

          <label className="field">
            <span>{t("resize")}</span>
            <select value={maxDim} onChange={(e) => setMaxDim(Number(e.target.value))}>
              {SIZE_PRESETS.map((s) => (
                <option key={s} value={s}>
                  {s === 0 ? t("noResize") : t("maxSide", { n: s })}
                </option>
              ))}
            </select>
          </label>

          <div className="field">
            <span>{t("saveTo")}</span>
            <div className="output">
              <code title={outputDir ?? ""}>{outputDir ?? t("nextToOriginal")}</code>
              <button className="link" onClick={pickOutput}>
                {t("change")}
              </button>
              {outputDir && (
                <button className="link" onClick={() => setOutputDir(null)}>
                  {t("reset")}
                </button>
              )}
            </div>
          </div>

          <p className="privacy">🔒 {t("privacy")}</p>

          <div className="spacer" />

          {stats.count > 0 && (
            <div className="summary">
              {t("saved")}: <strong>{formatBytes(stats.saved)}</strong>
              {stats.before > 0 && <> ({Math.round((stats.saved / stats.before) * 100)}%)</>}
            </div>
          )}

          <button
            className="btn primary big"
            disabled={running || pending === 0}
            onClick={start}
          >
            {running
              ? t("compressing")
              : allDone
                ? t("done")
                : t("compressN", { n: pending })}
          </button>
        </aside>
      </section>

      {dragging && <div className="drop-overlay">{t("dropOverlay")}</div>}
    </main>
  );
}
