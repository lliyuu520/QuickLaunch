//! Everything bridge commands: full-disk file search and opening a hit.
use tauri::AppHandle;

use crate::shell;
use super::settings_ipc::store_settings;

// ---------------------------------------------------------------------------
// Everything bridge (optional full-disk file search through es.exe)
// ---------------------------------------------------------------------------

/// Searches files through Everything's `es.exe`. `Ok(None)` means the bridge
/// is not usable on this machine (no `es.exe`), so the UI hides the feature.
#[tauri::command]
pub async fn everything_search(
    app: AppHandle,
    query: String,
) -> Result<Option<Vec<crate::everything::FileHit>>, String> {
    if !crate::everything::available() {
        return Ok(None);
    }
    let exempt = store_settings(&app)
        .everything_exempt
        .unwrap_or_else(|| crate::everything::DEFAULT_EXEMPT.iter().map(|s| s.to_string()).collect());
    // es.exe is a separate process and can take up to the timeout: keep it
    // off the main thread or every keystroke would freeze the launcher.
    tauri::async_runtime::spawn_blocking(move || crate::everything::search(&query, &exempt))
        .await
        .map_err(|e| e.to_string())?
        .map(Some)
}

/// Opens a file hit with its default program and closes the launcher.
#[tauri::command]
pub fn open_file(app: AppHandle, path: String) -> Result<(), String> {
    let target = std::path::Path::new(&path);
    if !target.exists() {
        return Err(format!("文件不存在：{path}"));
    }
    if target.is_dir() {
        return Err("这个结果是一个文件夹".into());
    }
    tauri_plugin_opener::open_path(&path, None::<&str>).map_err(|e| format!("无法打开：{e}"))?;
    shell::hide_window(&app);
    Ok(())
}
