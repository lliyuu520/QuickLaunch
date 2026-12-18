//! Clipboard history commands and the semantic Ctrl+K actions computed for text.
use std::collections::HashMap;

use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::clipboard::{self, ClipItem, ClipKind, ClipboardMutationReply, ClipboardSettings, ClipboardSnapshot};
use crate::config::Store;
use crate::launch;
use crate::shell;
use super::{publish_config, sync_clipboard_menu};

// ---------------------------------------------------------------------------
// Clipboard history
// ---------------------------------------------------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipboardView {
    pub(super) settings: ClipboardSettings,
    pub(super) revision: u64,
    pub(super) items: Vec<ClipItem>,
    /// Where the history and images live, shown in settings.
    pub(super) path: String,
    /// Optional legacy bulk thumbnails; the list requests visible rows separately.
    pub(super) thumbs: HashMap<String, String>,
    /// File names of the full-size pictures, so the overlay can ask for one
    /// (`clip_image_file`) instead of every poll carrying every PNG.
    pub(super) image_files: HashMap<String, String>,
    /// True while recording is paused (paste mute or the user's privacy pause).
    pub(super) paused: bool,
    /// Seconds left of the user's privacy pause (0: not paused).
    pub(super) privacy_remaining: u64,
    /// The history file could not be read and was moved aside.
    pub(super) broken: bool,
    /// The clipboard content is already the newest item (only checked when
    /// `with_current` is set, since that means opening the clipboard).
    pub(super) current: bool,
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
    let ClipboardSnapshot { revision, items } = stored.snapshot();
    let mut thumbs = HashMap::new();
    let mut image_files = HashMap::new();
    if include_images {
        for item in items.iter().filter(|item| item.kind == ClipKind::Image) {
            if let Some(name) = item.file.as_ref() {
                image_files.insert(item.id.clone(), name.clone());
            }
            if let Some(path) = stored.thumb_path(item) {
                if let Ok(bytes) = std::fs::read(&path) {
                    thumbs.insert(item.id.clone(), crate::launch::data_url(&bytes));
                }
            }
        }
    }
    let current = with_current && clipboard::clipboard_matches_head(&items);
    ClipboardView {
        settings,
        revision,
        items,
        path: stored.dir().display().to_string(),
        thumbs,
        image_files,
        paused: stored.paused(),
        privacy_remaining: stored.privacy_remaining(),
        broken: stored.is_broken(),
        current,
    }
}

/// The UI invalidates the sequence when its first row changes.
#[tauri::command]
pub async fn clipboard_current(id: String, sequence: Option<u32>) -> Result<Option<(u32, bool)>, String> {
    let current = crate::win_clip::sequence_number();
    if current != 0 && Some(current) == sequence {
        return Ok(None);
    }
    tauri::async_runtime::spawn_blocking(move || {
        let matches = clipboard::store().get(&id).is_some_and(|item| {
            clipboard::clipboard_matches_head(std::slice::from_ref(&item))
        });
        (current == crate::win_clip::sequence_number()).then_some((current, matches))
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn clip_thumbnail(id: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let history = clipboard::store();
        let item = history.get(&id).ok_or("图片记录不存在")?;
        if item.kind != ClipKind::Image || item.file.as_deref() != Some(&clipboard::image_file_name(&id))
            || id.contains(['/', '\\', ':']) || id.contains("..")
        {
            return Err("图片记录无效".to_string());
        }
        let path = history.thumb_path(&item).ok_or("无法生成缩略图")?;
        let bytes = std::fs::read(path).map_err(|e| format!("读取缩略图失败：{e}"))?;
        Ok(crate::launch::data_url(&bytes))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Reads one picture from the history as a data URL.
#[tauri::command]
pub fn clip_image_file(name: String, full: Option<bool>) -> Result<String, String> {
    let history = clipboard::store();
    let dir = history
        .dir()
        .join(if full.unwrap_or(false) { "clipboard-images" } else { "clipboard-thumbs" });
    // Only plain file names living in the image folder are served.
    if name.contains('/') || name.contains('\\') || name.contains("..") {
        return Err("图片名不合法".into());
    }
    let bytes = std::fs::read(dir.join(&name)).map_err(|e| format!("读取图片失败：{e}"))?;
    Ok(crate::launch::data_url(&bytes))
}

/// Starts (or stops) recording. Enabling reads the current clipboard right
/// away, so history is useful immediately.
#[tauri::command]
pub fn set_clipboard_history(app: AppHandle, store: State<'_, Store>, enabled: bool) -> Result<ClipboardSettings, String> {
    let saved = store.update(|config| {
        config.clipboard.history = enabled;
        config.clipboard.normalize();
    })?;
    if enabled && saved.clipboard.history {
        clipboard::record_now(&app);
    }
    publish_config(&app, &saved);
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
    match store.update(|config| {
        config.clipboard.default_view = if config.clipboard.default_view == clipboard::DefaultView::History {
            clipboard::DefaultView::Search
        } else {
            clipboard::DefaultView::History
        };
        config.clipboard.enabled = true;
    }) {
        Ok(saved) => publish_config(app, &saved),
        Err(e) => {
            sync_clipboard_menu(&store.snapshot());
            shell::log_line(&format!("tray default view toggle failed: {e}"));
        }
    }
}

/// Tray "记录剪贴板历史": flips the flag and keeps the menu check in sync.
pub fn toggle_history_from_tray(app: &AppHandle) {
    let store = app.state::<Store>();
    let saved = match store.update(|config| config.clipboard.history = !config.clipboard.history) {
        Ok(saved) => saved,
        Err(e) => {
            sync_clipboard_menu(&store.snapshot());
            shell::log_line(&format!("tray clipboard toggle failed: {e}"));
            return;
        }
    };
    if saved.clipboard.history {
        clipboard::record_now(app);
    }
    publish_config(app, &saved);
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
pub fn toggle_clip_pin(id: String, with_revision: Option<bool>) -> Result<ClipboardMutationReply, String> {
    Ok(clipboard::store().toggle_pinned(&id)?.into_reply(with_revision))
}

#[tauri::command]
pub fn delete_clip(id: String, with_revision: Option<bool>) -> Result<ClipboardMutationReply, String> {
    Ok(clipboard::store().delete(&id)?.into_reply(with_revision))
}

#[tauri::command]
pub fn clear_clip_history(with_revision: Option<bool>) -> Result<ClipboardMutationReply, String> {
    Ok(clipboard::store().clear()?.into_reply(with_revision))
}

/// Puts an item back on the clipboard. Image items are written as a bitmap so
/// they can be pasted anywhere.
#[tauri::command]
pub async fn copy_clip(app: AppHandle, id: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || clipboard::copy_item(&app, &id).map(|item| item.id))
        .await
        .map_err(|e| e.to_string())?
}

/// Copies plain text (a skill's `/name`, a calculator answer) and pastes it
/// into the window the launcher came from.
#[tauri::command]
pub async fn paste_text(app: AppHandle, text: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
        crate::win_clip::write_text(&app, &text)?;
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
pub fn color_only(text: &str) -> Option<[u8; 4]> {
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
pub fn timestamp_only(text: &str) -> Option<String> {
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
