//! Pure-Rust Animated GIF89a encoder (zero external dependencies) with adaptive median-cut
//! 256-color quantization, 5-5-5 RGB lookup cache, 2×2 Bayer ordered dithering,
//! `NETSCAPE2.0` infinite looping extension, and variable-width 9..12-bit LZW compression.

use crate::canvas::Canvas;
use crate::error::{Result, VernisError};

/// Encodes a non-empty sequence of same-size `Canvas` frames into a looping GIF89a byte stream.
pub fn encode_gif(frames: &[Canvas], fps: u16) -> Result<Vec<u8>> {
    if frames.is_empty() {
        return Err(VernisError::Codec("Cannot encode GIF with 0 frames".into()));
    }
    let w = frames[0].width;
    let h = frames[0].height;
    if w == 0 || h == 0 || w > u16::MAX as u32 || h > u16::MAX as u32 {
        return Err(VernisError::Codec(format!(
            "GIF dimensions ({w}x{h}) must be within 1..=65535"
        )));
    }
    for (i, f) in frames.iter().enumerate() {
        if f.width != w || f.height != h {
            return Err(VernisError::Codec(format!(
                "GIF frame {i} dimensions ({}x{}) differ from frame 0 ({w}x{h})",
                f.width, f.height
            )));
        }
    }

    let palette = build_median_cut_palette(frames);
    let lut = build_rgb555_lut(&palette);
    let delay_cs: u16 = ((100.0 / (fps.clamp(1, 50) as f32)).round() as u16).max(2);

    let mut out = Vec::with_capacity((w as usize) * (h as usize));
    // 1. GIF89a Header
    out.extend_from_slice(b"GIF89a");

    // 2. Logical Screen Descriptor (Global Color Table = 256 entries -> packed = 0xF7)
    out.extend_from_slice(&(w as u16).to_le_bytes());
    out.extend_from_slice(&(h as u16).to_le_bytes());
    out.push(0xF7); // GCT flag=1, color res=7 (8-bit), sort=0, size=7 (2^(7+1) = 256)
    out.push(0); // bg color index
    out.push(0); // pixel aspect ratio

    // 3. Global Color Table (256 * 3 bytes)
    for rgb in &palette {
        out.extend_from_slice(rgb);
    }

    // 4. NETSCAPE2.0 Application Extension (infinite loop count = 0)
    out.extend_from_slice(&[
        0x21, 0xFF, 0x0B, // Extension introducer, App Extension, block size 11
        b'N', b'E', b'T', b'S', b'C', b'A', b'P', b'E', b'2', b'.', b'0',
        0x03, 0x01, 0x00, 0x00, 0x00, // sub-block: loop forever (0x0000), terminator
    ]);

    // 5. Frames
    let mut indices = vec![0u8; (w as usize) * (h as usize)];
    for frame in frames {
        quantize_frame(frame, &lut, &mut indices);

        // Graphic Control Extension
        out.push(0x21);
        out.push(0xF9);
        out.push(0x04);
        out.push(0x04); // dispose = do not dispose (1), no transparency
        out.extend_from_slice(&delay_cs.to_le_bytes());
        out.push(0x00); // transparent index (unused)
        out.push(0x00); // terminator

        // Image Descriptor
        out.push(0x2C);
        out.extend_from_slice(&0u16.to_le_bytes()); // left
        out.extend_from_slice(&0u16.to_le_bytes()); // top
        out.extend_from_slice(&(w as u16).to_le_bytes());
        out.extend_from_slice(&(h as u16).to_le_bytes());
        out.push(0x00); // no local color table, non-interlaced

        // Image Data (LZW minimum code size = 8)
        out.push(8);
        let lzw = lzw_encode_8bit(&indices);
        for chunk in lzw.chunks(255) {
            out.push(chunk.len() as u8);
            out.extend_from_slice(chunk);
        }
        out.push(0x00); // block terminator
    }

    // 6. GIF Trailer
    out.push(0x3B);
    Ok(out)
}

