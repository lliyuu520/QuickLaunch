//! Quick notes: a few one-line captures and drafts, kept in their own
//! versioned JSON file next to the clipboard history.
//!
//! The JSON is atomically replaced. Damaged bytes are backed up separately,
//! unreadable sources block writes until reopened, and
//! the file is separate from `launcher.json` so a broken config never takes the
//! notes with it. Content is plain text (a light Markdown subset is handled by
//! the UI) with `{date}` / `{time}` / `{clipboard}` snippets expanded when a
//! note is copied or pasted.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use serde::{Deserialize, Serialize};
use tauri::AppHandle;

use crate::clipboard;
use crate::win_clip;

const NOTES_FILE: &str = "notes.json";
const SCHEMA_VERSION: u32 = 1;
/// Notes are cheap; this only stops a runaway paste from filling the file.
pub const MAX_CONTENT_CHARS: usize = 100_000;

/// Semantic colour of a note; unknown values fall back to `Default`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum NoteColor {
    #[default]
    Default,
    Yellow,
    Blue,
    Green,
    Pink,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteItem {
    pub id: String,
    /// May be empty; the UI then shows the first line of `content`.
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub color: NoteColor,
    #[serde(default)]
    pub pinned: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

/// What `upsert` writes; plain fields so the frontend never has to invent ids
/// or timestamps.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteDraft {
    pub id: Option<String>,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub color: Option<NoteColor>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct NotesFile {
    schema_version: u32,
    notes: Vec<NoteItem>,
}

// ---------------------------------------------------------------------------
// Pure helpers (unit-tested)
// ---------------------------------------------------------------------------

/// Pinned notes first, then most recently edited.
pub fn sort_notes(notes: &mut [NoteItem]) {
    notes.sort_by(|a, b| {
        b.pinned
            .cmp(&a.pinned)
            .then(b.updated_at.cmp(&a.updated_at))
            .then(a.id.cmp(&b.id))
    });
}

/// Expands `{date}`, `{time}`, `{clipboard}` in one pass, so a clipboard text
/// containing `{date}` is not expanded again.
pub fn expand_snippets(content: &str, date: &str, time: &str, clipboard: Option<&str>) -> String {
    let mut out = String::with_capacity(content.len());
    let mut rest = content;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let replacement = after.find('}').and_then(|end| match &after[..end] {
            "date" => Some((end, date.to_string())),
            "time" => Some((end, time.to_string())),
            "clipboard" => Some((end, clipboard.unwrap_or("").to_string())),
            _ => None,
        });
        match replacement {
            Some((end, value)) => {
                out.push_str(&value);
                rest = &after[end + 1..];
            }
            None => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Satisfied or not, as typed: `- [ ]`, `* [x]`, `1. [ ]` all count.
fn checkbox_at(line: &str) -> Option<(usize, bool)> {
    let trimmed = line.trim_start();
    let marker_len = trimmed
        .strip_prefix("- ")
        .or_else(|| trimmed.strip_prefix("* "))
        .or_else(|| trimmed.strip_prefix("+ "))
        .map(|_| 2)
        .or_else(|| {
            let digits = trimmed.chars().take_while(|c| c.is_ascii_digit()).count();
            let rest = &trimmed[digits..];
            rest.strip_prefix(". ").map(|_| digits + 2)
        })?;
    let body = &trimmed[marker_len..];
    let indent = line.len() - trimmed.len();
    if body.starts_with("[ ]") || body.starts_with("[x]") || body.starts_with("[X]") {
        let done = !body.starts_with("[ ]");
        Some((indent + marker_len, done))
    } else {
        None
    }
}

/// Toggles the checkbox of line `line_index` (0-based); other lines stay.
pub fn toggle_checkbox(content: &str, line_index: usize) -> Option<String> {
    let line = content.split('\n').nth(line_index)?;
    let (at, done) = checkbox_at(line)?;
    let rest = &line[at + 3..];
    let rebuilt = format!("{}[{}]{}", &line[..at], if done { " " } else { "x" }, rest);
    let mut out = String::with_capacity(content.len() + 1);
    for (index, line) in content.split('\n').enumerate() {
        if index > 0 {
            out.push('\n');
        }
        out.push_str(if index == line_index { &rebuilt } else { line });
    }
    Some(out)
}

fn clean_tags(tags: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for tag in tags {
        let tag = tag.trim().trim_start_matches('#').to_string();
        if !tag.is_empty() && !out.contains(&tag) {
            out.push(tag);
        }
    }
    out.truncate(10);
    out
}

fn truncate_content(content: &str) -> String {
    if content.chars().count() <= MAX_CONTENT_CHARS {
        return content.to_string();
    }
    content.chars().take(MAX_CONTENT_CHARS).collect()
}

// ---------------------------------------------------------------------------
// Storage
// ---------------------------------------------------------------------------

// Failed reads/backups never grant permission to overwrite, even if the
// filesystem later recovers. Reopening reloads the real source in that case.
enum Source {
    Ready,
    Preserved { bytes: Vec<u8>, backup: PathBuf },
    Blocked(String),
}

impl Source {
    fn load(path: &Path) -> (Self, Vec<NoteItem>) {
        match fs::read(path) {
            Ok(bytes) => match serde_json::from_slice::<NotesFile>(&bytes) {
                Ok(file) if file.schema_version == SCHEMA_VERSION => (Self::Ready, file.notes),
                _ => match crate::storage::preserve_broken(path, &bytes) {
                    Ok(backup) => (Self::Preserved { bytes, backup }, Vec::new()),
                    Err(e) => (Self::Blocked(format!("无法备份原便签：{e}")), Vec::new()),
                },
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound
                && fs::symlink_metadata(path).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) =>
                (Self::Ready, Vec::new()),
            Err(e) => (Self::Blocked(format!("无法读取原便签：{e}")), Vec::new()),
        }
    }

    fn allow_write(&self, path: &Path, empty: bool) -> Result<(), String> {
        match self {
            Self::Ready => Ok(()),
            Self::Blocked(reason) => Err(format!("{reason}；请重新打开后再保存")),
            Self::Preserved { .. } if empty => Err("未用空白清单覆盖损坏的便签".into()),
            Self::Preserved { bytes, backup } => {
                if fs::read(path).as_ref().ok() == Some(bytes)
                    && fs::read(backup).as_ref().ok() == Some(bytes)
                {
                    Ok(())
                } else {
                    Err("便签原文件或损坏备份已变化；请重新打开后再保存".into())
                }
            }
        }
    }
}

pub struct NoteStore {
    dir: PathBuf,
    notes: Mutex<Arc<NotesFile>>,
    writer: Mutex<Source>,
}

impl NoteStore {
    pub fn new(base_dir: &Path) -> Self {
        let dir = base_dir.to_path_buf();
        let (source, mut notes) = match fs::create_dir_all(&dir) {
            Ok(()) => Source::load(&dir.join(NOTES_FILE)),
            Err(e) => (Source::Blocked(format!("无法访问便签目录：{e}")), Vec::new()),
        };
        sort_notes(&mut notes);
        Self {
            dir,
            notes: Mutex::new(Arc::new(NotesFile { schema_version: SCHEMA_VERSION, notes })),
            writer: Mutex::new(source),
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn list(&self) -> Vec<NoteItem> {
        self.notes.lock().unwrap().notes.clone()
    }

    pub fn get(&self, id: &str) -> Option<NoteItem> {
        self.notes.lock().unwrap().notes.iter().find(|note| note.id == id).cloned()
    }

    pub fn is_broken(&self) -> bool {
        !matches!(*self.writer.lock().unwrap(), Source::Ready)
    }

    /// Creates or updates a note; empty content with no title is not stored.
    pub fn upsert(&self, draft: NoteDraft, now: i64) -> Result<Option<NoteItem>, String> {
        let content = truncate_content(&draft.content);
        let title = draft.title.trim().to_string();
        if content.trim().is_empty() && title.is_empty() {
            return Ok(None);
        }
        self.transact(|notes| {
            let existing = draft
                .id
                .as_ref()
                .and_then(|id| notes.iter().position(|note| &note.id == id));
            let saved = match existing {
                Some(index) => {
                    let note = &mut notes[index];
                    note.title = title;
                    note.content = content;
                    note.tags = clean_tags(draft.tags);
                    if let Some(color) = draft.color {
                        note.color = color;
                    }
                    note.updated_at = now;
                    note.clone()
                }
                None => {
                    let note = NoteItem {
                        id: crate::clipboard::new_id(now),
                        title,
                        content,
                        tags: clean_tags(draft.tags),
                        color: draft.color.unwrap_or_default(),
                        pinned: false,
                        created_at: now,
                        updated_at: now,
                    };
                    notes.push(note.clone());
                    note
                }
            };
            Ok((Some(saved), true))
        })
    }

    fn edit_note(
        &self,
        id: &str,
        edit: impl FnOnce(&mut NoteItem) -> Result<(), String>,
    ) -> Result<NoteItem, String> {
        self.transact(|notes| {
            let note = notes
                .iter_mut()
                .find(|note| note.id == id)
                .ok_or_else(|| "便签不存在".to_string())?;
            edit(note)?;
            Ok((note.clone(), true))
        })
    }

    pub fn set_pinned(&self, id: &str, pinned: bool) -> Result<NoteItem, String> {
        self.edit_note(id, |note| { note.pinned = pinned; Ok(()) })
    }

    pub fn toggle_pinned(&self, id: &str) -> Result<NoteItem, String> {
        self.edit_note(id, |note| { note.pinned = !note.pinned; Ok(()) })
    }

    pub fn toggle_checkbox(&self, id: &str, line: usize, now: i64) -> Result<NoteItem, String> {
        self.edit_note(id, |note| {
            note.content = toggle_checkbox(&note.content, line)
                .ok_or_else(|| "这一行不是待办项".to_string())?;
            note.updated_at = now;
            Ok(())
        })
    }

    pub fn delete(&self, id: &str) -> Result<(), String> {
        self.transact(|notes| {
            let before = notes.len();
            notes.retain(|note| note.id != id);
            Ok(((), notes.len() != before))
        })
    }

    pub fn persist(&self) -> Result<(), String> {
        self.transact(|_| Ok(((), true)))
    }

    // Serialize read/modify/write, including mirror order. Readers see only the last
    // committed snapshot and never hold up publication while Markdown is exported.
    fn transact<T>(
        &self,
        edit: impl FnOnce(&mut Vec<NoteItem>) -> Result<(T, bool), String>,
    ) -> Result<T, String> {
        let mut source = self.writer.lock().unwrap();
        let mut notes = self.list();
        let (result, changed) = edit(&mut notes)?;
        if !changed {
            return Ok(result);
        }
        sort_notes(&mut notes);
        let path = self.dir.join(NOTES_FILE);
        source.allow_write(&path, notes.is_empty())?;
        let snapshot = Arc::new(NotesFile { schema_version: SCHEMA_VERSION, notes });
        let json = serde_json::to_vec_pretty(&*snapshot).map_err(|e| e.to_string())?;
        crate::storage::write_atomic(&path, &json)
            .map_err(|e| format!("保存便签失败：{e}"))?;
        *self.notes.lock().unwrap() = snapshot.clone();
        *source = Source::Ready;
        // Only the process-wide store owns the (global) Markdown folder;
        // standalone stores (tests, scratch instances) stay JSON-only.
        if STORE.get().is_some_and(|global| std::ptr::eq(global, self)) {
            mirror_to_markdown(&snapshot.notes);
        }
        Ok(result)
    }
}

/// Optional mirror: when the user picked a folder in settings, every note is
/// also written as `<title>.md` with YAML front matter, readable by Obsidian
/// or any Markdown tool. Files this mirror did not write for that same note
/// are left untouched and reported through `markdown_warning`; the JSON file
/// stays the source of truth.
fn mirror_to_markdown(notes: &[NoteItem]) {
    let _guard = MIRROR_LOCK.get_or_init(Default::default).lock().unwrap();
    let dir = NOTES_DIR
        .get()
        .map(|d| d.lock().unwrap().clone())
        .unwrap_or_default();
    if dir.is_empty() {
        set_markdown_warning(None);
        return;
    }
    let dir = PathBuf::from(dir);
    if let Err(e) = fs::create_dir_all(&dir) {
        crate::shell::log_line(&format!("notes markdown mirror: cannot create {}: {e}", dir.display()));
        set_markdown_warning(Some(format!("无法创建 Markdown 同步目录：{e}")));
        return;
    }
    let mut live = std::collections::HashSet::new();
    let mut skipped = Vec::new();
    for note in notes {
        let name = format!("{}.md", markdown_name(note));
        live.insert(name.clone());
        let path = dir.join(&name);
        // Never overwrite a file that is not this mirror's copy of the note.
        if let Ok(existing) = fs::read_to_string(&path) {
            if !existing.starts_with(&format!("---\nql-id: {}\n", note.id)) {
                skipped.push(name);
                continue;
            }
        }
        let body = markdown_body(note);
        if let Err(e) = crate::storage::write_atomic(&path, body.as_bytes()) {
            crate::shell::log_line(&format!("notes markdown mirror failed: {e}"));
        }
    }
    // Files this mirror created for notes that are now gone.
    if let Ok(entries) = fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.ends_with(".md") || live.contains(&name) {
                continue;
            }
            let Some(id) = owned_markdown_id(&entry.path()) else { continue; };
            if name == format!("{id}.md") || name.ends_with(&format!(" ({id}).md")) {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
    set_markdown_warning(if skipped.is_empty() {
        None
    } else {
        Some(format!("跳过已存在的同名文件（保留原文件）：{}", skipped.join("、")))
    });
}

/// The note id in a mirror file's front matter, when the file carries one.
fn owned_markdown_id(path: &Path) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    let rest = text.strip_prefix("---\nql-id: ")?;
    let line = rest.split('\n').next()?.trim_end_matches('\r').trim();
    (!line.is_empty() && rest.starts_with(&format!("{line}\n"))).then(|| line.to_string())
}

/// File name for a note: title (or first line), unsafe characters replaced.
pub fn markdown_name(note: &NoteItem) -> String {
    let title = display_title(note);
    let mut name: String = title
        .chars()
        .map(|c| if "\\/:*?\"<>|".contains(c) || c.is_control() { ' ' } else { c })
        .collect();
    name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    // Windows silently drops trailing dots and spaces from file names.
    name = name.trim_end_matches([' ', '.']).to_string();
    let trimmed: String = name.trim().chars().take(60).collect();
    if trimmed.is_empty() {
        return note.id.clone();
    }
    format!("{trimmed} ({})", note.id)
}

/// Display title: the explicit one, else the first content line.
pub fn display_title(note: &NoteItem) -> String {
    let title = note.title.trim();
    if !title.is_empty() {
        return title.to_string();
    }
    note.content
        .lines()
        .map(|line| line.trim_start_matches(['-', '*', '#', '>', ' ']).trim())
        .find(|line| !line.is_empty() && !line.starts_with("[ ]") && !line.starts_with("[x]"))
        .map(|line| line.chars().take(80).collect())
        .unwrap_or_else(|| "（空白便签）".to_string())
}

fn markdown_body(note: &NoteItem) -> String {
    let tags = if note.tags.is_empty() {
        "[]".to_string()
    } else {
        format!("[{}]", note.tags.iter().map(|t| format!("\"{t}\"")).collect::<Vec<_>>().join(", "))
    };
    let title = note.title.replace('\n', " ");
    let front = format!(
        "---\nql-id: {}\ntitle: \"{}\"\ntags: {}\ncolor: {}\npinned: {}\nupdatedAt: {}\n---\n\n",
        note.id,
        title.replace('"', "'"),
        tags,
        color_name(note.color),
        note.pinned,
        note.updated_at
    );
    front + &note.content + "\n"
}

fn color_name(color: NoteColor) -> &'static str {
    match color {
        NoteColor::Default => "default",
        NoteColor::Yellow => "yellow",
        NoteColor::Blue => "blue",
        NoteColor::Green => "green",
        NoteColor::Pink => "pink",
    }
}

/// The settings-selected Markdown folder (empty: mirror off).
pub fn markdown_dir() -> String {
    NOTES_DIR
        .get()
        .map(|dir| dir.lock().unwrap().clone())
        .unwrap_or_default()
}

/// Points the Markdown mirror at `dir` and re-syncs every note into it. An
/// empty string turns the mirror off.
pub fn set_markdown_dir(dir: &str) {
    *NOTES_DIR.get_or_init(Default::default).lock().unwrap() = dir.trim().to_string();
    sync_markdown();
}

/// Writes every note into the Markdown folder (no-op when the mirror is off).
pub fn sync_markdown() {
    mirror_to_markdown(&store().list());
}

/// Conflicts skipped during the last mirror sync (None when clean or off).
pub fn markdown_warning() -> Option<String> {
    MARKDOWN_WARNING.get().and_then(|w| w.lock().unwrap().clone())
}

fn set_markdown_warning(warning: Option<String>) {
    *MARKDOWN_WARNING.get_or_init(Default::default).lock().unwrap() = warning;
}

// ---------------------------------------------------------------------------
// Runtime
// ---------------------------------------------------------------------------

/// Folder that also receives one Markdown file per note (settings option).
pub static NOTES_DIR: OnceLock<std::sync::Mutex<String>> = OnceLock::new();

static MARKDOWN_WARNING: OnceLock<std::sync::Mutex<Option<String>>> = OnceLock::new();

/// Serializes mirror runs (note edits race with the settings-tab refresh).
static MIRROR_LOCK: OnceLock<std::sync::Mutex<()>> = OnceLock::new();

static STORE: OnceLock<NoteStore> = OnceLock::new();

pub fn init(base_dir: &Path) {
    let _ = STORE.set(NoteStore::new(base_dir));
}

pub fn store() -> &'static NoteStore {
    STORE.get().expect("notes store initialised in setup")
}

/// `YYYY-MM-DD hh:mm`, local time, from the local wall clock.
fn now_parts() -> (String, String) {
    let epoch_ms = crate::shell::now_ms();
    let (date, time) = crate::win::local_date_time(epoch_ms);
    (date, time)
}

/// The note's content with snippets expanded; `{clipboard}` reads the current
/// clipboard text (never an image).
pub fn expanded_content(note: &NoteItem) -> String {
    let (date, time) = now_parts();
    let clipboard = note.content.contains("{clipboard}").then(win_clip::read_text).flatten();
    expand_snippets(&note.content, &date, &time, clipboard.as_deref())
}

/// Puts the expanded note on the clipboard without touching the window.
pub fn copy_note(app: &AppHandle, id: &str) -> Result<NoteItem, String> {
    let note = store().get(id).ok_or_else(|| "便签不存在".to_string())?;
    win_clip::write_text(app, &expanded_content(&note))?;
    clipboard::store().mark_own_write();
    Ok(note)
}

/// Copies the expanded note and pastes it into the window the user came from.
pub fn paste_note(app: &AppHandle, id: &str) -> Result<NoteItem, String> {
    let note = store().get(id).ok_or_else(|| "便签不存在".to_string())?;
    win_clip::write_text(app, &expanded_content(&note))?;
    clipboard::store().mark_own_write();
    crate::shell::hide_window(app);
    crate::win::paste_into_previous_window();
    Ok(note)
}

/// Stores text as a new note (the `n <text>` capture and "存为便签").
pub fn capture_text(app: &AppHandle, text: &str) -> Result<Option<NoteItem>, String> {
    let saved = store().upsert(
        NoteDraft {
            id: None,
            title: String::new(),
            content: text.to_string(),
            tags: Vec::new(),
            color: None,
        },
        crate::shell::now_ms(),
    )?;
    if saved.is_some() {
        emit_changed(app);
    }
    Ok(saved)
}

pub fn emit_changed(app: &AppHandle) {
    use tauri::Emitter;
    let _ = app.emit_to(
        crate::shell::MAIN_WINDOW,
        "launcher://notes",
        store().list(),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestDir(PathBuf);

    impl std::ops::Deref for TestDir {
        type Target = Path;
        fn deref(&self) -> &Path { &self.0 }
    }

    impl AsRef<Path> for TestDir {
        fn as_ref(&self) -> &Path { &self.0 }
    }

    impl Drop for TestDir {
        fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
    }

    fn temp_dir(tag: &str) -> TestDir {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        loop {
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!("quicklaunch-notes-{tag}-{}-{n}", std::process::id()));
            match fs::create_dir(&dir) {
                Ok(()) => return TestDir(dir),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("cannot reserve test directory: {e}"),
            }
        }
    }

    fn draft(title: &str, content: &str) -> NoteDraft {
        NoteDraft { id: None, title: title.into(), content: content.into(), tags: vec![], color: None }
    }

    #[cfg(windows)]
    #[test]
    fn locked_json_never_publishes_a_failed_edit() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = temp_dir("locked");
        let store = NoteStore::new(&dir);
        let old = store.upsert(draft("original", "- [ ] task"), 1).unwrap().unwrap();
        let path = dir.join("notes.json");
        let bytes = fs::read(&path).unwrap();
        // A real Windows reader allowing reads but denying writes and replacement.
        let lock = fs::OpenOptions::new().read(true).share_mode(1).open(&path).unwrap();
        assert!(store.upsert(draft("new", "unsaved"), 2).is_err());
        assert_eq!(store.list().len(), 1, "failed insert appeared in memory");
        assert!(store.set_pinned(&old.id, true).is_err());
        assert!(!store.get(&old.id).unwrap().pinned);
        assert!(store.toggle_checkbox(&old.id, 0, 9).is_err());
        assert_eq!(store.get(&old.id).unwrap().content, "- [ ] task");
        assert!(store.delete(&old.id).is_err());
        assert!(store.get(&old.id).is_some());
        assert_eq!(fs::read(&path).unwrap(), bytes);
        drop(lock);
        assert_eq!(NoteStore::new(&dir).list()[0].content, "- [ ] task");
        store.delete(&old.id).unwrap();
        assert!(NoteStore::new(&dir).list().is_empty());
    }

    fn note(id: &str, content: &str, updated_at: i64) -> NoteItem {
        NoteItem {
            id: id.into(),
            title: String::new(),
            content: content.into(),
            tags: Vec::new(),
            color: NoteColor::Default,
            pinned: false,
            created_at: updated_at,
            updated_at,
        }
    }

    #[test]
    fn snippets_expand_once() {
        let out = expand_snippets("a {date} b {time} c {clipboard} {unknown}", "D", "T", Some("C"));
        assert_eq!(out, "a D b T c C {unknown}");
        let no_clip = expand_snippets("{clipboard}", "D", "T", None);
        assert_eq!(no_clip, "");
        // Braces that do not close stay literal.
        assert_eq!(expand_snippets("{date", "D", "T", None), "{date");
    }

    #[test]
    fn checkboxes_toggle_in_place() {
        let content = "- [ ] a\n  - [x] b\n1. [ ] c\nplain";
        assert_eq!(toggle_checkbox(content, 0).unwrap(), "- [x] a\n  - [x] b\n1. [ ] c\nplain");
        assert_eq!(toggle_checkbox(content, 1).unwrap(), "- [ ] a\n  - [ ] b\n1. [ ] c\nplain");
        assert_eq!(toggle_checkbox(content, 2).unwrap(), "- [ ] a\n  - [x] b\n1. [x] c\nplain");
        assert_eq!(toggle_checkbox(content, 3), None);
        assert_eq!(toggle_checkbox(content, 9), None);
    }

    #[test]
    fn pinned_sort_first_then_recent() {
        let mut notes = vec![note("old", "x", 1), note("new", "y", 5), note("pin", "z", 2)];
        notes[2].pinned = true;
        sort_notes(&mut notes);
        let ids: Vec<&str> = notes.iter().map(|n| n.id.as_str()).collect();
        assert_eq!(ids, ["pin", "new", "old"]);
    }

    #[test]
    fn concurrent_checklist_and_pin_toggles_survive_reopening() {
        let dir = temp_dir("toggles");
        let store = NoteStore::new(&dir);
        let note = store.upsert(draft("tasks", "- [ ] a\n- [ ] b\n- [ ] c"), 1).unwrap().unwrap();
        let start = std::sync::Barrier::new(3);
        std::thread::scope(|scope| {
            for line in 0..3 {
                let (store, start, id) = (&store, &start, &note.id);
                scope.spawn(move || {
                    start.wait();
                    store.toggle_checkbox(id, line, 2).unwrap();
                    store.toggle_pinned(id).unwrap();
                });
            }
        });
        assert!(store.toggle_checkbox(&note.id, 3, 3).is_err());
        let saved = NoteStore::new(&dir).get(&note.id).unwrap();
        assert!(saved.pinned);
        assert_eq!(saved.content, "- [x] a\n- [x] b\n- [x] c");
        assert_eq!(saved.updated_at, 2);
    }

    #[test]
    fn damaged_bytes_and_future_schema_are_preserved_before_replacement() {
        for original in [&b"\xff\xfe\x80"[..], br#"{"schemaVersion":99,"notes":[],"future":"keep me"}"#] {
            let dir = temp_dir("invalid");
            let path = dir.join("notes.json");
            fs::write(&path, original).unwrap();
            let store = NoteStore::new(&dir);
            assert!(store.is_broken());
            assert_eq!(fs::read(&path).unwrap(), original);
            let backups: Vec<_> = fs::read_dir(&dir).unwrap().map(|e| e.unwrap().path())
                .filter(|p| p.file_name().unwrap().to_string_lossy().starts_with("notes.broken-")).collect();
            assert_eq!(backups.len(), 1);
            assert_eq!(fs::read(&backups[0]).unwrap(), original);
            assert!(store.persist().is_err(), "an empty snapshot is not a recovery action");
            store.upsert(draft("replacement", "new data"), 2).unwrap();
            assert!(!store.is_broken());
            assert_eq!(NoteStore::new(&dir).list()[0].title, "replacement");
            assert_eq!(fs::read(&backups[0]).unwrap(), original);
        }
    }

    #[test]
    fn recovered_source_is_not_overwritten_by_a_store_that_could_not_read_it() {
        let dir = temp_dir("unreadable");
        let path = dir.join("notes.json");
        fs::create_dir(&path).unwrap(); // Read fails; this is not a missing file.
        let store = NoteStore::new(&dir);
        fs::remove_dir(&path).unwrap();
        let restored = br#"{"schemaVersion":1,"notes":[{"id":"a","title":"restored","createdAt":1,"updatedAt":1}]}"#;
        fs::write(&path, restored).unwrap();
        assert!(store.is_broken());
        assert!(store.persist().is_err());
        assert!(store.upsert(draft("new", "no"), 2).is_err());
        assert!(store.list().is_empty());
        assert_eq!(fs::read(&path).unwrap(), restored);
        assert_eq!(NoteStore::new(&dir).list()[0].title, "restored");
    }

    #[test]
    fn store_roundtrips_and_keeps_broken_file() {
        let dir = temp_dir("rt");
        let store = NoteStore::new(&dir);
        let created = store
            .upsert(
                NoteDraft {
                    id: None,
                    title: String::new(),
                    content: "hello".into(),
                    tags: vec!["#a".into(), "a".into()],
                    color: None,
                },
                10,
            )
            .unwrap()
            .unwrap();
        assert_eq!(created.tags, vec!["a".to_string()]);
        let updated = store
            .upsert(
                NoteDraft {
                    id: Some(created.id.clone()),
                    title: "t".into(),
                    content: "hello 2".into(),
                    tags: vec![],
                    color: Some(NoteColor::Blue),
                },
                20,
            )
            .unwrap()
            .unwrap();
        assert_eq!(updated.created_at, 10);
        assert_eq!(updated.updated_at, 20);
        assert_eq!(updated.color, NoteColor::Blue);
        drop(store);

        let reloaded = NoteStore::new(&dir);
        assert_eq!(reloaded.list().len(), 1);
        assert_eq!(reloaded.list()[0].content, "hello 2");
        reloaded.delete(&created.id).unwrap();
        assert!(reloaded.list().is_empty());

        let broken_dir = temp_dir("broken");
        fs::write(broken_dir.join(NOTES_FILE), "[ not an object").unwrap();
        let broken = NoteStore::new(&broken_dir);
        assert!(broken.is_broken());
        let kept = fs::read_dir(&broken_dir)
            .unwrap()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().contains("notes.broken-"));
        assert!(kept);
    }

    #[test]
    fn markdown_mirror_writes_and_cleans_up() {
        let dir = temp_dir("md-store");
        init(&dir);
        let store = store();
        let note = store
            .upsert(
                NoteDraft {
                    id: None,
                    title: "a/b: c".into(),
                    content: "- [ ] 写周报".into(),
                    tags: vec!["工作".into()],
                    color: Some(NoteColor::Yellow),
                },
                5,
            )
            .unwrap()
            .unwrap();
        let md = temp_dir("md-mirror");
        let name = format!("{}.md", markdown_name(&note));
        assert!(!name.contains('/') && !name.contains(':'), "{name}");
        let path = md.join(&name);
        let unrelated = md.join("another-instance.md");
        fs::write(&path, "my existing file").unwrap();
        fs::write(&unrelated, "---\nql-id: other\n---\n").unwrap();
        set_markdown_dir(md.to_str().unwrap());
        assert_eq!(fs::read_to_string(&path).unwrap(), "my existing file");
        assert_eq!(fs::read_to_string(&unrelated).unwrap(), "---\nql-id: other\n---\n");
        fs::remove_file(&path).unwrap();
        sync_markdown();
        let text = fs::read_to_string(md.join(&name)).unwrap();
        assert!(text.starts_with("---
ql-id: "));
        assert!(text.contains("- [ ] 写周报"));
        assert!(text.contains("color: yellow"));
        store.delete(&note.id).unwrap();
        store.persist().unwrap();
        assert!(!md.join(&name).exists(), "deleted notes leave the mirror");
        assert!(unrelated.exists());
        set_markdown_dir("");
        assert!(markdown_dir().is_empty());
    }

    #[test]
    fn empty_notes_are_not_stored() {
        let dir = temp_dir("empty");
        let store = NoteStore::new(&dir);
        let result = store
            .upsert(
                NoteDraft {
                    id: None,
                    title: "  ".into(),
                    content: " \n ".into(),
                    tags: vec![],
                    color: None,
                },
                1,
            )
            .unwrap();
        assert!(result.is_none());
        assert!(store.list().is_empty());
    }
}
