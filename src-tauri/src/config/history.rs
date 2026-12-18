//! Private, bounded history of launcher.json only. Read paths never create or prune files.
use super::{validate_entry, ConfigBackup, ConfigBackups, LauncherConfig, Store, SCHEMA_VERSION};
use serde_json::Value;
use std::collections::HashSet;
use std::fs::{self, File, Metadata, OpenOptions};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

const KEEP: usize = 5;
const DIRECTORY: &str = "config-backups";

fn invalid(reason: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason.into())
}

pub(super) fn validate(config: &LauncherConfig) -> Result<(), String> {
    if config.schema_version != SCHEMA_VERSION {
        return Err("schemaVersion 不受支持".into());
    }
    let mut ids = HashSet::new();
    for entry in &config.entries {
        validate_entry(entry).map_err(|e| format!("入口「{}」无效：{e}", entry.name))?;
        if !ids.insert(&entry.id) {
            return Err(format!("入口 ID 重复：{}", entry.id));
        }
    }
    Ok(())
}

// Serde defaults are part of the legacy schema. Missing defaulted fields are fine;
// silently discarding supplied fields or interpreting an array as a struct is not.
fn supplied_fields_match(raw: &Value, typed: &Value) -> bool {
    match (raw, typed) {
        (Value::Object(r), Value::Object(t)) => r.iter().all(|(k, v)| {
            t.get(k).is_some_and(|field| supplied_fields_match(v, field))
        }),
        (Value::Array(r), Value::Array(t)) => r.len() == t.len()
            && r.iter().zip(t).all(|(v, field)| supplied_fields_match(v, field)),
        _ => raw == typed,
    }
}

pub(super) fn decode(bytes: &[u8]) -> io::Result<LauncherConfig> {
    // Deserialize directly first: going through Value would hide duplicate fields.
    let config: LauncherConfig = serde_json::from_slice(bytes)?;
    validate(&config).map_err(invalid)?;
    let raw: Value = serde_json::from_slice(bytes)?;
    let mut typed = serde_json::to_value(&config)?;
    if let Some(entries) = typed["entries"].as_array_mut() {
        for entry in entries.iter_mut().filter_map(Value::as_object_mut) {
            // These Option fields accept explicit null but omit it on serialization.
            for key in ["arguments", "workingDirectory", "lastUsedAt"] {
                entry.entry(key).or_insert(Value::Null);
            }
        }
    }
    if !supplied_fields_match(&raw, &typed) {
        return Err(invalid("配置字段未知或格式不正确"));
    }
    Ok(config)
}

struct Slot {
    sequence: u64,
    meta: ConfigBackup,
}

impl Slot {
    fn new(sequence: u64, revision: u64, created_at: u64) -> Self {
        let id = format!("launcher-{sequence:020}-{revision}-{created_at}.json");
        Self { sequence, meta: ConfigBackup { id, revision, created_at } }
    }

    fn parse(name: &str) -> Option<Self> {
        let mut parts = name.strip_prefix("launcher-")?.strip_suffix(".json")?.split('-');
        let slot = Self::new(parts.next()?.parse().ok()?, parts.next()?.parse().ok()?,
                             parts.next()?.parse().ok()?);
        (slot.meta.id == name).then_some(slot)
    }
}

struct History {
    path: PathBuf,
    // On Windows, deny replacement of the directory for the entire operation.
    _directory: File,
}

struct Snapshot {
    slot: Slot,
    config: LauncherConfig,
    bytes: Vec<u8>,
}

impl History {
    fn open(dir: &Path, create: bool) -> io::Result<Self> {
        let path = dir.join(DIRECTORY);
        if create {
            match fs::create_dir(&path) {
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
                result => result?,
            }
        }
        let directory = checked_open(&path, Access::Directory)?;
        Ok(Self { path, _directory: directory })
    }

    fn read_slot(&self, slot: &Slot, access: Access) -> io::Result<(File, Vec<u8>, LauncherConfig)> {
        let mut file = checked_open(&self.path.join(&slot.meta.id), access)?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        let config = decode(&bytes).map_err(|e| invalid(e.to_string()))?;
        if config.revision != slot.meta.revision {
            return Err(invalid("备份版本与文件名不一致"));
        }
        Ok((file, bytes, config))
    }

