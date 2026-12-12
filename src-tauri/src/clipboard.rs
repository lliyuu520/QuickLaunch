//! Clipboard history: capture, persistence, pruning and the two actions a
//! launcher user needs — copy an old item back and paste it into the window
//! they were working in.
//!
//! Mirrors the common design of mainstream tools (PowerToys, Ditto, Raycast,
//! uTools, ZTools): a conservative allowlist of formats (plain text + bitmap),
//! skipping oversized or secret-looking clipboard data, de-duplication to the
//! top item, an optional "ignore this app" list, a bounded persisted history,
//! and a README next to the data that states exactly what is stored.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter, Manager};

use serde::{Deserialize, Serialize};

use crate::config::Store;
use crate::win;
use crate::win_clip;

/// How often the clipboard sequence number is checked while history is on.
/// One cheap `GetClipboardSequenceNumber` call per tick; nothing else runs
/// unless the number changed.
const POLL_INTERVAL: Duration = Duration::from_millis(150);
/// A format owner may take a moment to render CF_DIB on request; wait this
/// long after the last change before reading so we do not cache a half-written
/// image (PowerToys uses the same trick).
const SETTLE_DELAY: Duration = Duration::from_millis(180);
/// Longest text kept as one item.
const MAX_TEXT_CHARS: usize = 200_000;
/// Largest clipboard bitmap kept. Larger screenshots are skipped.
const MAX_IMAGE_PIXELS: u64 = 32_000_000;
/// The mute around writing an item back and pasting it ends by itself after
/// this long (see `ClipboardStore::paused`): an app that hangs after being
/// asked to paste must not stop the history forever.
const PAUSE_LIMIT: Duration = Duration::from_secs(3);
/// How long the user's own "pause recording" lasts. Unlike the paste mute it
/// is not touched by hiding the window; it ends on time or when turned off.
pub const PRIVACY_PAUSE: Duration = Duration::from_secs(300);

const HISTORY_FILE: &str = "clipboard.json";
const IMAGE_DIR: &str = "clipboard-images";
const README_FILE: &str = "README.txt";

const README_TEXT: &str = "QuickLaunch 剪贴板历史\n\
\n\
存放内容\n\
- 剪贴板里的纯文本（最多 20 万字，格式信息不保留）。\n\
- 剪贴板里的图片（位图），以 PNG 存放在 clipboard-images 文件夹。\n\
- 浏览器/系统截图工具未放入位图的截图，会按来源窗口区域补截一张。\n\
- 看起来像密码或密钥的内容默认不记录。\n\
\n\
隐私\n\
- 资源管理器里复制的文件只记录路径文字，不记录文件内容。\n\
- 在设置里加入「不记录来源应用」的程序，其复制内容永远不会被记录。\n\
- 设置里可随时关闭记录或一键清空。\n\
\n\
数据\n\
- clipboard.json 就是全部历史；删除它即清空所有记录。\n\
- 数据只保存在本机，不会上传。\n";

// ---------------------------------------------------------------------------
// Model
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ClipKind {
    Text,
    Image,
}

/// How an image item was obtained. Shown in the UI so a fallback capture is
/// never mistaken for the original copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ImageSource {
    /// A real bitmap was on the clipboard.
    Clipboard,
    /// No bitmap was available; the source window's screen area was grabbed.
    Screen,
}

/// One history entry. Images keep only metadata here; the pixels live in a
/// PNG file so listing the history never loads image data.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipItem {
    pub id: String,
    pub kind: ClipKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub content_hash: String,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
    #[serde(default)]
    pub pinned: bool,
    /// Unix ms when the copy was observed.
    pub created_at: i64,
    /// Executable name the copy most likely came from.
    #[serde(default)]
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_source: Option<ImageSource>,
    /// For file copies (CF_HDROP): the full paths, one per entry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<Vec<String>>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct HistoryFile {
    schema_version: u32,
    items: Vec<ClipItem>,
}

// ---------------------------------------------------------------------------
// Settings (stored in launcher.json; a config without them gets the defaults)
// ---------------------------------------------------------------------------

/// Maximum number of items kept (not counting pins).
pub const DEFAULT_LIMIT: usize = 200;
pub const MIN_LIMIT: usize = 50;
pub const MAX_LIMIT: usize = 500;
/// Longest retention the settings offer (10 years: "effectively never").
pub const MAX_RETENTION_DAYS: u32 = 3650;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ClipboardSettings {
    /// History is on by default: this is why the feature exists.
    pub enabled: bool,
    /// Record new copies. Turning it off keeps existing items until cleared.
    pub history: bool,
    /// What the main hotkey opens: search, or the clipboard history.
    pub default_view: DefaultView,
    /// Enter pastes straight into the previous app; off means Enter copies
    /// and the user pastes with Ctrl+V themselves (PowerToys' "paste as plain
    /// text" style choice, and the safer default for a first version).
    pub paste_on_enter: bool,
    pub limit: usize,
    /// Exe names whose copies are never recorded.
    pub ignored_apps: Vec<String>,
    /// Days after which an unpinned item is dropped (0 = never). Pins stay
    /// until removed by hand.
    #[serde(default)]
    pub retention_days: u32,
    /// Optional folder that also receives one Markdown file per note (so notes
    /// show up in Obsidian / a synced folder). Empty: notes.json only.
    #[serde(default)]
    pub notes_dir: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum DefaultView {
    /// Plain launcher search.
    #[default]
    Search,
    /// Clipboard history in front, like the clipboard managers' own hotkey.
    History,
}

impl Default for ClipboardSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            history: true,
            default_view: DefaultView::Search,
            paste_on_enter: false,
            limit: DEFAULT_LIMIT,
            ignored_apps: default_ignored_apps(),
            retention_days: 0,
            notes_dir: String::new(),
        }
    }
}

