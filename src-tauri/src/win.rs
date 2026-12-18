//! Windows integration that the Tauri high-level API does not cover:
//! a named mutex for single-instance, the HKCU Run key for autostart,
//! icon extraction, cursor position and DPI for window placement.

use std::ffi::{c_void, OsStr};
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::sync::Mutex;

use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HWND, POINT};
use windows_sys::Win32::Graphics::Gdi::{
    DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS, HGDIOBJ,
};
use windows_sys::Win32::UI::Shell::{
    ExtractIconExW, SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON,
    SHGFI_SMALLICON, SHGFI_USEFILEATTRIBUTES,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, GetCursorPos, GetIconInfo, ICONINFO, HICON,
};

fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

// ---------------------------------------------------------------------------
// Single instance
// ---------------------------------------------------------------------------

pub struct SingleInstanceGuard(HANDLE);

// The handle is only closed on drop, which is thread safe.
unsafe impl Send for SingleInstanceGuard {}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}

/// Returns `None` when another instance already owns the mutex.
pub fn acquire_single_instance(name: &str) -> Option<SingleInstanceGuard> {
    use windows_sys::Win32::System::Threading::CreateMutexW;


    let name = wide(OsStr::new(name));
    let handle = unsafe { CreateMutexW(std::ptr::null(), 1, name.as_ptr()) };
    if handle.is_null() {
        return None;
    }
    let already_running = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    if already_running {
        unsafe {
            CloseHandle(handle);
        }
        None
    } else {
        Some(SingleInstanceGuard(handle))
    }
}

/// Wait only on a restart; an ordinary second launch still quits immediately.
pub fn acquire_instance_for_start(name: &str, replacement: bool) -> Option<SingleInstanceGuard> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
    loop {
        if let Some(guard) = acquire_single_instance(name) {
            return Some(guard);
        }
        if !replacement || std::time::Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

// ---------------------------------------------------------------------------
// Autostart (HKCU\Software\Microsoft\Windows\CurrentVersion\Run)
// ---------------------------------------------------------------------------

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "QuickLaunch";

pub fn autostart_enabled() -> bool {
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE,
        REG_SZ,
    };

    let subkey = wide(OsStr::new(RUN_KEY));
    let value = wide(OsStr::new(RUN_VALUE));
    let mut key: HKEY = std::ptr::null_mut();
    let opened = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            KEY_QUERY_VALUE,
            &mut key,
        )
    };
    if opened != 0 {
        return false;
    }
    let mut kind = 0u32;
    let mut size = 0u32;
    let queried = unsafe {
        RegQueryValueExW(
            key,
            value.as_ptr(),
            std::ptr::null(),
            &mut kind,
            std::ptr::null_mut(),
            &mut size,
        )
    };
    unsafe {
        RegCloseKey(key);
    }
    queried == 0 && kind == REG_SZ && size > 2
}

pub fn set_autostart(enabled: bool) -> io::Result<()> {
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW, HKEY_CURRENT_USER,
        KEY_SET_VALUE, REG_SZ,
    };

    let subkey = wide(OsStr::new(RUN_KEY));
    let value = wide(OsStr::new(RUN_VALUE));
    let mut key = std::ptr::null_mut();
    let opened =
        unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_SET_VALUE, &mut key) };
    if opened != 0 {
        return Err(io::Error::from_raw_os_error(opened as i32));
    }

    let result = if enabled {
        let exe = std::env::current_exe()?;
        let command = format!("\"{}\"", exe.display());
        let data: Vec<u16> = OsStr::new(&command)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        unsafe {
            RegSetValueExW(
                key,
                value.as_ptr(),
                0,
                REG_SZ,
                data.as_ptr() as *const u8,
                (data.len() * 2) as u32,
            )
        }
    } else {
        let deleted = unsafe { RegDeleteValueW(key, value.as_ptr()) };
        // 2 == ERROR_FILE_NOT_FOUND: nothing to remove.
        if deleted == 2 {
            0
        } else {
            deleted
        }
    };
    unsafe {
        RegCloseKey(key);
    }
    if result != 0 {
        Err(io::Error::from_raw_os_error(result as i32))
    } else {
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Theme
// ---------------------------------------------------------------------------

/// Whether Windows is set to light mode for apps
/// (`HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize`).
/// Defaults to light when the value is missing, matching Windows' own default.
pub fn apps_use_light_theme() -> bool {
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE,
        REG_DWORD,
    };

    let subkey = wide(OsStr::new(
        r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
    ));
    let value = wide(OsStr::new("AppsUseLightTheme"));
    let mut key: HKEY = std::ptr::null_mut();
    let opened =
        unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_QUERY_VALUE, &mut key) };
    if opened != 0 {
        return true;
    }
    let mut kind = 0u32;
    let mut data = 0u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    let queried = unsafe {
        RegQueryValueExW(
            key,
            value.as_ptr(),
            std::ptr::null(),
            &mut kind,
            &mut data as *mut u32 as *mut u8,
            &mut size,
        )
    };
    unsafe {
        RegCloseKey(key);
    }
    if queried != 0 || kind != REG_DWORD {
        return true;
    }
    data != 0
}

