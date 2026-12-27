//! Pure-Rust Animated PNG (APNG) encoder reusing `miniz_oxide` (zero new dependencies).
//! Emits spec-compliant `IHDR` + `acTL` + `fcTL`/`IDAT` + dirty-rect delta `fcTL`/`fdAT` + `IEND`
//! chunks so static backgrounds stay ultra-compact while animations play seamlessly everywhere.

use crate::canvas::Canvas;
use crate::error::{Result, VernisError};

const PNG_SIG: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];

/// Encodes a non-empty sequence of same-size `Canvas` frames into a looping APNG byte stream.
/// `fps` controls frame delay (`1..=60`), `num_plays = 0` loops infinitely.
pub fn encode_apng(frames: &[Canvas], fps: u16, num_plays: u32) -> Result<Vec<u8>> {
    if frames.is_empty() {
        return Err(VernisError::Codec("Cannot encode APNG with 0 frames".into()));
    }
    let w = frames[0].width;
    let h = frames[0].height;
    if w == 0 || h == 0 {
        return Err(VernisError::Codec("Cannot encode 0-sized APNG".into()));
    }
    for (i, f) in frames.iter().enumerate() {
        if f.width != w || f.height != h {
            return Err(VernisError::Codec(format!(
                "APNG frame {i} dimensions ({}x{}) differ from frame 0 ({w}x{h})",
                f.width, f.height
            )));
        }
    }

    let all_opaque = frames
        .iter()
        .all(|f| f.data.chunks_exact(4).all(|px| px[3] == 255));
    let color_type: u8 = if all_opaque { 2 } else { 6 };
    let delay_num: u16 = 1;
    let delay_den: u16 = fps.clamp(1, 60);

    let mut out = Vec::with_capacity((w as usize) * (h as usize) * 2);
    out.extend_from_slice(&PNG_SIG);

    // IHDR
    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&w.to_be_bytes());
    ihdr[4..8].copy_from_slice(&h.to_be_bytes());
    ihdr[8] = 8;
    ihdr[9] = color_type;
    ihdr[10] = 0;
    ihdr[11] = 0;
    ihdr[12] = 0;
    write_chunk(&mut out, *b"IHDR", &ihdr);
    write_chunk(&mut out, *b"sRGB", &[0]);

    // acTL (Animation Control Chunk)
    let mut actl = [0u8; 8];
    actl[0..4].copy_from_slice(&(frames.len() as u32).to_be_bytes());
    actl[4..8].copy_from_slice(&num_plays.to_be_bytes());
    write_chunk(&mut out, *b"acTL", &actl);

    let mut seq = 0u32;

    // Frame 0: fcTL + IDAT (full canvas)
    let fctl0 = build_fctl(seq, w, h, 0, 0, delay_num, delay_den, 0, 0);
    seq += 1;
    write_chunk(&mut out, *b"fcTL", &fctl0);

    let z0 = compress_subrect(&frames[0], 0, 0, w, h, all_opaque);
    write_chunk(&mut out, *b"IDAT", &z0);

    // Subsequent frames: dirty-rect delta fcTL + fdAT
    for idx in 1..frames.len() {
        let (rx, ry, rw, rh) = if all_opaque {
            dirty_rect(&frames[idx - 1], &frames[idx])
        } else {
            (0, 0, w, h)
        };
        let fctl = build_fctl(seq, rw, rh, rx, ry, delay_num, delay_den, 0, 0);
        seq += 1;
        write_chunk(&mut out, *b"fcTL", &fctl);

        let z = compress_subrect(&frames[idx], rx, ry, rw, rh, all_opaque);
        let mut fdat = Vec::with_capacity(4 + z.len());
        fdat.extend_from_slice(&seq.to_be_bytes());
        seq += 1;
        fdat.extend_from_slice(&z);
        write_chunk(&mut out, *b"fdAT", &fdat);
    }

    write_chunk(&mut out, *b"IEND", &[]);
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
fn build_fctl(
    seq: u32,
    w: u32,
    h: u32,
    x_off: u32,
    y_off: u32,
    delay_num: u16,
    delay_den: u16,
    dispose_op: u8,
    blend_op: u8,
) -> [u8; 26] {
    let mut b = [0u8; 26];
    b[0..4].copy_from_slice(&seq.to_be_bytes());
    b[4..8].copy_from_slice(&w.to_be_bytes());
    b[8..12].copy_from_slice(&h.to_be_bytes());
    b[12..16].copy_from_slice(&x_off.to_be_bytes());
    b[16..20].copy_from_slice(&y_off.to_be_bytes());
    b[20..22].copy_from_slice(&delay_num.to_be_bytes());
    b[22..24].copy_from_slice(&delay_den.to_be_bytes());
    b[24] = dispose_op;
    b[25] = blend_op;
    b
}

