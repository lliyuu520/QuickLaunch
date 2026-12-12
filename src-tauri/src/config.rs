//! Versioned JSON config in the app config directory.
//!
//! A config file that cannot be parsed is never overwritten: the raw text is kept
//! in memory and written back to the same path on every save, so the user's data
//! survives until they explicitly reset it.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

pub use crate::clipboard::ClipboardSettings;

pub const SCHEMA_VERSION: u32 = 1;
pub const DEFAULT_HOTKEY: &str = "Ctrl+Alt+Space";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EntryKind {
    Program,
    Folder,
    File,
    Url,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LauncherEntry {
    pub id: String,
    pub kind: EntryKind,
    pub name: String,
    pub target: String,
    #[serde(default)]
    pub keywords: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arguments: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub working_directory: Option<String>,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub use_count: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_used_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LauncherConfig {
    pub schema_version: u32,
    #[serde(default = "default_hotkey")]
    pub hotkey: String,
    #[serde(default)]
    pub entries: Vec<LauncherEntry>,
    #[serde(default)]
    pub clipboard: ClipboardSettings,
    /// Optional extra global hotkeys that open the window straight into a view
    /// (D.4 C.4). Empty means "not registered"; the main hotkey is unchanged.
    #[serde(default)]
    pub direct_hotkeys: DirectHotkeys,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DirectHotkeys {
    pub history: String,
    pub notes: String,
    pub skills: String,
}

impl DirectHotkeys {
    /// The three slots with their spec, used to register and release.
    pub fn slots(&self) -> [(&'static str, &str); 3] {
        [
            ("history", &self.history),
            ("notes", &self.notes),
            ("skills", &self.skills),
        ]
    }
}

fn default_hotkey() -> String {
    DEFAULT_HOTKEY.to_string()
}

impl Default for LauncherConfig {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            hotkey: default_hotkey(),
            entries: Vec::new(),
            clipboard: ClipboardSettings::default(),
            direct_hotkeys: DirectHotkeys::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LoadResult {
    pub config: LauncherConfig,
    /// Non-fatal problems the UI should surface (bad entries were dropped, etc).
    pub warnings: Vec<String>,
    /// The file exists but could not be used. Saving will not overwrite it.
    pub error: Option<String>,
    pub path: String,
}

pub struct Store {
    path: PathBuf,
    inner: Mutex<StoreInner>,
}

struct StoreInner {
    config: LauncherConfig,
    /// Set while the on-disk file is unreadable: saves are refused.
    locked: bool,
}

impl Store {
    pub fn new(dir: &Path) -> Self {
        let path = dir.join("launcher.json");
        let (config, locked) = match load(&path) {
            Ok(LoadOutcome::Fresh(config)) | Ok(LoadOutcome::Loaded(config, _)) => (config, false),
            Ok(LoadOutcome::Broken) | Err(_) => (LauncherConfig::default(), true),
        };
        Self {
            path,
            inner: Mutex::new(StoreInner { config, locked }),
        }
    }

    /// Load result for the UI. Re-reads the disk so external edits are visible.
    pub fn load_report(&self) -> LoadResult {
        let mut inner = self.inner.lock().unwrap();
        match load(&self.path) {
            Ok(LoadOutcome::Fresh(config)) => {
                inner.config = config.clone();
                inner.locked = false;
                LoadResult {
                    config,
                    warnings: Vec::new(),
                    error: None,
                    path: self.path.display().to_string(),
                }
            }
            Ok(LoadOutcome::Loaded(config, warnings)) => {
                inner.config = config.clone();
                inner.locked = false;
                LoadResult {
                    config,
                    warnings,
                    error: None,
                    path: self.path.display().to_string(),
                }
            }
            Ok(LoadOutcome::Broken) => {
                inner.locked = true;
                let error = read_broken_reason(&self.path);
                LoadResult {
                    config: LauncherConfig::default(),
                    warnings: Vec::new(),
                    error: Some(error),
                    path: self.path.display().to_string(),
                }
            }
            Err(e) => {
                inner.locked = true;
                LoadResult {
                    config: LauncherConfig::default(),
                    warnings: Vec::new(),
                    error: Some(format!("无法读取配置文件：{e}")),
                    path: self.path.display().to_string(),
                }
            }
        }
    }

    /// Path of launcher.json, for the "数据" settings tab.
    pub fn snapshot_path(&self) -> String {
        self.path.display().to_string()
    }

    pub fn snapshot(&self) -> LauncherConfig {
        self.inner.lock().unwrap().config.clone()
    }

    /// Saves a full config. Refused while the existing file is unreadable.
    pub fn save(&self, mut config: LauncherConfig) -> Result<LauncherConfig, String> {
        let mut inner = self.inner.lock().unwrap();
        if inner.locked {
            return Err(format!(
                "配置文件已损坏，为避免覆盖原文件，本次修改未保存。请先修复或备份 {}",
                self.path.display()
            ));
        }
        config.schema_version = SCHEMA_VERSION;
        write_atomic(&self.path, &config).map_err(|e| format!("保存失败：{e}"))?;
        inner.config = config.clone();
        Ok(config)
    }

    /// Copies an unreadable config file aside, then replaces it with a fresh
    /// one. Only used after the user explicitly chose to start over.
    pub fn reset_broken(&self) -> Result<LauncherConfig, String> {
        let mut inner = self.inner.lock().unwrap();
        if self.path.exists() {
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let backup = self.path.with_extension(format!("broken-{stamp}.json"));
            fs::copy(&self.path, &backup)
                .map_err(|e| format!("备份原配置失败：{e}"))?;
        }
        let config = LauncherConfig::default();
        write_atomic(&self.path, &config).map_err(|e| format!("保存失败：{e}"))?;
        inner.locked = false;
        inner.config = config.clone();
        Ok(config)
    }

    /// Updates usage statistics after a successful launch and persists them.
    pub fn record_use(&self, id: &str, now_ms: i64) -> Option<LauncherConfig> {
        let mut inner = self.inner.lock().unwrap();
        if inner.locked {
            return None;
        }
        let entry = inner.config.entries.iter_mut().find(|e| e.id == id)?;
        entry.use_count = entry.use_count.saturating_add(1);
        entry.last_used_at = Some(now_ms);
        let config = inner.config.clone();
        let _ = write_atomic(&self.path, &config);
        Some(config)
    }
}

enum LoadOutcome {
    /// No file yet: defaults, nothing to migrate.
    Fresh(LauncherConfig),
    /// Parsed successfully; the vector holds entry-level warnings.
    Loaded(LauncherConfig, Vec<String>),
    /// The file exists but is not usable.
    Broken,
}

fn load(path: &Path) -> std::io::Result<LoadOutcome> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(LoadOutcome::Fresh(LauncherConfig::default()))
        }
        Err(e) => return Err(e),
    };
    let value: serde_json::Value = match serde_json::from_str(&text) {
        Ok(v) => v,
        Err(_) => return Ok(LoadOutcome::Broken),
    };
    let schema = value.get("schemaVersion").and_then(|v| v.as_u64());
    if schema != Some(SCHEMA_VERSION as u64) {
        return Ok(LoadOutcome::Broken);
    }
    let config: LauncherConfig = match serde_json::from_value(value) {
        Ok(c) => c,
        Err(_) => return Ok(LoadOutcome::Broken),
    };
    let mut warnings = Vec::new();
    let mut entries = Vec::new();
    let mut config = config;
    for entry in std::mem::take(&mut config.entries) {
        match validate_entry(&entry) {
            Ok(()) => entries.push(entry),
            Err(reason) => warnings.push(format!("已跳过无效入口「{}」：{reason}", entry.name)),
        }
    }
    config.entries = entries;
    Ok(LoadOutcome::Loaded(config, warnings))
}

fn read_broken_reason(path: &Path) -> String {
    let detail = fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).err())
        .map(|e| e.to_string())
        .unwrap_or_else(|| "schemaVersion 不是 1，或字段类型不正确".to_string());
    format!(
        "配置文件无法解析：{detail}。原文件已保留在 {}，修改不会被写入。",
        path.display()
    )
}

