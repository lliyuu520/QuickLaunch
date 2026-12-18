//! Notes view and CRUD / snippet-copy commands.
use serde::Serialize;
use tauri::AppHandle;

use crate::clipboard::{self, ClipKind};
use crate::notes::{self, NoteDraft, NoteItem};
use crate::shell;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NotesView {
    pub(super) notes: Vec<NoteItem>,
    /// Where notes.json lives, shown in settings.
    pub(super) path: String,
    pub(super) broken: bool,
    /// The optional Markdown folder (settings), empty when off.
    pub(super) markdown_dir: String,
    /// Conflicts skipped during the last Markdown sync, if any.
    pub(super) markdown_warning: Option<String>,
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
        markdown_warning: notes::markdown_warning(),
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
pub async fn copy_note(app: AppHandle, id: String) -> Result<NoteItem, String> {
    tauri::async_runtime::spawn_blocking(move || notes::copy_note(&app, &id))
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
