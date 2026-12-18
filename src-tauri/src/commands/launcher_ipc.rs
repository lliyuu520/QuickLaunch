//! Launching entries, icons, window/hotkey/autostart state and system commands.
use std::collections::HashMap;

use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::config::Store;
use crate::launch::{self, IconCache};
use crate::shell;
use crate::sys_cmd;
use super::auto_import;

/// "重新扫描": scans again regardless of the cache, so apps installed since
/// the last scan appear. Runs off the UI thread because scan_all() touches
/// hundreds of shortcuts and starts PowerShell for Store apps.
#[tauri::command]
pub async fn rescan_entries(app: AppHandle) -> Result<usize, String> {
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let store = handle.state::<Store>();
        auto_import(&handle, &store, true)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn launch_entry(app: AppHandle, store: State<'_, Store>, id: String) -> Result<(), String> {
    let entry = store
        .snapshot()
        .entries
        .into_iter()
        .find(|e| e.id == id)
        .ok_or_else(|| "入口不存在，可能已被删除".to_string())?;
    launch::launch(&app, &entry)?;
    store.record_use(&id, shell::now_ms());
    shell::hide_window(&app);
    Ok(())
}

#[derive(Serialize)]
pub struct IconResult {
    id: String,
    icon: Option<String>,
}

#[tauri::command]
pub async fn load_icons(
    store: State<'_, Store>,
    icons: State<'_, IconCache>,
    ids: Option<std::collections::HashSet<String>>,
) -> Result<Vec<IconResult>, String> {
    let mut entries = store.snapshot().entries;
    if let Some(ids) = ids {
        entries.retain(|entry| ids.contains(&entry.id));
    }
    let cache = icons.inner().clone_ref();
    let results = tauri::async_runtime::spawn_blocking(move || {
        entries
            .into_iter()
            .map(|e| IconResult {
                icon: cache.get(&e),
                id: e.id,
            })
            .collect::<Vec<_>>()
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(results)
}

#[tauri::command]
pub fn hide_window(app: AppHandle) {
    shell::hide_window(&app);
}

/// Grows or shrinks the window to suit the view on screen.
#[tauri::command]
pub fn set_view_height(app: AppHandle, view: shell::ShowMode, generation: u32) {
    shell::set_view_height(&app, view, generation);
}

#[derive(Serialize)]
pub struct HotkeyStatus {
    /// The configured hotkey, as stored in the config.
    configured: String,
    /// `None` when the configured hotkey is active.
    error: Option<String>,
    fallback: Option<String>,
}

/// Lets the UI report a hotkey that failed to register at startup.
#[tauri::command]
pub fn hotkey_status(
    store: State<'_, Store>,
    hotkey: State<'_, std::sync::Arc<shell::HotkeyState>>,
) -> HotkeyStatus {
    HotkeyStatus {
        configured: store.snapshot().hotkey,
        error: hotkey.last_error(),
        fallback: hotkey.fallback().map(|h| shell::hotkey_label(&h)),
    }
}

/// Marks pointer interaction inside the window so a click is never mistaken
/// for the user leaving the launcher.
#[tauri::command]
pub fn set_interacting(active: bool) {
    shell::set_interacting(active);
}

#[tauri::command]
pub fn set_panel_open(open: bool) {
    shell::set_panel_open(open);
}


#[derive(Serialize)]
pub struct AutostartStatus {
    enabled: bool,
}

#[tauri::command]
pub fn autostart_status() -> AutostartStatus {
    AutostartStatus {
        enabled: crate::win::autostart_enabled(),
    }
}

/// "light" or "dark", from the Windows app theme setting.
#[tauri::command]
pub fn system_theme() -> &'static str {
    if crate::win::apps_use_light_theme() {
        "light"
    } else {
        "dark"
    }
}

#[tauri::command]
pub fn set_autostart(app: AppHandle, enabled: bool) -> Result<bool, String> {
    shell::set_autostart(&app, enabled)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PickedPath {
    pub(super) path: String,
    pub(super) is_dir: bool,
}

/// Native file/folder picker so the user does not have to type paths.
#[tauri::command]
pub async fn pick_path(
    window: tauri::WebviewWindow,
    kind: String,
    title: Option<String>,
) -> Result<Option<PickedPath>, String> {
    use tauri_plugin_dialog::DialogExt;

    let (tx, mut rx) = tauri::async_runtime::channel(1);
    let title = title.unwrap_or_else(|| "选择目标".to_string());
    let dialog = window.dialog().file().set_parent(&window).set_title(&title);
    let handle = move |picked: Option<tauri_plugin_dialog::FilePath>| {
        let result = picked.and_then(|p| {
            let path = p.into_path().ok()?;
            let is_dir = path.is_dir();
            Some(PickedPath {
                path: path.display().to_string(),
                is_dir,
            })
        });
        // The picker callback is synchronous: `Sender::send` is async and an
        // unpolled future would drop the value without sending, closing the
        // channel (the old "对话框意外关闭" error). The bounded channel is empty,
        // so try_send always succeeds while `rx` is still awaiting.
        let _ = tx.try_send(result);
    };
    if kind == "folder" {
        dialog.pick_folder(move |p| handle(p));
    } else {
        dialog.pick_file(move |p| handle(p));
    }
    rx.recv().await.ok_or_else(|| "对话框意外关闭".to_string())
}

/// Ctrl+K semantic actions on clipboard text: open the link or the folder the
/// text holds (the backend decided it does).
#[tauri::command]
pub fn open_clip_target(app: AppHandle, action: String, target: String) -> Result<(), String> {
    launch::run_clip_action(&app, &action, &target)?;
    shell::hide_window(&app);
    Ok(())
}

/// Ctrl+K actions for a launcher row.
#[tauri::command]
pub fn advanced_launch(store: State<'_, Store>, id: String, action: String) -> Result<(), String> {
    let entry = store
        .snapshot()
        .entries
        .into_iter()
        .find(|e| e.id == id)
        .ok_or_else(|| "入口不存在，可能已被删除".to_string())?;
    launch::run_action(&entry, &action)
}

/// Built-in Windows commands (`lock`, `task-manager`, ...). No user input is
/// passed through, only the fixed ids in `sys_cmd`.
#[tauri::command]
pub fn run_system_command(app: AppHandle, id: String) -> Result<(), String> {
    sys_cmd::run(&id)?;
    shell::hide_window(&app);
    Ok(())
}

#[tauri::command]
pub fn log_event(message: String, fields: HashMap<String, serde_json::Value>) {
    let suffix = if fields.is_empty() {
        String::new()
    } else {
        format!(" {fields:?}")
    };
    shell::log_line(&format!("{message}{suffix}"));
}