pub fn validate_entry(entry: &LauncherEntry) -> Result<(), String> {
    if entry.id.trim().is_empty() {
        return Err("缺少 id".into());
    }
    if entry.name.trim().is_empty() {
        return Err("名称为空".into());
    }
    if entry.target.trim().is_empty() {
        return Err("目标为空".into());
    }
    if entry.kind == EntryKind::Url && !is_http_url(&entry.target) {
        return Err("网址只支持 http/https".into());
    }
    Ok(())
}

pub fn is_http_url(target: &str) -> bool {
    let lower = target.trim().to_ascii_lowercase();
    (lower.starts_with("http://") || lower.starts_with("https://"))
        && lower.len() > "https://".len()
        && !lower.contains(char::is_whitespace)
}

/// Write to a sibling temp file, flush it, then replace the target. On Windows
/// `rename` over an existing file is an atomic replace of the directory entry.
fn write_atomic(path: &Path, config: &LauncherConfig) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let json = serde_json::to_string_pretty(config)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    let tmp = path.with_extension("json.tmp");
    {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(json.as_bytes())?;
        file.sync_all()?;
    }
    // Windows can briefly refuse the rename while another process holds the
    // target open (antivirus, indexer); retry a few times before giving up.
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

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("quicklaunch-test-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn entry(id: &str, kind: EntryKind, target: &str) -> LauncherEntry {
        LauncherEntry {
            id: id.into(),
            kind,
            name: id.into(),
            target: target.into(),
            keywords: vec![],
            arguments: None,
            working_directory: None,
            pinned: false,
            use_count: 0,
            last_used_at: None,
        }
    }

    #[test]
    fn fresh_store_starts_with_defaults() {
        let dir = temp_dir("fresh");
        let store = Store::new(&dir);
        let report = store.load_report();
        assert!(report.error.is_none());
        assert_eq!(report.config.hotkey, DEFAULT_HOTKEY);
        // A config written before the direct hotkeys existed stays valid, and
        // they start out switched off.
        assert!(report.config.direct_hotkeys.slots().iter().all(|(_, spec)| spec.is_empty()));
        let json = serde_json::to_string(&report.config).unwrap();
        assert!(json.contains("\"directHotkeys\""));
        assert!(report.config.entries.is_empty());
    }

    #[test]
    fn save_then_reload_roundtrips() {
        let dir = temp_dir("roundtrip");
        {
            let store = Store::new(&dir);
            let mut config = store.snapshot();
            config.entries.push(entry("a", EntryKind::Folder, r"C:\Windows"));
            store.save(config).unwrap();
        }
        let store = Store::new(&dir);
        let report = store.load_report();
        assert!(report.error.is_none());
        assert_eq!(report.config.entries.len(), 1);
        assert_eq!(report.config.entries[0].target, r"C:\Windows");
    }

    #[test]
    fn broken_file_is_preserved_and_blocks_save() {
        let dir = temp_dir("broken");
        let path = dir.join("launcher.json");
        fs::write(&path, "{ not json").unwrap();
        let store = Store::new(&dir);
        let report = store.load_report();
        assert!(report.error.is_some());
        assert!(store.save(LauncherConfig::default()).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "{ not json");
    }

    #[test]
    fn unknown_schema_version_is_not_overwritten() {
        let dir = temp_dir("schema");
        let path = dir.join("launcher.json");
        fs::write(&path, r#"{"schemaVersion":2,"hotkey":"Ctrl+Alt+Space","entries":[]}"#).unwrap();
        let store = Store::new(&dir);
        assert!(store.load_report().error.is_some());
        assert!(store.save(LauncherConfig::default()).is_err());
        assert!(fs::read_to_string(&path).unwrap().contains("\"schemaVersion\":2"));
    }

    #[test]
    fn reset_broken_backs_up_and_unlocks() {
        let dir = temp_dir("reset");
        let path = dir.join("launcher.json");
        fs::write(&path, "oops").unwrap();
        let store = Store::new(&dir);
        assert!(store.load_report().error.is_some());
        let fresh = store.reset_broken().unwrap();
        assert!(fresh.entries.is_empty());
        assert!(store.load_report().error.is_none());
        assert!(store.save(fresh).is_ok());
        let backups: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().contains("broken-"))
            .collect();
        assert_eq!(backups.len(), 1);
    }

    #[test]
    fn invalid_entries_are_dropped_with_warning() {
        let dir = temp_dir("invalid");
        let path = dir.join("launcher.json");
        let mut config = LauncherConfig::default();
        config.entries.push(entry("ok", EntryKind::File, r"C:\a.txt"));
        config.entries.push(entry("bad", EntryKind::Url, "ftp://example.com"));
        fs::write(&path, serde_json::to_string(&config).unwrap()).unwrap();
        let store = Store::new(&dir);
        let report = store.load_report();
        assert!(report.error.is_none());
        assert_eq!(report.config.entries.len(), 1);
        assert_eq!(report.warnings.len(), 1);
    }

    #[test]
    fn url_validation() {
        assert!(is_http_url("https://example.com"));
        assert!(is_http_url("HTTP://example.com"));
        assert!(!is_http_url("ftp://example.com"));
        assert!(!is_http_url("https://"));
        assert!(!is_http_url("https://a b.com"));
    }

    #[test]
    fn record_use_updates_stats() {
        let dir = temp_dir("stats");
        let store = Store::new(&dir);
        let mut config = store.snapshot();
        config.entries.push(entry("a", EntryKind::File, r"C:\a.txt"));
        store.save(config).unwrap();
        let updated = store.record_use("a", 1234).unwrap();
        assert_eq!(updated.entries[0].use_count, 1);
        assert_eq!(updated.entries[0].last_used_at, Some(1234));
        let reloaded = Store::new(&dir).load_report();
        assert_eq!(reloaded.config.entries[0].use_count, 1);
    }
}
