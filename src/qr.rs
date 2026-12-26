//! Zero-dependency ISO/IEC 18004 QR Code encoder (Byte mode, Versions 1–6, Error Correction Level M)
//! with Reed-Solomon GF(256), BCH(15,5) format bits, optimal 8-mask selection, and analytical vector output.

use crate::error::{Result, VernisError};
use crate::vector::Path as VPath;

#[derive(Debug, Clone)]
pub struct QrMatrix {
    pub size: usize,
    /// Row-major `size * size` dark module flags (`true` = dark).
    pub modules: Vec<bool>,
}

struct VersionSpec {
    size: usize,
    data_cw: usize,
    blocks: usize,
    ec_per_block: usize,
    align: &'static [usize],
}

const VERSIONS_M: [VersionSpec; 6] = [
    VersionSpec { size: 21, data_cw: 16, blocks: 1, ec_per_block: 10, align: &[] },
    VersionSpec { size: 25, data_cw: 28, blocks: 1, ec_per_block: 16, align: &[6, 18] },
    VersionSpec { size: 29, data_cw: 44, blocks: 1, ec_per_block: 26, align: &[6, 22] },
    VersionSpec { size: 33, data_cw: 64, blocks: 2, ec_per_block: 18, align: &[6, 26] },
    VersionSpec { size: 37, data_cw: 86, blocks: 2, ec_per_block: 24, align: &[6, 30] },
    VersionSpec { size: 41, data_cw: 108, blocks: 4, ec_per_block: 16, align: &[6, 34] },
];

impl QrMatrix {
    /// Encodes `payload` (UTF-8 / URL up to 106 bytes) into a scannable Level-M QR matrix.
    pub fn encode(payload: &str) -> Result<Self> {
        let bytes = payload.as_bytes();
        // Byte mode overhead: 4 bits mode + 8 bits length = 12 bits (+ up to 4 terminator bits = 2 bytes)
        let needed_cw = bytes.len() + 2;
        let spec = VERSIONS_M
            .iter()
            .find(|v| v.data_cw >= needed_cw)
            .ok_or_else(|| {
                VernisError::Parse(format!(
                    "QR payload too long ({} bytes, max 106 bytes for V1-V6 Level M)",
                    bytes.len()
                ))
            })?;

        // 1. Build data bit stream: mode(0100) + len(8b) + payload + terminator + 0xEC/0x11 padding
        let mut bits: Vec<bool> = Vec::with_capacity(spec.data_cw * 8);
        push_bits(&mut bits, 0b0100, 4);
        push_bits(&mut bits, bytes.len() as u32, 8);
        for &b in bytes {
            push_bits(&mut bits, b as u32, 8);
        }
        let max_bits = spec.data_cw * 8;
        let term = (max_bits - bits.len()).min(4);
        push_bits(&mut bits, 0, term);
        while bits.len() % 8 != 0 {
            bits.push(false);
        }
        let mut data_cw = Vec::with_capacity(spec.data_cw);
        for chunk in bits.chunks_exact(8) {
            let mut val = 0u8;
            for &bit in chunk {
                val = (val << 1) | u8::from(bit);
            }
            data_cw.push(val);
        }
        let pad_bytes = [0xECu8, 0x11u8];
        let mut pi = 0usize;
        while data_cw.len() < spec.data_cw {
            data_cw.push(pad_bytes[pi & 1]);
            pi += 1;
        }

        // 2. Split into blocks, compute Reed-Solomon EC codewords, and interleave
        let data_per_block = spec.data_cw / spec.blocks;
        let mut data_blocks: Vec<&[u8]> = Vec::with_capacity(spec.blocks);
        let mut ec_blocks: Vec<Vec<u8>> = Vec::with_capacity(spec.blocks);
        let gen_poly = rs_generator(spec.ec_per_block);
        for b in 0..spec.blocks {
            let slice = &data_cw[b * data_per_block..(b + 1) * data_per_block];
            data_blocks.push(slice);
            ec_blocks.push(rs_remainder(slice, &gen_poly));
        }

        let mut final_cw = Vec::with_capacity(spec.data_cw + spec.blocks * spec.ec_per_block);
        for i in 0..data_per_block {
            for blk in &data_blocks {
                final_cw.push(blk[i]);
            }
        }
        for i in 0..spec.ec_per_block {
            for blk in &ec_blocks {
                final_cw.push(blk[i]);
            }
        }

        // 3. Place function patterns (finder, separators, timing, alignment, dark module, format reserve)
        let n = spec.size;
        let mut base = vec![false; n * n];
        let mut is_func = vec![false; n * n];
        draw_function_patterns(&mut base, &mut is_func, n, spec.align);

        // 4. Zig-zag place codewords into non-function modules
        place_codewords(&mut base, &is_func, n, &final_cw);

        // 5. Try all 8 ISO mask patterns and pick lowest penalty score
        let mut best_modules = Vec::new();
        let mut best_penalty = u32::MAX;
        for mask in 0..8u8 {
            let mut cand = base.clone();
            apply_mask(&mut cand, &is_func, n, mask);
            draw_format_bits(&mut cand, n, mask);
            let pen = penalty_score(&cand, n);
            if pen < best_penalty {
                best_penalty = pen;
                best_modules = cand;
            }
        }

        Ok(Self {
            size: n,
            modules: best_modules,
        })
    }

