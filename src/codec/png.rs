use crate::canvas::Canvas;
use crate::error::{Result, VernisError};

const PNG_SIG: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];

/// Encodes a premultiplied RGBA8 `Canvas` into a compact, sRGB-tagged PNG byte stream.
pub fn encode_png(canvas: &Canvas) -> Result<Vec<u8>> {
    let w = canvas.width;
    let h = canvas.height;
    if w == 0 || h == 0 {
        return Err(VernisError::Codec("Cannot encode 0-sized PNG".into()));
    }
    // Fast path: when completely opaque (a == 255), premultiplied == straight RGBA8!
    let opaque = canvas.data.chunks_exact(4).all(|px| px[3] == 255);
    let straight_buf: Option<Vec<u8>> = if opaque {
        None
    } else {
        Some(canvas.to_straight_rgba8())
    };
    let pixels: &[u8] = straight_buf.as_deref().unwrap_or(&canvas.data);

    let (color_type, bpp): (u8, usize) = if opaque { (2, 3) } else { (6, 4) };
    let stride = (w as usize) * bpp;
    let out_row_len = stride + 1;
    let mut raw = vec![0u8; out_row_len * (h as usize)];

    // Parallel multi-core PNG scanline conversion + adaptive Sub(1) vs Paeth(4) filtering!
    let threads = crate::canvas::num_threads();
    let rows_per_chunk = (h as usize).div_ceil(threads).max(16);
    std::thread::scope(|s| {
        for (chunk_idx, out_band) in raw.chunks_mut(rows_per_chunk * out_row_len).enumerate() {
            let y0 = chunk_idx * rows_per_chunk;
            let band_rows = out_band.len() / out_row_len;
            s.spawn(move || {
                let mut prev_row = vec![0u8; stride];
                let mut cur_row = vec![0u8; stride];
                let mut sub_line = vec![0u8; stride];
                let mut paeth_line = vec![0u8; stride];

                if y0 > 0 {
                    fill_scanline(pixels, w as usize, y0 - 1, opaque, &mut prev_row);
                }

                for dy in 0..band_rows {
                    let y = y0 + dy;
                    fill_scanline(pixels, w as usize, y, opaque, &mut cur_row);

                    let mut score_sub = 0usize;
                    let mut score_paeth = 0usize;
                    for i in 0..stride {
                        let c = cur_row[i];
                        let a = if i >= bpp { cur_row[i - bpp] } else { 0 };
                        let b = prev_row[i];
                        let ul = if i >= bpp { prev_row[i - bpp] } else { 0 };
                        let vs = c.wrapping_sub(a);
                        let vp = c.wrapping_sub(paeth_predictor(a, b, ul));
                        sub_line[i] = vs;
                        paeth_line[i] = vp;
                        score_sub += (vs as i8).unsigned_abs() as usize;
                        score_paeth += (vp as i8).unsigned_abs() as usize;
                    }

                    let dst = &mut out_band[dy * out_row_len..(dy + 1) * out_row_len];
                    if score_paeth < score_sub {
                        dst[0] = 4;
                        dst[1..].copy_from_slice(&paeth_line);
                    } else {
                        dst[0] = 1;
                        dst[1..].copy_from_slice(&sub_line);
                    }
                    std::mem::swap(&mut prev_row, &mut cur_row);
                }
            });
        }
    });

    let compressed = miniz_oxide::deflate::compress_to_vec_zlib(&raw, 2);

    let mut out = Vec::with_capacity(compressed.len() + 128);
    out.extend_from_slice(&PNG_SIG);

    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&w.to_be_bytes());
    ihdr[4..8].copy_from_slice(&h.to_be_bytes());
    ihdr[8] = 8; // bit depth
    ihdr[9] = color_type;
    ihdr[10] = 0; // compression
    ihdr[11] = 0; // filter
    ihdr[12] = 0; // non-interlaced
    write_chunk(&mut out, *b"IHDR", &ihdr);
    write_chunk(&mut out, *b"sRGB", &[0]); // Perceptual rendering intent
    write_chunk(&mut out, *b"IDAT", &compressed);
    write_chunk(&mut out, *b"IEND", &[]);
    Ok(out)
}