/// Password managers are skipped until the user removes them from the list.
fn default_ignored_apps() -> Vec<String> {
    vec!["keepass.exe".into(), "1password.exe".into()]
}

impl ClipboardSettings {
    /// Hand edits and older configs must not break the runtime; clamp values
    /// instead of failing to load.
    pub fn normalize(&mut self) {
        if self.limit == 0 {
            self.limit = DEFAULT_LIMIT;
        }
        self.limit = self.limit.clamp(MIN_LIMIT, MAX_LIMIT);
        self.retention_days = self.retention_days.min(MAX_RETENTION_DAYS);
        self.ignored_apps = self
            .ignored_apps
            .iter()
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect();
    }
}

// ---------------------------------------------------------------------------
// Pure helpers (unit-tested)
// ---------------------------------------------------------------------------

/// True when `source` (an executable name) is on the user's ignore list. The
/// list is matched case-insensitively with or without the `.exe` suffix.
pub fn should_skip_source(source: &str, ignored: &[String]) -> bool {
    let source = source.trim().to_ascii_lowercase();
    let source_stem = source.strip_suffix(".exe").unwrap_or(&source);
    if source_stem.is_empty() {
        return false;
    }
    ignored
        .iter()
        .map(|name| name.trim().to_ascii_lowercase())
        .filter(|name| !name.is_empty())
        .any(|name| {
            let name = name.strip_suffix(".exe").unwrap_or(&name).to_string();
            name == source_stem
        })
}

/// Copies that look like passwords, keys or tokens are not recorded by
/// default. Deliberately narrow: a mistake here silently drops real history,
/// so only strong signals count.
pub fn looks_secret(text: &str) -> bool {
    if text.len() > 100_000 {
        return false;
    }
    let lower = text.to_ascii_lowercase();
    let marked = [
        "password:",
        "password=",
        "passwd=",
        "pwd=",
        "api_key",
        "apikey",
        "api-key",
        "access_token",
        "client_secret",
        "secret_key",
        "private_key",
        "-----begin",
        "aws_secret_access_key",
        "authorization: bearer",
    ]
    .iter()
    .any(|needle| lower.contains(needle));
    marked || looks_like_generated_password(text)
}

/// A single line of 24+ characters mixing upper case, lower case and digits,
/// with little punctuation — the shape of generated passwords and tokens.
/// Ordinary text (URLs, sentences, paths) fails at least one condition.
fn looks_like_generated_password(text: &str) -> bool {
    let text = text.trim();
    let len = text.chars().count();
    if !(24..=200).contains(&len) || text.contains(char::is_whitespace) {
        return false;
    }
    let alnum = text.chars().filter(|c| c.is_ascii_alphanumeric()).count();
    if alnum * 10 < len * 9 {
        return false;
    }
    text.chars().any(|c| c.is_ascii_digit())
        && text.chars().any(|c| c.is_ascii_uppercase())
        && text.chars().any(|c| c.is_ascii_lowercase())
}

/// A one-line copy that is exactly one existing local path (Explorer's text
/// half of a file copy); a sentence that merely starts with a drive letter is
/// not given the file-list treatment.
pub fn looks_like_path(text: &str) -> bool {
    let text = text.trim();
    let text = text.trim_matches('"').trim();
    if text.contains('\n') || text.len() > 4096 {
        return false;
    }
    let bytes = text.as_bytes();
    let drive = bytes.len() >= 3 && bytes[1] == b':' && (bytes[2] == 92 || bytes[2] == b'/');
    let unc = text.starts_with("\\\\");
    (drive || unc) && std::path::Path::new(text).exists()
}

/// Normalises text for duplicate detection: line endings and outer blanks
/// differ between apps for what the user considers "the same copy".
pub fn dedupe_key(text: &str) -> String {
    text.replace("\r\n", "\n").trim().to_string()
}

pub fn same_content(a: &ClipItem, b: &ClipItem) -> bool {
    if a.kind != b.kind {
        return false;
    }
    match a.kind {
        ClipKind::Text => match (&a.files, &b.files) {
            (Some(left), Some(right)) => same_files(left, right),
            (None, None) => {
                dedupe_key(a.text.as_deref().unwrap_or_default())
                    == dedupe_key(b.text.as_deref().unwrap_or_default())
            }
            // A file copy and a plain text copy are different history entries.
            _ => false,
        },
        ClipKind::Image => {
            !a.content_hash.is_empty() && a.content_hash == b.content_hash
        }
    }
}

/// Puts `item` on top of `items`, moving an identical older copy up instead of
/// storing it twice (it keeps its pin and image file). Enforces the limit.
pub fn insert_item(items: &mut Vec<ClipItem>, item: ClipItem, limit: usize) {
    let position = items.iter().position(|existing| same_content(existing, &item));
    if let Some(position) = position {
        let mut previous = items.remove(position);
        previous.created_at = item.created_at;
        if !item.source.is_empty() {
            previous.source = item.source;
        }
        if item.files.is_some() {
            previous.files = item.files;
        }
        if previous.pinned {
            items.insert(0, previous);
        } else {
            let head = items.iter().position(|existing| !existing.pinned).unwrap_or(items.len());
            items.insert(head, previous);
        }
    } else {
        // A brand-new item is never pinned (pins only come from `set_pinned`),
        // so it goes to the head of the unpinned items, below every pin.
        let head = items.iter().position(|existing| !existing.pinned).unwrap_or(items.len());
        items.insert(head, item);
    }
    prune(items, limit);
}

