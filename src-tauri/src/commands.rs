//! IPC commands. Every command is a thin wrapper over `config`/`launch`/`shell`.
//!
//! Handlers live in submodules grouped by responsibility; the re-exports keep
//! every existing `commands::<name>` path and IPC command name unchanged.

mod clipboard_ipc;
mod config_ipc;
mod files_ipc;
mod launcher_ipc;
mod notes_ipc;
mod qr_ipc;
mod settings_ipc;
mod skills_ipc;

pub use clipboard_ipc::*;
pub use config_ipc::*;
pub use files_ipc::*;
pub use launcher_ipc::*;
pub use notes_ipc::*;
pub use qr_ipc::*;
pub use settings_ipc::*;
pub use skills_ipc::*;

use tauri::{AppHandle, Manager};

use crate::clipboard;
use crate::config::{LauncherConfig, Store};
use crate::discover;
use crate::paths::AppPaths;
use crate::shell;

#[cfg(test)]
use std::collections::HashMap;
#[cfg(test)]
use crate::clipboard::ClipboardSettings;

fn sync_clipboard_menu(saved: &LauncherConfig) {
    if let Some(item) = DEFAULT_VIEW_ITEM.get() {
        let _ = item.set_checked(saved.clipboard.default_view == clipboard::DefaultView::History);
    }
    if let Some(item) = RECORD_MENU_ITEM.get() {
        let _ = item.set_checked(saved.clipboard.history);
    }
}

fn publish_config(app: &AppHandle, saved: &LauncherConfig) {
    use tauri::Emitter;
    sync_clipboard_menu(saved);
    let _ = app.emit_to(shell::MAIN_WINDOW, "launcher://config-changed", saved);
}

/// Where small sidecar settings (`search-fallback.json`, `app-settings.json`)
/// and the scan cache live: the local data dir for installed copies, and the
/// portable `data` folder in portable mode.
fn settings_root(app: &AppHandle) -> Option<std::path::PathBuf> {
    if let Some(paths) = app.try_state::<AppPaths>() {
        return Some(paths.settings_and_scan_dir().to_path_buf());
    }
    app.path()
        .app_local_data_dir()
        .or_else(|_| app.path().app_config_dir())
        .ok()
}

/// Where the scan cache lives for this installation.
fn discovery_cache(app: &AppHandle) -> Option<std::path::PathBuf> {
    Some(settings_root(app)?.join("discovered.json"))
}

/// True when the scan cache is missing, from an older scanner or older than
/// `discover::CACHE_MAX_AGE_MS`.
pub fn discovery_cache_is_stale(app: &AppHandle) -> bool {
    match discovery_cache(app) {
        Some(path) => discover::cache_is_stale(&path, shell::now_ms()),
        None => true,
    }
}

