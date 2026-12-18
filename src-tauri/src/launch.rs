//! Launching targets and icon cache.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::UNIX_EPOCH;

use tauri::AppHandle;
use tauri_plugin_opener::OpenerExt;

use crate::commands::{store_settings, FolderOpener};
use crate::config::{EntryKind, LauncherEntry};
use crate::win;

const ICON_MAX_EDGE: u32 = 96;

/// Where the Arke file manager may be installed; the first one that exists is
/// used. A per-machine install is the common case, the per-user one is what
/// another installer layout would use.
const ARKE_CANDIDATES: [&str; 2] = [
    r"C:\Program Files\Arke\arke.exe",
    r"C:\Program Files (x86)\Arke\arke.exe",
];

fn arke_exe() -> Option<PathBuf> {
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let user = PathBuf::from(local)
            .join("Programs")
            .join("Arke")
            .join("arke.exe");
        if user.exists() {
            return Some(user);
        }
    }
    ARKE_CANDIDATES
        .iter()
        .map(PathBuf::from)
        .find(|path| path.exists())
}

pub fn launch(app: &AppHandle, entry: &LauncherEntry) -> Result<(), String> {
    match entry.kind {
        EntryKind::Url => app
            .opener()
            .open_url(entry.target.clone(), None::<&str>)
            .map_err(|e| format!("无法打开网址：{e}")),
        EntryKind::Folder | EntryKind::File => open_path(app, entry),
        EntryKind::Program => launch_program(entry),
    }
}

/// Folders and files go to the system association unless settings say
/// otherwise; with Arke, a file opens in its folder with the file selected.
pub fn open_path(app: &AppHandle, entry: &LauncherEntry) -> Result<(), String> {
    let path = Path::new(&entry.target);
    if !path.exists() {
        return Err(format!("目标不存在：{}", entry.target));
    }
    match store_settings(app).folder_opener {
        FolderOpener::Arke => arke_open(path),
        _ => app
            .opener()            .open_path(entry.target.clone(), None::<&str>)
            .map_err(|e| format!("无法打开：{e}")),
    }
}

fn arke_open(path: &Path) -> Result<(), String> {
    let arke = arke_exe().ok_or("没有找到 Arke（C:\\Program Files\\Arke\\arke.exe）")?;
    let mut cmd = Command::new(&arke);
    // A file path opens its folder with the file selected.
    cmd.arg(path);
    cmd.spawn()
        .map(|_| ())
        .map_err(|e| format!("无法用 Arke 打开：{e}"))
}

pub fn arke_installed() -> bool {
    arke_exe().is_some()
}

/// Secondary actions the UI offers for an entry (Ctrl+K / context menu).
/// Unknown ids are rejected so the frontend can never reach an arbitrary verb.
pub fn run_action(entry: &LauncherEntry, action: &str) -> Result<(), String> {
    match action {
        "reveal" => reveal(entry),
        "run-as-admin" => run_as_admin(entry),
        other => Err(format!("未知的操作：{other}")),
    }
}

/// "打开所在位置" on a clipboard row that holds a file list: Explorer is
/// started once per entry, selecting it.
pub fn reveal_files(paths: &[String]) -> Result<(), String> {
    let Some(first) = paths.iter().find(|path| Path::new(path).exists()) else {
        return Err("这些文件都已不存在".into());
    };
    win::reveal_in_explorer(first)
}

/// Secondary actions on clipboard text that are not file paths: `action` is
/// "open-url" or "reveal" and `target` is the text the backend itself matched.
pub fn run_clip_action(app: &AppHandle, action: &str, target: &str) -> Result<(), String> {
    match action {
        "open-url" => tauri_plugin_opener::open_url(target, None::<&str>)
            .map_err(|e| format!("无法打开网址：{e}")),
        "reveal" => {
            let path = Path::new(target);
            if !path.exists() {
                return Err(format!("路径不存在：{target}"));
            }
            if path.is_dir() {
                match store_settings(app).folder_opener {
                    FolderOpener::Arke => arke_open(path),
                    FolderOpener::System => tauri_plugin_opener::open_path(target, None::<&str>)
                        .map_err(|e| format!("无法打开：{e}")),
                }
            } else {
                win::reveal_in_explorer(target)
            }
        }
        other => Err(format!("未知的操作：{other}")),
    }
}

fn reveal(entry: &LauncherEntry) -> Result<(), String> {
    if !Path::new(&entry.target).exists() {
        return Err("目标不存在，无法打开所在位置".into());
    }
    win::reveal_in_explorer(&entry.target)
}