/// Removes the oldest unpinned items beyond `limit`. Pinned items never count
/// against the limit, so pinning never evicts regular history. Returns the
/// removed ids so their image files can be deleted.
pub fn prune(items: &mut Vec<ClipItem>, limit: usize) -> Vec<String> {
    prune_with_age(items, limit, 0, 0)
}

/// `prune` plus the "keep N days" rule: unpinned items older than `days`
/// (measured from `now_ms`) go as well. `days == 0` keeps the age rule off.
pub fn prune_with_age(items: &mut Vec<ClipItem>, limit: usize, days: u32, now_ms: i64) -> Vec<String> {
    let mut expired = Vec::new();
    if days > 0 {
        let oldest = now_ms - i64::from(days) * 86_400_000;
        expired = items
            .iter()
            .filter(|item| !item.pinned && item.created_at < oldest)
            .map(|item| item.id.clone())
            .collect();
        items.retain(|item| !expired.contains(&item.id));
    }
    let mut removable: Vec<(usize, i64)> = items
        .iter()
        .enumerate()
        .filter(|(_, item)| !item.pinned)
        .map(|(index, item)| (index, item.created_at))
        .collect();
    let excess = removable.len().saturating_sub(limit);
    if excess > 0 {
        removable.sort_by_key(|(_, created_at)| *created_at);
        let dropped: HashSet<usize> = removable.into_iter().take(excess).map(|(i, _)| i).collect();
        for (index, item) in items.iter().enumerate() {
            if dropped.contains(&index) {
                expired.push(item.id.clone());
            }
        }
        items.retain(|item| !expired.contains(&item.id));
    }
    expired
}

/// Two paths count as the same copy the same way text does: same order, same
/// paths, case-insensitive (Windows paths are).
pub fn same_files(a: &[String], b: &[String]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(left, right)| left.to_lowercase() == right.to_lowercase())
}

pub fn image_file_name(id: &str) -> String {
    format!("{id}.png")
}

/// Stable fingerprint for image pixels, so copying the same screenshot twice
/// moves the existing item up instead of storing it again. `FNV-1a` over the
/// raw RGBA buffer is enough here: collisions only merge two pictures.
/// FNV-1a on 8 bytes at a time. It is still the same FNV-1a hash (so old
/// history entries keep matching), but byte-by-byte on a 4K screenshot costs
/// milliseconds on every clipboard poll.
pub fn image_hash(rgba: &[u8]) -> String {
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut chunks = rgba.chunks_exact(8);
    for chunk in &mut chunks {
        // Little-endian: the bytes go into the hash in buffer order.
        let word = u64::from_le_bytes(chunk.try_into().unwrap());
        for shift in (0..64).step_by(8) {
            hash ^= (word >> shift) & 0xff;
            hash = hash.wrapping_mul(PRIME);
        }
    }
    for byte in chunks.remainder() {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(PRIME);
    }
    format!("{hash:016x}")
}

// ---------------------------------------------------------------------------
// Storage
// ---------------------------------------------------------------------------

/// History + image files. Unreadable history files are moved aside, never
/// overwritten, so a crash or hand edit cannot destroy the user's data.
pub struct ClipboardStore {
    dir: PathBuf,
    history: Mutex<Vec<ClipItem>>,
    /// Set when the file on disk could not be parsed and was moved aside.
    broken: Mutex<bool>,
    /// Runtime mute while the user browses/pastes history into the window,
    /// with the time it started (a hang must not mute forever).
    paused: Mutex<Option<Instant>>,
    /// The user's own "pause recording for 5 minutes" (settings). Long-lived
    /// and independent of `paused`, so hiding the window keeps it.
    privacy_until: Mutex<Option<Instant>>,
    /// A copy we wrote on the user's behalf; the poller skips it.
    own_sequence: AtomicU32,
    /// Bit per sequence number already handled (64-deep, enough for the
    /// handful of bumps one copy produces).
    handled: AtomicU64,
}