#[inline]
fn fill_scanline(pixels: &[u8], w: usize, y: usize, opaque: bool, out: &mut [u8]) {
    let src_off = y * w * 4;
    if opaque {
        let s = &pixels[src_off..src_off + w * 4];
        for (dst_px, src_px) in out.chunks_exact_mut(3).zip(s.chunks_exact(4)) {
            dst_px[0] = src_px[0];
            dst_px[1] = src_px[1];
            dst_px[2] = src_px[2];
        }
    } else {
        out.copy_from_slice(&pixels[src_off..src_off + w * 4]);
    }
}

/// Decodes a PNG byte stream (RGBA, RGB, Gray, GrayAlpha, Indexed, 8/16-bit, Adam7) into a premultiplied `Canvas`.
pub fn decode_png(bytes: &[u8]) -> Result<Canvas> {
    if bytes.len() < 8 || bytes[0..8] != PNG_SIG {
        return Err(VernisError::Codec("Invalid PNG signature".into()));
    }
    let mut pos = 8usize;
    let mut width = 0u32;
    let mut height = 0u32;
    let mut bit_depth = 0u8;
    let mut color_type = 0u8;
    let mut interlace = 0u8;
    let mut idat = Vec::new();
    let mut palette: Vec<[u8; 3]> = Vec::new();
    let mut trns: Vec<u8> = Vec::new();

    while pos + 12 <= bytes.len() {
        let len = u32::from_be_bytes(bytes[pos..pos + 4].try_into().unwrap()) as usize;
        let ctype = &bytes[pos + 4..pos + 8];
        let data_start = pos + 8;
        let data_end = data_start + len;
        if data_end + 4 > bytes.len() {
            return Err(VernisError::Codec("Truncated PNG chunk".into()));
        }
        let chunk_data = &bytes[data_start..data_end];
        match ctype {
            b"IHDR" => {
                if chunk_data.len() != 13 {
                    return Err(VernisError::Codec("Invalid IHDR chunk length".into()));
                }
                width = u32::from_be_bytes(chunk_data[0..4].try_into().unwrap());
                height = u32::from_be_bytes(chunk_data[4..8].try_into().unwrap());
                bit_depth = chunk_data[8];
                color_type = chunk_data[9];
                interlace = chunk_data[12];
            }
            b"PLTE" => {
                for rgb in chunk_data.chunks_exact(3) {
                    palette.push([rgb[0], rgb[1], rgb[2]]);
                }
            }
            b"tRNS" => {
                trns.extend_from_slice(chunk_data);
            }
            b"IDAT" => {
                idat.extend_from_slice(chunk_data);
            }
            b"IEND" => break,
            _ => {}
        }
        pos = data_end + 4;
    }

    if width == 0 || height == 0 {
        return Err(VernisError::Codec("Missing PNG IHDR".into()));
    }

    let raw = miniz_oxide::inflate::decompress_to_vec_zlib(&idat)
        .map_err(|e| VernisError::Codec(format!("PNG inflate failed: {e:?}")))?;

    let channels: usize = match color_type {
        0 => 1,
        2 => 3,
        3 => 1,
        4 => 2,
        6 => 4,
        _ => {
            return Err(VernisError::Codec(format!(
                "Unsupported PNG color type {color_type}"
            )))
        }
    };
    let bits_per_pixel = channels * (bit_depth as usize);
    let bpp = bits_per_pixel.div_ceil(8).max(1);

    let mut straight = vec![0u8; (width as usize) * (height as usize) * 4];

    if interlace == 0 {
        decode_pass(
            &raw,
            width as usize,
            height as usize,
            bit_depth,
            color_type,
            bits_per_pixel,
            bpp,
            &palette,
            &trns,
            |x, y, px| {
                let di = (y * (width as usize) + x) * 4;
                straight[di..di + 4].copy_from_slice(&px);
            },
        )?;
    } else if interlace == 1 {
        // Adam7 7-pass interlace
        const X0: [usize; 7] = [0, 4, 0, 2, 0, 1, 0];
        const Y0: [usize; 7] = [0, 0, 4, 0, 2, 0, 1];
        const XS: [usize; 7] = [8, 8, 4, 4, 2, 2, 1];
        const YS: [usize; 7] = [8, 8, 8, 4, 4, 2, 2];
        let mut offset = 0usize;
        for p in 0..7 {
            let pw = (width as usize).saturating_sub(X0[p]).div_ceil(XS[p]);
            let ph = (height as usize).saturating_sub(Y0[p]).div_ceil(YS[p]);
            if pw == 0 || ph == 0 {
                continue;
            }
            let row_bytes = (pw * bits_per_pixel).div_ceil(8);
            let pass_bytes = (row_bytes + 1) * ph;
            if offset + pass_bytes > raw.len() {
                return Err(VernisError::Codec("Truncated Adam7 PNG data".into()));
            }
            decode_pass(
                &raw[offset..offset + pass_bytes],
                pw,
                ph,
                bit_depth,
                color_type,
                bits_per_pixel,
                bpp,
                &palette,
                &trns,
                |x, y, px| {
                    let gx = X0[p] + x * XS[p];
                    let gy = Y0[p] + y * YS[p];
                    let di = (gy * (width as usize) + gx) * 4;
                    straight[di..di + 4].copy_from_slice(&px);
                },
            )?;
            offset += pass_bytes;
        }
    } else {
        return Err(VernisError::Codec("Unsupported PNG interlace method".into()));
    }

    Ok(Canvas::from_straight_rgba8(width, height, &straight))
}

