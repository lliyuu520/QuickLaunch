//! Skills cheat sheet: reads the `SKILL.md` files of the agent skills
//! installed on this machine (and of the plugins that ship skills) so the
//! launcher can list, search and paste their invocation words.
//!
//! Read-only: nothing here writes to a skill folder. The scan is cached for a
//! short while because the folders are small but there are many of them.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

/// One skill as the sheet shows it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SkillItem {
    /// First letter for the sheet's tabs: A–Z for Latin names, "#" otherwise.
    #[serde(default)]
    pub letter: String,
    /// Folder name: what `/name` and `skill:name` use.
    pub name: String,
    /// Frontmatter `description`, trimmed to one readable line.
    pub description: String,
    /// Parent skill folders this one came from (none for user skills).
    pub plugin: Option<String>,
    /// Absolute path of SKILL.md (opened by "打开 SKILL.md").
    pub path: String,
    /// Absolute path of the skill folder.
    pub dir: String,
    /// Category id from the sheet's layout ("c1", "docs", "other", ...).
    #[serde(default)]
    pub category: String,
    /// Card title: the Chinese command word from the layout; empty when the
    /// layout has none (the sheet then shows the folder name).
    #[serde(default)]
    pub tag: String,
    /// One-line summary; the frontmatter description when the layout has none.
    #[serde(default)]
    pub short: String,
    /// Longer sentence for the expanded sheet.
    #[serde(default)]
    pub detail: String,
    /// Extra search aliases (e.g. Chinese command words).
    #[serde(default)]
    pub aliases: Vec<String>,
    /// True when the skill is passive/merged and should fold out of active views.
    #[serde(default)]
    pub passive: bool,
    /// Slash command that actually invokes this skill (e.g. "grill-me" for
    /// "grilling"), from `~/.zcode/commands`. Empty for passive-only skills:
    /// they are triggered by the agent hearing a command word, not by `/name`.
    #[serde(default)]
    pub slash: String,
    /// Sort key inside the category.
    #[serde(default)]
    pub order: i32,
}

/// A skill folder that exists on this machine.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillRoot {
    pub path: String,
    pub label: String,
}

/// Folders scanned on every start. Missing ones are simply skipped.
pub fn default_roots() -> Vec<(PathBuf, &'static str)> {
    let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) else {
        return Vec::new();
    };
    vec![
        (home.join(".agents").join("skills"), "用户技能"),
        (home.join(".dsh").join("skills"), "DSH 技能"),
        (home.join(".zcode").join("skills"), "ZCode 技能"),
    ]
}

/// The slash-command folder the agent actually answers to (`/grill-me`, …).
pub fn commands_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .map(|home| PathBuf::from(home).join(".zcode").join("commands"))
}

/// Names of the slash commands the user can actually type, from the
/// frontmatter-free command files (`<name>.md`). Sorted for stable merging.
pub fn scan_commands(dir: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter(|entry| entry.path().is_file())
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().to_string();
            name.strip_suffix(".md").map(str::to_string)
        })
        .filter(|name| !name.is_empty())
        .collect();
    names.sort();
    names
}

/// Every skill folder under a root: `<root>/<skill>/SKILL.md` plus the
/// `plugin:skill` layout `<root>/<plugin>/skills/<skill>/SKILL.md`.
pub fn scan_root(root: &Path) -> Vec<SkillItem> {
    let mut items = Vec::new();
    let mut candidates = vec![root.to_path_buf()];
    let nested = root.join("skills");
    if nested.is_dir() {
        candidates.push(nested);
    }
    let mut entries: Vec<fs::DirEntry> = Vec::new();
    for dir in candidates {
        if let Ok(list) = fs::read_dir(dir) {
            entries.extend(list.flatten());
        }
    }
    for entry in entries {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        // A skill: <root>/<name>/SKILL.md.
        let direct = path.join("SKILL.md");
        if direct.is_file() {
            if let Some(item) = read_skill(&direct, None) {
                items.push(item);
            }
        }
        // Plugin skills: <root>/<plugin>/skills/<name>/SKILL.md.
        let nested = path.join("skills");
        if let Ok(children) = fs::read_dir(&nested) {
            let plugin_name = path.file_name().map(|n| n.to_string_lossy().to_string());
            for child in children.flatten() {
                let file = child.path().join("SKILL.md");
                if !file.is_file() {
                    continue;
                }
                if let Some(item) = read_skill(&file, plugin_name.clone()) {
                    items.push(item);
                }
            }
        }
    }
    items
}