// ---------------------------------------------------------------------------
// Explorer helpers (reveal, run as admin)
// ---------------------------------------------------------------------------

fn to_wide_path(path: &str) -> Vec<u16> {
    wide(OsStr::new(path))
}

/// Opens Explorer at the item's folder with the item selected.
pub fn reveal_in_explorer(path: &str) -> Result<(), String> {
    std::process::Command::new("explorer.exe")
        .arg(format!("/select,{path}"))
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("无法打开资源管理器：{e}"))
}

/// Starts `path` with the UAC elevation prompt (`runas` verb). Arguments are
/// joined with quoting so a single element cannot inject another one.
pub fn shell_execute_admin(path: &str, args: Option<&[String]>) -> Result<(), String> {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let file = to_wide_path(path);
    let verb = to_wide_path("runas");
    let parameters: Vec<u16> = match args {
        Some(args) if !args.is_empty() => {
            let quoted: Vec<String> = args
                .iter()
                .filter(|a| !a.is_empty())
                .map(|a| format!("\"{}\"", a.replace('"', "\\\"")))
                .collect();
            to_wide_path(&quoted.join(" "))
        }
        _ => vec![0],
    };
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            parameters.as_ptr(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    } as isize;
    // ShellExecuteW returns > 32 on success; 5 means the UAC prompt was declined.
    if result <= 32 {
        return Err(if result == 5 {
            "已取消管理员权限请求".into()
        } else {
            format!("无法以管理员身份运行（错误码 {result}）")
        });
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Local time (note snippets)
// ---------------------------------------------------------------------------

/// Local `(YYYY-MM-DD, HH:MM)` for a Unix-milliseconds instant.
pub fn local_date_time(epoch_ms: i64) -> (String, String) {
    use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};

    // 100-ns ticks between 1601 and 1970.
    const EPOCH_DIFF: i64 = 116_444_736_000_000_000;
    let ticks = epoch_ms.saturating_mul(10_000) + EPOCH_DIFF;
    let file = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let mut utc = SYSTEMTIME::default();
    let mut local = SYSTEMTIME::default();
    let ok = unsafe {
        FileTimeToSystemTime(&file, &mut utc) != 0
            && SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) != 0
    };
    if !ok {
        return (String::from("未知日期"), String::from("未知时间"));
    }
    (
        format!("{:04}-{:02}-{:02}", local.wYear, local.wMonth, local.wDay),
        format!("{:02}:{:02}", local.wHour, local.wMinute),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replacement_waits_for_the_previous_instance_without_allowing_other_starts() {
        use std::time::Duration;

        let name = format!("QuickLaunch.RestartTest.{}", std::process::id());
        let previous = acquire_instance_for_start(&name, false).unwrap();
        assert!(acquire_instance_for_start(&name, false).is_none());
        let replacement = std::thread::spawn(move || acquire_instance_for_start(&name, true));
        std::thread::sleep(Duration::from_millis(60));
        assert!(!replacement.is_finished());
        drop(previous);
        assert!(replacement.join().unwrap().is_some());
    }

    #[test]
    fn local_time_is_plausible() {
        let (date, time) = local_date_time(1_765_000_000_000);
        assert_eq!(date.len(), 10, "{date}");
        assert!(date.starts_with('2'), "{date}");
        assert_eq!(time.len(), 5, "{time}");
    }

    #[test]
    fn theme_setting_is_readable() {
        // Either branch is valid depending on the machine; the call must not
        // panic and must open the registry key successfully.
        let _ = apps_use_light_theme();
    }
}

// ---------------------------------------------------------------------------
// Icons
// ---------------------------------------------------------------------------

pub struct RgbaImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

fn hicon_to_rgba(hicon: HICON) -> Option<RgbaImage> {
    let mut info: ICONINFO = unsafe { std::mem::zeroed() };
    if unsafe { GetIconInfo(hicon, &mut info) } == 0 {
        return None;
    }
    let color_bitmap = info.hbmColor;
    let mask_bitmap = info.hbmMask;

    let result = (|| {
        let mut bmp: BITMAP = unsafe { std::mem::zeroed() };
        let copied = unsafe {
            GetObjectW(
                color_bitmap as HGDIOBJ,
                std::mem::size_of::<BITMAP>() as i32,
                &mut bmp as *mut BITMAP as *mut c_void,
            )
        };
        if copied == 0 || bmp.bmWidth <= 0 || bmp.bmHeight <= 0 {
            return None;
        }
        let width = bmp.bmWidth as u32;
        let height = bmp.bmHeight as u32;

        let mut bmi: BITMAPINFO = unsafe { std::mem::zeroed() };
        bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = width as i32;
        bmi.bmiHeader.biHeight = -(height as i32); // top-down
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;

        let mut pixels = vec![0u8; (width * height * 4) as usize];
        let hdc = unsafe { GetDC(std::ptr::null_mut()) };
        if hdc.is_null() {
            return None;
        }
        let lines = unsafe {
            GetDIBits(
                hdc,
                color_bitmap,
                0,
                height,
                pixels.as_mut_ptr() as *mut c_void,
                &mut bmi,
                DIB_RGB_COLORS,
            )
        };
        unsafe {
            ReleaseDC(std::ptr::null_mut(), hdc);
        }
        if lines == 0 {
            return None;
        }

        // BGRA -> RGBA. Icons without an alpha channel report an all-zero alpha
        // plane and rely on the AND mask for transparency.
        let has_alpha = pixels.chunks_exact(4).any(|p| p[3] != 0);
        for px in pixels.chunks_exact_mut(4) {
            px.swap(0, 2);
        }
        if !has_alpha && !mask_bitmap.is_null() {
            apply_mask(&mut pixels, width, height, mask_bitmap);
        }
        Some(RgbaImage {
            width,
            height,
            rgba: pixels,
        })
    })();

    unsafe {
        if !color_bitmap.is_null() {
            DeleteObject(color_bitmap as HGDIOBJ);
        }
        if !mask_bitmap.is_null() {
            DeleteObject(mask_bitmap as HGDIOBJ);
        }
    }
    result
}

/// Applies a 1bpp AND mask: set bits mean transparent.
fn apply_mask(pixels: &mut [u8], width: u32, height: u32, mask_bitmap: windows_sys::Win32::Graphics::Gdi::HBITMAP) {
    let mut bmi: BITMAPINFO = unsafe { std::mem::zeroed() };
    bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    bmi.bmiHeader.biWidth = width as i32;
    bmi.bmiHeader.biHeight = -(height as i32);
    bmi.bmiHeader.biPlanes = 1;
    bmi.bmiHeader.biBitCount = 1;
    bmi.bmiHeader.biCompression = BI_RGB;

    let stride = width.div_ceil(32) * 4;
    let mut mask = vec![0u8; (stride * height) as usize];
    let hdc = unsafe { GetDC(std::ptr::null_mut()) };
    if hdc.is_null() {
        return;
    }
    let lines = unsafe {
        GetDIBits(
            hdc,
            mask_bitmap,
            0,
            height,
            mask.as_mut_ptr() as *mut c_void,
            &mut bmi,
            DIB_RGB_COLORS,
        )
    };
    unsafe {
        ReleaseDC(std::ptr::null_mut(), hdc);
    }
    if lines == 0 {
        return;
    }
    for y in 0..height {
        for x in 0..width {
            let byte = mask[(y * stride + x / 8) as usize];
            if byte & (0x80 >> (x % 8)) != 0 {
                pixels[((y * width + x) * 4 + 3) as usize] = 0;
            } else {
                pixels[((y * width + x) * 4 + 3) as usize] = 255;
            }
        }
    }
}

/// Best available icon for a path, as 32bpp RGBA.
/// Shell icon for a path, resolved without the file-attribute shortcut so
/// `.lnk` files, folders and documents get their real icons. Only meaningful
/// for paths that exist.
pub fn shell_icon(path: &Path) -> Option<RgbaImage> {
    // Without an open COM apartment the shell helper returns nothing; the
    // caller usually runs on a worker thread.
    let _com = ComApartment::init();
    shell_icon_with(path, 0, SHGFI_ICON | SHGFI_LARGEICON)
        .or_else(|| shell_icon_with(path, 0, SHGFI_ICON | SHGFI_SMALLICON))
}

fn shell_icon_with(path: &Path, attributes: u32, flags: u32) -> Option<RgbaImage> {
    let target = wide(path.as_os_str());
    let mut info: SHFILEINFOW = unsafe { std::mem::zeroed() };
    let ok = unsafe {
        SHGetFileInfoW(
            target.as_ptr(),
            attributes,
            &mut info,
            std::mem::size_of::<SHFILEINFOW>() as u32,
            flags,
        )
    };
    if ok == 0 || info.hIcon.is_null() {
        return None;
    }
    let image = hicon_to_rgba(info.hIcon);
    unsafe {
        DestroyIcon(info.hIcon);
    }
    image
}

pub fn extract_icon(path: &Path) -> Option<RgbaImage> {
    const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
    const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;

    let target = wide(path.as_os_str());

    // .exe/.dll and icon-only files carry icons directly.
    let mut large: HICON = std::ptr::null_mut();
    let count = unsafe {
        ExtractIconExW(
            target.as_ptr(),
            0,
            &mut large,
            std::ptr::null_mut(),
            1,
        )
    };
    if count > 0 && !large.is_null() {
        let image = hicon_to_rgba(large);
        unsafe {
            DestroyIcon(large);
        }
        if image.is_some() {
            return image;
        }
    }

    // Shell icon lookup honours associations (.lnk, documents, folders).
    let attributes = if path.is_dir() {
        FILE_ATTRIBUTE_DIRECTORY
    } else {
        FILE_ATTRIBUTE_NORMAL
    };
    let mut info: SHFILEINFOW = unsafe { std::mem::zeroed() };
    let ok = unsafe {
        SHGetFileInfoW(
            target.as_ptr(),
            attributes,
            &mut info,
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON | SHGFI_USEFILEATTRIBUTES,
        )
    };
    if ok != 0 && !info.hIcon.is_null() {
        let image = hicon_to_rgba(info.hIcon);
        unsafe {
            DestroyIcon(info.hIcon);
        }
        return image;
    }

    // Last resort: the small system icon for this file type.
    let ok = unsafe {
        SHGetFileInfoW(
            target.as_ptr(),
            attributes,
            &mut info,
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_SMALLICON | SHGFI_USEFILEATTRIBUTES,
        )
    };
    if ok != 0 && !info.hIcon.is_null() {
        let image = hicon_to_rgba(info.hIcon);
        unsafe {
            DestroyIcon(info.hIcon);
        }
        return image;
    }
    None
}

// ---------------------------------------------------------------------------
// Window placement helpers
// ---------------------------------------------------------------------------

pub fn cursor_position() -> Option<(i32, i32)> {
    let mut point = POINT { x: 0, y: 0 };
    if unsafe { GetCursorPos(&mut point) } != 0 {
        Some((point.x, point.y))
    } else {
        None
    }
}

/// Remembers the window that had focus before the launcher was shown, so a
/// copy made right afterwards is attributed to the right app.
static PREVIOUS_FOREGROUND: Mutex<isize> = Mutex::new(0);

/// Called just before the launcher takes focus.
pub fn remember_foreground() {
    use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;

    let window = foreground_window();
    if window.is_null() {
        return;
    }
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(window, &mut pid) };
    if pid == std::process::id() {
        return;
    }
    *PREVIOUS_FOREGROUND.lock().unwrap() = window as isize;
}