#[allow(clippy::too_many_arguments)]
fn decode_pass<F: FnMut(usize, usize, [u8; 4])>(
    raw: &[u8],
    w: usize,
    h: usize,
    bit_depth: u8,
    color_type: u8,
    bits_per_pixel: usize,
    bpp: usize,
    palette: &[[u8; 3]],
    trns: &[u8],
    mut emit: F,
) -> Result<()> {
    let row_bytes = (w * bits_per_pixel).div_ceil(8);
    if raw.len() < (row_bytes + 1) * h {
        return Err(VernisError::Codec("PNG scanline buffer too short".into()));
    }
    let mut prev = vec![0u8; row_bytes];
    let mut cur = vec![0u8; row_bytes];

    for y in 0..h {
        let base = y * (row_bytes + 1);
        let filter = raw[base];
        let src = &raw[base + 1..base + 1 + row_bytes];
        for i in 0..row_bytes {
            let a = if i >= bpp { cur[i - bpp] } else { 0 };
            let b = prev[i];
            let c = if i >= bpp { prev[i - bpp] } else { 0 };
            cur[i] = match filter {
                0 => src[i],
                1 => src[i].wrapping_add(a),
                2 => src[i].wrapping_add(b),
                3 => src[i].wrapping_add((((a as u16) + (b as u16)) >> 1) as u8),
                4 => src[i].wrapping_add(paeth_predictor(a, b, c)),
                _ => {
                    return Err(VernisError::Codec(format!(
                        "Invalid PNG filter type {filter}"
                    )))
                }
            };
        }

        for x in 0..w {
            let px = match (color_type, bit_depth) {
                (6, 8) => [cur[x * 4], cur[x * 4 + 1], cur[x * 4 + 2], cur[x * 4 + 3]],
                (2, 8) => [cur[x * 3], cur[x * 3 + 1], cur[x * 3 + 2], 255],
                (4, 8) => {
                    let g = cur[x * 2];
                    [g, g, g, cur[x * 2 + 1]]
                }
                (0, 8) => {
                    let g = cur[x];
                    [g, g, g, 255]
                }
                (6, 16) => [cur[x * 8], cur[x * 8 + 2], cur[x * 8 + 4], cur[x * 8 + 6]],
                (2, 16) => [cur[x * 6], cur[x * 6 + 2], cur[x * 6 + 4], 255],
                (4, 16) => {
                    let g = cur[x * 4];
                    [g, g, g, cur[x * 4 + 2]]
                }
                (0, 16) => {
                    let g = cur[x * 2];
                    [g, g, g, 255]
                }
                (3, 8) => {
                    let idx = cur[x] as usize;
                    let rgb = palette.get(idx).copied().unwrap_or([0, 0, 0]);
                    let a = trns.get(idx).copied().unwrap_or(255);
                    [rgb[0], rgb[1], rgb[2], a]
                }
                (3, bd) if bd == 1 || bd == 2 || bd == 4 => {
                    let ppb = 8 / (bd as usize);
                    let byte = cur[x / ppb];
                    let shift = 8 - (bd as usize) * ((x % ppb) + 1);
                    let mask = (1u8 << bd) - 1;
                    let idx = ((byte >> shift) & mask) as usize;
                    let rgb = palette.get(idx).copied().unwrap_or([0, 0, 0]);
                    let a = trns.get(idx).copied().unwrap_or(255);
                    [rgb[0], rgb[1], rgb[2], a]
                }
                (0, bd) if bd == 1 || bd == 2 || bd == 4 => {
                    let ppb = 8 / (bd as usize);
                    let byte = cur[x / ppb];
                    let shift = 8 - (bd as usize) * ((x % ppb) + 1);
                    let mask = (1u8 << bd) - 1;
                    let raw_v = (byte >> shift) & mask;
                    let g = ((raw_v as u16) * 255 / (mask as u16)) as u8;
                    [g, g, g, 255]
                }
                _ => {
                    return Err(VernisError::Codec(format!(
                        "Unsupported PNG format (type={color_type}, depth={bit_depth})"
                    )))
                }
            };
            emit(x, y, px);
        }
        prev.copy_from_slice(&cur);
    }
    Ok(())
}