    #[inline]
    pub fn get(&self, x: usize, y: usize) -> bool {
        self.modules[y * self.size + x]
    }

    /// Converts the QR matrix into an analytical vector `VPath` inside `(x, y, w, h)`.
    /// `dot_radius` in `0.0..=0.5` rounds data modules into modern squircle/pill dots while
    /// preserving crisp high-scannability finder patterns.
    pub fn to_path(&self, x: f32, y: f32, w: f32, h: f32, dot_radius: f32) -> VPath {
        let side = w.min(h);
        let ox = x + (w - side) * 0.5;
        let oy = y + (h - side) * 0.5;
        let cell = side / (self.size as f32);
        let r = (cell * dot_radius.clamp(0.0, 0.48)).min(cell * 0.48);
        let mut path = VPath::new();

        for my in 0..self.size {
            for mx in 0..self.size {
                if !self.get(mx, my) {
                    continue;
                }
                let px = ox + (mx as f32) * cell;
                let py = oy + (my as f32) * cell;
                let is_finder = (mx < 7 && my < 7)
                    || (mx >= self.size - 7 && my < 7)
                    || (mx < 7 && my >= self.size - 7);
                if r <= 0.15 || is_finder {
                    // Slight 0.02 overlap prevents hairline seams between adjacent finder modules
                    let eps = if is_finder { 0.02 * cell } else { 0.0 };
                    let sub = VPath::rect(px - eps, py - eps, cell + eps * 2.0, cell + eps * 2.0);
                    path.cmds.extend_from_slice(&sub.cmds);
                } else {
                    let gap = cell * 0.06;
                    let s = (cell - gap * 2.0).max(0.5);
                    let sub = VPath::rounded_rect(px + gap, py + gap, s, s, [r; 4], 0.5);
                    path.cmds.extend_from_slice(&sub.cmds);
                }
            }
        }
        path
    }
}

fn push_bits(out: &mut Vec<bool>, val: u32, len: usize) {
    for i in (0..len).rev() {
        out.push(((val >> i) & 1) != 0);
    }
}

fn gf_mul(mut a: u8, mut b: u8) -> u8 {
    let mut res = 0u8;
    for _ in 0..8 {
        if (b & 1) != 0 {
            res ^= a;
        }
        let hi = (a & 0x80) != 0;
        a <<= 1;
        if hi {
            a ^= 0x1D; // x^8 + x^4 + x^3 + x^2 + 1 (0x11D)
        }
        b >>= 1;
    }
    res
}

