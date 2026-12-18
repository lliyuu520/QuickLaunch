//!QR code generation: text to matrix, matrix to PNG.
//!
//! Text is encoded as UTF-8 bytes (the crate's `QrCode::new` does that for
//! `&[u8]`), error correction starts at M and falls back to L when the text
//! does not fit, so digits/uppercase still use the compact modes.

use serde::Serialize;

/// Error correction level exposed to the frontend.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum QrEcc {
    L,
    M,
}

/// QR modules, row-major, `size * size` booleans (true = dark).
#[derive(Clone)]
pub struct QrMatrix {
    pub size: usize,
    pub version: u8,
    pub ecc: QrEcc,
    pub modules: Vec<bool>,
}

impl QrMatrix {
    /// The modules as `"0"`/`"1"` digits, row-major.
    pub fn modules_string(&self) -> String {
        self.modules
            .iter()
            .map(|dark| if *dark { '1' } else { '0' })
            .collect()
    }

    /// `(column, row)` is dark. Out-of-range reads are light.
    pub fn is_dark(&self, column: usize, row: usize) -> bool {
        column < self.size && row < self.size && self.modules[row * self.size + column]
    }
}

/// Builds the matrix for `text`: M first, then L. `None` when even L cannot
/// hold the payload; the caller turns that into a human error.
pub fn build(text: &str) -> Option<QrMatrix> {
    let bytes = text.as_bytes();
    for (ecc, level) in [(QrEcc::M, qrcode::EcLevel::M), (QrEcc::L, qrcode::EcLevel::L)] {
        let Ok(code) = qrcode::QrCode::with_error_correction_level(bytes, level) else {
            continue;
        };
        let size = code.width();
        let version = ((size - 17) / 4) as u8;
        let modules = code
            .to_colors()
            .into_iter()
            .map(|color| color == qrcode::Color::Dark)
            .collect();
        return Some(QrMatrix { size, version, ecc, modules });
    }
    None
}

/// Renders the matrix as a PNG (RGBA) with a 4-module quiet zone, each module
/// `scale` pixels. Dark modules are black (#000), light ones white (#fff).
pub fn to_png(matrix: &QrMatrix, scale: u32) -> Result<Vec<u8>, String> {
    const QUIET: u32 = 4;
    let modules = matrix.size as u32;
    let side = modules + QUIET * 2;
    let pixels = side.checked_mul(scale).ok_or("二维码尺寸过大")?;
    if pixels == 0 || pixels > 16_384 {
        return Err("二维码尺寸超出范围".into());
    }
    let mut image = image::RgbaImage::from_pixel(pixels, pixels, image::Rgba([255, 255, 255, 255]));
    for row in 0..modules {
        for column in 0..modules {
            if !matrix.is_dark(column as usize, row as usize) {
                continue;
            }
            let x0 = (column + QUIET) * scale;
            let y0 = (row + QUIET) * scale;
            for y in y0..y0 + scale {
                for x in x0..x0 + scale {
                    image.put_pixel(x, y, image::Rgba([0, 0, 0, 255]));
                }
            }
        }
    }
    let mut png = Vec::new();
    image
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .map_err(|e| format!("PNG 编码失败：{e}"))?;
    Ok(png)
}

/// What the frontend needs to draw and describe a QR code.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QrResult {
    pub size: usize,
    pub version: u8,
    pub ecc: QrEcc,
    /// Row-major `"0"`/`"1"` digits.
    pub modules: String,
    /// UTF-8 byte length of the encoded text.
    pub bytes: usize,
    /// The text actually encoded (after note snippets are expanded).
    pub text: String,
}

/// Encodes `text` into the frontend result shape. The message names the byte
/// count so the user knows how much to trim.
pub fn result_for(text: String) -> Result<QrResult, String> {
    let bytes = text.len();
    let matrix = build(&text)
        .ok_or_else(|| format!("内容太长，单个二维码放不下（{bytes} 字节）"))?;
    Ok(QrResult {
        size: matrix.size,
        version: matrix.version,
        ecc: matrix.ecc,
        modules: matrix.modules_string(),
        bytes,
        text,
    })
}

/// Scale that makes the PNG about `side` pixels across (at least 1).
pub fn scale_for(matrix: &QrMatrix, side: u32) -> u32 {
    ((side as f32 / matrix.size as f32).ceil() as u32).clamp(1, 8)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode(matrix: &QrMatrix) -> String {
        let img = image::GrayImage::from_fn(matrix.size as u32, matrix.size as u32, |x, y| {
            image::Luma([if matrix.is_dark(x as usize, y as usize) { 0 } else { 255 }])
        });
        let mut prepared = rqrr::PreparedImage::prepare(img);
        let grids = prepared.detect_grids();
        assert_eq!(grids.len(), 1, "one QR code expected");
        let (_, content) = grids[0].decode().expect("decode");
        content
    }

    #[test]
    fn url_round_trips() {
        let matrix = build("https://example.com/a?b=1").unwrap();
        assert_eq!(decode(&matrix), "https://example.com/a?b=1");
    }

    #[test]
    fn chinese_utf8_round_trips() {
        let text = "你好世界，测试二维码";
        let matrix = build(text).unwrap();
        assert_eq!(decode(&matrix), text);
    }

    #[test]
    fn emoji_and_newline_round_trip() {
        let text = "🚀 Wi-Fi\n密码123";
        let matrix = build(text).unwrap();
        assert_eq!(decode(&matrix), text);
    }

    #[test]
    fn long_text_falls_back_to_l() {
        // ~2500 bytes of ASCII: too big for M (2331 bytes), fits L (2953).
        let text = "a".repeat(2500);
        let matrix = build(&text).unwrap();
        assert_eq!(matrix.ecc, QrEcc::L);
        // Decode from a real PNG (with quiet zone) rather than the raw grid:
        // rqrr needs the quiet zone to find the finder patterns cleanly.
        let png = to_png(&matrix, 3).unwrap();
        let img = image::load_from_memory(&png).unwrap().to_luma8();
        let mut prepared = rqrr::PreparedImage::prepare(img);
        let grids = prepared.detect_grids();
        assert_eq!(grids.len(), 1, "one QR code expected");
        let (_, content) = grids[0].decode().expect("decode");
        assert_eq!(content, text);
    }

    #[test]
    fn too_long_is_none() {
        assert!(build(&"a".repeat(3000)).is_none());
        let error = result_for("a".repeat(3000)).unwrap_err();
        assert!(error.contains("太长"), "unexpected error: {error}");
    }

    #[test]
    fn png_has_expected_magic_and_size() {
        let matrix = build("hello").unwrap();
        let png = to_png(&matrix, 2).unwrap();
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        let image = image::load_from_memory(&png).unwrap();
        let expected = (matrix.size as u32 + 8) * 2;
        assert_eq!(image.width(), expected);
        assert_eq!(image.height(), expected);
    }

    #[test]
    fn quiet_zone_is_white_and_modules_are_black() {
        let matrix = build("hello").unwrap();
        let png = to_png(&matrix, 1).unwrap();
        let image = image::load_from_memory(&png).unwrap().to_rgba8();
        // Top-left pixel is inside the quiet zone.
        assert_eq!(image.get_pixel(0, 0).0, [255, 255, 255, 255]);
        // The finder pattern's top-left module sits one quiet zone in.
        assert_eq!(image.get_pixel(4, 4).0, [0, 0, 0, 255]);
    }

    #[test]
    fn version_matches_size() {
        let matrix = build("hello").unwrap();
        assert_eq!(matrix.size, 17 + 4 * matrix.version as usize);
    }
}
