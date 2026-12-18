//! Everything bridge: an optional full-disk file search through the
//! `es.exe` command-line tool that ships with Everything (voidtools).
//!
//! Nothing here is required for the launcher to work: when `es.exe` cannot be
//! found or fails, callers get an error and the frontend simply hides the
//! feature. Queries are passed as an argument list (never through a shell).

use std::io::{self, Read};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use serde::Serialize;
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

/// How many hits a single query returns.
pub const MAX_HITS: usize = 8;
/// How long `es.exe` gets before the query is abandoned.
const TIMEOUT: Duration = Duration::from_secs(1);
/// Path fragments filtered out of results by default: build output, caches
/// and package trees that would drown real matches (case-insensitive).
pub const DEFAULT_EXEMPT: &[&str] = &[
    "\\node_modules\\",
    "\\target\\",
    "\\.git\\",
    "\\dist\\",
    "\\.gradle\\",
    "\\classes\\",
    ".class",
    "\\.obj\\",
    "\\bin\\",
    "\\obj\\",
];
/// How many raw hits to ask Everything for so filtering still leaves MAX_HITS.
const FETCH: usize = MAX_HITS * 8;
/// Room for all FETCH long Windows paths, even as six-byte JSON escapes.
const MAX_OUTPUT_BYTES: usize = 16 * 1024 * 1024;

/// One file result. Everything reports full paths; the UI shows the file name
/// with the path below it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileHit {
    pub path: String,
    pub name: String,
    /// Bytes, 0 when Everything did not report a size.
    pub size: u64,
    /// Unix milliseconds, 0 when unknown.
    pub modified: i64,
}

/// Where `es.exe` was found on this machine, if anywhere. Resolved once: the
/// tool is not going to appear in the middle of a session.
pub fn es_exe() -> Option<&'static PathBuf> {
    static FOUND: OnceLock<Option<PathBuf>> = OnceLock::new();
    FOUND.get_or_init(find_es_exe).as_ref()
}

fn find_es_exe() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    for var in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
        if let Some(base) = std::env::var_os(var) {
            let base = PathBuf::from(base);
            candidates.push(base.join("Everything").join("es.exe"));
            if var == "LOCALAPPDATA" {
                candidates.push(base.join("Programs").join("Everything").join("es.exe"));
            }
        }
    }
    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            candidates.push(dir.join("es.exe"));
        }
    }
    candidates.into_iter().find(|path| path.is_file())
}

/// Whether the Everything bridge is usable right now.
pub fn available() -> bool {
    es_exe().is_some()
}

/// Runs `es.exe` for `query` and parses its `-json` output. `Ok` is empty
/// when Everything matched nothing; `Err` when `es.exe` is missing, failed,
/// timed out or produced unparseable output. Hits whose path contains any
/// `exempt` fragment (case-insensitive) are dropped before the top MAX_HITS
/// are returned.
pub fn search(query: &str, exempt: &[String]) -> Result<Vec<FileHit>, String> {
    let exe = es_exe().ok_or("未找到 Everything 的 es.exe")?;
    let query = query.trim();
    if query.is_empty() {
        return Ok(Vec::new());
    }

    // ES 1.1 has no `-utf8` flag (it writes UTF-8 JSON already; `-utf8-bom`
    // only applies to exports) and no `--` terminator: a query that starts
    // with a dash would be read as a switch, so it is rejected instead.
    if query.starts_with('-') {
        return Err("搜索词不能以 - 开头".into());
    }
    // `-size` and `-date-modified` add the optional columns to the JSON.
    let mut command = Command::new(exe);
    command
        .args(["-json", "-size", "-date-modified", "-n", &FETCH.to_string()])
        .arg(query);
    parse_json_with_exempt(&run_es(&mut command)?, exempt)
}