fn rs_generator(degree: usize) -> Vec<u8> {
    let mut poly = vec![0u8; degree];
    poly[degree - 1] = 1;
    let mut root = 1u8;
    for _ in 0..degree {
        for j in 0..degree {
            poly[j] = gf_mul(poly[j], root);
            if j + 1 < degree {
                poly[j] ^= poly[j + 1];
            }
        }
        root = gf_mul(root, 0x02);
    }
    poly
}

fn rs_remainder(data: &[u8], gen_poly: &[u8]) -> Vec<u8> {
    let mut rem = vec![0u8; gen_poly.len()];
    for &b in data {
        let factor = b ^ rem[0];
        rem.rotate_left(1);
        *rem.last_mut().unwrap() = 0;
        for (r, &g) in rem.iter_mut().zip(gen_poly.iter()) {
            *r ^= gf_mul(g, factor);
        }
    }
    rem
}

fn draw_function_patterns(m: &mut [bool], f: &mut [bool], n: usize, align: &[usize]) {
    let set = |m: &mut [bool], f: &mut [bool], x: usize, y: usize, dark: bool| {
        m[y * n + x] = dark;
        f[y * n + x] = true;
    };

    // Timing patterns
    for i in 0..n {
        set(m, f, 6, i, i % 2 == 0);
        set(m, f, i, 6, i % 2 == 0);
    }

    // 3 Finder patterns + 1-module white separator
    for (fx, fy) in [(3isize, 3isize), (n as isize - 4, 3), (3, n as isize - 4)] {
        for dy in -4..=4isize {
            for dx in -4..=4isize {
                let x = fx + dx;
                let y = fy + dy;
                if x >= 0 && x < n as isize && y >= 0 && y < n as isize {
                    let dist = dx.abs().max(dy.abs());
                    let dark = dist != 2 && dist != 4;
                    set(m, f, x as usize, y as usize, dark);
                }
            }
        }
    }

    // Alignment patterns
    for &ay in align {
        for &ax in align {
            if (ax == 6 && ay == 6) || (ax == 6 && ay == n - 7) || (ax == n - 7 && ay == 6) {
                continue;
            }
            for dy in -2..=2isize {
                for dx in -2..=2isize {
                    let dist = dx.abs().max(dy.abs());
                    set(
                        m,
                        f,
                        (ax as isize + dx) as usize,
                        (ay as isize + dy) as usize,
                        dist != 1,
                    );
                }
            }
        }
    }

    // Reserve format info strips + fixed dark module
    for i in 0..9 {
        if i != 6 {
            f[8 * n + i] = true;
            f[i * n + 8] = true;
        }
    }
    for i in 0..8 {
        f[8 * n + (n - 1 - i)] = true;
        f[(n - 1 - i) * n + 8] = true;
    }
    set(m, f, 8, n - 8, true);
}

fn place_codewords(m: &mut [bool], f: &[bool], n: usize, cw: &[u8]) {
    let mut bit_idx = 0usize;
    let total_bits = cw.len() * 8;
    let mut right = n as isize - 1;
    let mut upward = true;

    while right >= 1 {
        if right == 6 {
            right -= 1;
        }
        for step in 0..n {
            let y = if upward { n - 1 - step } else { step };
            for dx in 0..2isize {
                let x = (right - dx) as usize;
                if !f[y * n + x] {
                    let dark = if bit_idx < total_bits {
                        ((cw[bit_idx >> 3] >> (7 - (bit_idx & 7))) & 1) != 0
                    } else {
                        false
                    };
                    m[y * n + x] = dark;
                    bit_idx += 1;
                }
            }
        }
        right -= 2;
        upward = !upward;
    }
}