fn run_as_admin(entry: &LauncherEntry) -> Result<(), String> {
    match entry.kind {
        EntryKind::Url => Err("网址不能用管理员身份打开".into()),
        EntryKind::Folder => Err("文件夹不能用管理员身份打开".into()),
        EntryKind::Program | EntryKind::File => {
            if !Path::new(&entry.target).exists() {
                return Err(format!("目标不存在：{}", entry.target));
            }
            win::shell_execute_admin(&entry.target, entry.arguments.as_deref())
        }
    }
}

fn launch_program(entry: &LauncherEntry) -> Result<(), String> {
    let target = Path::new(&entry.target);
    if !target.exists() {
        // Store targets are AppUserModelIDs, not paths to local files.
        if is_app_user_model_id(&entry.target) {
            return activate_store_app(&entry.target);
        }
        return Err(format!("目标不存在：{}", entry.target));
    }
    let is_lnk = target
        .extension()
        .map(|e| e.eq_ignore_ascii_case("lnk"))
        .unwrap_or(false);
    if is_lnk {
        // Shortcuts carry their own arguments and working directory.
        let mut cmd = Command::new("cmd");
        cmd.args(["/c", "start", ""]).arg(target);
        return spawn(cmd, target.parent());
    }

    let mut cmd = Command::new(target);
    if let Some(args) = &entry.arguments {
        cmd.args(args.iter().filter(|a| !a.is_empty()));
    }
    let workdir = entry
        .working_directory
        .as_deref()
        .filter(|w| !w.trim().is_empty())
        .map(PathBuf::from)
        .or_else(|| target.parent().map(Path::to_path_buf));
    match spawn(cmd, workdir.as_deref()) {
        // The program's manifest asks for admin rights, so a plain CreateProcess
        // is refused with ERROR_ELEVATION_REQUIRED (740). Retry through the
        // `runas` verb so Windows shows the UAC prompt instead of failing.
        Err(e) if e.contains("740") => {
            win::shell_execute_admin(&entry.target, entry.arguments.as_deref())
        }
        other => other,
    }
}

fn is_app_user_model_id(target: &str) -> bool {
    let is_id_part = |part: &str| {
        !part.is_empty()
            && part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    };
    target
        .split_once('!')
        .is_some_and(|(package, app)| is_id_part(package) && is_id_part(app))
}

fn activate_store_app(id: &str) -> Result<(), String> {
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::System::Com::{CoAllowSetForegroundWindow, CoCreateInstance, CLSCTX_LOCAL_SERVER};
    use windows::Win32::UI::Shell::{ApplicationActivationManager, IApplicationActivationManager, AO_NONE};

    let _com = win::ComApartment::init();
    let id = HSTRING::from(id);
    // The initialized apartment and the ID both outlive these COM calls.
    unsafe {
        let manager: IApplicationActivationManager =
            CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_LOCAL_SERVER)
                .map_err(|e| format!("无法连接 Windows 应用启动服务：{e}"))?;
        let _ = CoAllowSetForegroundWindow(&manager, None);
        manager
            .ActivateApplication(&id, PCWSTR::null(), AO_NONE)
            .map(|_| ())
            .map_err(|e| format!("无法启动 Store 应用 {id}：{e}"))
    }
}

fn spawn(mut cmd: Command, workdir: Option<&Path>) -> Result<(), String> {
    if let Some(dir) = workdir {
        if dir.is_dir() {
            cmd.current_dir(dir);
        }
    }
    cmd.spawn()
        .map(|_| ())
        .map_err(|e| format!("启动失败：{e}"))
}

// ---------------------------------------------------------------------------
// Icons
// ---------------------------------------------------------------------------

pub struct IconCache {
    dir: PathBuf,
    memory: Arc<Mutex<HashMap<String, Option<String>>>>,
}

impl Clone for IconCache {
    /// Shares the memory cache; the clone can move into a blocking task.
    fn clone(&self) -> Self {
        Self {
            dir: self.dir.clone(),
            memory: Arc::clone(&self.memory),
        }
    }
}

impl IconCache {
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            memory: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Returns the icon as a data URL, or `None` when nothing could be extracted.
    pub fn clone_ref(&self) -> Self {
        self.clone()
    }

    pub fn get(&self, entry: &LauncherEntry) -> Option<String> {
        let key = cache_key(entry);
        if let Some(cached) = self.memory.lock().unwrap().get(&key) {
            return cached.clone();
        }
        let value = self.load_or_extract(entry, &key);
        self.memory
            .lock()
            .unwrap()
            .insert(key, value.clone());
        value
    }

    fn load_or_extract(&self, entry: &LauncherEntry, key: &str) -> Option<String> {
        let file = self.dir.join(format!("{key}.png"));
        let source = if entry.kind == EntryKind::Url {
            None
        } else {
            Some(Path::new(&entry.target))
        };
        let source_mtime = source.and_then(modified);

        if let (Some(mtime), Ok(meta)) = (source_mtime, fs::metadata(&file)) {
            let cached_mtime = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok());
            if cached_mtime.map(|t| t.as_millis()) >= Some(mtime) {
                if let Ok(bytes) = fs::read(&file) {
                    return Some(data_url(&bytes));
                }
            }
        }