#[inline]
fn paeth_predictor(a: u8, b: u8, c: u8) -> u8 {
    let a = a as i32;
    let b = b as i32;
    let c = c as i32;
    let p = a + b - c;
    let pa = (p - a).abs();
    let pb = (p - b).abs();
    let pc = (p - c).abs();
    if pa <= pb && pa <= pc {
        a as u8
    } else if pb <= pc {
        b as u8
    } else {
        c as u8
    }
}

fn write_chunk(out: &mut Vec<u8>, ctype: [u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(&ctype);
    out.extend_from_slice(data);
    let crc = crc32(&ctype, data);
    out.extend_from_slice(&crc.to_be_bytes());
}

fn crc32(ctype: &[u8; 4], data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in ctype.iter().chain(data.iter()) {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::Color;

    #[test]
    fn test_png_encode_decode_roundtrip() {
        let mut c = Canvas::new(32, 24);
        for y in 0..24 {
            for x in 0..32 {
                let col = Color::from_rgba8(
                    (x * 8) as u8,
                    (y * 10) as u8,
                    180,
                    if x < 16 { 255 } else { 180 },
                );
                c.set_pixel(x, y, col.to_premul_rgba8());
            }
        }
        let png = encode_png(&c).unwrap();
        let decoded = decode_png(&png).unwrap();
        assert_eq!(decoded.width, 32);
        assert_eq!(decoded.height, 24);
        assert_eq!(decoded.get_pixel(5, 5), c.get_pixel(5, 5));
        assert!((decoded.get_pixel(20, 10).r as i32 - c.get_pixel(20, 10).r as i32).abs() <= 1);
    }
}