/// Installs the discovered apps that are missing from the config and prunes
/// auto-imported Store apps that are gone (uninstalled packages would fail
/// with 0x80073CF1). Pinned and hand-added entries are never touched.
pub fn auto_import(app: &AppHandle, store: &Store, force: bool) -> Result<usize, String> {
    let cache = discovery_cache(app);
    let items = discover::discover(cache.as_deref(), force);
    let mut net = 0;
    let mut pruned = 0;
    store.update(|config| {
        let added = discover::merge_into(config, &items);
        pruned = discover::prune_dead_store_entries(config, &items);
        net = added;
    })?;
    if net > 0 {
        shell::log_line(&format!("auto-imported {net} entries"));
    }
    if pruned > 0 {
        shell::log_line(&format!("pruned {pruned} dead store entries"));
    }
    Ok(net)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fallback_builds_engine_urls() {
        let mut settings = SearchFallback { enabled: true, engine: "bing".into(), template: String::new() };
        assert_eq!(
            settings.url_for("tauri window").as_deref(),
            Some("https://www.bing.com/search?q=tauri+window")
        );
        settings.enabled = false;
        assert!(settings.url_for("x").is_none());
        let custom = SearchFallback {
            enabled: true,
            engine: "custom".into(),
            template: "https://example.com/find?q={query}".into(),
        }
        .url_for("中文");
        assert_eq!(custom.as_deref(), Some("https://example.com/find?q=%E4%B8%AD%E6%96%87"));
        let broken = SearchFallback { enabled: true, engine: "custom".into(), template: "no query".into() };
        assert!(broken.url_for("x").is_none());
        // An unknown engine id falls back to the default one.
        let odd = SearchFallback { enabled: true, engine: "nope".into(), template: String::new() }.normalized();
        assert_eq!(odd.engine, "bing");
    }

    fn ids(text: &str) -> Vec<String> {
        actions_for_text(text).into_iter().map(|a| a.id).collect()
    }

    #[test]
    fn colours_and_timestamps_get_copy_actions() {
        let hex = actions_for_text("#1f6feb");
        assert!(hex
            .iter()
            .any(|a| a.id == "copy-color" && a.target.as_deref() == Some("#1F6FEB rgb(31, 111, 235)")));
        assert_eq!(color_only("#abc"), Some([170, 187, 204, 255]));
        assert_eq!(color_only("rgb(255, 0, 0)"), Some([255, 0, 0, 255]));
        assert_eq!(color_only("ff0000"), None, "a bare hex value is a word");
        let time = actions_for_text("1765000000");
        assert!(time.iter().any(|a| a.id == "copy-time"));
        assert!(timestamp_only("12345").is_none());
        assert!(actions_for_text("12345").iter().all(|a| a.id != "copy-time"));
    }

    #[test]
    fn text_actions_follow_the_content() {
        assert_eq!(ids("hello world"), ["copy-clean"]);
        assert_eq!(ids("https://github.com/tauri-apps/tauri"), ["open-url", "copy-clean"]);
        assert_eq!(ids("see https://example.com for details"), ["copy-clean"]);
        assert_eq!(ids(r#"{"b":1,"a":[2]}"#), ["copy-clean", "format-json"]);
        assert_eq!(ids("{ not json"), ["copy-clean"]);
        let existing = std::env::temp_dir();
        let path = existing.display().to_string();
        let actions = actions_for_text(&path);
        assert_eq!(actions[0].id, "open-folder");
        assert_eq!(actions[0].label, "打开文件夹");
        assert!(ids(r"C:\definitely\missing\path.txt") == ["copy-clean"]);
    }

    #[test]
    fn ipc_views_serialize_camel_case_fields() {
        let picked = serde_json::to_value(PickedPath {
            path: r"C:\Apps".into(),
            is_dir: true,
        })
        .unwrap();
        assert_eq!(picked.get("isDir"), Some(&serde_json::json!(true)));
        assert!(picked.get("is_dir").is_none());

        let clip_view = serde_json::to_value(ClipboardView {
            settings: ClipboardSettings::default(),
            revision: 7,
            items: Vec::new(),
            path: String::new(),
            thumbs: HashMap::new(),
            image_files: HashMap::new(),
            paused: true,
            privacy_remaining: 180,
            broken: false,
            current: false,
        })
        .unwrap();
        assert_eq!(clip_view.get("revision"), Some(&serde_json::json!(7)));
        assert_eq!(clip_view.get("items"), Some(&serde_json::json!([])));
        assert_eq!(clip_view.get("privacyRemaining"), Some(&serde_json::json!(180)));
        assert!(clip_view.get("privacy_remaining").is_none());

        let notes_view = serde_json::to_value(NotesView {
            notes: Vec::new(),
            path: String::new(),
            broken: false,
            markdown_dir: r"D:\Notes".into(),
            markdown_warning: Some("跳过已存在的同名文件".into()),
        })
        .unwrap();
        assert_eq!(notes_view.get("markdownDir"), Some(&serde_json::json!(r"D:\Notes")));
        assert_eq!(notes_view.get("markdownWarning"), Some(&serde_json::json!("跳过已存在的同名文件")));
        assert!(notes_view.get("markdown_dir").is_none());
    }
}