/// Finds the tight bounding box `(x, y, w, h)` of pixels that changed between `prev` and `cur`.
/// Returns `(0, 0, 1, 1)` when frames are identical so APNG chunk count stays valid.
fn dirty_rect(prev: &Canvas, cur: &Canvas) -> (u32, u32, u32, u32) {
    let w = cur.width as usize;
    let h = cur.height as usize;
    let mut min_x = w;
    let mut min_y = h;
    let mut max_x = 0usize;
    let mut max_y = 0usize;
    let mut any = false;

    for y in 0..h {
        let row_off = y * w * 4;
        let rp = &prev.data[row_off..row_off + w * 4];
        let rc = &cur.data[row_off..row_off + w * 4];
        if rp == rc {
            continue;
        }
        let mut x0 = 0usize;
        while x0 < w && rp[x0 * 4..x0 * 4 + 4] == rc[x0 * 4..x0 * 4 + 4] {
            x0 += 1;
        }
        let mut x1 = w - 1;
        while x1 > x0 && rp[x1 * 4..x1 * 4 + 4] == rc[x1 * 4..x1 * 4 + 4] {
            x1 -= 1;
        }
        any = true;
        min_x = min_x.min(x0);
        max_x = max_x.max(x1);
        min_y = min_y.min(y);
        max_y = max_y.max(y);
    }

    if !any {
        (0, 0, 1, 1)
    } else {
        (
            min_x as u32,
            min_y as u32,
            (max_x - min_x + 1) as u32,
            (max_y - min_y + 1) as u32,
        )
    }
}

fn compress_subrect(canvas: &Canvas, rx: u32, ry: u32, rw: u32, rh: u32, opaque: bool) -> Vec<u8> {
    let straight_buf = if opaque {
        None
    } else {
        Some(canvas.to_straight_rgba8())
    };
    let pixels: &[u8] = straight_buf.as_deref().unwrap_or(&canvas.data);

    let bpp = if opaque { 3usize } else { 4usize };
    let stride = (rw as usize) * bpp;
    let row_len = stride + 1;
    let mut raw = vec![0u8; row_len * (rh as usize)];

    let mut prev_row = vec![0u8; stride];
    let mut cur_row = vec![0u8; stride];
    let mut sub_line = vec![0u8; stride];
    let mut paeth_line = vec![0u8; stride];
    let cw = canvas.width as usize;

    for dy in 0..(rh as usize) {
        let sy = (ry as usize) + dy;
        let src_start = (sy * cw + (rx as usize)) * 4;
        let src_row = &pixels[src_start..src_start + (rw as usize) * 4];
        if opaque {
            for (dst_px, src_px) in cur_row.chunks_exact_mut(3).zip(src_row.chunks_exact(4)) {
                dst_px[0] = src_px[0];
                dst_px[1] = src_px[1];
                dst_px[2] = src_px[2];
            }
        } else {
            cur_row.copy_from_slice(src_row);
        }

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

        let dst = &mut raw[dy * row_len..(dy + 1) * row_len];
        if score_paeth < score_sub {
            dst[0] = 4;
            dst[1..].copy_from_slice(&paeth_line);
        } else {
            dst[0] = 1;
            dst[1..].copy_from_slice(&sub_line);
        }
        std::mem::swap(&mut prev_row, &mut cur_row);
    }

    miniz_oxide::deflate::compress_to_vec_zlib(&raw, 6)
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
    let crc = crc32_chunk(&ctype, data);
    out.extend_from_slice(&crc.to_be_bytes());
}

fn crc32_chunk(ctype: &[u8; 4], data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in ctype.iter().chain(data.iter()) {
        crc ^= b as u32;
        for _ in 0..8 {
            if crc & 1 != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::decode_image_bytes;
    use crate::color::Color;

    #[test]
    fn test_apng_contains_actl_fctl_fdat_and_decodes_frame0() {
        let mut f0 = Canvas::filled(64, 48, Color::from_rgb8(10, 14, 28));
        let mut f1 = f0.clone();
        let mut f2 = f0.clone();
        // Paint a moving 12x12 bright square across frames
        for y in 12..24 {
            for x in 12..24 {
                f0.set_pixel(x, y, Color::from_rgb8(56, 189, 248).to_premul_rgba8());
                f1.set_pixel(x + 8, y, Color::from_rgb8(168, 85, 247).to_premul_rgba8());
                f2.set_pixel(x + 16, y, Color::from_rgb8(244, 114, 182).to_premul_rgba8());
            }
        }

        let bytes = encode_apng(&[f0, f1, f2], 12, 0).unwrap();
        assert!(bytes.starts_with(&PNG_SIG));
        assert!(bytes.windows(4).any(|w| w == b"acTL"));
        assert!(bytes.windows(4).any(|w| w == b"fcTL"));
        assert!(bytes.windows(4).any(|w| w == b"fdAT"));
        assert!(bytes.windows(4).any(|w| w == b"IEND"));
        // Verify acTL frame count == 3 and num_plays == 0
        let actl_pos = bytes.windows(4).position(|w| w == b"acTL").unwrap();
        let num_frames = u32::from_be_bytes(bytes[actl_pos + 4..actl_pos + 8].try_into().unwrap());
        let num_plays = u32::from_be_bytes(bytes[actl_pos + 8..actl_pos + 12].try_into().unwrap());
        assert_eq!(num_frames, 3);
        assert_eq!(num_plays, 0);
        // Frame 0 IDAT must decode cleanly as a standard fallback PNG
        let dec = decode_image_bytes(&bytes).unwrap();
        assert_eq!((dec.width, dec.height), (64, 48));
    }
}
