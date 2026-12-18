//! Discovers what can be launched on this machine, the way mainstream
//! launchers do it: the whole Start Menu tree (not just `Programs`), both
//! desktops, `App Paths` in the registry, `PATH`, and Store apps.
//!
//! The scan is cached because it touches hundreds of files; the cache is
//! versioned and thrown away when the scanner changes.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::config::{EntryKind, LauncherEntry};
use crate::win;

/// A launchable item found on this machine.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveredItem {
    /// Stable identity, also used to skip entries the user already has.
    pub key: String,
    pub name: String,
    pub kind: EntryKind,
    pub target: String,
    /// Folder the shortcut lives in, used as the secondary line in the UI.
    pub group: String,
    /// Sorts ahead of items that were only found by scanning.
    pub pinned: bool,
}

/// Bump when the scan rules change so old caches are discarded.
const CACHE_VERSION: u32 = 3;
pub const MAX_ITEMS: usize = 500;

#[derive(Serialize, Deserialize)]
struct Cache {
    version: u32,
    items: Vec<DiscoveredItem>,
    /// When the cache file was written. Missing in older files: then it is
    /// refilled right away.
    #[serde(default)]
    scanned_at: i64,
}

/// A cache older than this is rescanned in the background on startup, so an
/// app installed yesterday shows up without clicking "重新扫描".
pub const CACHE_MAX_AGE_MS: i64 = 6 * 3_600_000;

/// True when the cache file is stale: old format, wrong version or older
/// than `CACHE_MAX_AGE_MS`.
pub fn cache_is_stale(path: &Path, now_ms: i64) -> bool {
    match std::fs::read_to_string(path).ok().and_then(|text| serde_json::from_str::<Cache>(&text).ok()) {
        // No timestamp (older file): stale, so it gets filled once.
        Some(cache) => {
            cache.version != CACHE_VERSION
                || cache.scanned_at == 0
                || now_ms - cache.scanned_at > CACHE_MAX_AGE_MS
        }
        None => true,
    }
}

/// Scans every source. Reads the cache when it matches, otherwise rescans and
/// writes it back. `force` ignores the cache so newly installed apps show up
/// right away.
pub fn discover(cache_file: Option<&Path>, force: bool) -> Vec<DiscoveredItem> {
    if let Some(path) = cache_file {
        if let Some(items) = read_cache(path).filter(|_| !force) {
            log_debug("cache hit");
            return items;
        }
    }
    let items = scan_all();
    log_debug(&format!("scanned {}", items.len()));
    if let Some(path) = cache_file {
        write_cache(path, &items);
    }
    items
}

fn read_cache(path: &Path) -> Option<Vec<DiscoveredItem>> {
    let text = std::fs::read_to_string(path).ok()?;
    let cache: Cache = serde_json::from_str(&text).ok()?;
    if cache.version != CACHE_VERSION {
        return None;
    }
    Some(cache.items)
}

fn write_cache(path: &Path, items: &[DiscoveredItem]) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let cache = Cache {
        version: CACHE_VERSION,
        items: items.to_vec(),
        scanned_at: crate::shell::now_ms(),
    };
    if let Ok(json) = serde_json::to_string(&cache) {
        let _ = std::fs::write(path, json);
    }
}

fn scan_all() -> Vec<DiscoveredItem> {
    let mut items = Vec::new();
    for dir in shortcut_dirs() {
        // A desktop folder can be a whole project tree; only look one level in.
        let is_desktop = dir
            .file_name()
            .map(|n| n.eq_ignore_ascii_case("Desktop"))
            .unwrap_or(false);
        let max_depth = if is_desktop { 1 } else { 5 };
        collect_shortcuts(&dir, &dir, &mut items, 0, max_depth);
    }
    items.extend(app_paths());
    items.extend(store_apps());
    dedupe(items)
}