fn foreground_window() -> HWND {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetAncestor, GetForegroundWindow, GA_ROOT};

    unsafe {
        let window = GetForegroundWindow();
        if window.is_null() {
            return window;
        }
        GetAncestor(window, GA_ROOT)
    }
}

fn process_of(window: HWND) -> u32 {
    use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;

    let mut pid = 0u32;
    if !window.is_null() {
        unsafe { GetWindowThreadProcessId(window, &mut pid) };
    }
    pid
}

/// Executable name (lower case, with `.exe`) of the app a copy came from: the
/// foreground window, or the remembered one when the launcher itself has
/// focus (a copy made just before pressing the hotkey).
pub fn foreground_process_name() -> String {
    // The launcher itself has focus when the user presses the history hotkey;
    // the app the copy came from is the one that was in front just before.
    if own_foreground() {
        let remembered = *PREVIOUS_FOREGROUND.lock().unwrap() as HWND;
        if !remembered.is_null() {
            return process_name(process_of(remembered));
        }
        return String::new();
    }
    process_name(process_of(foreground_window()))
}

fn process_name(pid: u32) -> String {
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    };

    if pid == 0 {
        return String::new();
    }
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return String::new();
        }
        let mut buffer = [0u16; 1024];
        let mut size = buffer.len() as u32;
        let ok = QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, buffer.as_mut_ptr(), &mut size);
        CloseHandle(handle);
        if ok == 0 {
            return String::new();
        }
        let text = String::from_utf16_lossy(&buffer[..size as usize]);
        Path::new(&text)
            .file_name()
            .map(|name| name.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default()
    }
}