fn apply_mask(m: &mut [bool], f: &[bool], n: usize, mask: u8) {
    for y in 0..n {
        for x in 0..n {
            if f[y * n + x] {
                continue;
            }
            let invert = match mask {
                0 => (x + y) % 2 == 0,
                1 => y % 2 == 0,
                2 => x % 3 == 0,
                3 => (x + y) % 3 == 0,
                4 => (y / 2 + x / 3) % 2 == 0,
                5 => (x * y) % 2 + (x * y) % 3 == 0,
                6 => (((x * y) % 2 + (x * y) % 3) % 2) == 0,
                _ => (((x + y) % 2 + (x * y) % 3) % 2) == 0,
            };
            if invert {
                m[y * n + x] = !m[y * n + x];
            }
        }
    }
}

fn draw_format_bits(m: &mut [bool], n: usize, mask: u8) {
    // EC Level M = 0b00
    let data = mask as u32;
    let mut rem = data;
    for _ in 0..10 {
        rem = (rem << 1) ^ ((rem >> 9) * 0x537);
    }
    let bits = ((data << 10) | rem) ^ 0x5412;

    // First copy around top-left finder
    for i in 0..6 {
        m[i * n + 8] = ((bits >> i) & 1) != 0;
    }
    m[7 * n + 8] = ((bits >> 6) & 1) != 0;
    m[8 * n + 8] = ((bits >> 7) & 1) != 0;
    m[8 * n + 7] = ((bits >> 8) & 1) != 0;
    for i in 9..15 {
        m[8 * n + (14 - i)] = ((bits >> i) & 1) != 0;
    }

    // Second copy split across bottom-left and top-right
    for i in 0..8 {
        m[8 * n + (n - 1 - i)] = ((bits >> i) & 1) != 0;
    }
    for i in 8..15 {
        m[(n - 15 + i) * n + 8] = ((bits >> i) & 1) != 0;
    }
}

fn penalty_score(m: &[bool], n: usize) -> u32 {
    let mut score = 0u32;
    // N1: 5+ consecutive same-color modules in rows & cols
    for y in 0..n {
        let mut run_col = m[y * n];
        let mut run_len = 1u32;
        for x in 1..n {
            if m[y * n + x] == run_col {
                run_len += 1;
            } else {
                if run_len >= 5 {
                    score += run_len - 2;
                }
                run_col = m[y * n + x];
                run_len = 1;
            }
        }
        if run_len >= 5 {
            score += run_len - 2;
        }
    }
    for x in 0..n {
        let mut run_col = m[x];
        let mut run_len = 1u32;
        for y in 1..n {
            if m[y * n + x] == run_col {
                run_len += 1;
            } else {
                if run_len >= 5 {
                    score += run_len - 2;
                }
                run_col = m[y * n + x];
                run_len = 1;
            }
        }
        if run_len >= 5 {
            score += run_len - 2;
        }
    }
    // N2: 2x2 same-color blocks
    for y in 0..n - 1 {
        for x in 0..n - 1 {
            let c = m[y * n + x];
            if c == m[y * n + x + 1] && c == m[(y + 1) * n + x] && c == m[(y + 1) * n + x + 1] {
                score += 3;
            }
        }
    }
    // N4: dark ratio balance
    let dark = m.iter().filter(|&&b| b).count();
    let pct = (dark * 100) / (n * n);
    let dev = pct.abs_diff(50) / 5;
    score += (dev as u32) * 10;
    score
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transform::Transform2D;
    use crate::vector::FillRule;

    #[test]
    fn test_qr_encode_and_vector_rasterize() {
        let qr = QrMatrix::encode("https://vernis.dev/release-v3").unwrap();
        assert_eq!(qr.size, 29); // 29 bytes -> Version 3 (29x29)
        // Top-left finder corners must be dark
        assert!(qr.get(0, 0) && qr.get(6, 0) && qr.get(0, 6) && qr.get(3, 3));
        assert!(!qr.get(1, 1));
        let path = qr.to_path(0.0, 0.0, 145.0, 145.0, 0.3);
        let mask = path.rasterize_mask(145, 145, FillRule::NonZero, &Transform2D::IDENTITY);
        let lit = mask.data.iter().filter(|&&v| v > 128).count();
        assert!(lit > 4000);
    }
}
