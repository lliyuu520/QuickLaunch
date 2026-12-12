//! Raw Win32 clipboard + screen access: read the current text/bitmap, watch the
//! sequence number, write text/bitmap back, and grab a screen region for the
//! screenshot fallback.
//!
//! The clipboard is a shared OS resource: every reader keeps its own
//! open/close window as short as possible and copies the data out first.

use windows_sys::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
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
fn with_open<T>(read: impl FnOnce() -> T) -> Option<T> {
    for attempt in 0..OPEN_RETRIES {
        if attempt > 0 {
            std::thread::sleep(OPEN_RETRY_DELAY);
        }
        if unsafe { OpenClipboard(std::ptr::null_mut()) } != 0 {
            let value = read();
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
fn read_bytes(format: u32) -> Option<Vec<u8>> {
    with_open(|| {
        let handle: HANDLE = unsafe { GetClipboardData(format) };
        if handle.is_null() {
            return None;
        }
        let global = handle as HGLOBAL;
        let size = unsafe { GlobalSize(global) };
        if size == 0 {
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
    let bytes = read_bytes(CF_UNICODETEXT as u32)?;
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

/// Files and folders copied in Explorer, as full paths. `None` when the
/// clipboard holds no file list (a plain text copy is not one).
pub fn read_files() -> Option<Vec<String>> {
    let bytes = read_bytes(CF_HDROP as u32)?;
    if bytes.len() < DROPFILES_SIZE {
        return None;
    }
    let offset = u32::from_le_bytes(bytes[0..4].try_into().ok()?) as usize;
    if offset >= bytes.len() {
        return None;
    }
    let wide: Vec<u16> = bytes[offset..]
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect();
    let files: Vec<String> = wide
        .split(|unit| *unit == 0)
        .take_while(|part| !part.is_empty())
        .map(String::from_utf16_lossy)
        .filter(|path| !path.trim().is_empty())
        .collect();
    if files.is_empty() {
        None
    } else {
        Some(files)
    }
}

/// Puts a file list (CF_HDROP) on the clipboard, the way Explorer does, so
/// "复制" on a file row can be pasted back into a folder or an upload box.
pub fn write_files(paths: &[String]) -> Result<(), String> {
    // DROPFILES + the double-NUL path list, all UTF-16.
    let mut units: Vec<u16> = vec![0; DROPFILES_SIZE / 2];
    units[0] = (DROPFILES_SIZE as u32) as u16; // pFiles
    units[1] = ((DROPFILES_SIZE as u32) >> 16) as u16;
    units[4] = 1; // fWide
    for path in paths {
        units.extend(path.encode_utf16());
        units.push(0);
    }
    units.push(0);
    let bytes: Vec<u8> = units.iter().flat_map(|unit| unit.to_le_bytes()).collect();
    with_open(|| unsafe {
        EmptyClipboard();
        put_block(CF_HDROP as u32, &bytes)
    })
    .unwrap_or_else(|| Err("剪贴板正被其他程序占用".into()))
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
        if let Some(bytes) = read_bytes(format) {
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
    let dib = read_bytes(CF_DIB as u32).ok_or("剪贴板图片正被其他程序占用")?;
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

/// Hands `bytes` to the open clipboard as `format`. The clipboard must already
/// be empty: several formats of one copy are written in a row, and emptying
/// again would throw the previous ones away. On failure the block is freed.
unsafe fn put_block(format: u32, bytes: &[u8]) -> Result<(), String> {
    let handle = alloc_block(bytes).ok_or("内存不足")?;
    if SetClipboardData(format, handle).is_null() {
        GlobalFree(handle);
        return Err("无法写入剪贴板".into());
    }
    Ok(())
}

/// Replaces the clipboard with an image as CF_DIB (which every Windows app
/// understands), plus the PNG format for apps that prefer it, so it can be
/// pasted into chats, editors and mail.
pub fn write_image_dib(path: &std::path::Path) -> Result<(), String> {
    let rgba = image::open(path).map_err(|e| format!("读取图片失败：{e}"))?.into_rgba8();
    let dib = crate::win::image_to_dib(&rgba).ok_or("图片无法转换")?;
    let mut png = Vec::new();
    if rgba
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .is_err()
    {
        png.clear();
    }
    let png_format = png_format();
    with_open(|| -> Result<(), String> {
        unsafe {
            EmptyClipboard();
            put_block(CF_DIB as u32, &dib)?;
            if let (false, Some(format)) = (png.is_empty(), png_format) {
                // Best effort: CF_DIB above is what every app reads, so a
                // PNG failure must not undo it.
                let _ = put_block(format, &png);
            }
            Ok(())
        }
    })
    .unwrap_or_else(|| Err("剪贴板正被其他程序占用".into()))
}

/// Replaces the clipboard contents with `text`. Blocks until the clipboard is
/// available, so call it only from a blocking context.
pub fn write_text(text: &str) -> Result<(), String> {
    let units: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let bytes: Vec<u8> = units.iter().flat_map(|unit| unit.to_le_bytes()).collect();
    with_open(|| unsafe {
        EmptyClipboard();
        put_block(CF_UNICODETEXT as u32, &bytes)
    })
    .unwrap_or_else(|| Err("剪贴板正被其他程序占用".into()))
}

/// Copies `text` to the clipboard. Unlike `write_text` this needs no further
/// action: pasting is done by the caller.
pub fn copy_text(text: &str) -> Result<(), String> {
    write_text(text)
}