impl ClipboardStore {
    pub fn new(base_dir: &Path) -> Self {
        let dir = base_dir.to_path_buf();
        let _ = fs::create_dir_all(&dir);
        ensure_readme(&dir);
        let mut history = Vec::new();
        let mut broken = false;
        let path = dir.join(HISTORY_FILE);
        if let Ok(text) = fs::read_to_string(&path) {
            match serde_json::from_str::<HistoryFile>(&text) {
                Ok(file) if file.schema_version == 1 => history = file.items,
                Ok(_) | Err(_) => {
                    broken = true;
                    let stamp = crate::shell::now_ms();
                    let _ = fs::rename(&path, dir.join(format!("clipboard.broken-{stamp}.json")));
                    crate::shell::log_line("clipboard history unreadable; moved aside");
                }
            }
        }
        let store = Self {
            dir,
            history: Mutex::new(history),
            broken: Mutex::new(broken),
            paused: Mutex::new(None),
            privacy_until: Mutex::new(None),
            own_sequence: AtomicU32::new(0),
            handled: AtomicU64::new(0),
        };
        store.remove_orphan_images();
        store
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn list(&self) -> Vec<ClipItem> {
        self.history.lock().unwrap().clone()
    }

    pub fn get(&self, id: &str) -> Option<ClipItem> {
        self.history.lock().unwrap().iter().find(|item| item.id == id).cloned()
    }

    pub fn is_broken(&self) -> bool {
        *self.broken.lock().unwrap()
    }

    pub fn set_broken(&self, value: bool) {
        *self.broken.lock().unwrap() = value;
    }

    /// Short mute around a paste or copy done from the history.
    pub fn pause(&self) {
        *self.paused.lock().unwrap() = Some(Instant::now());
    }

    pub fn resume(&self) {
        *self.paused.lock().unwrap() = None;
    }

    /// The user's privacy pause: recording stops for `PRIVACY_PAUSE`.
    pub fn pause_privacy(&self) {
        *self.privacy_until.lock().unwrap() = Some(Instant::now() + PRIVACY_PAUSE);
    }

    pub fn cancel_privacy(&self) {
        *self.privacy_until.lock().unwrap() = None;
    }

    /// Seconds left of the privacy pause (0: not paused).
    pub fn privacy_remaining(&self) -> u64 {
        let mut until = self.privacy_until.lock().unwrap();
        match *until {
            Some(at) => {
                let left = at.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    *until = None;
                    0
                } else {
                    left.as_secs() + 1
                }
            }
            None => 0,
        }
    }

    /// True when recording is off for either reason. The paste mute never
    /// lasts longer than `PAUSE_LIMIT`.
    pub fn paused(&self) -> bool {
        let mut paused = self.paused.lock().unwrap();
        let paste_mute = match *paused {
            Some(at) if at.elapsed() <= PAUSE_LIMIT => true,
            Some(_) => {
                *paused = None;
                false
            }
            None => false,
        };
        paste_mute || self.privacy_remaining() > 0
    }

    /// Remember that we wrote the clipboard ourselves.
    pub fn mark_own_write(&self) {
        self.own_sequence
            .store(win_clip::sequence_number(), Ordering::SeqCst);
    }

    /// True when the current clipboard content is something we wrote.
    pub fn is_own_write(&self, sequence: u32) -> bool {
        let own = self.own_sequence.load(Ordering::SeqCst);
        own != 0 && own == sequence
    }

    fn mark_handled(&self, sequence: u32) {
        let mut mask = self.handled.load(Ordering::SeqCst);
        mask |= 1 << ((sequence as u64) % 64);
        self.handled.store(mask, Ordering::SeqCst);
    }

    /// True when `sequence` or the few changes right before it were already
    /// handled. Windows bumps the number several times for one copy (mime
    /// markers, temp file, format conversion), so the tail matters.
    fn was_handled(&self, sequence: u32) -> bool {
        let recent = self.handled.load(Ordering::SeqCst);
        // Only the newest handled change suppresses the next one; the marks
        // before it exist to swallow bumps that follow the one just handled.
        let shift = (sequence as u64) % 64;
        (recent >> shift) & 1 == 1
    }

    /// Adds an item to memory and on disk, applying the limit and the
    /// retention days from `settings`.
    pub fn add_with_settings(&self, item: ClipItem, settings: &ClipboardSettings) {
        {
            let mut history = self.history.lock().unwrap();
            insert_item(&mut history, item, settings.limit);
            prune_with_age(&mut history, settings.limit, settings.retention_days, crate::shell::now_ms());
        }
        if let Err(e) = self.persist() {
            crate::shell::log_line(&format!("clipboard save failed: {e}"));
        }
    }

    /// Adds an item to memory and on disk with just a count limit; the tests
    /// and direct callers use it, the poller uses `add_with_settings`.
    #[cfg(test)]
    pub fn add(&self, item: ClipItem, limit: usize) {
        self.add_with_settings(
            item,
            &ClipboardSettings {
                limit,
                ..ClipboardSettings::default()
            },
        );
    }

    pub fn persist(&self) -> Result<(), String> {
        let items = self.history.lock().unwrap().clone();
        let snapshot = HistoryFile {
            schema_version: 1,
            items,
        };
        let json = serde_json::to_string_pretty(&snapshot).map_err(|e| e.to_string())?;
        write_atomic(&self.dir.join(HISTORY_FILE), json.as_bytes())
            .map_err(|e| format!("保存剪贴板历史失败：{e}"))?;
        self.set_broken(false);
        self.remove_orphan_images();
        Ok(())
    }

    pub fn set_pinned(&self, id: &str, pinned: bool) -> Result<(), String> {
        {
            let mut history = self.history.lock().unwrap();
            let item = history
                .iter_mut()
                .find(|item| item.id == id)
                .ok_or_else(|| "剪贴板记录不存在".to_string())?;
            item.pinned = pinned;
            // Pins stay above regular history in the list the UI shows.
            if pinned {
                if let Some(index) = history.iter().position(|item| item.id == id) {
                    let item = history.remove(index);
                    history.insert(0, item);
                }
            }
        }
        self.persist()
    }

    pub fn delete(&self, id: &str) -> Result<(), String> {
        {
            let mut history = self.history.lock().unwrap();
            history.retain(|item| item.id != id);
        }
        let _ = fs::remove_file(self.dir.join(IMAGE_DIR).join(image_file_name(id)));
        self.persist()
    }