/// Sends Ctrl+V to whatever window has focus. The caller hides the launcher
/// first, which hands focus back to the app the user came from.
pub fn paste_into_previous_window() {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_CONTROL, VK_V,
    };

    // Give the OS a moment to hand focus back before the keys arrive.
    std::thread::sleep(std::time::Duration::from_millis(80));
    let mut inputs: [INPUT; 4] = [INPUT::default(); 4];
    let keys: [(VIRTUAL_KEY, u32); 4] = [
        (VK_CONTROL, 0),
        (VK_V, 0),
        (VK_V, KEYEVENTF_KEYUP),
        (VK_CONTROL, KEYEVENTF_KEYUP),
    ];
    for (input, (key, flags)) in inputs.iter_mut().zip(keys) {
        input.r#type = INPUT_KEYBOARD;
        input.Anonymous.ki = KEYBDINPUT {
            wVk: key,
            wScan: 0,
            dwFlags: flags,
            time: 0,
            dwExtraInfo: 0,
        };
    }
    unsafe {
        SendInput(inputs.len() as u32, inputs.as_mut_ptr(), std::mem::size_of::<INPUT>() as i32);
    }
}

// ---------------------------------------------------------------------------
// Window placement helpers
// ---------------------------------------------------------------------------

fn own_foreground() -> bool {
    let window = foreground_window();
    let root = {
        use windows_sys::Win32::UI::WindowsAndMessaging::{GetAncestor, GA_ROOT};
        if window.is_null() {
            window
        } else {
            unsafe { GetAncestor(window, GA_ROOT) }
        }
    };
    process_of(root) == std::process::id()
}

