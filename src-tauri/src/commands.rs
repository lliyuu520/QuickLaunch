//! IPC commands. Every command is a thin wrapper over `config`/`launch`/`shell`.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};

use crate::clipboard::{self, ClipItem, ClipKind, ClipboardSettings};
use crate::config::{self, LauncherConfig, LoadResult, Store};
use crate::discover;
use crate::launch::{self, IconCache};
use crate::notes::{self, NoteDraft, NoteItem};
use crate::shell;
use crate::skills;
use crate::sys_cmd;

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
    if config.hotkey != previous.hotkey {
        hotkey.apply(&config.hotkey)?;
    }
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
    if config.clipboard.notes_dir != previous.clipboard.notes_dir {
        notes::set_markdown_dir(&config.clipboard.notes_dir);
    }
    let saved = store.save(config)?;
    shell::log_line("config saved");
    let hotkey_warnings = hotkey.sync_directs();
    if saved.clipboard.history && !previous.clipboard.history {
        clipboard::record_now(&app);
    }
    let _ = app.emit_history();
    // Re-read the stored hotkey so the UI shows what is actually registered.
    let _ = app.emit_hotkey(&saved.hotkey);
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

trait EmitHotkey {
    fn emit_hotkey(&self, hotkey: &str) -> Result<(), String>;
    fn emit_history(&self) -> Result<(), String>;
}

impl EmitHotkey for AppHandle {
    fn emit_hotkey(&self, hotkey: &str) -> Result<(), String> {
        use tauri::Emitter;
        self.emit_to(shell::MAIN_WINDOW, "launcher://hotkey", hotkey)
            .map_err(|e| e.to_string())
    }

    fn emit_history(&self) -> Result<(), String> {
        use tauri::Emitter;
        self.emit_to(
            shell::MAIN_WINDOW,
            "launcher://clipboard",
            clipboard::store().list(),
        )
        .map_err(|e| e.to_string())
    }
}

/// Where the scan cache lives for this installation.
fn discovery_cache(app: &AppHandle, store: &Store) -> Option<std::path::PathBuf> {
    let base = app
        .path()
        .app_local_data_dir()
        .or_else(|_| app.path().app_config_dir())
        .ok()?;
    let _ = store;
    Some(base.join("discovered.json"))
}

/// True when the scan cache is missing, from an older scanner or older than
/// `discover::CACHE_MAX_AGE_MS`.
pub fn discovery_cache_is_stale(app: &AppHandle) -> bool {
    let store = app.state::<Store>();
    match discovery_cache(app, &store) {
        Some(path) => discover::cache_is_stale(&path, shell::now_ms()),
        None => true,
    }
}

/// Installs the discovered apps that are missing from the config, keeping every
/// existing entry untouched. Returns the number of new entries.
pub fn auto_import(app: &AppHandle, store: &Store, force: bool) -> usize {
    let cache = discovery_cache(app, store);
    let items = discover::discover(cache.as_deref(), force);
    let mut config = store.snapshot();
    let added = discover::merge_into(&mut config, &items);
    if added > 0 {
        match store.save(config) {
            Ok(_) => shell::log_line(&format!("auto-imported {added} entries")),
            Err(e) => shell::log_line(&format!("auto-import failed: {e}")),
        }
    }
    added
}