        let image = match source {
            // Shortcuts resolve to the target's icon through the shell; the raw
            // file path would only yield the generic .lnk icon.
            Some(path) if path.exists() => win::shell_icon(path).or_else(|| win::extract_icon(path)),
            // URLs have no file icon; leave it to the type glyph in the UI.
            _ => None,
        }?;
        let (png, _) = resize_square(&image, ICON_MAX_EDGE);
        let _ = fs::create_dir_all(&self.dir);
        let _ = fs::write(&file, &png);
        Some(data_url(&png))
    }
}

pub fn data_url(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(ALPHABET[(n >> 18) as usize & 63] as char);
        out.push(ALPHABET[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { ALPHABET[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { ALPHABET[n as usize & 63] as char } else { '=' });
    }
    format!("data:image/png;base64,{out}")
}

fn modified(path: &Path) -> Option<u128> {
    fs::metadata(path)
        .ok()?
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()
        .map(|d| d.as_millis())
}

fn cache_key(entry: &LauncherEntry) -> String {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (entry.kind as u8).hash(&mut hasher);
    entry.target.to_ascii_lowercase().hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

/// Downscale to at most `max_edge` on the long side and pad to a square PNG.
fn resize_square(image: &win::RgbaImage, max_edge: u32) -> (Vec<u8>, u32) {
    let long = image.width.max(image.height).max(1);
    let scale = (max_edge as f64 / long as f64).min(1.0);
    let w = ((image.width as f64 * scale).round() as u32).max(1);
    let h = ((image.height as f64 * scale).round() as u32).max(1);
    let side = max_edge;

    let mut canvas = vec![0u8; (side * side * 4) as usize];
    let ox = (side - w) / 2;
    let oy = (side - h) / 2;

    for y in 0..h {
        let sy = (y as f64 / scale) as u32;
        for x in 0..w {
            let sx = (x as f64 / scale) as u32;
            let src = ((sy.min(image.height - 1) * image.width + sx.min(image.width - 1)) * 4) as usize;
            let dst = (((y + oy) * side + (x + ox)) * 4) as usize;
            canvas[dst..dst + 4].copy_from_slice(&image.rgba[src..src + 4]);
        }
    }

    let buffer = image::RgbaImage::from_raw(side, side, canvas).expect("canvas size matches");
    let mut out = std::io::Cursor::new(Vec::new());
    let encoded = image::codecs::png::PngEncoder::new(&mut out)
        .write_image(
            buffer.as_raw(),
            side,
            side,
            image::ExtendedColorType::Rgba8,
        )
        .is_ok();
    (if encoded { out.into_inner() } else { Vec::new() }, side)
}

use image::ImageEncoder;

/// The tray/window icon: rounded "Q" drawn procedurally so the app has no
/// binary icon assets to maintain. `accent` follows the system theme so the
/// mark stays legible on both light and dark taskbars.
pub fn app_icon_rgba(size: u32, accent: [u8; 3]) -> (Vec<u8>, u32) {
    let s = size as f64;
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    let ring_outer = s * 0.40;
    let ring_inner = s * 0.27;
    let tail_start = (s * 0.5, s * 0.5);
    let tail_end = (s * 0.82, s * 0.82);
    for y in 0..size {
        for x in 0..size {
            let px = x as f64 + 0.5;
            let py = y as f64 + 0.5;
            let dx = px - s / 2.0;
            let dy = py - s / 2.0;
            let dist = (dx * dx + dy * dy).sqrt();
            let in_ring = dist <= ring_outer && dist >= ring_inner;
            let in_tail = point_segment_distance((px, py), tail_start, tail_end) <= s * 0.075;
            let idx = ((y * size + x) * 4) as usize;
            if in_ring || in_tail {
                rgba[idx] = accent[0];
                rgba[idx + 1] = accent[1];
                rgba[idx + 2] = accent[2];
                rgba[idx + 3] = 0xff;
            }
        }
    }
    (rgba, size)
}

fn point_segment_distance(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let (px, py) = p;
    let (ax, ay) = a;
    let (bx, by) = b;
    let vx = bx - ax;
    let vy = by - ay;
    let len2 = vx * vx + vy * vy;
    let t = if len2 == 0.0 {
        0.0
    } else {
        (((px - ax) * vx + (py - ay) * vy) / len2).clamp(0.0, 1.0)
    };
    let cx = ax + t * vx;
    let cy = ay + t * vy;
    ((px - cx).powi(2) + (py - cy).powi(2)).sqrt()
}
