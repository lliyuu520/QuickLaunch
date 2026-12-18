//! Raw Win32 clipboard + screen access: read the current text/bitmap, watch the
//! sequence number, write text/bitmap back, and grab a screen region for the
//! screenshot fallback.
//!
//! The clipboard is a shared OS resource: every reader keeps its own
//! open/close window as short as possible and copies the data out first.

use tauri::Manager;
use windows_sys::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND};
use windows_sys::Win32::Globalization::{MultiByteToWideChar, CP_ACP, MB_ERR_INVALID_CHARS};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber,
    IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows_sys::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};
use windows_sys::Win32::System::Ole::{CF_DIB, CF_HDROP, CF_UNICODETEXT};

const OPEN_RETRIES: u32 = 5;
const OPEN_RETRY_DELAY: std::time::Duration = std::time::Duration::from_millis(20);

/// Runs `read` while holding the clipboard open. `None` when another process
/// owns the clipboard for the whole retry window.
fn with_open<T>(owner: HWND, operation: impl FnOnce() -> T) -> Option<T> {
    for attempt in 0..OPEN_RETRIES {
        if attempt > 0 {
            std::thread::sleep(OPEN_RETRY_DELAY);
        }
        if unsafe { OpenClipboard(owner) } != 0 {
            let value = operation();
            unsafe {
                CloseClipboard();
            }
            return Some(value);
        }
    }
    None
}

/// Increments on every clipboard change; cheap enough to poll.
pub fn sequence_number() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
}

pub fn has_format(format: u32) -> bool {
    unsafe { IsClipboardFormatAvailable(format) != 0 }
}

/// Copies the encoded contents of `format` into a fresh buffer.
fn read_bytes(format: u32, max_bytes: usize) -> Option<Vec<u8>> {
    with_open(std::ptr::null_mut(), || {
        let handle: HANDLE = unsafe { GetClipboardData(format) };
        if handle.is_null() {
            return None;
        }
        let global = handle as HGLOBAL;
        let size = unsafe { GlobalSize(global) };
        if size == 0 || size > max_bytes {
            return None;
        }
        let pointer = unsafe { GlobalLock(global) } as *const u8;
        if pointer.is_null() {
            return None;
        }
        let bytes = unsafe { std::slice::from_raw_parts(pointer, size) }.to_vec();
        unsafe {
            GlobalUnlock(global);
        }
        Some(bytes)
    })
    .flatten()
}

/// Unicode text, or `None` when the clipboard carries no text.
pub fn read_text() -> Option<String> {
    let bytes = read_bytes(CF_UNICODETEXT as u32, usize::MAX)?;
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .take_while(|unit| *unit != 0)
        .collect();
    Some(String::from_utf16_lossy(&units))
}

/// Whether a bitmap is on the clipboard, without decoding it: the capture
/// loop checks this before spending milliseconds on a large image.
pub fn has_image() -> bool {
    has_format(CF_DIB as u32) || png_format().is_some_and(has_format)
}

/// DROPFILES header: 32-bit offset to the file list (5 fields), no extra
/// coordinates. Explorer writes this before the double-NUL path block.
const DROPFILES_SIZE: usize = 20;
const MAX_DROPFILES_BYTES: usize = 1024 * 1024;

/// Files and folders copied in Explorer, as full paths. `None` when the
/// clipboard holds no file list (a plain text copy is not one).
pub fn read_files() -> Option<Vec<String>> {
    if !has_format(CF_HDROP as u32) { return None; }
    parse_dropfiles(&read_bytes(CF_HDROP as u32, MAX_DROPFILES_BYTES)?)
}

fn parse_dropfiles(bytes: &[u8]) -> Option<Vec<String>> {
    let header = bytes.get(..DROPFILES_SIZE)?;
    let offset = u32::from_le_bytes(header[..4].try_into().ok()?) as usize;
    let wide = u32::from_le_bytes(header[16..20].try_into().ok()?) != 0;
    if offset < DROPFILES_SIZE || (wide && offset % 2 != 0) {
        return None;
    }
    let payload = bytes.get(offset..)?;
    if wide {
        let units: Vec<u16> = payload.chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]])).collect();
        decode_path_list(&units, 0, |units| String::from_utf16(units).ok())
    } else {
        decode_path_list(payload, 0, decode_ansi)
    }
}

fn decode_path_list<T: PartialEq>(
    payload: &[T], nul: T, decode: impl Fn(&[T]) -> Option<String>,
) -> Option<Vec<String>> {
    let mut files = Vec::new();
    let mut rest = payload;
    loop {
        let end = rest.iter().position(|unit| *unit == nul)?;
        if end == 0 {
            return (!files.is_empty()).then_some(files);
        }
        let path = decode(&rest[..end])?;
        if path.trim().is_empty() { return None; }
        files.push(path);
        rest = &rest[end + 1..];
    }
}

