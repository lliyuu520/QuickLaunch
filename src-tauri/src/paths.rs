use std::{fs, io::{self, Write}, path::{Path, PathBuf}};

/// QuickLaunch-owned directories and the diagnostic log for this instance.
#[derive(Debug, Clone)]
pub struct AppPaths {
    pub config: PathBuf,
    pub data: PathBuf,
    pub icons: PathBuf,
    pub log: PathBuf,
    pub portable: Option<PathBuf>,
    settings_in_config: bool,
}

impl AppPaths {
    pub fn installed(config: PathBuf, local_data: Option<PathBuf>, cache: Option<PathBuf>) -> Self {
        Self {
            settings_in_config: local_data.is_none(),
            data: local_data.unwrap_or_else(|| config.join("data")),
            icons: cache.unwrap_or_else(|| config.join("cache")).join("icons"),
            log: config.join("launcher.log"),
            config,
            portable: None,
        }
    }

    /// Installed sidecar settings and discovery historically fell back to config,
    /// unlike clipboard/notes (config/data). Portable mode always uses data.
    pub fn settings_and_scan_dir(&self) -> &Path {
        if self.settings_in_config { &self.config } else { &self.data }
    }

    pub fn for_portable_exe(exe: &Path) -> io::Result<Self> {
        let root = exe.parent().filter(|dir| dir.is_absolute()).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "无法确定便携程序所在目录")
        })?;
        let metadata = fs::metadata(exe).map_err(|e| {
            io::Error::new(e.kind(), format!("无法访问便携程序 {}：{e}", exe.display()))
        })?;
        if !metadata.is_file() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput,
                format!("便携程序路径不是文件：{}", exe.display())));
        }
        probe_writable(root)?;
        let data = root.join("data");
        // Do not recreate a missing portable root.
        if let Err(e) = fs::create_dir(&data) {
            if e.kind() != io::ErrorKind::AlreadyExists || !data.is_dir() {
                return Err(cannot_write(&data, e));
            }
        }
        probe_writable(&data)?;
        Ok(Self {
            config: root.to_owned(),
            data,
            icons: root.join("cache").join("icons"),
            log: root.join("launcher.log"),
            portable: Some(root.to_owned()),
            settings_in_config: false,
        })
    }
}

fn cannot_write(dir: &Path, e: io::Error) -> io::Error {
    io::Error::new(e.kind(), format!("无法写入便携目录 {}：{e}", dir.display()))
}