fn run_es(command: &mut Command) -> Result<Vec<u8>, String> {
    let deadline = Instant::now() + TIMEOUT;
    let mut child = command
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("无法启动 es.exe：{e}"))?;

    let result = collect_stdout(&mut child, deadline);
    if let Err(reason) = &result {
        if let Err(e) = child.kill() {
            // The child may already have exited. Don't block on a failed kill.
            if !matches!(child.try_wait(), Ok(Some(_))) {
                return Err(format!("{reason}；无法终止 es.exe：{e}"));
            }
        }
        child.wait().map_err(|e| format!("{reason}；无法回收 es.exe：{e}"))?;
    }
    result
}

fn collect_stdout(child: &mut Child, deadline: Instant) -> Result<Vec<u8>, String> {
    let mut stdout = child.stdout.take().ok_or("缺少 es.exe 标准输出")?;
    let mut output = Vec::new();
    let mut chunk = [0; 32 * 1024];
    loop {
        if Instant::now() >= deadline {
            return Err("Everything 查询超时".into());
        }
        let status = child.try_wait().map_err(|e| format!("Everything 查询失败：{e}"))?;
        if status.is_some_and(|s| !s.success()) {
            return Err("es.exe 返回非零状态".into());
        }

        match try_read_stdout(&mut stdout, &mut chunk).map_err(|e| format!("读取 es.exe 输出失败：{e}"))? {
            Some(0) if status.is_some() => return Ok(output),
            Some(0) | None => {
                let left = deadline.saturating_duration_since(Instant::now());
                std::thread::sleep(left.min(Duration::from_millis(10)));
            }
            Some(n) => {
                if n > MAX_OUTPUT_BYTES - output.len() {
                    return Err("es.exe 输出过大".into());
                }
                output.extend_from_slice(&chunk[..n]);
            }
        }
    }
}

/// None = no data yet; Some(0) = EOF. Never block waiting for a writer:
/// even after the direct child exits another process could hold stdout open.
fn try_read_stdout(stdout: &mut ChildStdout, chunk: &mut [u8]) -> io::Result<Option<usize>> {
    use std::ffi::c_void;
    use std::os::windows::io::AsRawHandle;
    use std::ptr::null_mut;

    #[link(name = "kernel32")]
    extern "system" {
        fn PeekNamedPipe(
            pipe: *mut c_void,
            buffer: *mut c_void,
            size: u32,
            read: *mut u32,
            available: *mut u32,
            remaining: *mut u32,
        ) -> i32;
    }

    let mut available = 0;
    // SAFETY: stdout owns the live pipe; only the available-byte count is
    // requested, and its pointer remains valid for the call.
    let ok = unsafe {
        PeekNamedPipe(stdout.as_raw_handle(), null_mut(), 0, null_mut(), &mut available, null_mut())
    };
    if ok == 0 {
        let err = io::Error::last_os_error();
        return if err.kind() == io::ErrorKind::BrokenPipe { Ok(Some(0)) } else { Err(err) };
    }
    if available == 0 {
        return Ok(None);
    }

    // This is the sole reader: the bytes we just observed cannot disappear.
    let len = chunk.len().min(available as usize);
    stdout.read(&mut chunk[..len]).map(Some)
}

/// True when `path` contains any exempt fragment (case-insensitive).
pub fn is_exempt(path: &str, exempt: &[String]) -> bool {
    let lower = path.to_ascii_lowercase();
    exempt.iter().any(|fragment| {
        let fragment = fragment.trim().to_ascii_lowercase();
        !fragment.is_empty() && lower.contains(&fragment)
    })
}

/// ES 1.1 `-json` output: an array of objects with a full `filename` and
/// optional `size` / `date_modified` (Windows FILETIME, 100ns since 1601).
/// `date_modified` is converted to Unix milliseconds; 0 when absent.
pub fn parse_json(bytes: &[u8]) -> Result<Vec<FileHit>, String> {
    parse_json_with_exempt(bytes, &[])
}