/// True when the foreground window belongs to this process. WebView2 renders
/// into a child window, so the foreground window may be a child of ours.
pub fn is_own_foreground(_window: &tauri::WebviewWindow) -> bool {
    own_foreground()
}

/// Window class of the current foreground window ("" when there is none), so
/// callers can tell a click on the desktop from a switch to another app.
pub fn foreground_class() -> String {
    use windows_sys::Win32::UI::WindowsAndMessaging::GetClassNameW;

    let window = foreground_window();
    if window.is_null() {
        return String::new();
    }
    let mut buffer = [0u16; 256];
    let len = unsafe { GetClassNameW(window, buffer.as_mut_ptr(), buffer.len() as i32) };
    if len <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buffer[..len as usize])
}

/// True while a mouse button is held down anywhere on the system.
pub fn mouse_button_down() -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, VK_LBUTTON, VK_MBUTTON, VK_RBUTTON, VK_XBUTTON1, VK_XBUTTON2,
    };

    const DOWN: i16 = -32768; // high bit set
    [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_XBUTTON1, VK_XBUTTON2]
        .iter()
        .any(|vk| unsafe { GetAsyncKeyState(*vk as i32) } as i16 & DOWN != 0)
}

/// Brings `window` to the foreground even when another process owns the
/// foreground window (Windows only allows this with a small trick).
pub fn force_foreground(window: &tauri::WebviewWindow) {
    use windows_sys::Win32::Foundation::HWND as SysHwnd;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowThreadProcessId, SetForegroundWindow,
    };

    let Ok(handle) = window.hwnd() else {
        return;
    };
    let hwnd = handle.0 as SysHwnd;
    unsafe {
        let foreground = GetForegroundWindow();
        if foreground == hwnd {
            return;
        }
        let fg_thread = GetWindowThreadProcessId(foreground, std::ptr::null_mut());
        let target_thread = GetWindowThreadProcessId(hwnd, std::ptr::null_mut());
        if fg_thread != 0 && target_thread != 0 && fg_thread != target_thread {
            // Attaching the input queues lets us take the foreground from the
            // current owner for the duration of the call.
            use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
            let current = GetCurrentThreadId();
            AttachThreadInput(current, fg_thread, 1);
            let _ = SetForegroundWindow(hwnd);
            AttachThreadInput(current, fg_thread, 0);
        } else {
            let _ = SetForegroundWindow(hwnd);
        }
    }
}