/// Adaptive median-cut quantization producing a 256-color palette tailored to all frames.
fn build_median_cut_palette(frames: &[Canvas]) -> [[u8; 3]; 256] {
    let mut samples: Vec<[u8; 3]> = Vec::with_capacity(65_536);
    let total_px: usize = frames
        .iter()
        .map(|f| (f.width as usize) * (f.height as usize))
        .sum();
    let step = (total_px / 48_000).max(1);

    for f in frames {
        let straight = f.to_straight_rgba8();
        for px in straight.chunks_exact(4).step_by(step) {
            samples.push([px[0], px[1], px[2]]);
        }
    }

    let mut palette = [[0u8; 3]; 256];
    if samples.is_empty() {
        return palette;
    }

    let mut buckets: Vec<Vec<[u8; 3]>> = vec![samples];
    while buckets.len() < 256 {
        // Pick the splittable bucket with largest channel span * sqrt(len)
        let mut best_idx = None;
        let mut best_score = 0.0f32;
        let mut best_ch = 0usize;

        for (idx, b) in buckets.iter().enumerate() {
            if b.len() < 2 {
                continue;
            }
            let (ch, span) = widest_channel(b);
            if span == 0 {
                continue;
            }
            let score = (span as f32) * (b.len() as f32).sqrt();
            if score > best_score {
                best_score = score;
                best_idx = Some(idx);
                best_ch = ch;
            }
        }
        let Some(idx) = best_idx else {
            break;
        };
        let mut bucket = buckets.swap_remove(idx);
        bucket.sort_unstable_by_key(|c| c[best_ch]);
        let mid = bucket.len() / 2;
        let right = bucket.split_off(mid);
        buckets.push(bucket);
        buckets.push(right);
    }

    for (i, b) in buckets.iter().enumerate().take(256) {
        if b.is_empty() {
            continue;
        }
        let mut sr = 0u64;
        let mut sg = 0u64;
        let mut sb = 0u64;
        for c in b {
            sr += c[0] as u64;
            sg += c[1] as u64;
            sb += c[2] as u64;
        }
        let n = b.len() as u64;
        palette[i] = [
            ((sr + n / 2) / n) as u8,
            ((sg + n / 2) / n) as u8,
            ((sb + n / 2) / n) as u8,
        ];
    }
    palette
}

fn widest_channel(bucket: &[[u8; 3]]) -> (usize, u8) {
    let mut min_c = [255u8; 3];
    let mut max_c = [0u8; 3];
    for c in bucket {
        for ch in 0..3 {
            min_c[ch] = min_c[ch].min(c[ch]);
            max_c[ch] = max_c[ch].max(c[ch]);
        }
    }
    let spans = [
        max_c[0] - min_c[0],
        max_c[1] - min_c[1],
        max_c[2] - min_c[2],
    ];
    if spans[1] >= spans[0] && spans[1] >= spans[2] {
        (1, spans[1])
    } else if spans[0] >= spans[2] {
        (0, spans[0])
    } else {
        (2, spans[2])
    }
}

/// Precomputes a 5-5-5 bit RGB -> palette index lookup table (32 KiB) for O(1) quantization.
fn build_rgb555_lut(palette: &[[u8; 3]; 256]) -> Vec<u8> {
    let mut lut = vec![0u8; 32 * 32 * 32];
    for r5 in 0..32u32 {
        let r = ((r5 << 3) | (r5 >> 2)) as i32;
        for g5 in 0..32u32 {
            let g = ((g5 << 3) | (g5 >> 2)) as i32;
            for b5 in 0..32u32 {
                let b = ((b5 << 3) | (b5 >> 2)) as i32;
                let mut best_i = 0u8;
                let mut best_d = i32::MAX;
                for (pi, p) in palette.iter().enumerate() {
                    let dr = r - p[0] as i32;
                    let dg = g - p[1] as i32;
                    let db = b - p[2] as i32;
                    // Perceptually weighted squared RGB distance
                    let d = dr * dr * 2 + dg * dg * 4 + db * db;
                    if d < best_d {
                        best_d = d;
                        best_i = pi as u8;
                    }
                }
                lut[((r5 << 10) | (g5 << 5) | b5) as usize] = best_i;
            }
        }
    }
    lut
}

fn quantize_frame(frame: &Canvas, lut: &[u8], out: &mut [u8]) {
    // 2x2 Bayer ordered dither offsets (-3..+3) break gradient banding cleanly without frame flicker
    const BAYER: [[i32; 2]; 2] = [[-3, 1], [3, -1]];
    let straight = frame.to_straight_rgba8();
    let w = frame.width as usize;
    let h = frame.height as usize;

    for y in 0..h {
        let row_bayer = BAYER[y & 1];
        for x in 0..w {
            let idx = y * w + x;
            let o = idx * 4;
            let d = row_bayer[x & 1];
            let r5 = ((straight[o] as i32 + d).clamp(0, 255) as usize) >> 3;
            let g5 = ((straight[o + 1] as i32 + d).clamp(0, 255) as usize) >> 3;
            let b5 = ((straight[o + 2] as i32 + d).clamp(0, 255) as usize) >> 3;
            out[idx] = lut[(r5 << 10) | (g5 << 5) | b5];
        }
    }
}

