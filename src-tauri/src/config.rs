//! Versioned JSON config in the app config directory.
//!
//! Writes use the exact last observed launcher.json as their precondition. A
//! broken or externally changed file is never silently replaced by a snapshot.

use std::collections::HashMap;
#[cfg(test)]
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use serde::{Deserialize, Serialize};

mod history;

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
    /// Configuration edits advance this counter; launches do not.
    #[serde(default)]
    pub revision: u64,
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
            revision: 0,
            hotkey: default_hotkey(),
            entries: Vec::new(),
            clipboard: ClipboardSettings::default(),
            direct_hotkeys: DirectHotkeys::default(),
        }
    }
}

/// One entry in the history list shown by the "数据" settings tab.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigBackup {
    pub id: String,
    pub revision: u64,
    pub created_at: u64,
}

/// The current config revision plus the newest backups, for restore requests
/// that must be checked against the revision the user saw.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigBackups {
    pub revision: u64,
    pub backups: Vec<ConfigBackup>,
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

#[derive(Default)]
struct StoreInner {
    config: LauncherConfig,
    /// Exact bytes, not re-serialized JSON: external edits need not change revision.
    observed: Option<Vec<u8>>,
    locked: bool,
}

impl StoreInner {
    fn reload(&mut self, path: &Path) -> LoadResult {
        let previous = self.observed.clone();
        let result = read_active(path).map_err(|e| format!("无法读取配置文件：{e}"))
            .and_then(|bytes| {
                self.observed = bytes;
                match self.observed.as_deref() {
                    Some(bytes) => load(bytes).map_err(|reason| format!(
                        "配置文件无法解析：{reason}。原文件已保留在 {}，修改不会被写入。",
                        path.display()
                    )),
                    None => Ok((LauncherConfig::default(), Vec::new())),
                }
            });
        let (config, warnings, error) = match result {
            Ok((mut config, warnings)) => {
                if previous.is_some() {
                    if previous.as_deref() == self.observed.as_deref() {
                        // Same bytes as the last load/persist: keep the effective
                        // revision (it may already carry a same-revision bump).
                        config.revision = self.config.revision;
                    } else if config.revision == self.config.revision {
                        // Changed bytes under the same revision are still an
                        // edit: advance the in-memory revision so drafts made
                        // before the reload cannot overwrite what is now on disk.
                        config.revision = config.revision.checked_add(1).unwrap_or(config.revision);
                    }
                }
                self.config = config.clone();
                self.locked = false;
                (config, warnings, None)
            }
            Err(reason) => {
                self.locked = true;
                let fallback = LauncherConfig { revision: self.config.revision, ..Default::default() };
                (fallback, Vec::new(), Some(reason))
            }
        };
        LoadResult { config, warnings, error, path: path.display().to_string() }
    }

    fn verify_disk(&self, path: &Path) -> Result<(), String> {
        let current = read_active(path).map_err(|e| format!("无法核验原配置：{e}"))?;
        if current != self.observed {
            return Err("磁盘配置已更改，本次修改未保存。请重新加载配置后再试。".into());
        }
        Ok(())
    }

    fn persist(&mut self, path: &Path, config: LauncherConfig) -> Result<LauncherConfig, String> {
        let bytes = serde_json::to_vec_pretty(&config).map_err(|e| format!("保存失败：{e}"))?;
        self.verify_disk(path)?;
        crate::storage::write_atomic(path, &bytes).map_err(|e| format!("保存失败：{e}"))?;
        self.observed = Some(bytes);
        self.config = config.clone();
        Ok(config)
    }
}

impl Store {
    pub fn new(dir: &Path) -> Self {
        let path = dir.join("launcher.json");
        let mut inner = StoreInner::default();
        inner.reload(&path);
        Self { path, inner: Mutex::new(inner) }
    }

    /// Load result for the UI. Re-reads the disk so external edits are visible.
    pub fn load_report(&self) -> LoadResult {
        self.inner.lock().unwrap().reload(&self.path)
    }

    pub fn dir(&self) -> &Path {
        self.path.parent().unwrap_or_else(|| Path::new(""))
    }

    pub fn snapshot(&self) -> LauncherConfig {
        self.inner.lock().unwrap().config.clone()
    }