    fn snapshots(&self) -> io::Result<impl Iterator<Item = io::Result<Snapshot>> + '_> {
        let mut slots = Vec::new();
        for entry in fs::read_dir(&self.path)? {
            if let Some(slot) = entry?.file_name().to_str().and_then(Slot::parse) {
                slots.push(slot);
            }
        }
        // The exclusive sequence, not the wall clock, determines recency.
        slots.sort_unstable_by(|a, b| b.meta.id.cmp(&a.meta.id));
        Ok(slots.into_iter().filter_map(move |slot| {
            match self.read_slot(&slot, Access::Read) {
                Ok((_, bytes, config)) => Some(Ok(Snapshot { slot, config, bytes })),
                Err(e) if matches!(e.kind(), io::ErrorKind::InvalidData | io::ErrorKind::NotFound) => None,
                Err(e) => Some(Err(e)),
            }
        }))
    }

    fn preserve(&self, revision: u64, bytes: &[u8]) -> io::Result<()> {
        let mut existing = Vec::new();
        let mut already_saved = false;
        for snapshot in self.snapshots()? {
            let snapshot = snapshot?;
            if existing.is_empty() {
                already_saved = snapshot.bytes == bytes;
            }
            existing.push(snapshot.slot);
        }

        // An interrupted/failed active-file replacement can already have saved
        // these exact bytes. A retry must not push other good snapshots out.
        if !already_saved {
            let mut last = existing.first().map_or(0, |s| s.sequence);
            let now = crate::shell::now_ms().max(0) as u64;
            loop {
                last = last.checked_add(1).ok_or_else(|| invalid("历史序号已达上限"))?;
                let slot = Slot::new(last, revision, now);
                match crate::storage::write_new(&self.path.join(&slot.meta.id), bytes) {
                    Ok(()) => { existing.insert(0, slot); break; }
                    Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                    Err(e) => return Err(e),
                }
            }
        }

        for old in existing.iter().skip(KEEP) {
            // Re-validate the actual file to remove, not just a name from a scan.
            match self.read_slot(old, Access::Remove) {
                Ok((file, _, _)) => remove_checked(file, &self.path.join(&old.meta.id))?,
                Err(e) if matches!(e.kind(), io::ErrorKind::InvalidData | io::ErrorKind::NotFound) => (),
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }
}

pub(super) fn preserve(dir: &Path, revision: u64, bytes: &[u8]) -> Result<(), String> {
    History::open(dir, true).and_then(|h| h.preserve(revision, bytes))
        .map_err(|e| format!("备份原配置失败：{e}"))
}

impl Store {
    pub fn backups(&self) -> Result<ConfigBackups, String> {
        let inner = self.inner.lock().unwrap();
        let backups = match History::open(self.dir(), false) {
            Ok(history) => history.snapshots().and_then(|s| {
                s.take(KEEP).map(|r| r.map(|s| s.slot.meta)).collect()
            }),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(e) => Err(e),
        }.map_err(|e| format!("无法读取配置历史：{e}"))?;
        Ok(ConfigBackups { revision: inner.config.revision, backups })
    }

    pub fn read_backup(&self, id: &str) -> Result<LauncherConfig, String> {
        let _inner = self.inner.lock().unwrap();
        if Slot::parse(id).is_none() {
            return Err("无法识别配置备份 ID".into());
        }
        let history = History::open(self.dir(), false).map_err(|e| e.to_string())?;
        for result in history.snapshots().map_err(|e| e.to_string())?.take(KEEP) {
            let snapshot = result.map_err(|e| e.to_string())?;
            if snapshot.slot.meta.id == id {
                return Ok(snapshot.config);
            }
        }
        Err("备份不存在、已失效或内容无效".into())
    }

    /// Commits a backup the caller already read and checked (including its
    /// hotkeys) against the revision the user saw. Never re-reads the backup
    /// file here, so what gets committed is exactly what was inspected.
    pub fn restore(
        &self,
        candidate: LauncherConfig,
        expected_revision: u64,
    ) -> Result<LauncherConfig, String> {
        let mut inner = self.inner.lock().unwrap();
        if expected_revision != inner.config.revision {
            return Err("配置已更新，本次恢复未执行。请重新读取备份后再试。".into());
        }
        validate(&candidate)?;
        self.commit_locked(&mut inner, candidate)
    }
}

#[derive(Clone, Copy)]
enum Access { Directory, Read, Remove }

fn check_kind(meta: &Metadata, directory: bool) -> io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 { // FILE_ATTRIBUTE_REPARSE_POINT
            return Err(invalid("不接受重解析点"));
        }
    }
    if !(if directory { meta.is_dir() } else { meta.is_file() }) {
        return Err(invalid("配置路径不是预期的普通文件或目录"));
    }
    Ok(())
}