    pub fn clear(&self) -> Result<(), String> {
        {
            let mut history = self.history.lock().unwrap();
            history.clear();
        }
        let dir = self.dir.join(IMAGE_DIR);
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(&dir);
        self.persist()
    }

    /// Path of the stored PNG for an image item.
    pub fn image_path(&self, item: &ClipItem) -> Option<PathBuf> {
        let file = item.file.as_ref()?;
        let path = self.dir.join(IMAGE_DIR).join(file);
        path.exists().then_some(path)
    }

    /// Deletes PNG files whose item is gone (crashes, dedupe, manual edits).
    fn remove_orphan_images(&self) {
        let live: HashSet<String> = self
            .history
            .lock()
            .unwrap()
            .iter()
            .filter_map(|item| item.file.clone())
            .collect();
        let Ok(entries) = fs::read_dir(self.dir.join(IMAGE_DIR)) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.ends_with(".png") && !live.contains(&name) {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
}

fn ensure_readme(dir: &Path) {
    let path = dir.join(README_FILE);
    if fs::read_to_string(&path).ok().as_deref() != Some(README_TEXT) {
        let _ = fs::write(&path, README_TEXT);
    }
}

/// Same pattern as the config writer: sibling temp file, flush, then replace.
fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    {
        use std::io::Write;
        let mut file = fs::File::create(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
    }
    let mut last_err = None;
    for _ in 0..5 {
        match fs::rename(&tmp, path) {
            Ok(()) => return Ok(()),
            Err(e) => {
                last_err = Some(e);
                std::thread::sleep(Duration::from_millis(40));
            }
        }
    }
    let _ = fs::remove_file(&tmp);
    Err(last_err.unwrap_or_else(|| std::io::Error::other("rename failed")))
}

// ---------------------------------------------------------------------------
// Runtime
// ---------------------------------------------------------------------------

static STORE: OnceLock<ClipboardStore> = OnceLock::new();
static POLLER_STARTED: AtomicBool = AtomicBool::new(false);

pub fn init(base_dir: &Path) {
    let _ = STORE.set(ClipboardStore::new(base_dir));
}

pub fn store() -> &'static ClipboardStore {
    STORE.get().expect("clipboard store initialised in setup")
}

/// True when recording should happen right now: history on, not paused, and
/// a settings snapshot to filter against.
fn should_record(app: &AppHandle) -> Option<ClipboardSettings> {
    if store().paused() {
        return None;
    }
    let mut settings = app.state::<Store>().snapshot().clipboard;
    settings.normalize();
    if !settings.enabled || !settings.history {
        return None;
    }
    Some(settings)
}

/// Polls the clipboard sequence number with one light thread for the whole
/// process. Also records whatever is already on the clipboard at launch, so
/// the history is useful the first time the window opens.
pub fn start_poller(app: AppHandle) {
    if POLLER_STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(move || {
        if should_record(&app).is_some() {
            Handle::new(&app).step();
        }
        let mut last = win_clip::sequence_number();
        let mut pending: Option<(u32, Instant)> = None;
        loop {
            std::thread::sleep(POLL_INTERVAL);
            let sequence = win_clip::sequence_number();
            if sequence != last {
                last = sequence;
                pending = Some((sequence, Instant::now()));
            }
            let Some((sequence, at)) = pending else {
                continue;
            };
            if at.elapsed() < SETTLE_DELAY {
                continue;
            }
            pending = None;
            if should_record(&app).is_none() {
                store().mark_handled(sequence);
                continue;
            }
            Handle::new(&app).step_at(sequence);
        }
    });
}

/// Reads the clipboard now and records it; used when history is switched on.
pub fn record_now(app: &AppHandle) {
    if should_record(app).is_none() {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(SETTLE_DELAY);
        Handle::new(&app).step();
    });
}

pub fn new_id(created_at: i64) -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{created_at:x}-{:x}", nanos % 0xffff_ffff)
}

enum Captured {
    Empty,
    Skipped(&'static str),
    Draft(Draft),
}

struct Draft {
    text: Option<String>,
    /// The image plus how it was obtained.
    image: Option<(image::RgbaImage, ImageSource)>,
    /// Files/folders copied in Explorer (CF_HDROP).
    files: Option<Vec<String>>,
    source: String,
}

/// One capture attempt. Built per poll so the settings are current.
struct Handle {
    app: AppHandle,
    settings: ClipboardSettings,
}

impl Handle {
    fn new(app: &AppHandle) -> Self {
        let mut settings = app.state::<Store>().snapshot().clipboard;
        settings.normalize();
        Self {
            app: app.clone(),
            settings,
        }
    }

    /// Reads the clipboard now, whatever its sequence number.
    fn step(&self) {
        self.step_at(win_clip::sequence_number());
    }

    /// Reads the clipboard for `sequence`; skips copies already handled (the
    /// same change is seen by several polls).
    fn step_at(&self, sequence: u32) {
        let history = store();
        if history.is_own_write(sequence) || history.was_handled(sequence) {
            history.mark_handled(sequence);
            return;
        }
        let before = crate::shell::now_ms();
        let snapshot = self.capture();
        // Clean up no matter how the read went, or the next poll repeats.
        history.mark_handled(sequence);
        if win_clip::sequence_number() != sequence {
            // Something changed under us; the next poll picks that up.
            return;
        }
        match snapshot {
            Captured::Empty => {}
            Captured::Skipped(reason) => {
                crate::shell::log_line(&format!("clipboard skipped: {reason}"));
            }
            Captured::Draft(draft) => {
                if self.commit(draft, before) {
                    let _ = self
                        .app
                        .emit(crate::shell::HISTORY_CHANGED_EVENT, store().list());
                }
            }
        }
    }