/// "重新扫描": scans again regardless of the cache, so apps installed since
/// the last scan appear. Runs off the UI thread because scan_all() touches
/// hundreds of shortcuts and starts PowerShell for Store apps.
#[tauri::command]
pub async fn rescan_entries(app: AppHandle) -> Result<usize, String> {
    let handle = app.clone();
    let added = tauri::async_runtime::spawn_blocking(move || {
        let store = handle.state::<Store>();
        auto_import(&handle, &store, true)
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(added)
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
pub async fn load_icons(store: State<'_, Store>, icons: State<'_, IconCache>) -> Result<Vec<IconResult>, String> {
    let entries = store.snapshot().entries;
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
pub fn reset_config(store: State<'_, Store>) -> Result<LauncherConfig, String> {
    let config = store.reset_broken()?;
    shell::log_line("broken config backed up and reset");
    Ok(config)
}

#[tauri::command]
pub fn hide_window(app: AppHandle) {
    shell::hide_window(&app);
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
    path: String,
    is_dir: bool,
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
        let _ = tx.send(result);
    };
    if kind == "folder" {
        dialog.pick_folder(move |p| handle(p));
    } else {
        dialog.pick_file(move |p| handle(p));
    }
    rx.recv().await.ok_or_else(|| "对话框意外关闭".to_string())
}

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
    fn normalized(mut self) -> Self {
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
    let base = app
        .path()
        .app_local_data_dir()
        .or_else(|_| app.path().app_config_dir())
        .ok()?;
    Some(base.join(FALLBACK_FILE))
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
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let json = serde_json::to_string_pretty(&settings).map_err(|e| e.to_string())?;
    std::fs::write(&path, json).map_err(|e| format!("保存失败：{e}"))?;
    Ok(settings)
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

// ---------------------------------------------------------------------------
// Clipboard history
// ---------------------------------------------------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipboardView {
    settings: ClipboardSettings,
    items: Vec<ClipItem>,
    /// Where the history and images live, shown in settings.
    path: String,
    /// PNG data URL for image items (computed on demand, so the poller and the
    /// main panel stay cheap).
    images: HashMap<String, String>,
    /// True while recording is paused (paste mute or the user's privacy pause).
    paused: bool,
    /// Seconds left of the user's privacy pause (0: not paused).
    privacy_remaining: u64,
    /// The history file could not be read and was moved aside.
    broken: bool,
    /// The clipboard content is already the newest item (only checked when
    /// `with_current` is set, since that means opening the clipboard).
    current: bool,
}

#[tauri::command]
pub fn clipboard_view(
    store: State<'_, Store>,
    include_images: bool,
    with_current: bool,
) -> ClipboardView {
    let stored = clipboard::store();
    let mut settings = store.snapshot().clipboard;
    settings.normalize();
    let items = stored.list();
    let mut images = HashMap::new();
    if include_images {
        for item in items.iter().filter(|item| item.kind == ClipKind::Image) {
            if let Some(path) = stored.image_path(item) {
                if let Ok(bytes) = std::fs::read(&path) {
                    images.insert(item.id.clone(), crate::launch::data_url(&bytes));
                }
            }
        }
    }
    let current = with_current && clipboard::clipboard_matches_head(&items);
    ClipboardView {
        settings,
        items,
        path: stored.dir().display().to_string(),
        images,
        paused: stored.paused(),
        privacy_remaining: stored.privacy_remaining(),
        broken: stored.is_broken(),
        current,
    }
}

/// Starts (or stops) recording. Enabling reads the current clipboard right
/// away, so history is useful immediately.
#[tauri::command]
pub fn set_clipboard_history(app: AppHandle, store: State<'_, Store>, enabled: bool) -> Result<ClipboardSettings, String> {
    let mut config = store.snapshot();
    config.clipboard.history = enabled;
    config.clipboard.normalize();
    let saved = store.save(config)?;
    if enabled && saved.clipboard.history {
        clipboard::record_now(&app);
    }
    let _ = app.emit_history();
    Ok(saved.clipboard)
}

/// The tray check item; kept so the state can follow the setting.
pub static RECORD_MENU_ITEM: std::sync::OnceLock<tauri::menu::CheckMenuItem<tauri::Wry>> =
    std::sync::OnceLock::new();

/// Tray "呼出时显示剪贴板历史"; mirrors `defaultView`.
pub static DEFAULT_VIEW_ITEM: std::sync::OnceLock<tauri::menu::CheckMenuItem<tauri::Wry>> =
    std::sync::OnceLock::new();

/// Tray "呼出时显示剪贴板历史": toggles the start view. Recording stays on.
pub fn set_default_view_from_tray(app: &AppHandle) {
    let store = app.state::<Store>();
    let mut config = store.snapshot();
    let history = config.clipboard.default_view == clipboard::DefaultView::History;
    config.clipboard.default_view = if history {
        clipboard::DefaultView::Search
    } else {
        clipboard::DefaultView::History
    };
    config.clipboard.enabled = true;
    if let Err(e) = store.save(config) {
        shell::log_line(&format!("tray default view toggle failed: {e}"));
        return;
    }
    if let Some(item) = DEFAULT_VIEW_ITEM.get() {
        let _ = item.set_checked(!history);
    }
    let _ = app.emit_history();
}

/// Tray "记录剪贴板历史": flips the flag and keeps the menu check in sync.
pub fn toggle_history_from_tray(app: &AppHandle) {
    let store = app.state::<Store>();
    let mut config = store.snapshot();
    config.clipboard.history = !config.clipboard.history;
    let saved = match store.save(config) {
        Ok(saved) => saved,
        Err(e) => {
            shell::log_line(&format!("tray clipboard toggle failed: {e}"));
            return;
        }
    };
    if saved.clipboard.history {
        clipboard::record_now(app);
    }
    let _ = app.emit_history();
    if let Some(item) = RECORD_MENU_ITEM.get() {
        let _ = item.set_checked(saved.clipboard.history);
    }
}

/// Short mute around writing an item back / pasting it (see above).
#[tauri::command]
pub fn set_clipboard_paused(paused: bool) {
    if paused {
        clipboard::store().pause();
    } else {
        clipboard::store().resume();
    }
}

/// The user's "暂停记录 5 分钟" switch; hiding the window does not cancel it.
#[tauri::command]
pub fn set_clipboard_privacy_pause(paused: bool) -> u64 {
    if paused {
        clipboard::store().pause_privacy();
    } else {
        clipboard::store().cancel_privacy();
    }
    clipboard::store().privacy_remaining()
}

#[tauri::command]
pub fn toggle_clip_pin(id: String) -> Result<Vec<ClipItem>, String> {
    let stored = clipboard::store();
    let pinned = stored
        .get(&id)
        .map(|item| !item.pinned)
        .ok_or_else(|| "剪贴板记录不存在".to_string())?;
    stored.set_pinned(&id, pinned)?;
    Ok(stored.list())
}

#[tauri::command]
pub fn delete_clip(id: String) -> Result<Vec<ClipItem>, String> {
    clipboard::store().delete(&id)?;
    Ok(clipboard::store().list())
}

#[tauri::command]
pub fn clear_clip_history() -> Result<Vec<ClipItem>, String> {
    clipboard::store().clear()?;
    Ok(Vec::new())
}

/// Puts an item back on the clipboard. Image items are written as a bitmap so
/// they can be pasted anywhere.
#[tauri::command]
pub async fn copy_clip(id: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || clipboard::copy_item(&id).map(|item| item.id))
        .await
        .map_err(|e| e.to_string())?
}

/// Copies plain text (a skill's `/name`, a calculator answer) and pastes it
/// into the window the launcher came from.
#[tauri::command]
pub async fn paste_text(app: AppHandle, text: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
        crate::win_clip::copy_text(&text)?;
        clipboard::store().mark_own_write();
        shell::hide_window(&app);
        crate::win::paste_into_previous_window();
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Copies an item and pastes it into the window that had focus before the
/// launcher opened.
#[tauri::command]
pub async fn paste_clip(app: AppHandle, id: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || clipboard::paste_item(&app, &id).map(|item| item.id))
        .await
        .map_err(|e| e.to_string())?
}

// ---------------------------------------------------------------------------
// Clipboard actions, notes, secondary actions and system commands
// ---------------------------------------------------------------------------

/// Secondary actions a history row offers (open, again and again, in the same
/// place): open-url, open-folder, format-json, or copy-clean for plain text.
/// Worked out in Rust so "this is a URL / a folder / JSON" is decided once.
#[derive(Serialize)]
pub struct ClipboardAction {
    pub id: String,
    pub label: String,
    pub target: Option<String>,
    /// CSS colour for a colour swatch in the UI (`#RRGGBB`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

fn valid_json(text: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(text.trim()).ok()?;
    serde_json::to_string_pretty(&value).ok()
}

#[tauri::command]
pub fn clipboard_actions(id: String) -> Vec<ClipboardAction> {
    let Some(item) = clipboard::store().get(&id) else {
        return Vec::new();
    };
    if item.kind != ClipKind::Text {
        return Vec::new();
    }
    actions_for_text(item.text.as_deref().unwrap_or_default())
}

/// `#RGB`, `#RRGGBB`, `#RRGGBBAA` or `rgb(…)` on its own: the colour values.
fn color_only(text: &str) -> Option<[u8; 4]> {
    let lower = text.to_ascii_lowercase();
    if let Some(hex) = lower.strip_prefix('#') {
        let digits: Vec<u8> = hex
            .chars()
            .map(|c| c.to_digit(16).map(|d| d as u8))
            .collect::<Option<_>>()?;
        let pair = |hi: u8, lo: u8| hi * 16 + lo;
        return match digits.len() {
            3 => Some([digits[0] * 17, digits[1] * 17, digits[2] * 17, 255]),
            6 => Some([pair(digits[0], digits[1]), pair(digits[2], digits[3]), pair(digits[4], digits[5]), 255]),
            8 => Some([
                pair(digits[0], digits[1]),
                pair(digits[2], digits[3]),
                pair(digits[4], digits[5]),
                pair(digits[6], digits[7]),
            ]),
            _ => None,
        };
    }
    let inner = lower.strip_prefix("rgb(")?.strip_suffix(')')?;
    let parts: Vec<u8> = inner
        .split(',')
        .map(|part| part.trim().parse::<u8>().ok())
        .collect::<Option<_>>()?;
    match parts.len() {
        3 => Some([parts[0], parts[1], parts[2], 255]),
        4 => Some([parts[0], parts[1], parts[2], parts[3]]),
        _ => None,
    }
}

fn rgba_hex([r, g, b, a]: [u8; 4]) -> String {
    if a == 255 {
        format!("#{r:02X}{g:02X}{b:02X}")
    } else {
        format!("#{r:02X}{g:02X}{b:02X}{a:02X}")
    }
}

fn rgba_parts([r, g, b, a]: [u8; 4]) -> String {
    if a == 255 {
        format!("rgb({r}, {g}, {b})")
    } else {
        format!("rgba({r}, {g}, {b}, {:.2})", a as f32 / 255.0)
    }
}

/// A bare 10- or 13-digit Unix timestamp, rendered in local time.
fn timestamp_only(text: &str) -> Option<String> {
    let digits = text.chars().all(|c| c.is_ascii_digit());
    let is_ms = text.len() == 13;
    if !digits || !(text.len() == 10 || is_ms) {
        return None;
    }
    let value: i64 = text.parse().ok()?;
    let ms = if is_ms { value } else { value.checked_mul(1000)? };
    // 2001 … 2286, as in the inline calculator: outside that it is a number.
    if !(1_000_000_000_000..=10_000_000_000_000).contains(&ms) {
        return None;
    }
    let (date, time) = crate::win::local_date_time(ms);
    Some(format!("{date} {time}"))
}

/// The actions a piece of copied text offers. Kept separate from the store so
/// it can be unit-tested without a clipboard or a running app.
pub fn actions_for_text(text: &str) -> Vec<ClipboardAction> {
    let trimmed = text.trim();
    let mut actions = vec![ClipboardAction {
        id: "copy-clean".into(),
        label: "纯文本粘贴（合并换行）".into(),
        target: None,
        color: None,
    }];
    let one_line = !trimmed.contains(char::is_whitespace) && !trimmed.is_empty();
    let is_url = (trimmed.starts_with("http://") || trimmed.starts_with("https://"))
        && one_line
        && trimmed.contains('.');
    if is_url {
        actions.insert(
            0,
            ClipboardAction {
                id: "open-url".into(),
                label: "在浏览器打开链接".into(),
                target: Some(trimmed.to_string()),
                color: None,
            },
        );
    }
    // Drive-letter or UNC paths, one per line. Only existing paths get the
    // action, so a sentence that happens to start with "C:\" is not offered.
    let mut existing: Vec<&str> = Vec::new();
    for line in trimmed.lines().take(50) {
        let line = line.trim().trim_matches('"');
        let is_path = (line.len() > 3
            && line.as_bytes()[1] == b':'
            && matches!(line.as_bytes()[2], b'\\' | b'/'))
            || line.starts_with("\\\\");
        if is_path && std::path::Path::new(line).exists() {
            existing.push(line);
        }
    }
    if !existing.is_empty() {
        let all_dirs = existing.iter().all(|p| std::path::Path::new(p).is_dir());
        actions.insert(
            if is_url { 1 } else { 0 },
            ClipboardAction {
                id: "open-folder".into(),
                label: if existing.len() > 1 {
                    format!("打开这 {} 个位置", existing.len())
                } else if all_dirs {
                    "打开文件夹".into()
                } else {
                    "打开所在文件夹".into()
                },
                target: Some(existing.join("\n")),
                color: None,
            },
        );
    }
    if let Some(hex) = color_only(trimmed) {
        actions.push(ClipboardAction {
            id: "copy-color".into(),
            label: format!("复制颜色 {}({})", rgba_hex(hex), rgba_parts(hex)),
            target: Some(format!("{} {}", rgba_hex(hex), rgba_parts(hex))),
            color: Some(rgba_hex([hex[0], hex[1], hex[2], 255])),
        });
    }
    if let Some(stamp) = timestamp_only(trimmed) {
        actions.push(ClipboardAction {
            id: "copy-time".into(),
            label: format!("复制时间 {}", stamp),
            target: Some(stamp),
            color: None,
        });
    }
    if trimmed.starts_with(['{', '[']) && valid_json(trimmed).is_some() {
        actions.push(ClipboardAction {
            id: "format-json".into(),
            label: "复制格式化 JSON".into(),
            target: None,
            color: None,
        });
    }
    actions
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NotesView {
    notes: Vec<NoteItem>,
    /// Where notes.json lives, shown in settings.
    path: String,
    broken: bool,
    /// The optional Markdown folder (settings), empty when off.
    markdown_dir: String,
}

#[tauri::command]
pub fn notes_view() -> NotesView {
    let stored = notes::store();
    // Bring the optional Markdown folder up to date with notes.json, e.g. after
    // the folder was chosen while the app was running.
    notes::sync_markdown();
    NotesView {
        notes: stored.list(),
        path: stored.dir().join("notes.json").display().to_string(),
        broken: stored.is_broken(),
        markdown_dir: notes::markdown_dir(),
    }
}

#[tauri::command]
pub fn upsert_note(app: AppHandle, draft: NoteDraft) -> Result<NoteItem, String> {
    let saved = notes::store().upsert(draft, shell::now_ms())?;
    notes::emit_changed(&app);
    saved.ok_or_else(|| "便签内容为空，未保存".to_string())
}

#[tauri::command]
pub fn toggle_note_pin(app: AppHandle, id: String) -> Result<NoteItem, String> {
    let pinned = notes::store()
        .get(&id)
        .map(|note| !note.pinned)
        .ok_or_else(|| "便签不存在".to_string())?;
    let saved = notes::store().set_pinned(&id, pinned)?;
    notes::emit_changed(&app);
    Ok(saved)
}

#[tauri::command]
pub fn delete_note(app: AppHandle, id: String) -> Result<(), String> {
    notes::store().delete(&id)?;
    notes::emit_changed(&app);
    Ok(())
}

#[tauri::command]
pub async fn copy_note(id: String) -> Result<NoteItem, String> {
    tauri::async_runtime::spawn_blocking(move || notes::copy_note(&id))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn paste_note(app: AppHandle, id: String) -> Result<NoteItem, String> {
    tauri::async_runtime::spawn_blocking(move || notes::paste_note(&app, &id))
        .await
        .map_err(|e| e.to_string())?
}

/// `n <text>` in the search box: stores the text and reports what was saved.
#[tauri::command]
pub fn capture_note(app: AppHandle, text: String) -> Result<NoteItem, String> {
    notes::capture_text(&app, &text)?
        .ok_or_else(|| "便签内容为空，未保存".to_string())
}

/// "存为便签" on a clipboard row.
#[tauri::command]
pub fn clip_to_note(app: AppHandle, id: String) -> Result<NoteItem, String> {
    let item = clipboard::store()
        .get(&id)
        .ok_or_else(|| "剪贴板记录不存在".to_string())?;
    let text = item
        .text
        .filter(|_| item.kind == ClipKind::Text)
        .ok_or_else(|| "只有文本可以存为便签".to_string())?;
    notes::capture_text(&app, &text)?
        .ok_or_else(|| "便签内容为空，未保存".to_string())
}

#[tauri::command]
pub fn toggle_note_checkbox(app: AppHandle, id: String, line: usize) -> Result<NoteItem, String> {
    let note = notes::store().get(&id).ok_or_else(|| "便签不存在".to_string())?;
    let content = notes::toggle_checkbox(&note.content, line)
        .ok_or_else(|| "这一行不是待办项".to_string())?;
    let saved = notes::store().upsert(
        NoteDraft {
            id: Some(id),
            title: note.title,
            content,
            tags: note.tags,
            color: Some(note.color),
        },
        shell::now_ms(),
    )?;
    notes::emit_changed(&app);
    saved.ok_or_else(|| "便签不存在".to_string())
}

/// "打开所在位置" for a file-copy row.
#[tauri::command]
pub fn reveal_clip_files(app: AppHandle, id: String) -> Result<(), String> {
    let item = clipboard::store()
        .get(&id)
        .ok_or_else(|| "剪贴板记录不存在".to_string())?;
    let files = item.files.ok_or_else(|| "这条记录不是文件".to_string())?;
    launch::reveal_files(&files)?;
    shell::hide_window(&app);
    Ok(())
}

/// Ctrl+K semantic actions on clipboard text: open the link or the folder the
/// text holds (the backend decided it does).
#[tauri::command]
pub fn open_clip_target(app: AppHandle, action: String, target: String) -> Result<(), String> {
    launch::run_clip_action(&action, &target)?;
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

// ---------------------------------------------------------------------------
// Skills cheat sheet
// ---------------------------------------------------------------------------

#[derive(Serialize)]
pub struct SkillsView {
    skills: Vec<skills::SkillItem>,
    /// Folders that exist, shown in the sheet's footer.
    roots: Vec<skills::SkillRoot>,
}

/// Reads (or re-reads) the installed skills' SKILL.md files.
#[tauri::command]
pub async fn skills_view(app: AppHandle, force: bool) -> SkillsView {
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let cache = handle.state::<skills::SkillCache>();
        let roots = skills::default_roots();
        SkillsView {
            skills: cache.list(&roots, force),
            roots: cache.roots(&roots),
        }
    })
    .await
    .unwrap_or(SkillsView {
        skills: Vec::new(),
        roots: Vec::new(),
    })
}

/// "刷新": forget the cache and read the folders again.
#[tauri::command]
pub async fn refresh_skills(app: AppHandle) -> SkillsView {
    skills_view(app, true).await
}

/// Opens a skill's SKILL.md in the default editor.
#[tauri::command]
pub fn open_skill(app: AppHandle, path: String) -> Result<(), String> {
    let file = std::path::Path::new(&path);
    if !file.is_file() {
        return Err("SKILL.md 不存在，可能已被删除".into());
    }
    tauri_plugin_opener::OpenerExt::opener(&app)
        .open_path(path, None::<&str>)
        .map_err(|e| format!("无法打开：{e}"))?;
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
}

/// Where this instance keeps its data: the "数据" settings tab shows it.
#[tauri::command]
pub fn data_info(store: State<'_, Store>) -> DataInfo {
    let config_dir = std::path::Path::new(&store.snapshot_path())
        .parent()
        .map(|dir| dir.display().to_string())
        .unwrap_or_default();
    let portable_dir = std::env::var_os("QL_PORTABLE")
        .map(|_| {
            std::env::current_exe()
                .ok()
                .and_then(|exe| exe.parent().map(|p| p.to_path_buf()))
                .unwrap_or_default()
        })
        .map(|dir| dir.display().to_string())
        .unwrap_or_default();
    if !portable_dir.is_empty() {
        let path = std::path::PathBuf::from(&portable_dir);
        if data_folder_looks_foreign(&path) {
            shell::log_line("WARNING: portable data folder also holds an installed copy");
        }
    }
    DataInfo {
        // The backend reports camelCase to the frontend.
        portable: !portable_dir.is_empty(),
        portable_warning: !portable_dir.is_empty()
            && data_folder_looks_foreign(std::path::Path::new(&portable_dir)),
        config_dir,
        portable_dir,
    }
}

#[tauri::command]
pub fn restart_app(app: AppHandle) -> Result<(), String> {
    if std::env::var_os("QL_PORTABLE").is_none() {
        return Err("常规模式请使用安装程序升级".into());
    }
    let exe = std::env::current_exe().map_err(|e| format!("找不到程序位置：{e}"))?;
    let mut cmd = std::process::Command::new(&exe);
    cmd.current_dir(exe.parent().unwrap_or(std::path::Path::new(".")));
    cmd.env("QL_PORTABLE", "1");
    cmd.spawn().map_err(|e| format!("无法重新启动：{e}"))?;
    shell::log_line("restarting portable instance");
    app.exit(0);
    Ok(())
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
            items: Vec::new(),
            path: String::new(),
            images: HashMap::new(),
            paused: true,
            privacy_remaining: 180,
            broken: false,
            current: false,
        })
        .unwrap();
        assert_eq!(clip_view.get("privacyRemaining"), Some(&serde_json::json!(180)));
        assert!(clip_view.get("privacy_remaining").is_none());

        let notes_view = serde_json::to_value(NotesView {
            notes: Vec::new(),
            path: String::new(),
            broken: false,
            markdown_dir: r"D:\Notes".into(),
        })
        .unwrap();
        assert_eq!(notes_view.get("markdownDir"), Some(&serde_json::json!(r"D:\Notes")));
        assert!(notes_view.get("markdown_dir").is_none());
    }
}
