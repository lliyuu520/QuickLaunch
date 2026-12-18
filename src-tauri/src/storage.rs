use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

static NEXT_FILE: AtomicU64 = AtomicU64::new(0);

fn create_new(path: &Path) -> io::Result<File> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    OpenOptions::new().create_new(true).write(true).open(path)
}

fn flush(mut file: File, bytes: &[u8]) -> io::Result<()> {
    file.write_all(bytes)?;
    file.sync_all()
}

/// Publish only to a previously unused name; never truncate an export or backup.
pub fn write_new(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let file = create_new(path)?;
    flush(file, bytes).inspect_err(|_| { let _ = fs::remove_file(path); })
}

/// The staging file belongs only to this call, including during retries.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let (tmp, file) = loop {
        let sequence = NEXT_FILE.fetch_add(1, Ordering::Relaxed);
        let tmp = path.with_file_name(format!(".quicklaunch-{}-{sequence}.tmp", std::process::id()));
        match create_new(&tmp) {
            Ok(file) => break (tmp, file),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    };
    let result = flush(file, bytes).and_then(|()| {
        for attempt in 0..5 {
            match fs::rename(&tmp, path) {
                Err(e) if attempt < 4 && matches!(e.raw_os_error(), Some(5 | 32 | 33)) => {
                    std::thread::sleep(Duration::from_millis(40));
                }
                result => return result,
            }
        }
        unreachable!()
    });
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

/// Keep the original bytes intact before an explicit replacement of a broken file.
pub fn preserve_broken(path: &Path, bytes: &[u8]) -> io::Result<PathBuf> {
    let stamp = crate::shell::now_ms();
    loop {
        let sequence = NEXT_FILE.fetch_add(1, Ordering::Relaxed);
        let backup = path.with_extension(format!("broken-{stamp}-{sequence}.json"));
        match write_new(&backup, bytes) {
            Ok(()) => return Ok(backup),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
}
