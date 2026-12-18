//! Sidecar settings outside launcher.json: web-search fallback, folder opener,
//! Everything exemptions, and the web-search command that reads them.
use serde::{Deserialize, Serialize};
use tauri::AppHandle;

use crate::launch;
use crate::shell;
use super::settings_root;

// ---------------------------------------------------------------------------
// Web search fallback (the settings switch the user chose)
// ---------------------------------------------------------------------------

/// Search engines the fallback can point at; "custom" uses the URL below.
pub const SEARCH_ENGINES: [(&str, &str); 5] = [
    ("bing", "https://www.bing.com/search?q={query}"),
    ("google", "https://www.google.com/search?q={query}"),
    ("baidu", "https://www.baidu.com/s?wd={query}"),
    ("ddg", "https://duckduckgo.com/?q={query}"),
    ("custom", ""),
];

const FALLBACK_FILE: &str = "search-fallback.json";

#[derive(Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SearchFallback {
    /// Off by default: no surprise traffic from a launcher.
    pub enabled: bool,
    pub engine: String,
    /// Template used when `engine` is "custom" (or unknown).
    pub template: String,
}

impl SearchFallback {
    pub(super) fn normalized(mut self) -> Self {
        let known = SEARCH_ENGINES.iter().any(|(id, _)| *id == self.engine);
        if !known {
            self.engine = "bing".into();
        }
        self.template = self.template.trim().to_string();
        self
    }

    /// The URL to open for `query`, or None when the fallback is off / broken.
    pub fn url_for(&self, query: &str) -> Option<String> {
        if !self.enabled {
            return None;
        }
        let template = match self.engine.as_str() {
            "custom" => self.template.as_str(),
            other => SEARCH_ENGINES
                .iter()
                .find(|(id, _)| *id == other)
                .map(|(_, url)| *url)?,
        };
        if !template.contains("{query}") {
            return None;
        }
        Some(template.replace("{query}", &encode_query(query)))
    }
}

/// URL-encodes a search term (spaces become `+`, as search engines expect).
fn encode_query(query: &str) -> String {
    let mut out = String::new();
    for byte in query.trim().bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            b' ' => out.push('+'),
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

fn fallback_file(app: &AppHandle) -> Option<std::path::PathBuf> {
    Some(settings_root(app)?.join(FALLBACK_FILE))
}

fn read_fallback(app: &AppHandle) -> SearchFallback {
    fallback_file(app)
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|text| serde_json::from_str::<SearchFallback>(&text).ok())
        .unwrap_or_default()
        .normalized()
}

#[derive(Serialize)]
pub struct SearchFallbackView {
    settings: SearchFallback,
    engines: Vec<(&'static str, &'static str)>,
}

fn fallback_view(settings: SearchFallback) -> SearchFallbackView {
    SearchFallbackView {
        settings,
        engines: SEARCH_ENGINES.to_vec(),
    }
}

#[tauri::command]
pub fn search_fallback(app: AppHandle) -> SearchFallbackView {
    fallback_view(read_fallback(&app))
}

/// Saves the fallback settings; kept out of launcher.json so the config stays
/// the user's own entries.
#[tauri::command]
pub fn set_search_fallback(app: AppHandle, settings: SearchFallback) -> Result<SearchFallback, String> {
    let settings = settings.normalized();
    let path = fallback_file(&app).ok_or("找不到数据目录")?;
    let json = serde_json::to_string_pretty(&settings).map_err(|e| e.to_string())?;
    crate::storage::write_atomic(&path, json.as_bytes()).map_err(|e| format!("保存失败：{e}"))?;
    Ok(settings)
}

// ---------------------------------------------------------------------------
// Folder opener (Explorer or Arke)
// ---------------------------------------------------------------------------

const APP_SETTINGS_FILE: &str = "app-settings.json";

/// Which program opens folders and files. Kept in its own small file next to
/// search-fallback.json so launcher.json stays the user's own entries.
#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FolderOpener {
    /// The system association (Windows Explorer).
    #[default]
    System,
    /// The Arke file manager, when installed.
    Arke,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppSettings {
    pub folder_opener: FolderOpener,
    /// Path fragments Everything results are filtered by. `None` uses the
    /// built-in list (`everything::DEFAULT_EXEMPT`); `Some(list)` replaces it.
    pub everything_exempt: Option<Vec<String>>,
}

fn app_settings_file(app: &AppHandle) -> Option<std::path::PathBuf> {
    Some(settings_root(app)?.join(APP_SETTINGS_FILE))
}

/// Settings as stored on disk; a missing or broken file means the defaults.
pub(crate) fn store_settings(app: &AppHandle) -> AppSettings {
    app_settings_file(app)
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|text| serde_json::from_str::<AppSettings>(&text).ok())
        .unwrap_or_default()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettingsView {
    settings: AppSettings,
    /// Arke is installed, so the folder-opener switch is worth offering.
    arke_installed: bool,
}

#[tauri::command]
pub fn app_settings(app: AppHandle) -> AppSettingsView {
    AppSettingsView {
        settings: store_settings(&app),
        arke_installed: launch::arke_installed(),
    }
}

#[tauri::command]
pub fn set_app_settings(
    app: AppHandle,
    settings: AppSettings,
) -> Result<AppSettingsView, String> {
    let path = app_settings_file(&app).ok_or("找不到数据目录")?;
    let json = serde_json::to_string_pretty(&settings).map_err(|e| e.to_string())?;
    crate::storage::write_atomic(&path, json.as_bytes()).map_err(|e| format!("保存失败：{e}"))?;
    Ok(AppSettingsView {
        settings,
        arke_installed: launch::arke_installed(),
    })
}

/// Opens the configured search engine with `query` (the frontend offers this
/// row only when no entry or quicklink matches).
#[tauri::command]
pub async fn web_search(app: AppHandle, query: String) -> Result<(), String> {
    let settings = read_fallback(&app);
    let url = settings
        .url_for(&query)
        .ok_or_else(|| "网页搜索未开启，可在设置里打开".to_string())?;
    tauri_plugin_opener::OpenerExt::opener(&app)
        .open_url(url, None::<&str>)
        .map_err(|e| format!("无法打开浏览器：{e}"))?;
    shell::hide_window(&app);
    Ok(())
}
