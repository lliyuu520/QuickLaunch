//! The Skills sheet's layout: which category a skill belongs to, its short
//! tag and the sentence shown next to it.
//!
//! User overrides in `skills-layout.json` (next to `launcher.json`) take
//! precedence over the built-in catalogue and keyword rules. Missing or
//! malformed overrides fall back to the catalogue. The app only creates the
//! layout on the user's request and never rewrites an existing file.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

const LAYOUT_FILE: &str = "skills-layout.json";
const CATALOG_JSON: &str = include_str!("skill_catalog.json");

/// One board column: a coloured heading with the skills under it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SkillCategory {
    pub id: String,
    pub title: String,
    /// Accent colour of the column's left rule and title.
    #[serde(default)]
    pub color: String,
    /// Tinted background of the count badge.
    #[serde(default)]
    pub background: String,
}

/// What the sheet knows about one skill. All fields optional in the file: a
/// hand-edited entry only has to carry what it wants to change.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SkillLayoutEntry {
    /// Category id; unknown ids fall back to "other".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    /// Card title: the Chinese command word, e.g. "盘一下". Must stay unique
    /// in the built-in catalogue so two cards never share a headline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    /// One-line summary shown in the column.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub short: Option<String>,
    /// Longer sentence shown when the sheet is expanded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// Extra search aliases (e.g. Chinese command words).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aliases: Option<Vec<String>>,
    /// Passive or merged skill: hidden from default active browsing, still searchable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub passive: Option<bool>,
    /// Sort key inside the category; lower comes first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<i32>,
}

/// The hand-edited file.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillLayout {
    /// Columns, in display order. Empty means "keep the built-in ones".
    #[serde(default)]
    pub categories: Vec<SkillCategory>,
    /// Per-skill overrides, keyed by folder name.
    #[serde(default)]
    pub skills: BTreeMap<String, SkillLayoutEntry>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CatalogFile {
    categories: Vec<SkillCategory>,
    curated: BTreeMap<String, SkillLayoutEntry>,
}

fn catalog() -> &'static CatalogFile {
    static CATALOG: OnceLock<CatalogFile> = OnceLock::new();
    CATALOG.get_or_init(|| {
        serde_json::from_str(CATALOG_JSON).unwrap_or_else(|e| {
            // A malformed embedded catalogue is a build error, not a runtime
            // one; failing soft keeps the sheet usable if it ever slips in.
            eprintln!("skill_catalog.json is malformed: {e}");
            CatalogFile {
                categories: Vec::new(),
                curated: BTreeMap::new(),
            }
        })
    })
}

/// Category id used for anything the two data layers do not classify.
pub const OTHER: &str = "other";

/// The columns to show: the user's own list when they wrote one, otherwise the
/// built-in catalogue plus the "other" bucket.
pub fn categories(layout: &SkillLayout) -> Vec<SkillCategory> {
    let mut list = configured_categories(layout).to_vec();
    let mut seen = BTreeSet::new();
    list.retain(|category| !category.id.trim().is_empty() && seen.insert(category.id.clone()));
    if !seen.contains(OTHER) {
        list.push(other_category());
    }
    list
}

fn configured_categories(layout: &SkillLayout) -> &[SkillCategory] {
    if layout.categories.is_empty() { &catalog().categories } else { &layout.categories }
}

fn other_category() -> SkillCategory {
    SkillCategory {
        id: OTHER.to_string(),
        title: "其他 / 新增技能".to_string(),
        color: String::new(),
        background: String::new(),
    }
}

/// Keyword rules tried for a skill the two data layers do not classify.
///
/// `SKILL.md` only carries `name` and `description`, so this is a guess from
/// those words. Order matters: the first category whose keywords match wins.
const RULES: &[(&str, &[&str])] = &[
    (
        "dev",
        &[
            "grill", "research", "prototype", "questionnaire", "how", "wayfinder", "braindump",
            "spec", "ticket", "triage", "issue", "brief", "implement", "tdd", "bug", "debug",
            "wizard", "design", "modeling", "architecture", "fix", "refactor", "review", "pr",
            "security", "audit", "handoff", "retro", "interrogate", "correct",
        ],
    ),
    (
        "ops",
        &[
            "ops", "runbook", "deploy", "ui", "ux", "delegate", "agent", "obsidian", "mermaid",
            "excalidraw", "canvas", "diagram", "archify", "markdown",
        ],
    ),
    ("growth", &["job", "resume", "offer", "contributor", "portfolio", "course", "interview", "evidence"]),
];

