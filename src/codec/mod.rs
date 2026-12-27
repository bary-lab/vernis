pub mod apng;
pub mod gif;
pub mod jpeg;
pub mod pdf;
pub mod png;
pub mod svg_export;
pub mod webp;

use std::path::Path;

use crate::canvas::Canvas;
use crate::error::{Result, VernisError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageFormat {
    Png,
    Jpeg,
    Webp,
    Svg,
    Pdf,
}

impl ImageFormat {
    pub fn from_path(path: &Path) -> Option<Self> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        match ext.as_str() {
            "png" => Some(Self::Png),
            "jpg" | "jpeg" => Some(Self::Jpeg),
            "webp" => Some(Self::Webp),
            "svg" => Some(Self::Svg),
            "pdf" => Some(Self::Pdf),
            _ => None,
        }
    }
}

pub fn encode_canvas(canvas: &Canvas, fmt: ImageFormat, quality: u8) -> Result<Vec<u8>> {
    match fmt {
        ImageFormat::Png => png::encode_png(canvas),
        ImageFormat::Jpeg => jpeg::encode_jpeg(canvas, quality),
        ImageFormat::Webp => webp::encode_webp(canvas),
        ImageFormat::Pdf => pdf::encode_pdf(canvas, &pdf::PdfOptions::default()),
        ImageFormat::Svg => Err(VernisError::Codec(
            "SVG requires scene vector export (`export_svg`)".into(),
        )),
    }
}

pub fn save_canvas(canvas: &Canvas, path: &Path, quality: u8) -> Result<()> {
    let fmt = ImageFormat::from_path(path).unwrap_or(ImageFormat::Png);
    let bytes = encode_canvas(canvas, fmt, quality)?;
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, bytes)?;
    Ok(())
}

pub fn decode_image_bytes(bytes: &[u8]) -> Result<Canvas> {
    if bytes.len() >= 8 && bytes[0..8] == [137, 80, 78, 71, 13, 10, 26, 10] {
        return png::decode_png(bytes);
    }
    if bytes.len() >= 3 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF {
        return jpeg::decode_jpeg(bytes);
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return webp::decode_webp(bytes);
    }
    Err(VernisError::Codec(
        "Unrecognized image header (expected PNG, JPEG, or WebP)".into(),
    ))
}

pub fn load_image(path: &Path) -> Result<Canvas> {
    let bytes = std::fs::read(path)?;
    decode_image_bytes(&bytes)
}
