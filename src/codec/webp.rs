use std::io::Cursor;

use image_webp::{ColorType, WebPDecoder, WebPEncoder};

use crate::canvas::Canvas;
use crate::error::{Result, VernisError};

pub fn encode_webp(canvas: &Canvas) -> Result<Vec<u8>> {
    if canvas.width == 0 || canvas.height == 0 {
        return Err(VernisError::Codec("Cannot encode 0-sized WebP".into()));
    }
    let straight = canvas.to_straight_rgba8();
    let mut out = Vec::new();
    let encoder = WebPEncoder::new(&mut out);
    encoder
        .encode(&straight, canvas.width, canvas.height, ColorType::Rgba8)
        .map_err(|e| VernisError::Codec(format!("WebP encode failed: {e}")))?;
    Ok(out)
}

pub fn decode_webp(bytes: &[u8]) -> Result<Canvas> {
    let mut decoder = WebPDecoder::new(Cursor::new(bytes))
        .map_err(|e| VernisError::Codec(format!("WebP header decode failed: {e}")))?;
    let (w, h) = decoder.dimensions();
    let has_alpha = decoder.has_alpha();
    let buf_size = decoder
        .output_buffer_size()
        .ok_or_else(|| VernisError::Codec("WebP image dimensions overflow".into()))?;
    let mut raw = vec![0u8; buf_size];
    decoder
        .read_image(&mut raw)
        .map_err(|e| VernisError::Codec(format!("WebP decode failed: {e}")))?;
    if has_alpha {
        Ok(Canvas::from_straight_rgba8(w, h, &raw))
    } else {
        let mut rgba = Vec::with_capacity((w as usize) * (h as usize) * 4);
        for rgb in raw.chunks_exact(3) {
            rgba.extend_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
        }
        Ok(Canvas::from_straight_rgba8(w, h, &rgba))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::Color;

    #[test]
    fn test_webp_roundtrip() {
        let c = Canvas::filled(24, 24, Color::from_rgba8(80, 160, 240, 200));
        let webp = encode_webp(&c).unwrap();
        let dec = decode_webp(&webp).unwrap();
        assert_eq!(dec.width, 24);
        assert_eq!(dec.height, 24);
        let p = dec.get_pixel(12, 12);
        assert_eq!(p.a, 200);
        assert!((p.b as i32 - c.get_pixel(12, 12).b as i32).abs() <= 1);
    }
}