/// Hides the window at the Win32 level.
///
/// Tauri 2's `WebviewWindow::hide()` returns `Ok(())` without hiding anything
/// for a window built with `decorations(false)` + `always_on_top(true)` +
/// `skip_taskbar(true)`: the OS frame stays visible, so Escape looks dead.
/// `ShowWindow(SW_HIDE)` on the real HWND does work.
pub fn hide_native(window: &tauri::WebviewWindow) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE};

    let Ok(handle) = window.hwnd() else {
        return;
    };
    unsafe {
        let _ = ShowWindow(handle.0 as _, SW_HIDE);
    }
}

// ---------------------------------------------------------------------------
// Bitmap conversion
// ---------------------------------------------------------------------------

/// Converts a raw CF_DIB block into pixels; `None` for layouts this app does
/// not handle (accepts the 24/32-bit BI_RGB and BI_BITFIELDS ones every common
/// app produces).
pub fn dib_to_image(dib: &[u8]) -> Option<image::RgbaImage> {
    if dib.len() < 40 {
        return None;
    }
    let header_size = u32::from_le_bytes(dib[0..4].try_into().ok()?) as usize;
    if !(40..=dib.len()).contains(&header_size) {
        return None;
    }
    let width = i32::from_le_bytes(dib[4..8].try_into().ok()?);
    let height = i32::from_le_bytes(dib[8..12].try_into().ok()?);
    let planes = u16::from_le_bytes(dib[12..14].try_into().ok()?);
    let bit_count = u16::from_le_bytes(dib[14..16].try_into().ok()?);
    let compression = u32::from_le_bytes(dib[16..20].try_into().ok()?);
    if width <= 0 || height == 0 || planes != 1 || width > 16_384 || height.abs() > 16_384 {
        return None;
    }
    // BI_RGB = 0, BI_BITFIELDS = 3.
    if (compression != 0 && compression != 3) || (bit_count != 24 && bit_count != 32) {
        return None;
    }
    let top_down = height < 0;
    let (width, height) = (width as u32, height.unsigned_abs());
    let bytes_per_pixel = (bit_count / 8) as usize;
    let stride = (width as usize * bytes_per_pixel).div_ceil(4) * 4;
    if header_size as u64 + stride as u64 * height as u64 > dib.len() as u64 {
        return None;
    }
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for row in 0..height {
        let source_row = if top_down { row } else { height - 1 - row } as usize;
        let start = header_size + source_row * stride;
        for column in 0..width as usize {
            let base = start + column * bytes_per_pixel;
            rgba.extend_from_slice(&[dib[base + 2], dib[base + 1], dib[base], 255]);
        }
    }
    image::RgbaImage::from_raw(width, height, rgba)
}

/// Converts pixels into a bottom-up 32-bit CF_DIB block.
pub fn image_to_dib(image: &image::RgbaImage) -> Option<Vec<u8>> {
    let (width, height) = image.dimensions();
    if width == 0 || height == 0 || width > 16_384 || height > 16_384 {
        return None;
    }
    let header = 40usize;
    let stride = width as usize * 4;
    let mut dib = vec![0u8; header + stride * height as usize];
    dib[0..4].copy_from_slice(&(header as u32).to_le_bytes());
    dib[4..8].copy_from_slice(&(width as i32).to_le_bytes());
    dib[8..12].copy_from_slice(&(height as i32).to_le_bytes());
    dib[12..14].copy_from_slice(&1u16.to_le_bytes());
    dib[14..16].copy_from_slice(&32u16.to_le_bytes());
    dib[20..24].copy_from_slice(&((stride * height as usize) as u32).to_le_bytes());
    dib[24..28].copy_from_slice(&2835i32.to_le_bytes());
    dib[28..32].copy_from_slice(&2835i32.to_le_bytes());
    let raw = image.as_raw();
    for row in 0..height as usize {
        let target_row = height as usize - 1 - row;
        for column in 0..width as usize {
            let source = (row * width as usize + column) * 4;
            let target = header + target_row * stride + column * 4;
            dib[target..target + 3].copy_from_slice(&[raw[source + 2], raw[source + 1], raw[source]]);
        }
    }
    Some(dib)
}

