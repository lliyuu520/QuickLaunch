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
/// Longest side of the small picture the list shows per row. Thumbnails are
/// separate files: the original PNG can be several megabytes, and decoding
/// a screenful of those is what made scrolling crawl.
const THUMB_DIR: &str = "clipboard-thumbs";
const THUMB_SIZE: u32 = 96;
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
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipItem {
    pub id: String,
    pub kind: ClipKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// Small PNG shown in the list; written once per image, so rows never
    /// decode the full-size picture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail: Option<String>,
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

/// A committed in-memory history. Revisions are local to this run, not saved in HistoryFile.
#[derive(Debug, Clone, Serialize)]
pub struct ClipboardSnapshot {
    pub revision: u64,
    pub items: Vec<ClipItem>,
}

#[derive(Serialize)]
#[serde(untagged)]
pub enum ClipboardMutationReply {
    Snapshot(ClipboardSnapshot),
    Items(Vec<ClipItem>),
}

impl ClipboardSnapshot {
    pub fn into_reply(self, with_revision: Option<bool>) -> ClipboardMutationReply {
        if with_revision == Some(true) {
            ClipboardMutationReply::Snapshot(self)
        } else {
            ClipboardMutationReply::Items(self.items)
        }
    }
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
/// Images kept regardless of the overall limit: a screenshot is easy to
/// re-take from its source, while a copied text is often the only copy.
pub const DEFAULT_IMAGE_LIMIT: usize = 30;
pub const MIN_IMAGE_LIMIT: usize = 10;
pub const MAX_IMAGE_LIMIT: usize = 200;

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
    /// Images kept beyond `limit` are dropped first, newest first kept:
    /// they are the bulk of the memory and the disk.
    #[serde(default = "default_image_limit")]
    pub image_limit: usize,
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
            image_limit: DEFAULT_IMAGE_LIMIT,
            ignored_apps: default_ignored_apps(),
            retention_days: 0,
            notes_dir: String::new(),
        }
    }
}

/// Password managers are skipped until the user removes them from the list.
fn default_image_limit() -> usize {
    DEFAULT_IMAGE_LIMIT
}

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
        if self.image_limit == 0 {
            self.image_limit = DEFAULT_IMAGE_LIMIT;
        }
        self.image_limit = self.image_limit.clamp(MIN_IMAGE_LIMIT, MAX_IMAGE_LIMIT).min(self.limit);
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
        // The thumbnail belongs to the retained id, not the discarded capture.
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