fn decode_ansi(bytes: &[u8]) -> Option<String> {
    let len = i32::try_from(bytes.len()).ok()?;
    // CF_HDROP uses the Windows ANSI code page, not UTF-8.
    let size = unsafe { MultiByteToWideChar(CP_ACP, MB_ERR_INVALID_CHARS, bytes.as_ptr(), len, std::ptr::null_mut(), 0) };
    if size == 0 { return None; }
    let mut units = vec![0; size as usize];
    let written = unsafe { MultiByteToWideChar(CP_ACP, MB_ERR_INVALID_CHARS, bytes.as_ptr(), len, units.as_mut_ptr(), size) };
    if written != size { return None; }
    String::from_utf16(&units).ok()
}

/// Publish the file list and its text representation without clearing twice.
pub fn write_files(app: &tauri::AppHandle, paths: &[String]) -> Result<(), String> {
    let (dropfiles, text) = file_payloads(paths)?;
    // Allocate before touching the shared clipboard, including the second format.
    let dropfiles = ClipboardBlock::new(&dropfiles)?;
    let text = ClipboardBlock::new(&text)?;
    with_write(app, || {
        dropfiles.publish(CF_HDROP as u32)?;
        if let Err(e) = text.publish(CF_UNICODETEXT as u32) {
            crate::shell::log_line(&format!("clipboard path text unavailable: {e}"));
        }
        Ok(())
    })
}

fn file_payloads(paths: &[String]) -> Result<(Vec<u8>, Vec<u8>), String> {
    if paths.is_empty() || paths.iter().any(|path| path.trim().is_empty() || path.contains('\0')) {
        return Err("没有可复制的文件，或文件路径无效".into());
    }
    Ok((dropfiles_bytes(paths), text_bytes(&paths.join("\r\n"))))
}

/// The CF_HDROP payload: a `DROPFILES` header followed by the double-NUL path
/// list, all UTF-16.
///
/// The header is `pFiles` (0..4), `pt` (4..12), `fNC` (12..16) and `fWide`
/// (16..20); writing the wide flag anywhere else makes Explorer read the paths
/// as ANSI and cut them at the first `\0`.
fn dropfiles_bytes(paths: &[String]) -> Vec<u8> {
    let mut units: Vec<u16> = vec![0; DROPFILES_SIZE / 2];
    units[0] = (DROPFILES_SIZE as u32) as u16; // pFiles
    units[1] = ((DROPFILES_SIZE as u32) >> 16) as u16;
    units[8] = 1; // fWide
    for path in paths {
        units.extend(path.encode_utf16());
        units.push(0);
    }
    units.push(0);
    units.iter().flat_map(|unit| unit.to_le_bytes()).collect()
}

/// The private "PNG" clipboard format (value > CF_PRIVATE) many apps publish.
fn png_format() -> Option<u32> {
    static FORMAT: std::sync::OnceLock<Option<u32>> = std::sync::OnceLock::new();
    *FORMAT.get_or_init(|| {
        let name: Vec<u16> = "PNG\0".encode_utf16().collect();
        match unsafe { RegisterClipboardFormatW(name.as_ptr()) } {
            0 => None,
            id => Some(id),
        }
    })
}

/// Decodes the clipboard image. `None` when no image is on the clipboard; an
/// error when one is present but cannot be decoded.
///
/// Several Windows apps (Snipping Tool, browsers, chat clients) put only a
/// "PNG" blob on the clipboard, so that format is tried before CF_DIB.
pub fn read_image() -> Result<Option<image::RgbaImage>, &'static str> {
    if let Some(format) = png_format().filter(|id| has_format(*id)) {
        if let Some(bytes) = read_bytes(format, usize::MAX) {
            return match image::load_from_memory(&bytes) {
                Ok(image) => Ok(Some(image.to_rgba8())),
                Err(_) if has_format(CF_DIB as u32) => read_dib(),
                Err(_) => Err("剪贴板图片数据无法解析"),
            };
        }
    }
    if has_format(CF_DIB as u32) {
        return read_dib();
    }
    Ok(None)
}

fn read_dib() -> Result<Option<image::RgbaImage>, &'static str> {
    let dib = read_bytes(CF_DIB as u32, usize::MAX).ok_or("剪贴板图片正被其他程序占用")?;
    match crate::win::dib_to_image(&dib) {
        Some(image) => Ok(Some(image)),
        None => Err("剪贴板图片数据无法解析"),
    }
}

/// Copies `bytes` into a new unlocked moveable HGLOBAL. The caller owns it and
/// must free it if the clipboard does not take it.
fn alloc_block(bytes: &[u8]) -> Option<HGLOBAL> {
    unsafe {
        let handle = GlobalAlloc(GMEM_MOVEABLE, bytes.len());
        if handle.is_null() {
            return None;
        }
        let pointer = GlobalLock(handle) as *mut u8;
        if pointer.is_null() {
            GlobalFree(handle);
            return None;
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), pointer, bytes.len());
        GlobalUnlock(handle);
        Some(handle)
    }
}

struct ClipboardBlock(HGLOBAL);

impl ClipboardBlock {
    fn new(bytes: &[u8]) -> Result<Self, String> {
        alloc_block(bytes).map(Self).ok_or_else(|| "内存不足".into())
    }