/// Returns the first MAX_HITS non-exempt paths in Everything's output order.
pub fn parse_json_with_exempt(bytes: &[u8], exempt: &[String]) -> Result<Vec<FileHit>, String> {
    let text = String::from_utf8_lossy(bytes);
    let text = text.trim().trim_start_matches('\u{feff}');
    if text.is_empty() {
        return Ok(Vec::new());
    }
    let value: serde_json::Value = serde_json::from_str(text).map_err(|e| format!("解析结果失败：{e}"))?;
    let items = value.as_array().ok_or("解析结果失败：不是数组")?;
    let mut hits = Vec::with_capacity(items.len());
    for item in items {
        let path = item
            .get("filename")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        if path.is_empty() || is_exempt(&path, exempt) {
            continue;
        }
        let name = path
            .rsplit(['\\', '/'])
            .next()
            .unwrap_or(&path)
            .to_string();
        let size = item.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
        let modified = item
            .get("date_modified")
            .and_then(|v| v.as_i64())
            .map(filetim_to_unix_ms)
            .unwrap_or(0);
        hits.push(FileHit { path, name, size, modified });
        if hits.len() >= MAX_HITS {
            break;
        }
    }
    Ok(hits)
}

/// Windows FILETIME (100ns ticks since 1601-01-01) to Unix milliseconds.
fn filetim_to_unix_ms(ticks: i64) -> i64 {
    // 11644473600 seconds between 1601-01-01 and 1970-01-01.
    const EPOCH_DIFF_SECONDS: i64 = 11_644_473_600;
    ticks / 10_000 - EPOCH_DIFF_SECONDS * 1000
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE_MODE: &str = "QUICKLAUNCH_TEST_EVERYTHING_OUTPUT";
    const LARGE_OUTPUT: usize = 256 * 1024;

    fn fixture(mode: &str) -> Command {
        let mut cmd = Command::new(std::env::current_exe().unwrap());
        cmd.args(["--ignored", "--exact", "everything::tests::output_fixture", "--nocapture"])
            .creation_flags(CREATE_NO_WINDOW)
            .env(FIXTURE_MODE, mode);
        cmd
    }

    #[test]
    #[ignore = "only run as an isolated stdout fixture"]
    fn output_fixture() {
        use std::io::Write;
        match std::env::var(FIXTURE_MODE).as_deref() {
            Ok("large") => std::io::stdout().lock().write_all(&vec![b'~'; LARGE_OUTPUT]).unwrap(),
            Ok("oversize") => {
                let _ = std::io::stdout().lock().write_all(&vec![b'~'; MAX_OUTPUT_BYTES + 1]);
            }
            Ok("fail") => std::process::exit(2),
            Ok("sleep") => std::thread::sleep(Duration::from_secs(5)),
            Ok("leave_writer") => {
                // Deliberately exit before the inherited stdout writer.
                drop(fixture("hold_writer").spawn().unwrap());
            }
            Ok("hold_writer") => {
                // Stop on a closed reader; even a broken collector can't hang the test.
                for _ in 0..50 {
                    if std::io::stdout().lock().write_all(b".\n").is_err() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
            _ => {}
        }
    }

    #[test]
    fn returns_all_output_larger_than_a_pipe() {
        let output = run_es(&mut fixture("large")).unwrap();
        assert_eq!(output.iter().filter(|&&b| b == b'~').count(), LARGE_OUTPUT);
    }

    #[test]
    fn rejects_oversize_output_instead_of_truncating_it() {
        assert_eq!(run_es(&mut fixture("oversize")).err().as_deref(), Some("es.exe 输出过大"));
    }

    #[test]
    fn reports_nonzero_exit() {
        assert_eq!(run_es(&mut fixture("fail")).err().as_deref(), Some("es.exe 返回非零状态"));
    }

    #[test]
    fn times_out_if_the_process_or_its_stdout_is_still_open() {
        for mode in ["sleep", "leave_writer"] {
            let start = std::time::Instant::now();
            assert_eq!(run_es(&mut fixture(mode)).err().as_deref(), Some("Everything 查询超时"), "{mode}");
            // Allow scheduler slack, but don't wait the fixture's full five seconds.
            assert!(start.elapsed() < Duration::from_secs(4), "{mode} outlived its deadline");
        }
    }

    // Real ES 1.1 output shape: a full `filename` plus optional `size` and
    // FILETIME `date_modified` (100ns ticks since 1601).
    const SAMPLE: &str = r#"[
  {"filename":"C:\\Users\\me\\Docs\\report.docx","size":12345,"date_modified":134136107220000000},
  {"filename":"D:\\photos"}
]"#;

    #[test]
    fn parses_paths_and_optional_fields() {
        let hits = parse_json(SAMPLE.as_bytes()).unwrap();
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].path, "C:\\Users\\me\\Docs\\report.docx");
        assert_eq!(hits[0].name, "report.docx");
        assert_eq!(hits[0].size, 12345);
        // FILETIME 134136107220000000 ticks -> 2026-01-22 15:... UTC (positive,
        // in milliseconds, not the raw 100ns value).
        assert!(hits[0].modified > 1_700_000_000_000, "modified={}", hits[0].modified);
        // Missing size/date default to 0.
        assert_eq!(hits[1].name, "photos");
        assert_eq!(hits[1].size, 0);
        assert_eq!(hits[1].modified, 0);
    }

    #[test]
    fn filetim_to_unix_ms_matches_epoch() {
        // 1970-01-01 00:00:00 UTC is 11644473600 * 10_000_000 FILETIME ticks.
        assert_eq!(filetim_to_unix_ms(11_644_473_600 * 10_000_000), 0);
        assert_eq!(filetim_to_unix_ms(11_644_473_601 * 10_000_000), 1000);
    }

    #[test]
    fn empty_and_bom_output_are_empty_lists() {
        assert!(parse_json(b"").unwrap().is_empty());
        assert!(parse_json(b"\xef\xbb\xbf").unwrap().is_empty());
        assert!(parse_json(b"[]").unwrap().is_empty());
    }

    #[test]
    fn rejects_non_array_and_malformed_json() {
        assert!(parse_json(b"{}").is_err());
        assert!(parse_json(b"not json").is_err());
    }

    #[test]
    fn caps_hits_at_max() {
        let many: Vec<String> = (0..20)
            .map(|i| format!(r#"{{"filename":"C:\\x\\f{i}.txt"}}"#))
            .collect();
        let json = format!("[{}]", many.join(","));
        assert_eq!(parse_json(json.as_bytes()).unwrap().len(), MAX_HITS);
    }

    #[test]
    fn returns_first_eight_allowed_hits_when_first_eight_are_exempt() {
        let items: Vec<_> = (0..17)
            .map(|i| {
                let dir = if i < 8 { "Cache" } else { "Docs" };
                serde_json::json!({ "filename": format!(r"C:\{dir}\f{i}.txt") })
            })
            .collect();
        let output = serde_json::to_vec(&items).unwrap();
        let hits = parse_json_with_exempt(&output, &[r"\cache\".into()]).unwrap();
        let names: Vec<_> = hits.iter().map(|hit| hit.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "f8.txt", "f9.txt", "f10.txt", "f11.txt", "f12.txt", "f13.txt", "f14.txt", "f15.txt"
            ]
        );
    }

    #[test]
    fn drops_exempt_paths_case_insensitively() {
        let exempt: Vec<String> = DEFAULT_EXEMPT.iter().map(|s| s.to_string()).collect();
        assert!(is_exempt(r"C:\app\node_modules\pkg\index.js", &exempt));
        assert!(is_exempt(r"C:\proj\target\debug\app.exe", &exempt));
        assert!(is_exempt(r"C:\proj\Foo.class", &exempt));
        assert!(is_exempt(r"C:\proj\.GIT\HEAD", &exempt));
        assert!(!is_exempt(r"C:\Users\me\Documents\target.md", &exempt));
        assert!(!is_exempt(r"C:\Users\me\Documents\report.docx", &exempt));
        // An empty fragment never matches.
        assert!(!is_exempt(r"C:\x\y.txt", &[String::new()]));
        assert!(!is_exempt(r"C:\x\y.txt", &[]));
    }
}
