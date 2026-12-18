//! Config load/save, backup history, data location and portable restart.
use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::clipboard;
use crate::config::{self, LauncherConfig, LoadResult, Store};
use crate::notes;
use crate::paths::AppPaths;
use crate::shell;
use super::sync_clipboard_menu;

#[tauri::command]
pub fn load_config(store: State<'_, Store>) -> LoadResult {
    store.load_report()
}

#[tauri::command]
pub fn save_config(
    app: AppHandle,
    store: State<'_, Store>,
    hotkey: State<'_, std::sync::Arc<shell::HotkeyState>>,
    mut config: LauncherConfig,
) -> Result<LauncherConfig, String> {
    for entry in &config.entries {
        config::validate_entry(entry).map_err(|e| format!("入口「{}」无效：{e}", entry.name))?;
    }
    let previous = store.snapshot();
    // Malformed optional hotkeys are rejected up front; registration failures
    // (taken by another app) are reported below instead of failing the save,
    // since the rest of the settings are unrelated to them.
    for (slot, spec) in config.direct_hotkeys.slots() {
        let spec = spec.trim();
        if !spec.is_empty() {
            shell::parse_hotkey(spec).map_err(|e| {
                format!("{}快捷键格式不正确：{spec}（{e}）", shell::direct_label(slot))
            })?;
        }
    }
    // Store trimmed specs so the UI shows exactly what gets registered.
    config.direct_hotkeys = config::DirectHotkeys {
        history: config.direct_hotkeys.history.trim().to_string(),
        notes: config.direct_hotkeys.notes.trim().to_string(),
        skills: config.direct_hotkeys.skills.trim().to_string(),
    };
    config.clipboard.normalize();
    let saved = if config.hotkey != previous.hotkey {
        let spec = config.hotkey.clone();
        hotkey.apply_with(&spec, || store.save(config))?.1
    } else {
        store.save(config)?
    };
    if saved.clipboard.notes_dir != previous.clipboard.notes_dir {
        notes::set_markdown_dir(&saved.clipboard.notes_dir);
    }
    shell::log_line("config saved");
    let hotkey_warnings = hotkey.sync_directs();
    if saved.clipboard.history && !previous.clipboard.history {
        clipboard::record_now(&app);
    }
    sync_clipboard_menu(&saved);
    if !hotkey_warnings.is_empty() {
        use tauri::Emitter;
        let _ = app.emit_to(
            shell::MAIN_WINDOW,
            "launcher://hotkey-warning",
            hotkey_warnings.join("；"),
        );
    }
    Ok(saved)
}


#[tauri::command]
pub fn reset_config(store: State<'_, Store>) -> Result<LauncherConfig, String> {
    let config = store.reset_broken()?;
    shell::log_line("broken config backed up and reset");
    Ok(config)
}

/// The bounded history of launcher.json the "数据" settings tab offers to restore.
#[tauri::command]
pub fn list_config_backups(store: State<'_, Store>) -> Result<config::ConfigBackups, String> {
    store.backups()
}

/// Restores a backup picked from the list read at `expected_revision`. The
/// candidate is read once and committed as-is; the hotkey is swapped only
/// after the config write succeeds.
#[tauri::command]
pub fn restore_config_backup(
    app: AppHandle,
    store: State<'_, Store>,
    hotkey: State<'_, std::sync::Arc<shell::HotkeyState>>,
    id: String,
    expected_revision: u64,
) -> Result<LauncherConfig, String> {
    let candidate = store.read_backup(&id)?;
    let previous = store.snapshot();
    let saved = if candidate.hotkey != previous.hotkey {
        let spec = candidate.hotkey.clone();
        hotkey
            .apply_with(&spec, || store.restore(candidate.clone(), expected_revision))?
            .1
    } else {
        store.restore(candidate, expected_revision)?
    };
    if saved.clipboard.notes_dir != previous.clipboard.notes_dir {
        notes::set_markdown_dir(&saved.clipboard.notes_dir);
    }
    shell::log_line("config restored from backup");
    let hotkey_warnings = hotkey.sync_directs();
    if saved.clipboard.history && !previous.clipboard.history {
        clipboard::record_now(&app);
    }
    sync_clipboard_menu(&saved);
    if !hotkey_warnings.is_empty() {
        use tauri::Emitter;
        let _ = app.emit_to(
            shell::MAIN_WINDOW,
            "launcher://hotkey-warning",
            hotkey_warnings.join("；"),
        );
    }
    Ok(saved)
}

/// True when real AppData data from a non-portable run sits next to this
/// portable instance: that usually means the portable install was unpacked
/// into a folder that already held the installed app's data.
pub fn data_folder_looks_foreign(portable_dir: &std::path::Path) -> bool {
    let data = portable_dir.join("data");
    data.join("launcher.json").is_file() && portable_dir.join("uninstall.exe").is_file()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DataInfo {
    portable: bool,
    /// The portable folder also holds an installed copy's data / uninstaller.
    portable_warning: bool,
    config_dir: String,
    portable_dir: String,
    /// Actual data root in either mode (clipboard, notes, icons, cache).
    data_dir: String,
}

/// Where this instance keeps its data: the "数据" settings tab shows it.
#[tauri::command]
pub fn data_info(store: State<'_, Store>, paths: State<'_, AppPaths>) -> DataInfo {
    let portable_warning = paths.portable.as_deref().is_some_and(data_folder_looks_foreign);
    if portable_warning {
        shell::log_line("WARNING: portable data folder also holds an installed copy");
    }
    DataInfo {
        portable: paths.portable.is_some(),
        portable_warning,
        config_dir: store.dir().display().to_string(),
        portable_dir: paths
            .portable
            .as_ref()
            .map(|dir| dir.display().to_string())
            .unwrap_or_default(),
        data_dir: paths.data.display().to_string(),
    }
}

#[tauri::command]
pub fn restart_app(app: AppHandle) -> Result<(), String> {
    use std::sync::atomic::Ordering;

    let state = app.state::<crate::RestartState>();
    if !state.portable {
        return Err("常规模式请使用安装程序升级".into());
    }
    let exe = std::env::current_exe().map_err(|e| format!("找不到程序位置：{e}"))?;
    let mut cmd = std::process::Command::new(&exe);
    cmd.current_dir(exe.parent().unwrap_or(std::path::Path::new(".")));
    cmd.env("QL_PORTABLE", "1").arg(crate::RESTART_FLAG);
    if state.pending.swap(true, Ordering::AcqRel) {
        return Err("应用正在重启".into());
    }
    if let Err(e) = cmd.spawn() {
        state.pending.store(false, Ordering::Release);
        return Err(format!("无法重新启动：{e}"));
    }
    shell::log_line("restarting portable instance");
    app.exit(0);
    Ok(())
}