/// Parses the YAML frontmatter `name` and `description` from a SKILL.md.
pub fn read_skill(file: &Path, plugin: Option<String>) -> Option<SkillItem> {
    let text = fs::read_to_string(file).ok()?;
    let (name, description) = frontmatter(&text)?;
    let dir = file.parent()?.to_path_buf();
    let fallback = dir
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let name = if name.is_empty() { fallback } else { name };
    let letter = name
        .chars()
        .next()
        .map(|c| c.to_ascii_uppercase())
        .filter(|c| c.is_ascii_alphabetic())
        .map(|c| c.to_string())
        .unwrap_or_else(|| "#".to_string());
    Some(SkillItem {
        letter,
        name,
        description,
        plugin,
        path: file.display().to_string(),
        dir: dir.display().to_string(),
        // Filled in by `SkillCache::list`, which owns the layout.
        category: String::new(),
        tag: String::new(),
        short: String::new(),
        detail: String::new(),
        aliases: Vec::new(),
        passive: false,
        slash: String::new(),
        order: 0,
    })
}

/// Reads `name:` and `description:` from a leading `---` block. Descriptions
/// may span lines (YAML folded scalars); they are joined into one line.
pub fn frontmatter(text: &str) -> Option<(String, String)> {
    let mut lines = text.lines();
    if lines.next()?.trim() != "---" {
        return None;
    }
    let mut name = String::new();
    let mut description = String::new();
    let mut in_description = false;
    for line in lines {
        let trimmed = line.trim_end();
        if trimmed == "---" {
            break;
        }
        let indent = line.len() - line.trim_start().len();
        if indent == 0 {
            in_description = false;
            if let Some(value) = trimmed.strip_prefix("name:") {
                name = unquote(value);
            } else if let Some(value) = trimmed.strip_prefix("description:") {
                let value = unquote(value);
                in_description = true;
                description.push_str(&value);
            }
        } else if in_description {
            let part = trimmed.trim();
            if !part.is_empty() {
                if !description.is_empty() && !description.ends_with(' ') {
                    description.push(' ');
                }
                description.push_str(part);
            }
        }
    }
    Some((name.trim().to_string(), clean_description(&description)))
}

fn unquote(value: &str) -> String {
    let value = value.trim();
    let value = value.strip_prefix('"').and_then(|v| v.strip_suffix('"')).unwrap_or(value);
    let value = value.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')).unwrap_or(value);
    value.replace("\\n", " ").replace('\n', " ")
}

/// First sentence, at most 160 characters: the sheet is a cheat sheet.
pub fn clean_description(text: &str) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let full: Vec<char> = text.chars().collect();
    // First sentence: ends at a period followed by a space and a capital
    // letter (not "v0.8.1" / "e.g."), or at an ideographic full stop that is
    // followed by more text.
    let mut end: Option<usize> = None;
    for index in 0..full.len() {
        if full[index] as u32 == 0x3002 && index + 1 < full.len() {
            end = Some(index);
            break;
        }
        let next_is_capital = full.get(index + 2).is_some_and(|c| c.is_uppercase());
        if full[index] == '.' && full.get(index + 1) == Some(&' ') && next_is_capital {
            end = Some(index);
            break;
        }
    }
    let sentence: &[char] = match end {
        Some(index) if index > 2 => &full[..index],
        _ => &full,
    };
    if sentence.len() > 160 {
        // 157 characters + "...": the sheet shows 160 characters at most.
        let head = sentence[..157].iter().collect::<String>();
        format!("{}...", head.trim_end())
    } else {
        sentence.iter().collect::<String>().trim().to_string()
    }
}

/// Cached view of every root. The cache is dropped when the app asks for a
/// refresh or after `STALE`.
pub struct SkillCache {
    inner: Mutex<Option<(Instant, Vec<SkillItem>)>>,
}

const STALE: Duration = Duration::from_secs(300);