    fn publish(mut self, format: u32) -> Result<(), String> {
        if unsafe { SetClipboardData(format, self.0) }.is_null() {
            return Err("无法写入剪贴板".into());
        }
        // Windows now owns the memory.
        self.0 = std::ptr::null_mut();
        Ok(())
    }
}

impl Drop for ClipboardBlock {
    fn drop(&mut self) {
        if !self.0.is_null() { unsafe { GlobalFree(self.0); } }
    }
}

fn with_write<T>(app: &tauri::AppHandle, write: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    let window = app.get_webview_window(crate::shell::MAIN_WINDOW).ok_or("找不到主窗口")?;
    let owner = window.hwnd().map_err(|e| format!("无法读取窗口句柄：{e}"))?;
    with_open(owner.0, || {
        if unsafe { EmptyClipboard() } == 0 {
            return Err("无法清空剪贴板".into());
        }
        write()
    }).unwrap_or_else(|| Err("剪贴板正被其他程序占用".into()))
}

/// Replaces the clipboard with an image as CF_DIB (which every Windows app
/// understands), plus the PNG format for apps that prefer it, so it can be
/// pasted into chats, editors and mail.
pub fn write_image_dib(app: &tauri::AppHandle, path: &std::path::Path) -> Result<(), String> {
    let rgba = image::open(path).map_err(|e| format!("读取图片失败：{e}"))?.into_rgba8();
    write_rgba_dib(app, &rgba)
}

/// Same as [`write_image_dib`] but for a bitmap already in memory (used for
/// generated QR images, which never touch the disk).
pub fn write_rgba_dib(app: &tauri::AppHandle, rgba: &image::RgbaImage) -> Result<(), String> {
    let dib = crate::win::image_to_dib(rgba).ok_or("图片无法转换")?;
    let mut png = Vec::new();
    if rgba
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .is_err()
    {
        png.clear();
    }
    let dib = ClipboardBlock::new(&dib)?;
    let png = png_format().filter(|_| !png.is_empty())
        .and_then(|format| ClipboardBlock::new(&png).ok().map(|block| (format, block)));
    with_write(app, || {
        dib.publish(CF_DIB as u32)?;
        if let Some((format, block)) = png {
            // Best effort: CF_DIB above is what every app reads.
            let _ = block.publish(format);
        }
        Ok(())
    })
}

fn text_bytes(text: &str) -> Vec<u8> {
    text.encode_utf16().chain(std::iter::once(0)).flat_map(u16::to_le_bytes).collect()
}

/// Replaces the clipboard contents with `text`. Blocks until the clipboard is
/// available, so call it only from a blocking context.
pub fn write_text(app: &tauri::AppHandle, text: &str) -> Result<(), String> {
    let text = ClipboardBlock::new(&text_bytes(text))?;
    with_write(app, || text.publish(CF_UNICODETEXT as u32))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dropfiles_accepts_ansi_and_rejects_bad_offsets_and_truncated_lists() {
        let mut data = vec![0; DROPFILES_SIZE];
        data[0] = DROPFILES_SIZE as u8;
        data.extend_from_slice(b"C:/one\0D:/two\0\0padding");
        assert_eq!(parse_dropfiles(&data), Some(vec!["C:/one".into(), "D:/two".into()]));
        data[0] = 4;
        assert!(parse_dropfiles(&data).is_none());
        data[0] = DROPFILES_SIZE as u8;
        data.truncate(DROPFILES_SIZE + b"C:/one\0D:/two\0".len());
        assert!(parse_dropfiles(&data).is_none());
    }

    #[test]
    fn file_copy_encodes_unicode_text_and_rejects_empty_paths() {
        let paths = ["C:/报告.txt".into(), "D:/照片".into()];
        let (mut dropfiles, text) = file_payloads(&paths).unwrap();
        dropfiles[16] = 2;
        assert_eq!(parse_dropfiles(&dropfiles).as_deref(), Some(paths.as_slice()));
        let units: Vec<u16> = text.chunks_exact(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]])).collect();
        assert_eq!(String::from_utf16(&units).unwrap(), "C:/报告.txt\r\nD:/照片\0");
        assert!(file_payloads(&[]).is_err());
        for path in ["", " ", "C:/a\0b"] {
            assert!(file_payloads(&[path.into()]).is_err());
        }
    }

    #[test]
    fn dropfiles_header_marks_the_path_list_wide() {
        let paths = vec!["C:\\Users\\me\\a.txt".to_string(), "D:\\b".to_string()];
        let bytes = dropfiles_bytes(&paths);
        let header: Vec<u16> = bytes[..DROPFILES_SIZE]
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect();

        assert_eq!(u32::from_le_bytes(bytes[0..4].try_into().unwrap()), DROPFILES_SIZE as u32);
        assert_eq!(header[8], 1, "fWide lives at byte offset 16");
        // pt (4..12) stays zero: it used to be clobbered by the wide flag.
        assert_eq!(&header[2..6], &[0, 0, 0, 0], "pt must stay at 0,0");
        assert_eq!(header[6], 0, "fNC stays unset");
        assert_eq!(parse_dropfiles(&bytes), Some(paths));
    }
}
