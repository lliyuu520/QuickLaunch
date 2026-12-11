//! Quick notes: a few one-line captures and drafts, kept in their own
//! versioned JSON file next to the clipboard history.
//!
//! Same storage rules as the other modules: atomic writes, an unreadable file
//! is moved aside as `notes.broken-<ts>.json` instead of being overwritten, and
//! the file is separate from `launcher.json` so a broken config never takes the
//! notes with it. Content is plain text (a light Markdown subset is handled by
//! the UI) with `{date}` / `{time}` / `{clipboard}` snippets expanded when a
//! note is copied or pasted.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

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

pub struct NoteStore {
    dir: PathBuf,
    notes: Mutex<Vec<NoteItem>>,
    broken: Mutex<bool>,
}

impl NoteStore {
    pub fn new(base_dir: &Path) -> Self {
        let dir = base_dir.to_path_buf();
        let _ = fs::create_dir_all(&dir);
        let mut notes = Vec::new();
        let mut broken = false;
        let path = dir.join(NOTES_FILE);
        if let Ok(text) = fs::read_to_string(&path) {
            match serde_json::from_str::<NotesFile>(&text) {
                Ok(file) if file.schema_version == SCHEMA_VERSION => notes = file.notes,
                Ok(_) | Err(_) => {
                    broken = true;
                    let stamp = crate::shell::now_ms();
                    let _ = fs::rename(&path, dir.join(format!("notes.broken-{stamp}.json")));
                    crate::shell::log_line("notes file unreadable; moved aside");
                }
            }
        }
        sort_notes(&mut notes);
        Self {
            dir,
            notes: Mutex::new(notes),
            broken: Mutex::new(broken),
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn list(&self) -> Vec<NoteItem> {
        self.notes.lock().unwrap().clone()
    }

    pub fn get(&self, id: &str) -> Option<NoteItem> {
        self.notes.lock().unwrap().iter().find(|note| note.id == id).cloned()
    }

    pub fn is_broken(&self) -> bool {
        *self.broken.lock().unwrap()
    }

    /// Creates or updates a note; empty content with no title is not stored.
    pub fn upsert(&self, draft: NoteDraft, now: i64) -> Result<Option<NoteItem>, String> {
        let content = truncate_content(&draft.content);
        let title = draft.title.trim().to_string();
        if content.trim().is_empty() && title.is_empty() {
            return Ok(None);
        }
        let mut notes = self.notes.lock().unwrap();
        let saved = {
            let existing = draft
                .id
                .as_ref()
                .and_then(|id| notes.iter().position(|note| &note.id == id));
            match existing {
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
            }
        };
        sort_notes(&mut notes);
        drop(notes);
        self.persist()?;
        Ok(Some(saved))
    }

    pub fn set_pinned(&self, id: &str, pinned: bool) -> Result<NoteItem, String> {
        let mut notes = self.notes.lock().unwrap();
        let saved = {
            let note = notes
                .iter_mut()
                .find(|note| note.id == id)
                .ok_or_else(|| "便签不存在".to_string())?;
            note.pinned = pinned;
            note.clone()
        };
        sort_notes(&mut notes);
        drop(notes);
        self.persist()?;
        Ok(saved)
    }

    pub fn delete(&self, id: &str) -> Result<(), String> {
        {
            let mut notes = self.notes.lock().unwrap();
            let before = notes.len();
            notes.retain(|note| note.id != id);
            if notes.len() == before {
                return Ok(());
            }
        }
        self.persist()
    }

    pub fn persist(&self) -> Result<(), String> {
        let notes = self.notes.lock().unwrap().clone();
        let snapshot = NotesFile {
            schema_version: SCHEMA_VERSION,
            notes: notes.clone(),
        };
        let json = serde_json::to_string_pretty(&snapshot).map_err(|e| e.to_string())?;
        write_atomic(&self.dir.join(NOTES_FILE), json.as_bytes())
            .map_err(|e| format!("保存便签失败：{e}"))?;
        *self.broken.lock().unwrap() = false;
        mirror_to_markdown(&notes);
        Ok(())
    }
}

/// Optional mirror: when the user picked a folder in settings, every note is
/// also written as `<title>.md` with YAML front matter, readable by Obsidian
/// or any Markdown tool. Failures are logged, never surfaced: the JSON file
/// stays the source of truth.
fn mirror_to_markdown(notes: &[NoteItem]) {
    let dir = NOTES_DIR
        .get()
        .map(|d| d.lock().unwrap().clone())
        .unwrap_or_default();
    if dir.is_empty() {
        return;
    }
    let dir = PathBuf::from(dir);
    if let Err(e) = fs::create_dir_all(&dir) {
        crate::shell::log_line(&format!("notes markdown mirror: cannot create {}: {e}", dir.display()));
        return;
    }
    let mut live = std::collections::HashSet::new();
    for note in notes {
        let name = format!("{}.md", markdown_name(note));
        live.insert(name.clone());
        let body = markdown_body(note);
        if let Err(e) = write_atomic(&dir.join(&name), body.as_bytes()) {
            crate::shell::log_line(&format!("notes markdown mirror failed: {e}"));
        }
    }
    // Files this mirror created for notes that are now gone.
    if let Ok(entries) = fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            let ours = fs::read_to_string(entry.path())
                .map(|text| text.starts_with("---\nql-id:"))
                .unwrap_or(false);
            if ours && name.ends_with(".md") && !live.contains(&name) {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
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

/// Same pattern as the config and clipboard writers: temp sibling, flush,
/// then replace.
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
                std::thread::sleep(std::time::Duration::from_millis(40));
            }
        }
    }
    let _ = fs::remove_file(&tmp);
    Err(last_err.unwrap_or_else(|| std::io::Error::other("rename failed")))
}