/// Removes duplicates and gives every item a stable key.
fn dedupe(items: Vec<DiscoveredItem>) -> Vec<DiscoveredItem> {
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut kept: Vec<DiscoveredItem> = Vec::new();
    for item in items {
        let key = keyed(&item);
        match seen.get(&key).copied() {
            Some(index) => {
                // Prefer the entry with a source folder (Start Menu over desktop).
                if kept[index].group.is_empty() && !item.group.is_empty() {
                    kept[index] = with_key(item, &key);
                }
            }
            None => {
                seen.insert(key.clone(), kept.len());
                kept.push(with_key(item, &key));
            }
        }
    }
    kept.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.target.cmp(&b.target))
    });
    kept.truncate(MAX_ITEMS);
    kept
}

fn with_key(mut item: DiscoveredItem, key: &str) -> DiscoveredItem {
    item.key = format!("scn:{key}");
    item
}

/// Name plus target, case-insensitive. URLs ignore a trailing slash.
pub fn keyed(item: &DiscoveredItem) -> String {
    let target = match item.kind {
        EntryKind::Url => item.target.trim().trim_end_matches('/').to_lowercase(),
        _ => item.target.trim().to_lowercase(),
    };
    format!("{}|{target}", item.name.trim().to_lowercase())
}

/// Builds a config entry from a discovered item.
pub fn to_entry(item: &DiscoveredItem) -> LauncherEntry {
    LauncherEntry {
        id: new_id(&item.key),
        kind: item.kind,
        name: item.name.clone(),
        target: item.target.clone(),
        keywords: keywords_for(&item.name),
        arguments: None,
        working_directory: None,
        pinned: item.pinned,
        use_count: 0,
        last_used_at: None,
    }
}

/// Merges discovered items into a config without touching existing entries.
/// Web shortcuts are skipped: those are only worth adding when asked for.
/// Duplicates are matched by target path only, because a discovered item may
/// carry a different name for an app the user already added by hand.
pub fn merge_into(config: &mut crate::config::LauncherConfig, items: &[DiscoveredItem]) -> usize {
    let mut added = 0;
    for item in items {
        if item.kind == EntryKind::Url {
            continue;
        }
        let entry = to_entry(item);
        let duplicate = config
            .entries
            .iter()
            .any(|e| same_target(e, &entry));
        if duplicate {
            continue;
        }
        if crate::config::validate_entry(&entry).is_ok() {
            config.entries.push(entry);
            added += 1;
        }
    }
    added
}

/// Removes auto-imported Store entries whose app is gone: their AUMID target
/// (`package!App`) no longer appears in the current scan. Pinned entries and
/// hand-added ones (non-`sys-` ids) are kept so a scan never deletes curation.
/// Returns the number of pruned entries.
pub fn prune_dead_store_entries(
    config: &mut crate::config::LauncherConfig,
    items: &[DiscoveredItem],
) -> usize {
    let live: std::collections::HashSet<&str> = items
        .iter()
        .map(|item| item.target.as_str())
        .collect();
    let before = config.entries.len();
    config.entries.retain(|entry| {
        let is_store_target = entry.target.contains('!') && !entry.target.contains('\\');
        let auto = entry.id.starts_with("sys-");
        !(is_store_target && auto && !entry.pinned && !live.contains(entry.target.as_str()))
    });
    before - config.entries.len()
}

fn same_target(a: &LauncherEntry, b: &LauncherEntry) -> bool {
    normalize_path(&a.target) == normalize_path(&b.target)
}

fn normalize_path(target: &str) -> String {
    target
        .trim()
        .trim_matches('"')
        .replace('/', "\\")
        .to_lowercase()
}

/// Search keywords: initials of multi-word names, so "vsc" finds
/// "Visual Studio Code".
fn keywords_for(name: &str) -> Vec<String> {
    let mut keywords = Vec::new();
    let initials: String = name
        .split(|c: char| c.is_whitespace() || matches!(c, '-' | '_' | '.' | '(' | ')'))
        .filter_map(|word| word.chars().next())
        .collect();
    if initials.len() >= 2 && initials.len() < name.chars().count() {
        keywords.push(initials.to_lowercase());
    }
    keywords
}

fn new_id(seed: &str) -> String {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    seed.to_lowercase().hash(&mut hasher);
    format!("sys-{:016x}", hasher.finish())
}