    fn lock_writable(&self) -> Result<MutexGuard<'_, StoreInner>, String> {
        let inner = self.inner.lock().unwrap();
        if inner.locked {
            return Err(format!(
                "配置文件已损坏，为避免覆盖原文件，本次修改未保存。请先修复或备份 {}",
                self.path.display()
            ));
        }
        Ok(inner)
    }

    /// Saves a full UI snapshot only if no configuration edit has superseded it.
    pub fn save(&self, mut config: LauncherConfig) -> Result<LauncherConfig, String> {
        let mut inner = self.lock_writable()?;
        if config.revision != inner.config.revision {
            return Err("配置已更新，本次修改未保存。请重新加载配置后再试。".into());
        }
        // Launches can occur while the UI edits a snapshot of the same revision.
        let usage: HashMap<_, _> = inner
            .config
            .entries
            .iter()
            .map(|e| (e.id.as_str(), (e.use_count, e.last_used_at)))
            .collect();
        for entry in &mut config.entries {
            (entry.use_count, entry.last_used_at) =
                usage.get(entry.id.as_str()).copied().unwrap_or_default();
        }
        self.commit_locked(&mut inner, config)
    }

    /// Apply a backend edit to the latest snapshot. The closure runs under the
    /// store lock: prepare imports beforehand and don't re-enter the store.
    pub fn update<F>(&self, change: F) -> Result<LauncherConfig, String>
    where
        F: FnOnce(&mut LauncherConfig),
    {
        let mut inner = self.lock_writable()?;
        let mut config = inner.config.clone();
        change(&mut config);
        config.revision = inner.config.revision;
        config.schema_version = SCHEMA_VERSION;

        // ClipboardSettings has no PartialEq; compare the persisted representation.
        let encode = |c: &LauncherConfig| serde_json::to_vec(c).map_err(|e| format!("保存失败：{e}"));
        if encode(&config)? == encode(&inner.config)? {
            return Ok(config);
        }
        self.commit_locked(&mut inner, config)
    }

    fn commit_locked(
        &self,
        inner: &mut StoreInner,
        mut config: LauncherConfig,
    ) -> Result<LauncherConfig, String> {
        config.schema_version = SCHEMA_VERSION;
        config.revision = inner
            .config
            .revision
            .checked_add(1)
            .ok_or("配置版本号已达上限，无法保存。")?;
        history::validate(&config)?;
        inner.verify_disk(&self.path)?;
        if let Some(bytes) = &inner.observed {
            if inner.locked {
                crate::storage::preserve_broken(&self.path, bytes)
                    .map_err(|e| format!("备份损坏配置失败：{e}"))?;
            } else {
                // Entries dropped while loading (with a warning) are still valid
                // old bytes to keep; fall back to the raw revision for those.
                let revision = history::decode(bytes)
                    .map(|old| old.revision)
                    .unwrap_or_else(|_| raw_revision(bytes).unwrap_or(inner.config.revision));
                history::preserve(self.dir(), revision, bytes)?;
            }
        }
        let saved = inner.persist(&self.path, config)?;
        inner.locked = false;
        Ok(saved)
    }

    /// Copies an unreadable config file aside, then replaces it with a fresh
    /// one. Only used after the user explicitly chose to start over.
    pub fn reset_broken(&self) -> Result<LauncherConfig, String> {
        let mut inner = self.inner.lock().unwrap();
        if !inner.locked {
            return Err("配置文件未损坏，无需重置。".into());
        }
        self.commit_locked(&mut inner, LauncherConfig::default())
    }

    /// Updates usage statistics after a successful launch and persists them.
    pub fn record_use(&self, id: &str, now_ms: i64) -> Option<LauncherConfig> {
        let mut inner = self.inner.lock().unwrap();
        if inner.locked {
            return None;
        }
        let mut config = inner.config.clone();
        let entry = config.entries.iter_mut().find(|e| e.id == id)?;
        entry.use_count = entry.use_count.saturating_add(1);
        entry.last_used_at = Some(now_ms);
        inner.persist(&self.path, config).ok()
    }
}