impl SkillCache {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(None),
        }
    }

    /// All skills, from the cache when it is fresh and `force` is false.
    ///
    /// The layout is applied on top of every result (including the cached
    /// ones), so editing `skills-layout.json` and asking for a refresh is
    /// enough to re-group the sheet without a restart.
    pub fn list(
        &self,
        roots: &[(PathBuf, &'static str)],
        layout: &crate::skill_layout::SkillLayout,
        force: bool,
        commands: &[String],
    ) -> Vec<SkillItem> {
        let mut inner = self.inner.lock().unwrap();
        let fresh = inner
            .as_ref()
            .filter(|(at, _)| !force && at.elapsed() < STALE);
        let mut items = match fresh {
            Some((_, items)) => items.clone(),
            None => {
                let mut seen = std::collections::HashSet::new();
                let mut scanned: Vec<SkillItem> = roots
                    .iter()
                    .flat_map(|(root, _)| scan_root(root))
                    .filter(|item| seen.insert((item.name.clone(), item.plugin.clone())))
                    .collect();
                scanned.sort_by(|a, b| a.name.cmp(&b.name).then(a.plugin.cmp(&b.plugin)));
                *inner = Some((Instant::now(), scanned.clone()));
                scanned
            }
        };
        drop(inner);
        // Slash commands the user can actually type. A command claims the
        // skill sharing its name, or one that lists the command as an alias
        // (`grill-me` -> `grilling`): that skill's card copies `/command`.
        // Skills without a command copy their Chinese command word (first
        // alias) instead - both are hand-invoked. Folding is decided by the
        // catalogue/user `passive` mark alone (agent-triggered or merged)
        for item in &mut items {
            let entry = crate::skill_layout::entry_for(layout, &item.name, &item.description);
            item.category = entry.category.unwrap_or_else(|| crate::skill_layout::OTHER.to_string());
            item.tag = entry.tag.unwrap_or_default();
            item.short = entry
                .short
                .unwrap_or_else(|| crate::skill_layout::fallback_short(&item.name, &item.description));
            item.detail = entry.detail.unwrap_or_else(|| item.description.clone());
            item.aliases = entry.aliases.unwrap_or_default();
            item.slash = commands
                .iter()
                .find(|command| **command == item.name || item.aliases.iter().any(|alias| alias == *command))
                .cloned()
                .unwrap_or_default();
            item.passive = entry.passive.unwrap_or(false);
            item.order = entry.order.unwrap_or(999);
        }
        let claimed: std::collections::BTreeSet<&str> = items
            .iter()
            .filter(|item| !item.slash.is_empty())
            .map(|item| item.slash.as_str())
            .collect();
        let item_names: std::collections::BTreeSet<&str> =
            items.iter().map(|item| item.name.as_str()).collect();
        let leftover: Vec<&String> = commands
            .iter()
            .filter(|command| !claimed.contains(command.as_str()) && !item_names.contains(command.as_str()))
            .collect();
        for command in leftover {
            let letter = command
                .chars()
                .next()
                .map(|c| c.to_ascii_uppercase())
                .filter(|c| c.is_ascii_alphabetic())
                .map(|c| c.to_string())
                .unwrap_or_else(|| "#".to_string());
            let path = commands_dir()
                .map(|dir| dir.join(format!("{command}.md")))
                .unwrap_or_default()
                .display()
                .to_string();
            items.push(SkillItem {
                letter,
                name: command.clone(),
                description: format!("斜杠命令 /{command}"),
                plugin: None,
                path,
                dir: String::new(),
                category: crate::skill_layout::OTHER.to_string(),
                // No title of its own: the sheet shows the command name.
                tag: String::new(),
                short: "斜杠命令，无 SKILL.md".into(),
                detail: format!("斜杠命令 /{command}（~/.zcode/commands，无 SKILL.md）"),
                aliases: Vec::new(),
                passive: false,
                slash: command.clone(),
                order: 998,
            });
        }
        items
    }

    /// The roots that actually exist, for the sheet's footer.
    pub fn roots(&self, roots: &[(PathBuf, &'static str)]) -> Vec<SkillRoot> {
        roots
            .iter()
            .filter(|(path, _)| path.is_dir())
            .map(|(path, label)| SkillRoot {
                path: path.display().to_string(),
                label: label.to_string(),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("quicklaunch-skills-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_skill(root: &Path, rel: &str, front: &str) {
        let dir = root.join(rel);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("SKILL.md"), front).unwrap();
    }

    #[test]
    fn frontmatter_reads_name_and_folded_description() {
        let text = "---\nname: tdd\ndescription: First line of the description\n  that continues on the next line\nother: x\n---\n# Body\n";
        let (name, description) = frontmatter(text).unwrap();
        assert_eq!(name, "tdd");
        assert_eq!(description, "First line of the description that continues on the next line");
        assert!(frontmatter("# no frontmatter").is_none());
    }

    #[test]
    fn folded_frontmatter_keys_stay_literal() {
        let sep = [0x0a as u8].iter().map(|byte| *byte as char).collect::<String>();
        let note = ["name: tdd", "description: First line", "  and the rest", "other: x"].join(&sep);
        let text = ["---", note.as_str(), "---"].join(&sep);
        let (name, text_description) = frontmatter(&text).unwrap();
        assert_eq!(name, "tdd", "text was {:?}", text);
        assert_eq!(text_description, "First line and the rest");
    }

    #[test]
    fn description_is_cut_to_one_sentence() {
        assert_eq!(clean_description("Short and sweet. More text follows."), "Short and sweet");
        assert_eq!(clean_description("中文描述。后面还有。"), "中文描述");
        let long = clean_description(&"x".repeat(300));
        assert_eq!(long.chars().count(), 160);
        assert!(long.ends_with("..."));
    }

    #[test]
    fn scan_finds_user_and_plugin_layouts() {
        let root = temp_dir("scan");
        write_skill(&root, "tdd", "---\nname: tdd\ndescription: Test first.\n---\n");
        write_skill(
            &root,
            "github/skills/pr",
            "---\nname: pr\ndescription: Open a pull request.\n---\n",
        );
        // A folder without SKILL.md and a skill without frontmatter are skipped.
        fs::create_dir_all(root.join("empty")).unwrap();
        write_skill(&root, "broken", "# no frontmatter\n");
        let items = scan_root(&root);
        let names: Vec<&str> = items.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["pr", "tdd"]);
        assert_eq!(items[0].plugin.as_deref(), Some("github"));
        assert!(items[0].path.ends_with("SKILL.md"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn cache_reuses_and_refreshes() {
        let root = temp_dir("cache");
        write_skill(&root, "a", "---\nname: alpha\ndescription: A.\n---\n");
        let cache = SkillCache::new();
        let roots = vec![(root.clone(), "test")];
        assert_eq!(cache.list(&roots, &crate::skill_layout::SkillLayout::default(), false, &[]).len(), 1);
        write_skill(&root, "b", "---\nname: beta\ndescription: B.\n---\n");
        assert_eq!(cache.list(&roots, &crate::skill_layout::SkillLayout::default(), false, &[]).len(), 1, "fresh cache is reused");
        assert_eq!(cache.list(&roots, &crate::skill_layout::SkillLayout::default(), true, &[]).len(), 2, "force rescans");
        assert_eq!(cache.roots(&roots).len(), 1);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn scan_commands_reads_command_files() {
        let dir = temp_dir("commands");
        fs::write(dir.join("grill-me.md"), "# grill\n").unwrap();
        fs::write(dir.join("review.md"), "# review\n").unwrap();
        fs::create_dir_all(dir.join("sub")).unwrap();
        assert_eq!(scan_commands(&dir), ["grill-me", "review"]);
        assert!(scan_commands(&dir.join("missing")).is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    /// Builds a layout whose only entry gives `grilling` the alias
    /// `grill-me`, mirroring the built-in catalogue.
    fn layout_with_alias() -> crate::skill_layout::SkillLayout {
        let mut skills = std::collections::BTreeMap::new();
        skills.insert(
            "grilling".to_string(),
            crate::skill_layout::SkillLayoutEntry {
                aliases: Some(vec!["grill-me".to_string()]),
                ..Default::default()
            },
        );
        crate::skill_layout::SkillLayout {
            skills,
            ..Default::default()
        }
    }

    #[test]
    fn commands_mark_skills_invocable_and_rest_passive() {
        let root = temp_dir("merge");
        write_skill(&root, "grilling", "---\nname: grilling\ndescription: G.\n---\n");
        write_skill(&root, "tdd", "---\nname: tdd\ndescription: T.\n---\n");

        let cache = SkillCache::new();
        let roots = vec![(root.clone(), "test")];
        let commands = vec!["grill-me".to_string(), "to-spec".to_string()];
        let items = cache.list(&roots, &layout_with_alias(), true, &commands);

        let grilling = items.iter().find(|s| s.name == "grilling").unwrap();
        assert_eq!(grilling.slash, "grill-me", "alias claims the command");
        assert!(!grilling.passive, "invocable skill stays visible");
        let tdd = items.iter().find(|s| s.name == "tdd").unwrap();
        assert_eq!(tdd.slash, "", "no command claims tdd");
        assert!(!tdd.passive, "command-word skills stay active; folding follows the catalogue mark only");
        // The leftover command becomes its own card.
        let to_spec = items.iter().find(|s| s.name == "to-spec").unwrap();
        assert_eq!(to_spec.slash, "to-spec");
        assert!(to_spec.tag.is_empty(), "a bare command is titled by its name");
        assert!(!to_spec.passive);
        assert!(to_spec.path.ends_with("to-spec.md"));
        let _ = fs::remove_dir_all(&root);
    }
}