// ---------------------------------------------------------------------------
// Runtime
// ---------------------------------------------------------------------------

/// Folder that also receives one Markdown file per note (settings option).
pub static NOTES_DIR: OnceLock<std::sync::Mutex<String>> = OnceLock::new();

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
pub fn copy_note(id: &str) -> Result<NoteItem, String> {
    let note = store().get(id).ok_or_else(|| "便签不存在".to_string())?;
    win_clip::write_text(&expanded_content(&note))?;
    clipboard::store().mark_own_write();
    Ok(note)
}

/// Copies the expanded note and pastes it into the window the user came from.
pub fn paste_note(app: &AppHandle, id: &str) -> Result<NoteItem, String> {
    let note = store().get(id).ok_or_else(|| "便签不存在".to_string())?;
    win_clip::write_text(&expanded_content(&note))?;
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

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("quicklaunch-notes-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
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
        let _ = fs::remove_dir_all(&dir);

        let broken_dir = temp_dir("broken");
        fs::create_dir_all(&broken_dir).unwrap();
        fs::write(broken_dir.join(NOTES_FILE), "[ not an object").unwrap();
        let broken = NoteStore::new(&broken_dir);
        assert!(broken.is_broken());
        let kept = fs::read_dir(&broken_dir)
            .unwrap()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().contains("notes.broken-"));
        assert!(kept);
        let _ = fs::remove_dir_all(&broken_dir);
    }

    #[test]
    fn markdown_mirror_writes_and_cleans_up() {
        let dir = temp_dir("md-store");
        fs::create_dir_all(&dir).unwrap();
        let store = NoteStore::new(&dir);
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
        store.persist().unwrap();
        let md = temp_dir("md-mirror");
        // `set_markdown_dir` is the settings callback; its extra re-sync needs
        // the app-level store, so the folder is set directly here.
        *NOTES_DIR.get_or_init(Default::default).lock().unwrap() = md.display().to_string();
        store.persist().unwrap();
        let name = format!("{}.md", markdown_name(&note));
        assert!(!name.contains('/') && !name.contains(':'), "{name}");
        let text = fs::read_to_string(md.join(&name)).unwrap();
        assert!(text.starts_with("---
ql-id: "));
        assert!(text.contains("- [ ] 写周报"));
        assert!(text.contains("color: yellow"));
        store.delete(&note.id).unwrap();
        store.persist().unwrap();
        assert!(!md.join(&name).exists(), "deleted notes leave the mirror");
        *NOTES_DIR.get_or_init(Default::default).lock().unwrap() = String::new();
        assert!(markdown_dir().is_empty());
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&md);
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
        let _ = fs::remove_dir_all(&dir);
    }
}