    /// Reads text and bitmap in one short clipboard session.
    fn capture(&self) -> Captured {
        let source = win::foreground_process_name();
        if should_skip_source(&source, &self.settings.ignored_apps) {
            return Captured::Skipped("来源应用在忽略列表中");
        }
        let text = win_clip::read_text();
        if !win_clip::has_image() {
            // Most copies are text; a screenshot is decoded only when one is
            // actually there.
            return match text {
                Some(text) if !text.trim().is_empty() => {
                    let files = win_clip::read_files().filter(|_| looks_like_path(&text));
                    Captured::Draft(Draft {
                        text: Some(text),
                        image: None,
                        files,
                        source,
                    })
                }
                _ => Captured::Empty,
            };
        }
        let image = match win_clip::read_image() {
            Ok(image) => image,
            Err(reason) => return Captured::Skipped(reason),
        };
        if let Some(image) = image {
            return Captured::Draft(Draft {
                text,
                image: Some((image, ImageSource::Clipboard)),
                files: None,
                source,
            });
        }
        match text {
            Some(text) if !text.trim().is_empty() => {
                let files = win_clip::read_files().filter(|_| looks_like_path(&text));
                Captured::Draft(Draft {
                    text: Some(text),
                    image: None,
                    // Explorer puts both CF_HDROP and a text list on the clipboard;
                    // the file list is what the row shows and pastes.
                    files,
                    source,
                })
            }
            _ => Captured::Empty,
        }
    }