fn read_active(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match history::read_plain(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

fn raw_revision(bytes: &[u8]) -> Option<u64> {
    serde_json::from_slice::<serde_json::Value>(bytes)
        .ok()?
        .get("revision")?
        .as_u64()
}

fn load(bytes: &[u8]) -> Result<(LauncherConfig, Vec<String>), String> {
    let value: serde_json::Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    if value.get("schemaVersion").and_then(|v| v.as_u64()) != Some(u64::from(SCHEMA_VERSION)) {
        return Err("schemaVersion 不受支持".into());
    }
    let config: LauncherConfig = serde_json::from_value(value).map_err(|e| e.to_string())?;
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
    Ok((config, warnings))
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
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        loop {
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir()
                .join(format!("quicklaunch-test-{tag}-{}-{n}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => return TestDir(path),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("create private test directory: {e}"),
            }
        }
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
    fn legacy_config_starts_at_zero_and_stale_saves_are_rejected() {
        let dir = temp_dir("revision");
        let store = Store::new(&dir);
        let legacy: LauncherConfig =
            serde_json::from_str(r#"{"schemaVersion":1,"hotkey":"Ctrl+Space"}"#).unwrap();
        assert_eq!(legacy.revision, 0);
        let stale = store.snapshot();
        assert_eq!(stale.revision, 0);

        let saved = store.save(legacy).unwrap();
        assert_eq!(saved.revision, 1);
        assert!(store.save(stale).unwrap_err().contains("重新加载"));
        assert_eq!(store.snapshot().hotkey, "Ctrl+Space");
        let reopened = Store::new(&dir);
        let current = reopened.snapshot();
        assert_eq!(current.revision, 1);
        assert_eq!(current.hotkey, "Ctrl+Space");
        assert_eq!(reopened.save(current).unwrap().revision, 2);
    }

    #[test]
    fn save_preserves_backend_usage_by_id_after_launch_and_reorder() {
        let dir = temp_dir("save-usage");
        let store = Store::new(&dir);
        let mut config = store.snapshot();
        config.entries.push(entry("a", EntryKind::File, r"C:\a.txt"));
        config.entries.push(entry("b", EntryKind::File, r"C:\b.txt"));
        let mut draft = store.save(config).unwrap();
        let launched = store.record_use("a", 1234).unwrap();
        assert_eq!(launched.revision, draft.revision);

        draft.entries.reverse();
        draft.entries[1].name = "renamed".into();
        let mut new_entry = entry("c", EntryKind::File, r"C:\c.txt");
        new_entry.use_count = 99;
        new_entry.last_used_at = Some(9999);
        draft.entries.push(new_entry);
        let saved = store.save(draft).unwrap();
        assert_eq!(saved.entries[1].use_count, 1);
        let entries = Store::new(&dir).snapshot().entries;
        assert_eq!(entries[1].name, "renamed");
        assert_eq!(entries[1].use_count, 1);
        assert_eq!(entries[1].last_used_at, Some(1234));
        assert_eq!(entries[0].use_count, 0);
        assert_eq!(entries[2].use_count, 0);
        assert_eq!(entries[2].last_used_at, None);
    }

    #[test]
    fn update_applies_to_latest_config_and_skips_unchanged_edits() {
        let dir = temp_dir("update");
        let store = Store::new(&dir);
        let mut draft = store.snapshot();
        draft.hotkey = "Ctrl+Space".into();
        let stale = store.save(draft).unwrap();

        let imported = entry("a", EntryKind::File, r"C:\a.txt");
        let updated = store.update(|c| c.entries.push(imported)).unwrap();
        assert_eq!(updated.revision, 2);
        assert_eq!(updated.hotkey, "Ctrl+Space");
        assert!(store.save(stale).unwrap_err().contains("重新加载"));

        let toggled = store.update(|c| c.clipboard.history = false).unwrap();
        assert_eq!(toggled.revision, 3);
        let unchanged = store.update(|c| c.clipboard.history = false).unwrap();
        assert_eq!(unchanged.revision, 3);
        let current = Store::new(&dir).snapshot();
        assert_eq!(current.revision, 3);
        assert!(!current.clipboard.history);
        assert_eq!(current.entries[0].id, "a");
        assert_eq!(current.hotkey, "Ctrl+Space");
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
        let stale = store.snapshot();
        let fresh = store.reset_broken().unwrap();
        assert_eq!(fresh.revision, 1);
        assert_eq!(Store::new(&dir).snapshot().revision, 1);
        assert!(store.save(stale).unwrap_err().contains("重新加载"));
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
    fn history_preserves_legacy_bytes_and_rotates_only_structural_edits() {
        let dir = temp_dir("config-history");
        let path = dir.join("launcher.json");
        let history = dir.join("config-backups");
        let raw = br#"{ "schemaVersion": 1, "hotkey":"Alt+L",
          "entries":[{"id":"a","name":"a","kind":"file","target":"a"}] }
"#;
        fs::write(&path, raw).unwrap();
        let store = Store::new(&dir);
        let empty = store.backups().unwrap();
        assert_eq!(empty.revision, 0);
        assert!(empty.backups.is_empty());
        assert!(store.read_backup("../launcher.json").is_err());
        assert!(!history.exists());

        store.update(|c| c.hotkey = "Alt+K".into()).unwrap();
        let first = store.backups().unwrap();
        assert_eq!(first.revision, 1);
        assert_eq!(first.backups.len(), 1);
        let first = &first.backups[0];
        let json = serde_json::to_value(first).unwrap();
        assert_eq!(json["revision"], 0);
        assert_eq!(json["id"], first.id);
        assert!(json["createdAt"].as_u64().unwrap() > 1_000_000_000_000);
        assert_eq!(fs::read(history.join(&first.id)).unwrap(), raw);
        assert_eq!(store.read_backup(&first.id).unwrap().hotkey, "Alt+L");

        store.record_use("a", 456).unwrap();
        assert_eq!(Store::new(&dir).snapshot().entries[0].last_used_at, Some(456));
        assert_eq!(store.backups().unwrap().backups.len(), 1);
        let unknown = history.join("launcher-00000000000000000000-0-user.json");
        fs::write(&unknown, b"not owned").unwrap();
        for revision in 2..=7 {
            store.update(|c| c.hotkey = format!("Alt+{revision}")).unwrap();
        }
        let reopened = Store::new(&dir);
        let latest = reopened.backups().unwrap();
        assert_eq!(latest.revision, 7);
        assert_eq!(latest.backups.iter().map(|b| b.revision).collect::<Vec<_>>(), [6, 5, 4, 3, 2]);
        assert!(reopened.read_backup(&first.id).is_err());
        assert!(!history.join(&first.id).exists());
        assert_eq!(fs::read(unknown).unwrap(), b"not owned");
        assert_eq!(fs::read_dir(history).unwrap().count(), 6);
    }

    #[test]
    fn only_recognized_regular_valid_history_can_be_read() {
        let dir = temp_dir("history-read");
        let store = Store::new(&dir);
        store.save(store.snapshot()).unwrap();
        store.update(|c| c.hotkey = "Alt+K".into()).unwrap();
        let listing = store.backups().unwrap();
        let id = &listing.backups[0].id;
        let backup = dir.join("config-backups").join(id);
        let original = fs::read(&backup).unwrap();
        let active = fs::read(dir.join("launcher.json")).unwrap();
        for foreign in ["../launcher.json", "..\\launcher.json", "notes.json", "launcher.json", "C:/x", ""] {
            assert!(store.read_backup(foreign).is_err());
        }
        for json in [
            r#"{"schemaVersion":2,"revision":1}"#,
            r#"{"revision":1}"#,
            r#"{"schemaVersion":1,"revision":1,"hotkey":123}"#,
            r#"{"schemaVersion":1,"revision":1,"entires":[]}"#,
            r#"{"schemaVersion":1,"revision":1,"entries":[{"id":"x","kind":"file","name":"x"}]}"#,
            r#"{"schemaVersion":1,"revision":1,"entries":[{"id":"x","kind":"url","name":"x","target":"file:///x"}]}"#,
            r#"{"schemaVersion":1,"revision":1,"entries":[{"id":"x","kind":"file","name":"a","target":"a"},{"id":"x","kind":"file","name":"b","target":"b"}]}"#,
            r#"{"schemaVersion":1,"schemaVersion":1,"revision":1}"#,
            r#"{"schemaVersion":1,"revision":1,"directHotkeys":[]}"#,
            r#"{"schemaVersion":1,"revision":2}"#,
        ] {
            fs::write(&backup, json).unwrap();
            assert!(store.read_backup(id).is_err(), "accepted {json}");
            assert_eq!(fs::read(&backup).unwrap(), json.as_bytes());
        }
        fs::remove_file(&backup).unwrap();
        let other = dir.join("other.json");
        fs::write(&other, &original).unwrap();
        fs::hard_link(&other, &backup).unwrap();
        assert!(store.read_backup(id).is_err(), "must reject aliases, even to valid JSON");
        assert_eq!(fs::read(&other).unwrap(), original);
        assert_eq!(fs::read(dir.join("launcher.json")).unwrap(), active);
    }

    #[test]
    fn external_changes_are_never_overwritten_by_stale_store_writes() {
        let dir = temp_dir("external-change");
        let path = dir.join("launcher.json");
        let store = Store::new(&dir);
        let current = store.update(|c| c.entries.push(entry("x", EntryKind::File, "x"))).unwrap();
        let mut edited = current.clone();
        edited.hotkey = "Alt+K".into(); // Same revision, different valid bytes.
        for external in [serde_json::to_vec(&edited).unwrap(), vec![0xff, 0xfe]] {
            fs::write(&path, &external).unwrap();
            assert!(store.record_use("x", 123).is_none());
            assert!(store.save(current.clone()).is_err());
            assert!(store.update(|c| c.entries.clear()).is_err());
            assert_eq!(fs::read(&path).unwrap(), external);
            assert_eq!(store.snapshot().entries[0].use_count, 0);
        }
        fs::remove_file(&path).unwrap();
        assert!(store.record_use("x", 456).is_none());
        assert!(!path.exists());
    }

    #[test]
    fn restore_commits_the_checked_candidate_against_the_displayed_revision() {
        let dir = temp_dir("restore");
        let path = dir.join("launcher.json");
        let store = Store::new(&dir);
        store.update(|c| c.entries.push(entry("a", EntryKind::File, "a"))).unwrap();
        store.record_use("a", 77).unwrap();
        store.update(|c| c.entries.clear()).unwrap();
        let list = store.backups().unwrap();
        let backup = &list.backups[0];
        let candidate = store.read_backup(&backup.id).unwrap();

        let draft = store.update(|c| c.hotkey = "Alt+K".into()).unwrap();
        let unchanged = fs::read(&path).unwrap();
        assert!(store.restore(candidate.clone(), list.revision).is_err());
        let mut invalid = candidate.clone();
        invalid.schema_version = 2;
        assert!(store.restore(invalid, draft.revision).is_err());
        let mut invalid = candidate.clone();
        invalid.entries.push(invalid.entries[0].clone());
        assert!(store.restore(invalid, draft.revision).is_err());
        assert_eq!(store.snapshot().revision, draft.revision);
        assert_eq!(fs::read(&path).unwrap(), unchanged);

        // The caller checked the candidate's hotkeys already. Never re-read a
        // changed file and commit something different from what it registered.
        fs::write(dir.join("config-backups").join(&backup.id), b"changed").unwrap();
        let restored = store.restore(candidate, draft.revision).unwrap();
        assert_eq!(restored.revision, draft.revision + 1);
        assert_eq!(restored.hotkey, DEFAULT_HOTKEY);
        assert_eq!(restored.entries[0].last_used_at, Some(77));
        assert!(store.save(draft).is_err());
        let reopened = Store::new(&dir);
        assert_eq!(reopened.snapshot().entries[0].id, "a");
        let list = reopened.backups().unwrap();
        assert_eq!(list.revision, restored.revision);
        assert_eq!(fs::read(dir.join("config-backups").join(&list.backups[0].id)).unwrap(), unchanged);
    }

    #[test]
    fn restore_and_explicit_reset_preserve_distinct_broken_bytes() {
        let dir = temp_dir("recover-broken");
        let path = dir.join("launcher.json");
        let store = Store::new(&dir);
        store.update(|c| c.hotkey = "Alt+K".into()).unwrap();
        store.update(|c| c.entries.push(entry("a", EntryKind::File, "a"))).unwrap();
        let old = store.snapshot();
        let list = store.backups().unwrap();
        let candidate = store.read_backup(&list.backups[0].id).unwrap();
        let bad_a = [0xff, 0, 9];
        fs::write(&path, bad_a).unwrap();
        assert!(store.restore(candidate.clone(), list.revision).is_err());
        assert_eq!(fs::read(&path).unwrap(), bad_a);
        assert!(store.load_report().error.is_some());
        let shown = store.backups().unwrap();
        let recovered = store.restore(candidate.clone(), shown.revision).unwrap();
        assert!(recovered.revision > shown.revision && recovered.revision > candidate.revision);
        assert_eq!(recovered.hotkey, "Alt+K");
        assert!(store.save(old).is_err());

        let bad_b = [0, 1, 3, 6];
        fs::write(&path, bad_b).unwrap();
        assert!(store.load_report().error.is_some());
        let reset = store.reset_broken().unwrap();
        assert!(reset.revision > recovered.revision);
        assert_eq!(reset.hotkey, DEFAULT_HOTKEY);
        let copies: Vec<_> = fs::read_dir(&dir).unwrap().map(Result::unwrap)
            .filter(|f| f.file_name().to_string_lossy().starts_with("launcher.broken-"))
            .map(|f| fs::read(f.path()).unwrap()).collect();
        assert_eq!(copies.len(), 2);
        assert!(copies.iter().any(|c| c == &bad_a));
        assert!(copies.iter().any(|c| c == &bad_b));
        assert!(store.reset_broken().is_err(), "a healthy file is not a broken-file reset");
    }

    #[test]
    fn explicit_reload_invalidates_drafts_after_an_external_same_revision_edit() {
        let dir = temp_dir("reload-same-revision");
        let store = Store::new(&dir);
        let old = store.save(store.snapshot()).unwrap();
        let mut edited = old.clone();
        edited.hotkey = "Alt+K".into();
        let path = dir.join("launcher.json");
        let external = serde_json::to_vec(&edited).unwrap();
        fs::write(&path, &external).unwrap();
        let displayed = store.load_report().config;
        assert_eq!(displayed.hotkey, "Alt+K");
        assert!(store.save(old).is_err());
        assert_eq!(store.load_report().config.revision, displayed.revision);
        assert_eq!(fs::read(&path).unwrap(), external, "reload must not rewrite the file");
        let saved = store.save(displayed).unwrap();
        assert_eq!(saved.hotkey, "Alt+K");
        let list = store.backups().unwrap();
        assert_eq!(list.backups[0].revision, edited.revision);
    }

    #[test]
    fn failed_history_creation_leaves_disk_and_snapshot_untouched() {
        let dir = temp_dir("history-blocked");
        let path = dir.join("launcher.json");
        let store = Store::new(&dir);
        let current = store.save(store.snapshot()).unwrap();
        let before = fs::read(&path).unwrap();
        let blocker = dir.join("config-backups");
        fs::write(&blocker, b"unrelated").unwrap();
        assert!(store.update(|c| c.hotkey = "Alt+K".into()).is_err());
        assert!(store.restore(current.clone(), current.revision).is_err());
        assert_eq!(store.snapshot().revision, current.revision);
        assert_eq!(store.snapshot().hotkey, current.hotkey);
        assert_eq!(fs::read(&path).unwrap(), before);
        assert_eq!(fs::read(blocker).unwrap(), b"unrelated");
    }

    #[cfg(windows)]
    #[test]
    fn sharing_violation_never_publishes_an_edit_or_usage_and_retry_reuses_history() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = temp_dir("locked-active");
        let path = dir.join("launcher.json");
        let store = Store::new(&dir);
        let current = store.update(|c| c.entries.push(entry("a", EntryKind::File, "a"))).unwrap();
        let before = fs::read(&path).unwrap();
        let guard = fs::File::options().read(true).share_mode(1).open(&path).unwrap();
        assert!(store.update(|c| c.entries.clear()).is_err());
        assert!(store.record_use("a", 456).is_none());
        assert_eq!(store.snapshot().revision, current.revision);
        assert_eq!(store.snapshot().entries[0].use_count, 0);
        assert_eq!(fs::read(&path).unwrap(), before);
        let kept = store.backups().unwrap().backups.remove(0).id;
        drop(guard);
        assert_eq!(store.update(|c| c.entries.clear()).unwrap().revision, current.revision + 1);
        let list = store.backups().unwrap();
        assert_eq!(list.backups.len(), 1);
        assert_eq!(list.backups[0].id, kept);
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