fn checked_open(path: &Path, access: Access) -> io::Result<File> {
    let directory = matches!(access, Access::Directory);
    let before = fs::symlink_metadata(path)?;
    check_kind(&before, directory)?;
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Open the reparse point itself; never follow it between stat and open.
        // Deny write/delete sharing on the handle whose bytes we validate.
        options.custom_flags(0x00200000 | if directory { 0x02000000 } else { 0 })
            .share_mode(1); // FILE_SHARE_READ
        if matches!(access, Access::Remove) {
            options.access_mode(0x80000000 | 0x10000); // GENERIC_READ | DELETE
        }
    }
    let file = options.open(path)?;
    let actual = file.metadata()?;
    check_kind(&actual, directory)?;
    #[cfg(windows)]
    if !directory && win::link_count(&file)? != 1 {
        return Err(invalid("不接受硬链接"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if before.dev() != actual.dev() || before.ino() != actual.ino()
            || (!directory && actual.nlink() != 1) {
            return Err(invalid("不接受链接或已被替换的文件"));
        }
    }
    Ok(file)
}

pub(super) fn read_plain(path: &Path) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    checked_open(path, Access::Read)?.read_to_end(&mut bytes)?;
    Ok(bytes)
}

#[cfg(windows)]
fn remove_checked(file: File, _: &Path) -> io::Result<()> {
    win::delete_on_close(&file)
}

#[cfg(not(windows))]
fn remove_checked(_file: File, path: &Path) -> io::Result<()> {
    fs::remove_file(path)
}

// Rust 1.77 does not expose stable Windows link counts or handle-based unlink.
#[cfg(windows)]
mod win {
    use std::{ffi::c_void, fs::File, io, mem, os::windows::io::AsRawHandle};

    #[repr(C)]
    #[derive(Default)]
    struct StandardInfo {
        allocation_size: i64,
        end_of_file: i64,
        number_of_links: u32,
        delete_pending: u8,
        directory: u8,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetFileInformationByHandleEx(h: *mut c_void, class: i32, data: *mut c_void, size: u32) -> i32;
        fn SetFileInformationByHandle(h: *mut c_void, class: i32, data: *const c_void, size: u32) -> i32;
    }

    pub(super) fn link_count(file: &File) -> io::Result<u32> {
        let mut info = StandardInfo::default();
        // SAFETY: FileStandardInfo (1), correctly sized writable FILE_STANDARD_INFO, live handle.
        let ok = unsafe { GetFileInformationByHandleEx(file.as_raw_handle(), 1,
            (&mut info as *mut StandardInfo).cast(), mem::size_of_val(&info) as u32) };
        if ok == 0 { Err(io::Error::last_os_error()) } else { Ok(info.number_of_links) }
    }

    pub(super) fn delete_on_close(file: &File) -> io::Result<()> {
        let delete = 1u8;
        // SAFETY: FileDispositionInfo (4) takes a FILE_DISPOSITION_INFO (one BOOLEAN).
        // The validated regular file is still open with DELETE access, denying replacement.
        let ok = unsafe { SetFileInformationByHandle(file.as_raw_handle(), 4,
            (&delete as *const u8).cast(), mem::size_of_val(&delete) as u32) };
        if ok == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
    }
}