/// The category guessed from a skill's name and description.
fn infer(name: &str, description: &str) -> Option<&'static str> {
    let haystack = format!("{} {}", name, description).to_lowercase();
    RULES
        .iter()
        .find(|(_, words)| words.iter().any(|word| haystack.contains(word)))
        .map(|(id, _)| *id)
}

/// Resolves one skill's layout: user file, then built-in catalogue, then rules.
pub fn entry_for(layout: &SkillLayout, name: &str, description: &str) -> SkillLayoutEntry {
    let user = layout.skills.get(name);
    let built_in = catalog().curated.get(name);

    let pick = |field: fn(&SkillLayoutEntry) -> Option<String>| {
        user.and_then(|entry| field(entry))
            .or_else(|| built_in.and_then(|entry| field(entry)))
    };

    let category = pick(|entry| entry.category.clone())
        .or_else(|| infer(name, description).map(str::to_string))
        .filter(|id| {
            id == OTHER || (!id.trim().is_empty()
                && configured_categories(layout).iter().any(|category| &category.id == id))
        })
        .unwrap_or_else(|| OTHER.to_string());
    let order = user
        .and_then(|entry| entry.order)
        .or_else(|| built_in.and_then(|entry| entry.order));
    let aliases = user
        .and_then(|entry| entry.aliases.clone())
        .or_else(|| built_in.and_then(|entry| entry.aliases.clone()));
    let passive = user
        .and_then(|entry| entry.passive)
        .or_else(|| built_in.and_then(|entry| entry.passive));

    SkillLayoutEntry {
        category: Some(category),
        tag: pick(|entry| entry.tag.clone()),
        short: pick(|entry| entry.short.clone()),
        detail: pick(|entry| entry.detail.clone()),
        aliases,
        passive,
        order,
    }
}

/// Reads `skills-layout.json` from the data folder. A missing or broken file
/// yields an empty layout so the built-in catalogue takes over.
pub fn load(dir: &Path) -> SkillLayout {
    let path = dir.join(LAYOUT_FILE);
    let Ok(text) = std::fs::read_to_string(&path) else {
        return SkillLayout::default();
    };
    match serde_json::from_str(&text) {
        Ok(layout) => layout,
        Err(e) => {
            eprintln!("{} is malformed, using built-in categories: {e}", path.display());
            SkillLayout::default()
        }
    }
}

/// Where the hand-editable file lives; shown in the sheet so it can be opened.
pub fn layout_path(dir: &Path) -> PathBuf {
    dir.join(LAYOUT_FILE)
}

/// Writes a starter file with every category and the current skills already
/// classified, so editing it is a matter of moving names between groups.
pub fn write_starter(dir: &Path, skills: &[(String, String)]) -> Result<PathBuf, String> {
    let path = layout_path(dir);
    if path.is_file() {
        return Ok(path);
    }
    let defaults = SkillLayout::default();
    let mut layout = SkillLayout::default();
    for (name, description) in skills {
        layout.skills.entry(name.clone()).or_insert_with(|| SkillLayoutEntry {
            category: entry_for(&defaults, name, description).category,
            ..Default::default()
        });
    }
    let text = serde_json::to_string_pretty(&layout).map_err(|e| format!("无法生成分类文件：{e}"))?;
    match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
        Ok(mut file) => {
            if let Err(e) = writeln!(file, "{text}") {
                drop(file);
                let _ = std::fs::remove_file(&path);
                return Err(format!("无法写入分类文件：{e}"));
            }
        }
        Err(e) if e.kind() == ErrorKind::AlreadyExists && path.is_file() => {},
        Err(e) => return Err(format!("无法创建分类文件：{e}")),
    }
    Ok(path)
}

