use jpeg_encoder::{ColorType, Encoder};
use zune_jpeg::zune_core::bytestream::ZCursor;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;
use zune_jpeg::JpegDecoder;

use crate::canvas::Canvas;
use crate::error::{Result, VernisError};

pub fn encode_jpeg(canvas: &Canvas, quality: u8) -> Result<Vec<u8>> {
    if canvas.width == 0 || canvas.height == 0 {
        return Err(VernisError::Codec("Cannot encode 0-sized JPEG".into()));
    }
    if canvas.width > u16::MAX as u32 || canvas.height > u16::MAX as u32 {
        return Err(VernisError::Codec(
            "JPEG dimensions exceed 65535px limit".into(),
        ));
    }
    // Flatten transparent pixels over black (premultiplied RGB already represents over-black!)
    let pixels = (canvas.width as usize) * (canvas.height as usize);
    let mut rgb = Vec::with_capacity(pixels * 3);
    for px in canvas.data.chunks_exact(4) {
        rgb.push(px[0]);
        rgb.push(px[1]);
        rgb.push(px[2]);
    }
    let mut out = Vec::new();
    let encoder = Encoder::new(&mut out, quality.clamp(1, 100));
    encoder
        .encode(&rgb, canvas.width as u16, canvas.height as u16, ColorType::Rgb)
        .map_err(|e| VernisError::Codec(format!("JPEG encode failed: {e}")))?;
    Ok(out)
}

pub fn decode_jpeg(bytes: &[u8]) -> Result<Canvas> {
    let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGBA);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(bytes), options);
    let pixels = decoder
        .decode()
        .map_err(|e| VernisError::Codec(format!("JPEG decode failed: {e:?}")))?;
    let info = decoder
        .info()
        .ok_or_else(|| VernisError::Codec("Missing JPEG header info".into()))?;
    let w = info.width as u32;
    let h = info.height as u32;
    Ok(Canvas::from_straight_rgba8(w, h, &pixels))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::Color;

    #[test]
    fn test_jpeg_roundtrip() {
        let c = Canvas::filled(32, 32, Color::from_rgb8(200, 100, 50));
        let jpg = encode_jpeg(&c, 92).unwrap();
        let dec = decode_jpeg(&jpg).unwrap();
        assert_eq!(dec.width, 32);
        assert_eq!(dec.height, 32);
        let p = dec.get_pixel(16, 16);
        assert!((p.r as i32 - 200).abs() <= 6);
        assert!((p.g as i32 - 100).abs() <= 6);
        assert!((p.b as i32 - 50).abs() <= 6);
    }
}
