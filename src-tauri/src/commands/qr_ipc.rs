//! QR code commands: matrix/PNG generation, copying the image, saving a PNG.
use tauri::AppHandle;

use crate::clipboard;
use crate::notes;

// ---------------------------------------------------------------------------
// QR codes: text to matrix / PNG, copy image, save as file
// ---------------------------------------------------------------------------

/// Text to QR code (matrix + metadata). Error correction is M, falling back
/// to L when the text does not fit.
#[tauri::command]
pub fn build_qr(text: String) -> Result<crate::qr::QrResult, String> {
    crate::qr::result_for(text)
}

/// A note's QR code: the note content with `{date}` / `{time}` / `{clipboard}`
/// expanded, exactly like copying the note.
#[tauri::command]
pub fn build_note_qr(note_id: String) -> Result<crate::qr::QrResult, String> {
    let note = notes::store()
        .get(&note_id)
        .ok_or_else(|| "便签不存在".to_string())?;
    crate::qr::result_for(notes::expanded_content(&note))
}

/// Copies the QR view's source text to the clipboard and marks the write, so
/// the clipboard history does not record it as a fresh copy.
#[tauri::command]
pub async fn copy_qr_text(app: AppHandle, text: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
        crate::win_clip::write_text(&app, &text)?;
        clipboard::store().mark_own_write();
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Puts the QR image on the clipboard (CF_DIB + PNG) so it can be pasted into
/// chats. Marks the write so the clipboard history does not record it.
#[tauri::command]
pub async fn copy_qr_image(app: AppHandle, text: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
        let matrix = crate::qr::build(&text)
            .ok_or_else(|| format!("内容太长，单个二维码放不下（{} 字节）", text.len()))?;
        let png = crate::qr::to_png(&matrix, crate::qr::scale_for(&matrix, 600))?;
        let rgba = image::load_from_memory(&png)
            .map_err(|e| format!("二维码图片解码失败：{e}"))?
            .to_rgba8();
        crate::win_clip::write_rgba_dib(&app, &rgba)?;
        clipboard::store().mark_own_write();
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Saves the QR image as a PNG. The path comes from the native save dialog
/// only, never from the frontend. `Ok(None)` when the user cancels.
#[tauri::command]
pub async fn save_qr_png(
    window: tauri::WebviewWindow,
    text: String,
) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;

    let matrix = crate::qr::build(&text)
        .ok_or_else(|| format!("内容太长，单个二维码放不下（{} 字节）", text.len()))?;
    let png = crate::qr::to_png(&matrix, crate::qr::scale_for(&matrix, 800))?;

    let (tx, mut rx) = tauri::async_runtime::channel::<Option<std::path::PathBuf>>(1);
    window
        .dialog()
        .file()
        .set_parent(&window)
        .set_title("另存为 PNG")
        .set_file_name("qr.png")
        .add_filter("PNG 图片", &["png"])
        .save_file(move |picked| {
            // Sync callback: send() is async; try_send delivers immediately.
            let _ = tx.try_send(picked.and_then(|p| p.into_path().ok()));
        });
    let Some(path) = rx.recv().await else {
        return Err("对话框意外关闭".to_string());
    };
    let Some(path) = path else {
        return Ok(None);
    };
    let path = if path.extension().is_none() {
        path.with_extension("png")
    } else {
        path
    };
    std::fs::write(&path, &png).map_err(|e| format!("保存失败：{e}"))?;
    Ok(Some(path.display().to_string()))
}