/// Variable-width GIF LZW encoder (8-bit symbols, 9..=12-bit codes, open-addressed hash table).
fn lzw_encode_8bit(indices: &[u8]) -> Vec<u8> {
    const CLEAR: u16 = 256;
    const EOI: u16 = 257;
    const MAX_CODE: u16 = 4096;
    const HASH_SIZE: usize = 8192; // power-of-2 > 4096 for fast probing

    let mut out = Vec::with_capacity(indices.len() / 2 + 16);
    let mut bit_buf = 0u32;
    let mut bit_cnt = 0u32;

    let mut emit = |code: u16, width: u32, out: &mut Vec<u8>| {
        bit_buf |= (code as u32) << bit_cnt;
        bit_cnt += width;
        while bit_cnt >= 8 {
            out.push((bit_buf & 0xFF) as u8);
            bit_buf >>= 8;
            bit_cnt -= 8;
        }
    };

    // Hash table storing packed key `(prefix << 8) | suffix` and assigned code (0 = empty)
    let mut keys = vec![u32::MAX; HASH_SIZE];
    let mut vals = vec![0u16; HASH_SIZE];

    let mut next_code: u16 = 258;
    let mut code_size: u32 = 9;
    emit(CLEAR, code_size, &mut out);

    if indices.is_empty() {
        emit(EOI, code_size, &mut out);
        if bit_cnt > 0 {
            out.push((bit_buf & 0xFF) as u8);
        }
        return out;
    }

    let mut prefix = indices[0] as u16;

    for &sym in &indices[1..] {
        let key = ((prefix as u32) << 8) | (sym as u32);
        let mut slot = ((key.wrapping_mul(2_654_435_761)) as usize) & (HASH_SIZE - 1);
        let mut found = None;
        while keys[slot] != u32::MAX {
            if keys[slot] == key {
                found = Some(vals[slot]);
                break;
            }
            slot = (slot + 1) & (HASH_SIZE - 1);
        }

        if let Some(code) = found {
            prefix = code;
        } else {
            emit(prefix, code_size, &mut out);
            if next_code < MAX_CODE {
                keys[slot] = key;
                vals[slot] = next_code;
                next_code += 1;
                if next_code > (1u16 << code_size) && code_size < 12 {
                    code_size += 1;
                }
            } else {
                emit(CLEAR, code_size, &mut out);
                keys.fill(u32::MAX);
                next_code = 258;
                code_size = 9;
            }
            prefix = sym as u16;
        }
    }

    emit(prefix, code_size, &mut out);
    emit(EOI, code_size, &mut out);
    if bit_cnt > 0 {
        out.push((bit_buf & 0xFF) as u8);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::Color;

    #[test]
    fn test_gif89a_header_netscape_loop_and_trailer() {
        let mut f0 = Canvas::filled(48, 36, Color::from_rgb8(12, 16, 32));
        let mut f1 = Canvas::filled(48, 36, Color::from_rgb8(24, 18, 48));
        for y in 8..28 {
            for x in 10..38 {
                f0.set_pixel(x, y, Color::from_rgb8(99, 102, 241).to_premul_rgba8());
                f1.set_pixel(x, y, Color::from_rgb8(56, 189, 248).to_premul_rgba8());
            }
        }
        let bytes = encode_gif(&[f0, f1], 10).unwrap();
        assert!(bytes.starts_with(b"GIF89a"));
        assert!(bytes.windows(11).any(|w| w == b"NETSCAPE2.0"));
        assert_eq!(*bytes.last().unwrap(), 0x3B);
        // Must contain two Graphic Control Extensions (0x21 0xF9 0x04)
        let gce_count = bytes.windows(3).filter(|w| *w == [0x21, 0xF9, 0x04]).count();
        assert_eq!(gce_count, 2);
    }

    #[test]
    fn test_gif_lzw_roundtrip_across_code_width_transitions_and_resets() {
        // 12,000 pixels of pseudo-random + gradient patterns to force 9->10->11->12-bit growth & CLEAR resets
        let mut src = Vec::with_capacity(12_000);
        let mut s = 0x1234_5678u32;
        for i in 0..12_000usize {
            s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let v = if i % 5 == 0 {
                ((i / 3) & 0xFF) as u8
            } else {
                (s >> 24) as u8
            };
            src.push(v);
        }
        let encoded = lzw_encode_8bit(&src);

        // Textbook GIF LZW decoder
        let mut bit_pos = 0usize;
        let read_bits = |bp: &mut usize, w: usize| -> u16 {
            let mut val = 0u32;
            for k in 0..w {
                let byte = encoded[(*bp + k) / 8];
                let bit = (byte >> ((*bp + k) % 8)) & 1;
                val |= (bit as u32) << k;
            }
            *bp += w;
            val as u16
        };

        let mut dict: Vec<Vec<u8>> = (0..=255u8).map(|b| vec![b]).collect();
        dict.push(Vec::new()); // 256 CLEAR
        dict.push(Vec::new()); // 257 EOI
        let mut code_size = 9usize;
        let mut decoded = Vec::with_capacity(src.len());
        let mut prev: Option<Vec<u8>> = None;

        loop {
            let code = read_bits(&mut bit_pos, code_size);
            if code == 256 {
                dict.truncate(258);
                code_size = 9;
                prev = None;
                continue;
            }
            if code == 257 {
                break;
            }
            let entry = if (code as usize) < dict.len() {
                dict[code as usize].clone()
            } else {
                let mut e = prev.clone().expect("KwKwK requires prev");
                e.push(e[0]);
                e
            };
            decoded.extend_from_slice(&entry);
            if let Some(p) = prev {
                if dict.len() < 4096 {
                    let mut combined = p;
                    combined.push(entry[0]);
                    dict.push(combined);
                    if dict.len() == (1usize << code_size) && code_size < 12 {
                        code_size += 1;
                    }
                }
            }
            prev = Some(entry);
        }
        assert_eq!(decoded, src, "GIF LZW bitstream must decode bit-for-bit identically");
    }
}
