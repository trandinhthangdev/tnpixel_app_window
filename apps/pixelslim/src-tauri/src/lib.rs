mod compress;

use compress::{CompressOptions, FileInfo, ProgressEvent};
use tauri::ipc::Channel;

/// Expand dropped/selected paths (files and folders) into supported image files.
#[tauri::command]
async fn scan_paths(paths: Vec<String>) -> Result<Vec<FileInfo>, String> {
    tauri::async_runtime::spawn_blocking(move || compress::scan_paths(paths))
        .await
        .map_err(|e| e.to_string())
}

/// Compress a batch of files in parallel, streaming progress to the UI.
#[tauri::command]
async fn compress_files(
    paths: Vec<String>,
    options: CompressOptions,
    on_event: Channel<ProgressEvent>,
) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        compress::compress_batch(paths, options, on_event);
    })
    .await
    .map_err(|e| e.to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![scan_paths, compress_files])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