/// `prune` plus the image cap: unpinned images beyond `images` are dropped
/// first, so a pile of screenshots cannot push out years of copied text.
pub fn prune_with_images(items: &mut Vec<ClipItem>, limit: usize, images: usize) -> Vec<String> {
    let mut expired = Vec::new();
    let mut kept_images = 0usize;
    let mut image_overflow: HashSet<String> = HashSet::new();
    // Items are newest first, so the first `images` unpinned pictures stay.
    for item in items.iter().filter(|item| !item.pinned && item.kind == ClipKind::Image) {
        kept_images += 1;
        if kept_images > images {
            image_overflow.insert(item.id.clone());
        }
    }
    if !image_overflow.is_empty() {
        expired.extend(
            items
                .iter()
                .filter(|item| image_overflow.contains(&item.id))
                .map(|item| item.id.clone()),
        );
        items.retain(|item| !image_overflow.contains(&item.id));
    }
    expired.extend(prune(items, limit));
    expired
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

pub fn thumb_file_name(id: &str) -> String {
    format!("{id}.png")
}

/// Writes the row-sized thumbnail of an image into `dir` (the thumb folder).
pub fn save_thumbnail(image: &image::RgbaImage, id: &str, dir: &Path) -> bool {
    let thumb = image::imageops::thumbnail(image, THUMB_SIZE, THUMB_SIZE);
    if fs::create_dir_all(dir).is_err() {
        return false;
    }
    thumb
        .save_with_format(dir.join(thumb_file_name(id)), image::ImageFormat::Png)
        .is_ok()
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

// Both PNGs belong to an image only under its own, plain <id>.png name.
// Never use a path or a mismatched thumbnail from the JSON as a deletion target.
fn owned_image_name(item: &ClipItem) -> Option<&str> {
    let name = item.file.as_deref()?;
    (item.kind == ClipKind::Image
        && !item.id.is_empty()
        && item.id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        && name.strip_suffix(".png") == Some(item.id.as_str()))
    .then_some(name)
}

/// History + image files. Unreadable history files are moved aside, never
/// overwritten, so a crash or hand edit cannot destroy the user's data.
pub struct ClipboardStore {
    dir: PathBuf,
    history: Mutex<ClipboardSnapshot>,
    // Serialize the entire read-modify-write, without blocking readers on disk I/O.
    writer: Mutex<()>,
    broken: Mutex<bool>,
    /// An unreadable or unmovable original must survive even if the lock later clears.
    write_blocked: bool,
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
        let path = dir.join(HISTORY_FILE);
        let mut history = Vec::new();
        let mut broken = false;
        let mut write_blocked = false;
        match fs::read(&path) {
            Ok(bytes) => match serde_json::from_slice::<HistoryFile>(&bytes) {
                Ok(file) if file.schema_version == 1 => history = file.items,
                _ => {
                    broken = true;
                    let stamp = crate::shell::now_ms();
                    let backup = dir.join(format!("clipboard.broken-{stamp}.json"));
                    write_blocked = backup.try_exists().unwrap_or(true)
                        || fs::rename(&path, backup).is_err();
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => {
                broken = true;
                write_blocked = true;
            }
        }
        if write_blocked {
            crate::shell::log_line("clipboard history unavailable; writes disabled until restart");
        } else if broken {
            crate::shell::log_line("clipboard history unreadable; moved aside");
        }
        Self {
            dir,
            history: Mutex::new(ClipboardSnapshot { revision: 0, items: history }),
            writer: Mutex::new(()),
            broken: Mutex::new(broken),
            write_blocked,
            paused: Mutex::new(None),
            privacy_until: Mutex::new(None),
            own_sequence: AtomicU32::new(0),
            handled: AtomicU64::new(0),
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn snapshot(&self) -> ClipboardSnapshot {
        self.history.lock().unwrap().clone()
    }

    pub fn list(&self) -> Vec<ClipItem> {
        self.snapshot().items
    }

    pub fn get(&self, id: &str) -> Option<ClipItem> {
        self.history.lock().unwrap().items.iter().find(|item| item.id == id).cloned()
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
    pub fn add_with_settings(&self, item: ClipItem, settings: &ClipboardSettings) -> Option<ClipboardSnapshot> {
        // A duplicate or immediately expired capture never appears in either snapshot.
        let incoming = owned_image_name(&item).map(str::to_owned);
        let result = self.update(incoming, |items| {
            insert_item(items, item, settings.limit);
            prune_with_images(items, settings.limit, settings.image_limit);
            prune_with_age(items, settings.limit, settings.retention_days, crate::shell::now_ms());
            Ok(())
        });
        result.map_err(|e| crate::shell::log_line(&format!("clipboard save failed: {e}"))).ok()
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
        self.update(None, |_| Ok(())).map(drop)
    }

    fn update(
        &self,
        incoming: Option<String>,
        edit: impl FnOnce(&mut Vec<ClipItem>) -> Result<(), String>,
    ) -> Result<ClipboardSnapshot, String> {
        let _writer = self.writer.lock().unwrap();
        if self.write_blocked {
            return Err("剪贴板历史无法读取或备份，请解除占用后重启".into());
        }
        let mut snapshot = HistoryFile {
            schema_version: 1,
            items: self.list(),
        };
        edit(&mut snapshot.items)?;
        // The writer lock keeps this baseline stable until publication. No-op writes
        // keep their revision, and the wire number must stay distinguishable in JS.
        let revision = {
            let history = self.history.lock().unwrap();
            history.revision + u64::from(history.items != snapshot.items)
        };
        if revision >= 1 << 53 {
            return Err("剪贴板历史版本已用尽，请重启".into());
        }
        let json = serde_json::to_string_pretty(&snapshot).map_err(|e| e.to_string())?;
        crate::storage::write_atomic(&self.dir.join(HISTORY_FILE), json.as_bytes())
            .map_err(|e| format!("保存剪贴板历史失败：{e}"))?;
        // Protect shared references, including legacy thumbnail metadata on Windows.
        let live: HashSet<_> = snapshot.items.iter()
            .flat_map(|item| item.file.iter().chain(&item.thumbnail))
            .map(|name| name.to_ascii_lowercase())
            .collect();
        let (previous, committed) = {
            let mut history = self.history.lock().unwrap();
            let previous = std::mem::replace(&mut *history, ClipboardSnapshot { revision, items: snapshot.items });
            (previous, history.clone())
        };
        self.set_broken(false);

        // Only after commit, still under the writer lock. A locked PNG can be
        // left behind; it must not turn a committed history into a failed save.
        let candidates = previous.items.iter().filter_map(owned_image_name).chain(incoming.as_deref());
        for name in candidates {
            if !live.contains(&name.to_ascii_lowercase()) {
                for folder in [IMAGE_DIR, THUMB_DIR] {
                    let dir = self.dir.join(folder);
                    if fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir()) {
                        let _ = fs::remove_file(dir.join(name));
                    }
                }
            }
        }
        Ok(committed)
    }

    pub fn set_pinned(&self, id: &str, pinned: bool) -> Result<(), String> {
        self.update_pin(id, Some(pinned)).map(drop)
    }

    pub fn toggle_pinned(&self, id: &str) -> Result<ClipboardSnapshot, String> {
        self.update_pin(id, None)
    }

    fn update_pin(&self, id: &str, pinned: Option<bool>) -> Result<ClipboardSnapshot, String> {
        self.update(None, |items| {
            let index = items.iter().position(|item| item.id == id)
                .ok_or_else(|| "剪贴板记录不存在".to_string())?;
            let pinned = pinned.unwrap_or(!items[index].pinned);
            items[index].pinned = pinned;
            if pinned {
                let item = items.remove(index);
                items.insert(0, item);
            }
            Ok(())
        })
    }

    pub fn delete(&self, id: &str) -> Result<ClipboardSnapshot, String> {
        self.update(None, |items| {
            items.retain(|item| item.id != id);
            Ok(())
        })
    }

    pub fn clear(&self) -> Result<ClipboardSnapshot, String> {
        self.update(None, |items| {
            items.clear();
            Ok(())
        })
    }

    /// Path of the row thumbnail, written on first use for images that
    /// predate thumbnails (or whose thumbnail was lost).
    pub fn thumb_path(&self, item: &ClipItem) -> Option<PathBuf> {
        // Serialize lookup and generation with delete/prune: a stale caller
        // must not recreate a PNG after its owner has been removed.
        let _writer = self.writer.lock().unwrap();
        let current = self.get(&item.id)?;
        let name = owned_image_name(&current)?;
        if current.thumbnail.as_deref().is_some_and(|thumb| thumb != name) {
            return None;
        }

        let dir = self.dir.join(THUMB_DIR);
        let path = dir.join(name);
        // A missing directory or file is a cache miss; a link is not.
        match fs::symlink_metadata(&dir) {
            Ok(meta) if !meta.is_dir() => return None,
            Err(err) if err.kind() != std::io::ErrorKind::NotFound => return None,
            _ => {}
        }
        match fs::symlink_metadata(&path) {
            Ok(meta) => return meta.is_file().then_some(path),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return None,
        }

        let full = self.image_path(&current)?;
        let image = image::open(full).ok()?.to_rgba8();
        save_thumbnail(&image, &current.id, &dir).then_some(path)
    }

    /// Path of the stored PNG for an image item.
    pub fn image_path(&self, item: &ClipItem) -> Option<PathBuf> {
        let file = owned_image_name(item)?;
        let dir = self.dir.join(IMAGE_DIR);
        if !fs::symlink_metadata(&dir).ok()?.is_dir() {
            return None;
        }
        let path = dir.join(file);
        fs::symlink_metadata(&path).ok()?.is_file().then_some(path)
    }

}

fn ensure_readme(dir: &Path) {
    let _ = crate::storage::write_new(&dir.join(README_FILE), README_TEXT.as_bytes());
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
                if let Some(committed) = self.commit(draft, before) {
                    let _ = self.app.emit("launcher://clipboard-snapshot", &committed);
                    let _ = self.app.emit(crate::shell::HISTORY_CHANGED_EVENT, &committed.items);
                }
            }
        }
    }

    /// Reads the current clipboard; the caller detects mid-read changes by sequence number.
    fn capture(&self) -> Captured {
        let source = win::foreground_process_name();
        if should_skip_source(&source, &self.settings.ignored_apps) {
            return Captured::Skipped("来源应用在忽略列表中");
        }
        let text = win_clip::read_text();
        if win_clip::has_image() {
            match win_clip::read_image() {
                Ok(Some(image)) => return Captured::Draft(Draft {
                    text,
                    image: Some((image, ImageSource::Clipboard)),
                    files: None,
                    source,
                }),
                Ok(None) => {},
                Err(reason) => return Captured::Skipped(reason),
            }
        }
        let files = win_clip::read_files();
        capture_paths_or_text(source, text, files)
    }

    /// Validates a draft and returns the snapshot from that capture's commit.
    fn commit(&self, draft: Draft, observed_at: i64) -> Option<ClipboardSnapshot> {
        let stored = store();
        if let Some((image, image_source)) = draft.image {
            let (width, height) = image.dimensions();
            if width == 0 || height == 0 || width as u64 * height as u64 > MAX_IMAGE_PIXELS {
                crate::shell::log_line("clipboard image skipped: size");
                return None;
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
                return None;
            }
            // A missing thumbnail is not fatal: the row asks for the picture
            // on demand instead.
            let thumb_dir = stored.dir().join(THUMB_DIR);
            let thumbnail = save_thumbnail(&image, &id, &thumb_dir).then(|| thumb_file_name(&id));
            return stored.add_with_settings(
                ClipItem {
                    id,
                    kind: ClipKind::Image,
                    text: None,
                    file: Some(file),
                    thumbnail,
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
        }
        let text = draft.text?;
        let text = text.trim_end_matches('\0').to_string();
        if text.trim().is_empty() {
            return None;
        }
        if text.chars().count() > MAX_TEXT_CHARS {
            crate::shell::log_line("clipboard text skipped: too long");
            return None;
        }
        if looks_secret(&text) {
            crate::shell::log_line("clipboard text skipped: looks secret");
            return None;
        }
        stored.add_with_settings(
            ClipItem {
                id: new_id(observed_at),
                kind: ClipKind::Text,
                text: Some(text),
                file: None,
                thumbnail: None,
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
        )
    }
}

fn capture_paths_or_text(source: String, text: Option<String>, files: Option<Vec<String>>) -> Captured {
    let text = files.as_ref().map(|paths| paths.join("\r\n"))
        .or_else(|| text.filter(|value| !value.trim().is_empty()));
    match text {
        Some(text) => Captured::Draft(Draft { text: Some(text), image: None, files, source }),
        None => Captured::Empty,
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
        ClipKind::Text => match &head.files {
            Some(paths) => win_clip::read_files().is_some_and(|files| same_files(&files, paths)),
            None => win_clip::read_files().is_none() && win_clip::read_text()
                .is_some_and(|text| dedupe_key(&text) == dedupe_key(head.text.as_deref().unwrap_or_default())),
        },
        ClipKind::Image => {
            let Ok(Some(image)) = win_clip::read_image() else {
                return false;
            };
            !head.content_hash.is_empty() && image_hash(image.as_raw()) == head.content_hash
        }
    }
}

/// Puts an item back on the clipboard: text as-is, images as a bitmap.
pub fn copy_item(app: &AppHandle, id: &str) -> Result<ClipItem, String> {
    let item = store()
        .get(id)
        .ok_or_else(|| "剪贴板记录不存在，可能已被删除".to_string())?;
    match item.kind {
        ClipKind::Text => {
            match &item.files {
                // A file copy goes back as a file list plus its paths, like
                // Explorer's own copy, so it can be pasted into folders.
                Some(files) => win_clip::write_files(app, files)?,
                None => win_clip::write_text(app, item.text.as_deref().unwrap_or_default())?,
            }
            store().mark_own_write();
            Ok(item)
        }
        ClipKind::Image => {
            let path = store()
                .image_path(&item)
                .ok_or_else(|| "图片文件已丢失".to_string())?;
            win_clip::write_image_dib(app, &path)?;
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
            Some(files) => win_clip::write_files(app, files)?,
            None => win_clip::write_text(app, item.text.as_deref().unwrap_or_default())?,
        },
        ClipKind::Image => {
            let path = store()
                .image_path(&item)
                .ok_or_else(|| "图片文件已丢失".to_string())?;
            win_clip::write_image_dib(app, &path)?;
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
            thumbnail: None,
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

    fn image_item(id: &str, at: i64) -> ClipItem {
        let mut item = text_item(id, "", at);
        item.kind = ClipKind::Image;
        item.text = None;
        item.file = Some(image_file_name(id));
        item.thumbnail = Some(thumb_file_name(id));
        item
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
    fn recording_preserves_preexisting_sibling_files() {
        let dir = temp_dir("keep-neighbors");
        fs::create_dir_all(&dir).unwrap();
        let old_tmp = dir.join("clipboard.json.tmp");
        fs::write(&old_tmp, b"unfinished recovery").unwrap();
        fs::write(dir.join(README_FILE), b"my notes").unwrap();
        let store = ClipboardStore::new(&dir);
        store.add(text_item("a", "saved", 1), 10);
        assert_eq!(ClipboardStore::new(&dir).list().len(), 1);
        assert_eq!(fs::read(old_tmp).unwrap(), b"unfinished recovery");
        assert_eq!(fs::read(dir.join(README_FILE)).unwrap(), b"my notes");
        fs::remove_dir_all(dir).unwrap();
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
    fn hdrop_only_is_captured_and_plain_paths_are_not_files() {
        let files = vec!["C:/one".into(), "D:/two".into()];
        let Captured::Draft(draft) = capture_paths_or_text(String::new(), None, Some(files.clone())) else {
            panic!("a file list does not require a text format");
        };
        assert_eq!(draft.files, Some(files));
        assert_eq!(draft.text.as_deref(), Some("C:/one\r\nD:/two"));
        let Captured::Draft(draft) = capture_paths_or_text(String::new(), Some("C:/one".into()), None) else {
            panic!("plain path text is still text");
        };
        assert_eq!(draft.files, None);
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
    fn image_cap_drops_oldest_images_before_text() {
        let mut pinned = image_item("pin", 1);
        pinned.pinned = true;
        let mut items = vec![
            image_item("i3", 5),
            text_item("t2", "text", 4),
            image_item("i2", 3),
            image_item("i1", 2),
            pinned,
        ];
        // Room for 100 items but only one unpinned picture: the newest stays.
        let removed = prune_with_images(&mut items, 100, 1);
        let removed: HashSet<String> = removed.into_iter().collect();
        assert_eq!(removed, HashSet::from(["i1".to_string(), "i2".to_string()]));
        assert!(items.iter().any(|i| i.id == "i3"));
        assert!(items.iter().any(|i| i.id == "pin"));
        assert!(items.iter().any(|i| i.id == "t2"));
    }

    #[test]
    fn image_limit_is_normalized() {
        let mut settings = ClipboardSettings {
            image_limit: 0,
            ..ClipboardSettings::default()
        };
        settings.normalize();
        assert_eq!(settings.image_limit, DEFAULT_IMAGE_LIMIT);
        settings.image_limit = 10_000;
        settings.limit = 50;
        settings.normalize();
        assert_eq!(settings.image_limit, 50);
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

    fn put_picture(dir: &Path, id: &str, at: i64) -> ClipItem {
        for folder in [IMAGE_DIR, THUMB_DIR] {
            fs::create_dir_all(dir.join(folder)).unwrap();
            fs::write(dir.join(folder).join(format!("{id}.png")), id).unwrap();
        }
        image_item(id, at)
    }

    fn assert_picture(dir: &Path, id: &str, present: bool) {
        for folder in [IMAGE_DIR, THUMB_DIR] {
            let path = dir.join(folder).join(format!("{id}.png"));
            assert_eq!(path.try_exists().unwrap(), present, "{}", path.display());
        }
    }

    #[test]
    fn committed_removals_only_reclaim_owned_pictures() {
        let dir = temp_dir("reclaim");
        let store = ClipboardStore::new(&dir);
        put_picture(&dir, "unknown", 1);
        let mut invalid = image_item("other", 1);
        invalid.file = Some("unknown.png".into());
        invalid.thumbnail = Some("unknown.png".into());
        store.add(invalid, 10);
        store.delete("other").unwrap();
        assert_picture(&dir, "unknown", true);

        store.add(put_picture(&dir, "pin", 1), 10);
        store.set_pinned("pin", true).unwrap();
        store.add(put_picture(&dir, "deleted", 2), 10);
        store.delete("deleted").unwrap();
        assert_picture(&dir, "deleted", false);

        store.add(put_picture(&dir, "count", 3), 10);
        store.add(put_picture(&dir, "cap", 4), 1);
        assert_picture(&dir, "count", false);
        store.add_with_settings(put_picture(&dir, "old", 5), &ClipboardSettings {
            image_limit: 1,
            ..ClipboardSettings::default()
        });
        assert_picture(&dir, "cap", false);
        store.add_with_settings(text_item("text", "new", crate::shell::now_ms()), &ClipboardSettings {
            retention_days: 1,
            ..ClipboardSettings::default()
        });
        assert_picture(&dir, "old", false);
        assert_picture(&dir, "pin", true);
        store.clear().unwrap();
        assert_picture(&dir, "pin", false);
        assert_picture(&dir, "unknown", true);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn duplicate_capture_keeps_the_pinned_pair_and_discards_only_the_new_pair() {
        let dir = temp_dir("duplicate");
        let store = ClipboardStore::new(&dir);
        let mut first = put_picture(&dir, "first", 1);
        first.content_hash = "same".into();
        store.add(first, 10);
        store.set_pinned("first", true).unwrap();

        let mut second = put_picture(&dir, "second", 2);
        second.content_hash = "same".into();
        store.add(second, 10);
        let saved = ClipboardStore::new(&dir).list();
        assert_eq!(saved.len(), 1);
        assert!(saved[0].pinned);
        assert_eq!(saved[0].created_at, 2);
        assert_eq!(saved[0].file.as_deref(), Some("first.png"));
        assert_eq!(saved[0].thumbnail.as_deref(), Some("first.png"));
        assert_picture(&dir, "first", true);
        assert_picture(&dir, "second", false);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn thumbnail_rejects_foreign_original_and_thumbnail_names() {
        let dir = temp_dir("thumbnail-owner");
        let store = ClipboardStore::new(&dir);
        let original = put_picture(&dir, "original", 1);
        image::RgbaImage::new(8, 8)
            .save(dir.join(IMAGE_DIR).join("original.png")).unwrap();
        store.add(original.clone(), 10);

        let mut alias = image_item("alias", 2);
        alias.file = original.file;
        store.add(alias.clone(), 10);
        assert!(store.thumb_path(&alias).is_none());
        assert!(!dir.join(THUMB_DIR).join("alias.png").exists());

        let mut mismatch = put_picture(&dir, "mismatch", 3);
        mismatch.thumbnail = original.thumbnail;
        store.add(mismatch.clone(), 10);
        assert!(store.thumb_path(&mismatch).is_none());
        assert_picture(&dir, "original", true);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn legacy_thumbnail_is_rebuilt_on_demand_but_not_after_deletion() {
        let dir = temp_dir("legacy");
        let mut item = image_item("legacy", 1);
        item.thumbnail = None;
        fs::create_dir_all(dir.join(IMAGE_DIR)).unwrap();
        let full = dir.join(IMAGE_DIR).join("legacy.png");
        let thumb = dir.join(THUMB_DIR).join("legacy.png");
        let pixels = image::RgbaImage::new(128, 128);
        pixels.save(&full).unwrap();
        ClipboardStore::new(&dir).add(item, 10);

        let store = ClipboardStore::new(&dir);
        let row = store.get("legacy").unwrap();
        assert!(!thumb.exists());
        assert_eq!(store.thumb_path(&row).as_ref(), Some(&thumb));
        assert_eq!(image::image_dimensions(&thumb).unwrap(), (96, 96));

        store.delete("legacy").unwrap();
        assert_picture(&dir, "legacy", false);
        // A delayed request must not recreate the thumbnail, even if the
        // original is readable again (e.g. another file at the same path).
        pixels.save(&full).unwrap();
        assert!(store.thumb_path(&row).is_none());
        assert!(!thumb.exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn locked_history_keeps_the_last_commit_and_its_images() {
        use std::os::windows::fs::OpenOptionsExt;

        let dir = temp_dir("locked");
        let store = ClipboardStore::new(&dir);
        let picture = image_item("photo", 1);
        for folder in [IMAGE_DIR, THUMB_DIR] {
            fs::create_dir_all(dir.join(folder)).unwrap();
            fs::write(dir.join(folder).join("photo.png"), b"original").unwrap();
        }
        store.add(picture.clone(), 10);
        store.add(text_item("note", "saved", 2), 10);
        let before = store.snapshot();

        // Allow reads but prevent Windows from replacing the history file.
        let lock = fs::File::options().read(true).share_mode(1)
            .open(dir.join(HISTORY_FILE)).unwrap();
        assert!(store.set_pinned("photo", true).is_err());
        assert!(!store.get("photo").unwrap().pinned);
        assert_eq!(store.list()[0].id, "note");
        store.add(text_item("new", "unsaved", 3), 1);
        assert!(store.get("new").is_none());
        assert!(store.delete("photo").is_err());
        assert!(store.clear().is_err());
        let after = store.snapshot();
        assert_eq!(after.revision, before.revision);
        assert_eq!(after.items, before.items);
        assert_eq!(store.list().len(), 2);
        assert_eq!(fs::read(store.image_path(&picture).unwrap()).unwrap(), b"original");
        assert_eq!(fs::read(store.thumb_path(&picture).unwrap()).unwrap(), b"original");

        drop(lock);
        store.set_pinned("note", true).unwrap();
        let reloaded = ClipboardStore::new(&dir);
        assert!(reloaded.get("note").unwrap().pinned);
        assert!(!reloaded.get("photo").unwrap().pinned);
        assert!(reloaded.get("new").is_none());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn overlapping_toggles_return_distinct_pin_transitions() {
        let dir = temp_dir("toggle-revisions");
        let store = ClipboardStore::new(&dir);
        store.add(text_item("row", "saved", 1), 10);

        let ready = std::sync::Barrier::new(2);
        let toggle = || {
            ready.wait();
            store.toggle_pinned("row").unwrap()
        };
        let mut replies = std::thread::scope(|scope| {
            let first = scope.spawn(&toggle);
            let second = toggle();
            [first.join().unwrap(), second]
        });
        replies.sort_by_key(|reply| reply.revision);
        assert_eq!(replies.map(|reply| (reply.revision, reply.items[0].pinned)),
            [(2, true), (3, false)]);
        assert!(store.toggle_pinned("missing").is_err());
        let current = store.snapshot();
        assert_eq!(current.revision, 3);
        assert!(!current.items[0].pinned);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn history_edits_return_their_own_committed_snapshots() {
        let dir = temp_dir("revision");
        let store = ClipboardStore::new(&dir);
        let kept = text_item("b", "beta", 2);
        store.add(text_item("a", "alpha", 1), 10);
        store.add(kept.clone(), 10);

        let deleted = store.delete("a").unwrap();
        let cleared = store.clear().unwrap();
        assert_eq!(store.delete("absent").unwrap().revision, cleared.revision);
        assert_eq!(serde_json::to_value(deleted).unwrap(), serde_json::json!({
            "revision": 3, "items": [kept]
        }));
        assert_eq!(serde_json::to_value(cleared).unwrap(), serde_json::json!({
            "revision": 4, "items": []
        }));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn mutation_reply_keeps_legacy_array_unless_revision_is_requested() {
        let dir = temp_dir("reply-shape");
        let store = ClipboardStore::new(&dir);
        store.add(text_item("row", "saved", 1), 10);
        let committed = store.toggle_pinned("row").unwrap();
        let reply = |flag| serde_json::to_value(committed.clone().into_reply(flag)).unwrap();

        let rows = serde_json::json!([{
            "id": "row", "kind": "text", "text": "saved", "width": 0, "height": 0,
            "pinned": true, "createdAt": 1, "source": "code.exe"
        }]);
        assert_eq!(reply(None), rows);
        assert_eq!(reply(Some(false)), rows);
        assert_eq!(reply(Some(true)), serde_json::json!({ "revision": 2, "items": rows }));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn capture_returns_its_committed_snapshot_even_if_history_is_then_cleared() {
        let dir = temp_dir("capture-reply");
        let store = ClipboardStore::new(&dir);
        let item = text_item("copy", "captured", 1);
        let captured = store.add_with_settings(item.clone(), &ClipboardSettings::default());
        store.clear().unwrap();
        assert_eq!(serde_json::to_value(captured).unwrap(), serde_json::json!({
            "revision": 1, "items": [item]
        }));
        assert!(store.snapshot().items.is_empty());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn store_persists_and_writes_readme() {
        let dir = temp_dir("persist");
        let store = ClipboardStore::new(&dir);
        assert!(store.dir().join(README_FILE).exists());
        let item = text_item("a", "hello", 1);
        store.add(item.clone(), 10);
        let file = fs::read(dir.join(HISTORY_FILE)).unwrap();
        assert_eq!(serde_json::from_slice::<serde_json::Value>(&file).unwrap(),
            serde_json::json!({ "schemaVersion": 1, "items": [item] }));
        drop(store);
        let reloaded = ClipboardStore::new(&dir);
        assert_eq!(reloaded.snapshot().revision, 0);
        assert_eq!(reloaded.list().len(), 1);
        assert_eq!(reloaded.list()[0].text.as_deref(), Some("hello"));
        reloaded.delete("a").unwrap();
        assert!(reloaded.list().is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn recovery_and_later_writes_leave_unclaimed_files_alone() {
        let dir = temp_dir("unclaimed");
        for folder in [IMAGE_DIR, THUMB_DIR] {
            fs::create_dir_all(dir.join(folder)).unwrap();
            fs::write(dir.join(folder).join("lost.png"), b"recoverable").unwrap();
        }
        fs::write(dir.join(HISTORY_FILE), b"{bad").unwrap();
        let store = ClipboardStore::new(&dir);
        assert!(store.is_broken());
        store.add(text_item("lost", "not a picture", 1), 10);
        store.persist().unwrap();
        store.delete("lost").unwrap();
        store.clear().unwrap();
        assert!(ClipboardStore::new(&dir).list().is_empty());
        for folder in [IMAGE_DIR, THUMB_DIR] {
            assert_eq!(fs::read(dir.join(folder).join("lost.png")).unwrap(), b"recoverable");
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn failed_recovery_cannot_overwrite_the_original_after_unlock() {
        use std::os::windows::fs::OpenOptionsExt;

        let dir = temp_dir("locked-broken");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(HISTORY_FILE);
        fs::write(&path, b"incomplete").unwrap();
        let lock = fs::File::options().read(true).share_mode(1).open(&path).unwrap();
        let store = ClipboardStore::new(&dir);
        assert!(store.is_broken());
        drop(lock);
        store.add(text_item("next", "new", 1), 10);
        assert!(store.clear().is_err());
        assert_eq!(fs::read(path).unwrap(), b"incomplete");
        assert!(store.list().is_empty());
        fs::remove_dir_all(dir).unwrap();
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