fn probe_writable(dir: &Path) -> io::Result<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_DELETE_ON_CLOSE: u32 = 0x0400_0000;
        // Delete this handle's file, never a path someone could have replaced.
        options.share_mode(0).custom_flags(FILE_FLAG_DELETE_ON_CLOSE);
    }

    let mut sequence = 0u64;
    loop {
        let path = dir.join(format!(".quicklaunch-probe-{}-{sequence}.tmp", std::process::id()));
        match options.open(&path) {
            Ok(mut file) => {
                #[cfg(not(windows))]
                fs::remove_file(&path).map_err(|e| cannot_write(dir, e))?;
                return file.write_all(b"x").and_then(|()| file.sync_all())
                    .map_err(|e| cannot_write(dir, e));
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => sequence += 1,
            Err(e) => return Err(cannot_write(dir, e)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::AppPaths;
    use std::{fs, io, path::PathBuf};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            for n in 0u64.. {
                let dir = std::env::temp_dir().join(format!("quicklaunch-paths-test-{}-{n}", std::process::id()));
                match fs::create_dir(&dir) {
                    Ok(()) => return Self(dir),
                    Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                    Err(e) => panic!("create test directory: {e}"),
                }
            }
            unreachable!()
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).expect("remove owned test directory");
        }
    }

    #[test]
    fn installed_keeps_runtime_directories_and_their_distinct_fallbacks() {
        let tmp = TempDir::new();
        let config = tmp.0.join("roaming");
        let data = tmp.0.join("local-data");
        let cache = tmp.0.join("local-cache");
        let paths = AppPaths::installed(config.clone(), Some(data.clone()), Some(cache.clone()));
        assert_eq!(paths.config, config);
        assert_eq!(paths.data, data);
        assert_eq!(paths.settings_and_scan_dir(), data);
        assert_eq!(paths.icons, cache.join("icons"));
        assert_eq!(paths.log, config.join("launcher.log"));
        assert_eq!(paths.portable, None);

        let fallback = AppPaths::installed(config.clone(), None, None);
        assert_eq!(fallback.data, config.join("data"));
        assert_eq!(fallback.settings_and_scan_dir(), config);
        assert_eq!(fallback.icons, config.join("cache/icons"));
        assert_eq!(fallback.log, config.join("launcher.log"));
    }

    #[test]
    fn missing_executable_never_recreates_a_root_or_selects_an_installed_path() {
        let tmp = TempDir::new();
        let missing = tmp.0.join("removed").join("quicklaunch.exe");
        assert!(AppPaths::for_portable_exe(&missing).is_err());
        assert!(!tmp.0.join("removed").exists());
        let exe = tmp.0.join("vanished.exe");
        let err = AppPaths::for_portable_exe(&exe).expect_err("missing executable");
        assert!(err.to_string().contains(&exe.display().to_string()), "{err}");
        assert!(!tmp.0.join("data").exists());
        assert!(AppPaths::for_portable_exe(std::path::Path::new("")).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn portable_requires_file_write_access_to_both_existing_directories() {
        use std::process::Command;

        let tmp = TempDir::new();
        let exe = tmp.0.join("quicklaunch.exe");
        let data = tmp.0.join("data");
        fs::write(&exe, b"test").unwrap();
        fs::create_dir(&data).unwrap();
        let icacls = PathBuf::from(std::env::var_os("SystemRoot").unwrap())
            .join("System32/icacls.exe");
        for dir in [&tmp.0, &data] {
            // This non-inherited ACE only denies adding files to this fixture.
            // The well-known Everyone SID needs no account lookup or changes.
            let acl = |args: &[&str]| {
                let out = Command::new(&icacls).arg(dir).args(args).output().unwrap();
                assert!(out.status.success(), "icacls: {out:?}");
            };
            acl(&["/deny", "*S-1-1-0:(WD)"]);
            let control = fs::OpenOptions::new().write(true).create_new(true)
                .open(dir.join("control.tmp")).map(drop);
            let result = AppPaths::for_portable_exe(&exe);
            acl(&["/remove:d", "*S-1-1-0"]);
            assert_eq!(control.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
            let err = result.expect_err("an existing directory need not be writable");
            assert!(err.to_string().contains(&dir.display().to_string()), "{err}");
        }
        assert_eq!(fs::read_dir(&tmp.0).unwrap().count(), 2);
        assert_eq!(fs::read_dir(&data).unwrap().count(), 0);
    }

    #[test]
    fn portable_keeps_the_published_layout_and_existing_files() {
        let tmp = TempDir::new();
        let exe = tmp.0.join("quicklaunch.exe");
        fs::write(&exe, b"test").unwrap();
        fs::write(tmp.0.join("launcher.json"), b"existing config").unwrap();
        fs::write(tmp.0.join("launcher.log"), b"existing log").unwrap();

        let paths = AppPaths::for_portable_exe(&exe).unwrap();
        assert_eq!(paths.config, tmp.0);
        assert_eq!(paths.data, tmp.0.join("data"));
        assert!(paths.data.is_dir());
        assert_eq!(paths.settings_and_scan_dir(), tmp.0.join("data"));
        assert_eq!(paths.icons, tmp.0.join("cache/icons"));
        assert_eq!(paths.log, tmp.0.join("launcher.log"));
        assert_eq!(paths.portable.as_ref(), Some(&tmp.0));
        assert_eq!(fs::read(paths.config.join("launcher.json")).unwrap(), b"existing config");
        assert_eq!(fs::read(paths.log).unwrap(), b"existing log");
    }
}