fn shortcut_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(appdata) = std::env::var_os("APPDATA") {
        dirs.push(PathBuf::from(appdata).join(join(&["Microsoft", "Windows", "Start Menu"])));
    }
    if let Some(common) = std::env::var_os("ProgramData") {
        dirs.push(PathBuf::from(common).join(join(&["Microsoft", "Windows", "Start Menu"])));
    }
    if let Some(profile) = std::env::var_os("USERPROFILE") {
        dirs.push(PathBuf::from(profile).join("Desktop"));
    }
    if let Some(public) = std::env::var_os("PUBLIC") {
        dirs.push(PathBuf::from(public).join("Desktop"));
    }
    dirs.into_iter().filter(|d| d.is_dir()).collect()
}

fn join(parts: &[&str]) -> PathBuf {
    let mut path = PathBuf::new();
    for part in parts {
        path.push(part);
    }
    path
}

/// Directories inside the Start Menu that never hold launchable apps.
fn is_skipped_dir(name: &str) -> bool {
    let lower = name.to_lowercase();
    ["startup", "启动", "sdk", "doc", "docs", "samples", "sample"]
        .iter()
        .any(|marker| lower == *marker)
}

fn collect_shortcuts(
    root: &Path,
    dir: &Path,
    out: &mut Vec<DiscoveredItem>,
    depth: usize,
    max_depth: usize,
) {
    if depth > max_depth {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if !is_skipped_dir(name) {
                collect_shortcuts(root, &path, out, depth + 1, max_depth);
            }
            continue;
        }
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            continue;
        };
        let ext = ext.to_ascii_lowercase();
        if ext != "lnk" && ext != "url" {
            continue;
        }
        let Some(name) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if is_noise(name) {
            continue;
        }
        let group = path
            .parent()
            .and_then(|p| p.strip_prefix(root).ok())
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        let target = win::resolve_shortcut(&path).unwrap_or_else(|| path.display().to_string());
        let target = expand_env(target.trim_matches('"'));
        // File-name heuristics also apply to shortcut targets (Discord's
        // Update.exe, Tencent WeType's wetype_update.exe, ...).
        if is_internal_binary(&target) {
            continue;
        }
        if is_system_file(&target) {
            continue;
        }
        out.push(DiscoveredItem {
            key: path.display().to_string(),
            name: name.to_string(),
            kind: if ext == "url" {
                EntryKind::Url
            } else {
                EntryKind::Program
            },
            target,
            group,
            pinned: false,
        });
    }
}

/// Windows' own executables (system32, winsxs, ...) are not things a user
/// launches by name; they only add hundreds of useless entries.
fn log_debug(msg: &str) {
    if std::env::var_os("QL_DEBUG_DISCOVER").is_some() {
        crate::shell::log_line(&format!("discover: {msg}"));
    }
}

