pub mod png;

use std::path::Path;

use crate::canvas::Canvas;
use crate::error::{Result, VernisError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageFormat {
    Png,
    Jpeg,
    Webp,
    Svg,
}

impl ImageFormat {
    pub fn from_path(path: &Path) -> Option<Self> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        match ext.as_str() {
            "png" => Some(Self::Png),
            "jpg" | "jpeg" => Some(Self::Jpeg),
            "webp" => Some(Self::Webp),
            "svg" => Some(Self::Svg),
            _ => None,
        }
    }
}

pub fn save_canvas(canvas: &Canvas, path: &Path, quality: u8) -> Result<()> {
    let fmt = ImageFormat::from_path(path).unwrap_or(ImageFormat::Png);
    let _ = quality;
    match fmt {
        ImageFormat::Png => {
            let bytes = png::encode_png(canvas)?;
            std::fs::write(path, bytes)?;
            Ok(())
        }
        _ => Err(VernisError::Codec(format!(
            "Format {fmt:?} coming in v0.3.0 / v0.10.0"
        ))),
    }
}

pub fn load_image(path: &Path) -> Result<Canvas> {
    let bytes = std::fs::read(path)?;
    if bytes.starts_with(&[137, 80, 78, 71]) {
        return png::decode_png(&bytes);
    }
    Err(VernisError::Codec(format!(
        "Unsupported image format for {}",
        path.display()
    )))
}