/// A one-line summary for a skill the layout does not describe: the first
/// sentence of its description, clipped to the width of a sheet row.
pub fn fallback_short(name: &str, description: &str) -> String {
    let text = description.trim();
    if text.is_empty() {
        return name.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= 18 {
        return text.to_string();
    }
    format!("{}…", chars[..18].iter().collect::<String>())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_catalogue_classifies_known_skills() {
        let layout = SkillLayout::default();
        let entry = entry_for(&layout, "grilling", "whatever");
        assert_eq!(entry.category.as_deref(), Some("top"));
        assert_eq!(entry.tag.as_deref(), Some("盘一下"));
        assert_eq!(entry.passive, None);
        assert!(entry.aliases.as_ref().is_some_and(|list| list.iter().any(|word| word == "盘一下")));

        let passive = entry_for(&layout, "diagnosing-bugs", "whatever");
        assert_eq!(passive.category.as_deref(), Some("dev"));
        assert_eq!(passive.passive, Some(true));
    }

    #[test]
    fn built_in_titles_are_unique() {
        let mut seen = BTreeSet::new();
        for (name, entry) in &catalog().curated {
            if let Some(tag) = &entry.tag {
                assert!(seen.insert(tag), "{name} reuses the title {tag:?}");
            }
        }
    }

    #[test]
    fn user_file_overrides_the_catalogue() {
        let mut layout = SkillLayout::default();
        layout.skills.insert(
            "grilling".into(),
            SkillLayoutEntry {
                category: Some("dev".into()),
                tag: Some("自定义".into()),
                passive: Some(true),
                ..Default::default()
            },
        );
        let entry = entry_for(&layout, "grilling", "x");
        assert_eq!(entry.category.as_deref(), Some("dev"));
        assert_eq!(entry.tag.as_deref(), Some("自定义"));
        assert_eq!(entry.passive, Some(true));
        // Fields the user did not set still come from the catalogue.
        assert_eq!(entry.short.as_deref(), Some("决策树拷问需求边界"));
    }

    #[test]
    fn unknown_skills_are_inferred_by_keyword() {
        let layout = SkillLayout::default();
        assert_eq!(entry_for(&layout, "my-tdd-helper", "").category.as_deref(), Some("dev"));
        assert_eq!(entry_for(&layout, "storybook-review", "").category.as_deref(), Some("dev"));
        assert_eq!(entry_for(&layout, "obsidian-extra", "").category.as_deref(), Some("ops"));
        assert_eq!(entry_for(&layout, "totally-unrelated", "").category.as_deref(), Some(OTHER));
    }

    #[test]
    fn invalid_categories_fall_back_to_other() {
        let mut layout = SkillLayout::default();
        for id in ["", "   ", "misspelled"] {
            layout.skills.insert(
                "grilling".into(),
                SkillLayoutEntry { category: Some(id.into()), ..Default::default() },
            );
            assert_eq!(entry_for(&layout, "grilling", "").category.as_deref(), Some(OTHER));
        }
        layout.skills.clear();
        layout.categories.push(other_category());
        for name in ["grilling", "my-tdd-helper"] {
            assert_eq!(entry_for(&layout, name, "").category.as_deref(), Some(OTHER));
        }
    }

    #[test]
    fn starter_lists_all_skills_without_freezing_catalogue_text() {
        let dir = std::env::temp_dir().join(format!("quicklaunch-skill-layout-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = write_starter(&dir, &[
            ("grilling".into(), "".into()),
            ("my-tdd-helper".into(), "".into()),
            ("totally-unrelated".into(), "".into()),
        ]).unwrap();
        let layout = load(&dir);
        let before = std::fs::read(&path).unwrap();
        write_starter(&dir, &[]).unwrap();
        let after = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        let directory_result = write_starter(&dir, &[]);
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(directory_result.is_err());
        assert_eq!(before, after);
        for (name, id) in [("grilling", "top"), ("my-tdd-helper", "dev"), ("totally-unrelated", OTHER)] {
            assert_eq!(layout.skills.get(name), Some(&SkillLayoutEntry {
                category: Some(id.into()),
                ..Default::default()
            }));
        }
        assert_eq!(entry_for(&layout, "grilling", "").tag.as_deref(), Some("盘一下"));
    }

    #[test]
    fn other_bucket_is_always_present() {
        let layout = SkillLayout::default();
        assert!(categories(&layout).iter().any(|category| category.id == OTHER));
    }
}