/// Expands `%windir%`-style placeholders the shell leaves in some shortcuts,
/// so path-based filtering sees the real location.
fn expand_env(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(end) => {
                let name = &after[..end];
                match std::env::var(name) {
                    Ok(expanded) => out.push_str(&expanded),
                    Err(_) => {
                        out.push('%');
                        out.push_str(name);
                        out.push('%');
                    }
                }
                rest = &after[end + 1..];
            }
            None => {
                out.push_str(&rest[start..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

fn is_system_file(target: &str) -> bool {
    let lower = normalize_path(target);
    let prefix = lower
        .get(..2)
        .and_then(|p| p.strip_suffix(':'))
        .unwrap_or("c");
    let windows = std::env::var("SystemRoot")
        .map(|root| normalize_path(&root))
        .unwrap_or_else(|_| format!("{prefix}:\\windows"));
    if lower.starts_with(&format!("{windows}\\")) {
        return true;
    }
    // Older tools ship under "Program Files\Windows <something>" (Mail, Media
    // Player, Defender); 32-bit builds land in "Program Files (x86)". The SDK
    // is developer tooling and stays.
    let legacy = [
        format!("{prefix}:\\program files\\windows "),
        format!("{prefix}:\\program files (x86)\\windows "),
    ];
    legacy.iter().any(|dir| lower.starts_with(dir)) && !lower.contains("windows kits")
}

fn is_noise(name: &str) -> bool {
    let lower = name.to_lowercase();
    // Windows SDK samples and documentation shortcuts are never launched.
    // "Documentation" alone would also drop real help tools, so match the
    // shortcut wording Windows uses.
    if lower.contains("sample")
        || lower.contains("documentation")
        || lower.contains("tools for ")
    {
        return true;
    }
    [
        "卸载",
        "uninstall",
        "uninst",
        "帮助",
        "help",
        "readme",
        "read me",
        "documentation",
        "manual",
        "手册",
        "website",
        "网站",
        "license",
        "许可证",
        "update",
        "升级",
        // Office / OEM helper executables that ship their own shortcuts.
        "msoadfsb",
        "tvsu",
        "unopkg",
    ]
    .iter()
    .any(|marker| lower.contains(marker))
}

/// `HKLM/HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\<exe>`
/// is where installers register their executables for Win+R.
fn path_from_command(value: &str) -> String {
    let value = value.trim();
    if let Some(rest) = value.strip_prefix('"') {
        return rest.split('"').next().unwrap_or("").to_string();
    }
    let lower = value.to_lowercase();
    if let Some(index) = lower.find(".exe") {
        value[..index + 4].to_string()
    } else {
        value.split_whitespace().next().unwrap_or("").to_string()
    }
}

fn is_internal_binary(target: &str) -> bool {
    let lower = target.to_lowercase();
    if lower.contains("windowsapps") {
        return true;
    }
    // Programs whose file name marks them as updaters, uninstallers, COM
    // proxies or installers are helpers, not the app a user launches.
    let file_name = lower.rsplit('\\').next().unwrap_or("");
    let stem = file_name.strip_suffix(".exe").unwrap_or(file_name);
    if ["update", "unins", "installer"].iter().any(|m| stem.contains(m)) {
        return true;
    }
    let name = stem;
    let markers = [
        "adminserver",
        "updater",
        "crashpad",
        "elevation",
        "notification",
    ];
    markers.iter().any(|marker| name.ends_with(marker))
}


fn app_paths() -> Vec<DiscoveredItem> {
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ};
    use winreg::RegKey;

    let mut items = Vec::new();
    for hive in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
        let Ok(root) = RegKey::predef(hive).open_subkey_with_flags(
            join(&["SOFTWARE", "Microsoft", "Windows", "CurrentVersion", "App Paths"])
                .to_string_lossy()
                .as_ref(),
            KEY_READ,
        ) else {
            continue;
        };
        for exe in root.enum_keys().flatten() {
            let Ok(key) = root.open_subkey_with_flags(&exe, KEY_READ) else {
                continue;
            };
            let Ok(raw) = key.get_value::<String, _>("") else {
                continue;
            };
            let raw = expand_env(raw.trim().trim_matches('"'));
            // App Paths values may carry arguments ("C:\app.exe" /reuse); the
            // executable is the leading token.
            let path = PathBuf::from(path_from_command(&raw));
            let target = path.display().to_string();
            if !path.is_file() || is_system_file(&target) || is_internal_binary(&target) {
                continue;
            }
            let name = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(&exe)
                .to_string();
            if is_noise(&name) {
                continue;
            }
            items.push(DiscoveredItem {
                key: format!("apppath:{}", path.display()),
                name,
                kind: EntryKind::Program,
                target: path.display().to_string(),
                group: "已注册程序".to_string(),
                pinned: false,
            });
        }
    }
    items
}

/// Store/UWP apps as reported by the shell's AppsFolder.
fn store_apps() -> Vec<DiscoveredItem> {
    let script = r#"
$ErrorActionPreference = 'SilentlyContinue'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$shell = New-Object -ComObject Shell.Application
$folder = $shell.Namespace('shell:AppsFolder')
if (-not $folder) { return }
foreach ($item in $folder.Items()) {
  $target = $item.Path
  if (-not $target) { continue }
  if ($target -notmatch '^[^{}]+![^{}]+$') { continue }
  Write-Output ($item.Name + "`t" + $target)
}
"#;
    let output = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .output();
    let Ok(output) = output else {
        return Vec::new();
    };
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| {
            let (name, target) = line.split_once('\t')?;
            let name = name.trim();
            if name.is_empty() || is_noise(name) {
                return None;
            }
            Some(DiscoveredItem {
                key: format!("appx:{}", target.trim()),
                name: name.to_string(),
                kind: EntryKind::Program,
                target: target.trim().to_string(),
                group: "Store 应用".to_string(),
                pinned: false,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::LauncherConfig;

    fn item(name: &str, target: &str, group: &str) -> DiscoveredItem {
        DiscoveredItem {
            key: String::new(),
            name: name.into(),
            kind: EntryKind::Program,
            target: target.into(),
            group: group.into(),
            pinned: false,
        }
    }

    #[test]
    fn initials_become_keywords() {
        assert_eq!(keywords_for("Visual Studio Code"), vec!["vsc".to_string()]);
        assert!(keywords_for("Notepad").is_empty());
        assert!(keywords_for("A").is_empty());
    }

    #[test]
    fn stale_cache_is_detected_by_version_and_age() {
        let dir = std::env::temp_dir().join(format!("ql-stale-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("scan.json");
        write_cache(&file, &[item("Notepad", "C:/x/notepad.exe", "A")]);
        let now = crate::shell::now_ms();
        assert!(!cache_is_stale(&file, now));
        assert!(cache_is_stale(&file, now + CACHE_MAX_AGE_MS + 1));
        // An old cache without the timestamp is stale too.
        std::fs::write(&file, "{\"version\":3,\"items\":[]}").unwrap();
        assert!(cache_is_stale(&file, now));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn uninstallers_and_help_pages_are_noise() {
        assert!(is_noise("卸载 PixPin"));
        assert!(is_noise("Python 3.14 Manuals"));
        assert!(is_noise("Update Checker"));
        assert!(is_noise("msoadfsb"));
        assert!(is_noise("tvsu"));
        assert!(is_noise("unopkg"));
        assert!(!is_noise("Visual Studio Code"));
        assert!(!is_noise("Keepass"));
    }


    #[test]
    fn command_lines_give_up_the_executable() {
        assert_eq!(path_from_command(r#""C:\a b\app.exe" /flag"#), r"C:\a b\app.exe");
        assert_eq!(path_from_command(r"C:\a\app.exe /flag"), r"C:\a\app.exe");
        assert_eq!(path_from_command(r"C:\a\app.exe"), r"C:\a\app.exe");
    }

    #[test]
    fn internal_binaries_are_skipped() {
        assert!(is_internal_binary(r"C:\Program Files\WindowsApps\X\Notepad.exe"));
        assert!(is_internal_binary(r"C:\App\XboxPcAppAdminServer.exe"));
        assert!(!is_internal_binary(r"C:\App\Code.exe"));
        assert!(!is_internal_binary(r"C:\App\msedge.exe"));
    }

    #[test]
    fn dedupe_matches_urls_ignoring_trailing_slash() {
        let mut site = item("Site", "https://example.com/", "");
        site.kind = EntryKind::Url;
        let mut site2 = item("site", "https://example.com", "");
        site2.kind = EntryKind::Url;
        assert_eq!(keyed(&site), keyed(&site2));
    }

    #[test]
    fn environment_placeholders_are_expanded() {
        std::env::set_var("QL_TEST_DIR", r"C:\Test");
        assert_eq!(expand_env(r"%QL_TEST_DIR%\app.exe"), r"C:\Test\app.exe");
        assert_eq!(expand_env("no placeholders"), "no placeholders");
        assert_eq!(expand_env(r"%QL_UNSET_VAR%\x"), r"%QL_UNSET_VAR%\x");
    }

    #[test]
    fn windows_executables_are_rejected() {
        let root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
        let system_exe = format!("{root}\\System32\\notepad.exe");
        assert!(is_system_file(&system_exe));
        assert!(!is_system_file("C:\\Program Files\\App\\app.exe"));
    }

    #[test]
    fn startup_and_sdk_folders_are_skipped() {
        assert!(is_skipped_dir("Startup"));
        assert!(is_skipped_dir("启动"));
        assert!(is_skipped_dir("Samples"));
        assert!(!is_skipped_dir("Visual Studio 2022"));
    }

    #[test]
    fn duplicates_keep_the_start_menu_entry() {
        let items = vec![
            item("Chrome", "C:/x/chrome.exe", ""),
            item("chrome", "C:/X/Chrome.exe", "Google Chrome"),
        ];
        let kept = dedupe(items);
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].group, "Google Chrome");
        assert!(kept[0].key.starts_with("scn:"));
    }

    #[test]
    fn ids_are_stable_and_case_insensitive() {
        assert_eq!(new_id("C:A-B-lnk"), new_id("c:a-b-lnk"));
        assert_ne!(new_id("C:A-B-lnk"), new_id("C:A-C-lnk"));
    }

    #[test]
    fn merge_skips_duplicates_and_urls() {
        let mut config = LauncherConfig::default();
        let first = vec![item("Chrome", "C:/Chrome/chrome.exe", "")];
        assert_eq!(merge_into(&mut config, &first), 1);

        let second = vec![
            item("chrome", "c:/chrome/CHROME.exe", ""),
            item("Notepad", "C:/Notepad/notepad.exe", "Accessories"),
            DiscoveredItem {
                kind: EntryKind::Url,
                ..item("Site", "https://example.com", "")
            },
        ];
        assert_eq!(merge_into(&mut config, &second), 1);
        assert_eq!(config.entries.len(), 2);
        // The existing entry keeps its original name.
        assert_eq!(config.entries[0].name, "Chrome");
    }

    #[test]
    fn prune_removes_uninstalled_store_apps_but_keeps_curation() {
        let mut config = LauncherConfig::default();
        // A live store app, an uninstalled one (the ChatGPT case), the same
        // uninstalled one pinned, and a hand-added one with a stale target.
        let items = vec![
            item("ZCode", "B134H9Z.code_abc123!App", "Store 应用"),
            item("ChatGPT", "OpenAI.Codex_2p2nqsd0c76g0!App", "Store 应用"),
        ];
        assert_eq!(merge_into(&mut config, &items), 2);
        let mut pinned = config.entries[1].clone();
        pinned.id = new_id("pinned-chatgpt");
        pinned.pinned = true;
        config.entries.push(pinned.clone());
        let mut manual = config.entries[1].clone();
        manual.id = "user-manual-1".into();
        config.entries.push(manual);
        let before = config.entries.len();

        // The next scan no longer sees ChatGPT: only ZCode is live now.
        let rescan = vec![item("ZCode", "B134H9Z.code_abc123!App", "Store 应用")];
        assert_eq!(prune_dead_store_entries(&mut config, &rescan), 1);
        assert_eq!(config.entries.len(), before - 1);
        let names: Vec<&str> = config.entries.iter().map(|e| e.name.as_str()).collect();
        assert!(names.contains(&"ChatGPT"), "pinned survives");
        assert!(names.contains(&"ZCode"), "live store app survives");
        assert_eq!(
            config.entries.iter().filter(|e| e.name == "ChatGPT").count(),
            2,
            "pinned and manual copies survive; only the auto one is gone"
        );
    }

    #[test]
    fn cache_roundtrip_and_version_check() {
        let dir = std::env::temp_dir().join(format!("ql-cache-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("scan.json");
        let items = vec![item("Notepad", "C:/x/notepad.exe", "A")];
        write_cache(&file, &items);
        assert_eq!(read_cache(&file).unwrap(), items);

        let mut cache: Cache =
            serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        cache.version = CACHE_VERSION - 1;
        std::fs::write(&file, serde_json::to_string(&cache).unwrap()).unwrap();
        assert!(read_cache(&file).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