    /// Validates a draft and stores it. Returns true when history changed.
    fn commit(&self, draft: Draft, observed_at: i64) -> bool {
        let stored = store();
        if let Some((image, image_source)) = draft.image {
            let (width, height) = image.dimensions();
            if width == 0 || height == 0 || width as u64 * height as u64 > MAX_IMAGE_PIXELS {
                crate::shell::log_line("clipboard image skipped: size");
                return false;
            }
            let content_hash = image_hash(image.as_raw());
            let id = new_id(observed_at);
            let file = image_file_name(&id);
            let dir = stored.dir().join(IMAGE_DIR);
            if fs::create_dir_all(&dir).is_err()
                || image
                    .save_with_format(dir.join(&file), image::ImageFormat::Png)
                    .is_err()
            {
                crate::shell::log_line("clipboard image skipped: cannot write png");
                return false;
            }
            stored.add_with_settings(
                ClipItem {
                    id,
                    kind: ClipKind::Image,
                    text: None,
                    file: Some(file),
                    content_hash,
                    width,
                    height,
                    pinned: false,
                    created_at: observed_at,
                    source: draft.source,
                    image_source: Some(image_source),
                    files: None,
                },
                &self.settings,
            );
            return true;
        }
        let Some(text) = draft.text else {
            return false;
        };
        let text = text.trim_end_matches('\0').to_string();
        if text.trim().is_empty() {
            return false;
        }
        if text.chars().count() > MAX_TEXT_CHARS {
            crate::shell::log_line("clipboard text skipped: too long");
            return false;
        }
        if looks_secret(&text) {
            crate::shell::log_line("clipboard text skipped: looks secret");
            return false;
        }
        stored.add_with_settings(
            ClipItem {
                id: new_id(observed_at),
                kind: ClipKind::Text,
                text: Some(text),
                file: None,
                content_hash: String::new(),
                width: 0,
                height: 0,
                pinned: false,
                created_at: observed_at,
                source: draft.source,
                image_source: None,
                files: draft.files,
            },
            &self.settings,
        );
        true
    }
}

// ---------------------------------------------------------------------------
// Actions
// ---------------------------------------------------------------------------

/// True when the clipboard already holds the newest history item, so the UI
/// can label it "已复制" instead of offering to copy it again.
pub fn clipboard_matches_head(items: &[ClipItem]) -> bool {
    let Some(head) = items.first() else {
        return false;
    };
    match head.kind {
        ClipKind::Text => win_clip::read_text()
            .map(|text| dedupe_key(&text) == dedupe_key(head.text.as_deref().unwrap_or_default()))
            .unwrap_or(false),
        ClipKind::Image => {
            let Ok(Some(image)) = win_clip::read_image() else {
                return false;
            };
            !head.content_hash.is_empty() && image_hash(image.as_raw()) == head.content_hash
        }
    }
}

/// Puts an item back on the clipboard: text as-is, images as a bitmap.
pub fn copy_item(id: &str) -> Result<ClipItem, String> {
    let item = store()
        .get(id)
        .ok_or_else(|| "剪贴板记录不存在，可能已被删除".to_string())?;
    match item.kind {
        ClipKind::Text => {
            match &item.files {
                // A file copy goes back as a file list plus its paths, like
                // Explorer's own copy, so it can be pasted into folders.
                Some(files) => win_clip::write_files(files)?,
                None => win_clip::write_text(item.text.as_deref().unwrap_or_default())?,
            }
            store().mark_own_write();
            Ok(item)
        }
        ClipKind::Image => {
            let path = store()
                .image_path(&item)
                .ok_or_else(|| "图片文件已丢失".to_string())?;
            win_clip::write_image_dib(&path)?;
            store().mark_own_write();
            Ok(item)
        }
    }
}

/// Puts an item on the clipboard and sends Ctrl+V to the window that had focus
/// before the launcher opened.
pub fn paste_item(app: &AppHandle, id: &str) -> Result<ClipItem, String> {
    let item = store()
        .get(id)
        .ok_or_else(|| "剪贴板记录不存在，可能已被删除".to_string())?;
    match item.kind {
        ClipKind::Text => match &item.files {
            Some(files) => win_clip::write_files(files)?,
            None => win_clip::write_text(item.text.as_deref().unwrap_or_default())?,
        },
        ClipKind::Image => {
            let path = store()
                .image_path(&item)
                .ok_or_else(|| "图片文件已丢失".to_string())?;
            win_clip::write_image_dib(&path)?;
        }
    }
    store().mark_own_write();
    crate::shell::hide_window(app);
    win::paste_into_previous_window();
    Ok(item)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text_item(id: &str, text: &str, at: i64) -> ClipItem {
        ClipItem {
            id: id.into(),
            kind: ClipKind::Text,
            text: Some(text.into()),
            file: None,
            content_hash: String::new(),
            width: 0,
            height: 0,
            pinned: false,
            created_at: at,
            source: "code.exe".into(),
            image_source: None,
            files: None,
        }
    }

    fn file_item(id: &str, files: &[&str], at: i64) -> ClipItem {
        let text = files.join(" ");
        let mut item = text_item(id, &text, at);
        item.files = Some(files.iter().map(|f| f.to_string()).collect());
        item
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "quicklaunch-clip-{tag}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn duplicate_copy_moves_to_top_and_keeps_pin() {
        let mut items = vec![text_item("a", "alpha", 1), text_item("b", "beta", 2)];
        items[0].pinned = true;
        let mut again = text_item("new", "alpha\r\n", 3);
        again.source = "notepad.exe".into();
        insert_item(&mut items, again, 10);
        assert_eq!(items.len(), 2, "identical text must not be stored twice");
        assert_eq!(items[0].id, "a");
        assert_eq!(items[0].created_at, 3);
        assert!(items[0].pinned);
        assert_eq!(items[0].source, "notepad.exe");
        assert_eq!(items[0].text.as_deref(), Some("alpha"));
    }

    #[test]
    fn new_items_go_below_pins_and_pinning_brings_items_to_the_top() {
        let mut items = vec![text_item("old", "old", 1)];
        items[0].pinned = true;
        insert_item(&mut items, text_item("new", "new", 2), 10);
        assert_eq!(items.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["old", "new"]);

        let dir = temp_dir("pin");
        let store = ClipboardStore::new(&dir);
        store.add(text_item("a", "a", 1), 10);
        store.add(text_item("b", "b", 2), 10);
        store.set_pinned("a", true).unwrap();
        let ids: Vec<String> = store.list().into_iter().map(|i| i.id).collect();
        assert_eq!(ids, ["a", "b"]);
        store.add(text_item("c", "c", 3), 10);
        let ids: Vec<String> = store.list().into_iter().map(|i| i.id).collect();
        assert_eq!(ids, ["a", "c", "b"]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn file_copies_dedupe_by_path_list_and_stay_separate_from_text() {
        let a = file_item("a", &["C:\\one.txt", "C:\\two.txt"], 1);
        let b = file_item("b", &["c:\\ONE.txt", "C:\\two.txt"], 2);
        assert!(same_content(&a, &b), "paths compare case-insensitively");
        let c = file_item("c", &["C:\\one.txt"], 1);
        assert!(!same_content(&a, &c));
        let text = text_item("t", "C:\\one.txt", 1);
        assert!(!same_content(&a, &text));
        let mut items = vec![a.clone()];
        let mut moved = b.clone();
        moved.created_at = 3;
        insert_item(&mut items, moved, 10);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].created_at, 3);
        assert_eq!(items[0].files.as_ref().map(|f| f.len()), Some(2));
    }

    #[test]
    fn path_shape_is_checked_without_touching_the_disk() {
        // Multi-line text is never a single path.
        let two_lines = format!("{}{}{}", "C:\\first", char::from(10), "D:\\second");
        assert!(!looks_like_path(&two_lines));
        assert!(!looks_like_path("会议时间：周三"));
        // A real temp folder is recognised.
        let dir = temp_dir("path-shape");
        fs::create_dir_all(&dir).unwrap();
        assert!(looks_like_path(&dir.display().to_string()));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn privacy_pause_outlives_the_paste_mute() {
        let dir = temp_dir("privacy");
        let store = ClipboardStore::new(&dir);
        assert!(!store.paused());
        // A paste mute ends on resume(), like hide_window does.
        store.pause();
        assert!(store.paused());
        store.resume();
        assert!(!store.paused());
        // The user's pause survives both resume() and the 3s paste limit.
        store.pause_privacy();
        store.resume();
        assert!(store.paused(), "hiding the window must not end the privacy pause");
        assert!(store.privacy_remaining() >= PRIVACY_PAUSE.as_secs() - 1);
        store.cancel_privacy();
        assert!(!store.paused());
        assert_eq!(store.privacy_remaining(), 0);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn limit_counts_unpinned_items_only() {
        let mut pinned = text_item("pin", "pinned", 1);
        pinned.pinned = true;
        let mut items = vec![
            text_item("n3", "three", 3),
            text_item("n2", "two", 2),
            pinned,
            text_item("n1", "one", 1),
        ];
        let removed = prune(&mut items, 1);
        let removed: HashSet<String> = removed.into_iter().collect();
        assert_eq!(removed, HashSet::from(["n1".to_string(), "n2".to_string()]));
        assert!(items.iter().any(|i| i.id == "pin"));
        assert!(items.iter().any(|i| i.id == "n3"));
    }

    #[test]
    fn retention_days_drops_old_unpinned_items_only() {
        let now = 1_000 * 86_400_000;
        let day = 86_400_000;
        let mut pinned = text_item("pin", "old but pinned", now - 30 * day);
        pinned.pinned = true;
        let mut items = vec![
            text_item("fresh", "yesterday", now - day),
            pinned,
            text_item("old", "ten days ago", now - 10 * day),
        ];
        let removed = prune_with_age(&mut items, 100, 7, now);
        assert_eq!(removed, vec!["old".to_string()]);
        assert_eq!(items.len(), 2);
        // 0 days means "never expire".
        let mut items = vec![text_item("ancient", "x", 1)];
        assert!(prune_with_age(&mut items, 100, 0, now).is_empty());
        assert_eq!(items.len(), 1);
    }

    #[test]
    fn image_hash_matches_plain_fnv1a() {
        // The fast path must equal the byte-by-byte definition, including
        // lengths that are not a multiple of 8.
        let fnv = |bytes: &[u8]| {
            let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
            for byte in bytes {
                hash ^= *byte as u64;
                hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
            }
            format!("{hash:016x}")
        };
        for len in [0usize, 1, 7, 8, 9, 16, 101] {
            let bytes: Vec<u8> = (0..len).map(|i| (i * 37 % 251) as u8).collect();
            assert_eq!(image_hash(&bytes), fnv(&bytes), "len {len}");
        }
    }

    #[test]
    fn ignore_list_matches_exe_names_case_insensitively() {
        let ignored: Vec<String> = vec!["keepass.exe".into(), "1password.exe".into()];
        assert!(should_skip_source("KeePass.exe", &ignored));
        assert!(should_skip_source("keepass", &ignored));
        assert!(!should_skip_source("code.exe", &ignored));
        assert!(!should_skip_source("", &ignored));
        assert!(!should_skip_source("keep", &ignored));
        assert!(!should_skip_source("KeePassXC.exe", &ignored));
    }

    #[test]
    fn secret_detection_keeps_everyday_text() {
        assert!(looks_secret("password: hunter2"));
        assert!(looks_secret("OPENAI_API_KEY=sk-abc123"));
        assert!(looks_secret("-----BEGIN RSA PRIVATE KEY-----"));
        assert!(looks_secret("Xk9fR2mQ7vT4pL8sN1bC3dE6hJ0aZ5wY"));
        assert!(!looks_secret("https://github.com/tauri-apps/tauri/pull/10432"));
        assert!(!looks_secret("会议时间：周三下午 3 点，地点 2 楼"));
        assert!(!looks_secret("the quick brown fox jumps over the lazy dog"));
        assert!(!looks_secret("C:\\Users\\me\\Documents\\Q3 report 2026.xlsx"));
    }

    #[test]
    fn store_persists_and_writes_readme() {
        let dir = temp_dir("persist");
        let store = ClipboardStore::new(&dir);
        assert!(store.dir().join(README_FILE).exists());
        store.add(text_item("a", "hello", 1), 10);
        drop(store);
        let reloaded = ClipboardStore::new(&dir);
        assert_eq!(reloaded.list().len(), 1);
        assert_eq!(reloaded.list()[0].text.as_deref(), Some("hello"));
        reloaded.delete("a").unwrap();
        assert!(reloaded.list().is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn unreadable_history_is_moved_aside_not_overwritten() {
        let dir = temp_dir("broken");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(HISTORY_FILE), "{ not json").unwrap();
        let store = ClipboardStore::new(&dir);
        assert!(store.is_broken());
        assert!(store.list().is_empty());
        let kept = fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .any(|e| e.file_name().to_string_lossy().contains("clipboard.broken-"));
        assert!(kept, "unreadable history must be kept, not overwritten");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn own_writes_and_handled_sequences_are_skipped() {
        let dir = temp_dir("seq");
        let store = ClipboardStore::new(&dir);
        assert!(!store.was_handled(100));
        store.mark_handled(100);
        assert!(store.was_handled(100));
        // A later change is new even though it comes right after.
        assert!(!store.was_handled(101));
        store.mark_handled(101);
        assert!(store.was_handled(101));
        assert!(!store.was_handled(105));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn same_image_moves_up_and_keeps_its_file() {
        let mut first = text_item("a", "x", 1);
        first.kind = ClipKind::Image;
        first.text = None;
        first.file = Some("a.png".into());
        first.content_hash = "h1".into();
        let mut items = vec![first];
        let mut second = items[0].clone();
        second.id = "b".into();
        second.created_at = 2;
        insert_item(&mut items, second, 10);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, "a");
        assert_eq!(items[0].file.as_deref(), Some("a.png"));
        assert_ne!(image_hash(b"pixels"), image_hash(b"pixelz"));
        assert_eq!(image_hash(b"same"), image_hash(b"same"));
    }
}
