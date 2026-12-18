//! Skills cheat sheet commands: read SKILL.md files, categories, open files.
use serde::Serialize;
use tauri::{AppHandle, Manager};

use crate::config::Store;
use crate::shell;
use crate::skill_layout;
use crate::skills;

// ---------------------------------------------------------------------------
// Skills cheat sheet
// ---------------------------------------------------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillsView {
    skills: Vec<skills::SkillItem>,
    /// Folders that exist, shown in the sheet's footer.
    roots: Vec<skills::SkillRoot>,
    /// Board columns, in display order.
    categories: Vec<skill_layout::SkillCategory>,
    /// The hand-editable file, so the sheet can offer to open it.
    layout_path: String,
}

/// Reads (or re-reads) the installed skills' SKILL.md files.
#[tauri::command]
pub async fn skills_view(app: AppHandle, force: bool) -> SkillsView {
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let cache = handle.state::<skills::SkillCache>();
        let roots = skills::default_roots();
        let store = handle.state::<Store>();
        let layout_dir = store.dir();
        let layout = skill_layout::load(layout_dir);
        let commands = skills::commands_dir()
            .map(|dir| skills::scan_commands(&dir))
            .unwrap_or_default();
        SkillsView {
            skills: cache.list(&roots, &layout, force, &commands),
            roots: cache.roots(&roots),
            categories: skill_layout::categories(&layout),
            layout_path: skill_layout::layout_path(layout_dir).display().to_string(),
        }
    })
    .await
    .unwrap_or(SkillsView {
        skills: Vec::new(),
        roots: Vec::new(),
        categories: Vec::new(),
        layout_path: String::new(),
    })
}

/// Opens the hand-editable category file, creating it first when it is missing
/// so the sheet's "编辑分类" always lands somewhere useful.
#[tauri::command]
pub async fn open_skill_layout(app: AppHandle) -> Result<String, String> {
    let handle = app.clone();
    let path = tauri::async_runtime::spawn_blocking(move || {
        let store = handle.state::<Store>();
        let dir = store.dir();
        let path = skill_layout::layout_path(dir);
        if path.is_file() {
            return Ok(path);
        }
        let cache = handle.state::<skills::SkillCache>();
        let roots = skills::default_roots();
        let scanned: Vec<(String, String)> = cache
            .list(&roots, &skill_layout::SkillLayout::default(), false, &[])
            .into_iter()
            .map(|item| (item.name, item.description))
            .collect();
        skill_layout::write_starter(dir, &scanned)
    })
    .await
    .map_err(|e| format!("无法准备分类文件：{e}"))??;
    tauri_plugin_opener::OpenerExt::opener(&app)
        .open_path(path.display().to_string(), None::<&str>)
        .map_err(|e| format!("无法打开：{e}"))?;
    Ok(path.display().to_string())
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