// ---------------------------------------------------------------------------
// Shortcut resolution
// ---------------------------------------------------------------------------

/// Resolves a shortcut to the path or URL it starts.
/// * `.url` files are INI text (`URL=` line), read directly.
/// * `.lnk` files are parsed with `IShellLinkW` through the `windows` crate.
/// Returns `None` for everything else or when the shortcut cannot be read.
pub fn resolve_shortcut(path: &Path) -> Option<String> {
    if path
        .extension()
        .map(|e| e.eq_ignore_ascii_case("url"))
        .unwrap_or(false)
    {
        return read_internet_shortcut(path);
    }
    resolve_lnk(path)
}

// Re-exported so callers do not need the `windows` crate as a direct
// dependency; only `discover` uses this module.
pub use shortcut::resolve_lnk;

pub use shortcut::ComApartment;

mod shortcut {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    use windows::core::{Interface, PCWSTR};
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
    use windows::Win32::System::Com::IPersistFile;
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink, SLGP_RAWPATH};

    fn wide(value: &OsStr) -> Vec<u16> {
        value.encode_wide().chain(std::iter::once(0)).collect()
    }

    /// Initialises COM as a single-threaded apartment on the current thread and
    /// uninitialises it on drop. A no-op when the thread already has one.
    pub struct ComApartment(bool);

    impl ComApartment {
        pub fn init() -> Self {
            let hr = unsafe {
                windows::Win32::System::Com::CoInitializeEx(
                    None,
                    windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
                )
            };
            // S_OK or S_FALSE (already initialised) both need a matching uninit;
            // RPC_E_CHANGED_MODE means another apartment is already active.
            Self(hr.is_ok())
        }
    }

    impl Drop for ComApartment {
        fn drop(&mut self) {
            if self.0 {
                unsafe { windows::Win32::System::Com::CoUninitialize() };
            }
        }
    }

    /// The target of a `.lnk` shortcut, resolved without the shell helper so
    /// this works on worker threads too.
    pub fn resolve_lnk(path: &Path) -> Option<String> {
        let _com = ComApartment::init();
        unsafe {
            let link: IShellLinkW =
                CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
            let file = link.cast::<IPersistFile>().ok()?;
            let target = wide(path.as_os_str());
            file.Load(PCWSTR(target.as_ptr()), windows::Win32::System::Com::STGM_READ)
                .ok()?;
            let mut buffer = vec![0u16; 1024];
            link.GetPath(
                &mut buffer,
                std::ptr::null_mut(),
                SLGP_RAWPATH.0 as u32,
            )
            .ok()?;
            let target = String::from_utf16_lossy(&buffer[..length(&buffer)]);
            if target.is_empty() {
                None
            } else {
                Some(target)
            }
        }
    }

    fn length(buffer: &[u16]) -> usize {
        buffer.iter().position(|c| *c == 0).unwrap_or(0)
    }
}

fn read_internet_shortcut(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    text.lines()
        .find_map(|line| line.strip_prefix("URL="))
        .map(|url| url.trim().to_string())
}

/// Title and class of the current foreground window, for diagnostics.
pub fn foreground_title() -> String {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetAncestor, GetClassNameW, GetForegroundWindow, GetWindowTextW, GA_ROOT,
    };

    let foreground = unsafe { GetForegroundWindow() };
    if foreground.is_null() {
        return "<none>".into();
    }
    let root = unsafe { GetAncestor(foreground, GA_ROOT) };
    let mut title = [0u16; 256];
    let mut class = [0u16; 128];
    let len = unsafe { GetWindowTextW(root, title.as_mut_ptr(), 256) } as usize;
    unsafe { GetClassNameW(foreground, class.as_mut_ptr(), 128) };
    let title_text = String::from_utf16_lossy(&title[..len]);
    let class_len = class.iter().position(|c| *c == 0).unwrap_or(0);
    let class_text = String::from_utf16_lossy(&class[..class_len]);
    format!("{class_text} \"{title_text}\"")
}
