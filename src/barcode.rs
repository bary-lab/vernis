//! Zero-dependency ISO/IEC 15417 Code-128B analytical vector barcode encoder (`barcode#id "..."`).
//! Produces razor-sharp scalable vector bars with modulo-103 checksum for luxury product packaging,
//! vinyl catalog sleeves, museum tickets, and Swiss editorial posters.

use crate::error::{Result, VernisError};
use crate::vector::Path as VPath;

/// Code-128 symbol bar/space widths (`0..=105`), 6 elements each summing to 11 modules.
const PATTERNS: [[u8; 6]; 106] = [
    [2, 1, 2, 2, 2, 2], [2, 2, 2, 1, 2, 2], [2, 2, 2, 2, 2, 1], [1, 2, 1, 2, 2, 3],
    [1, 2, 1, 3, 2, 2], [1, 3, 1, 2, 2, 2], [1, 2, 2, 2, 1, 3], [1, 2, 2, 3, 1, 2],
    [1, 3, 2, 2, 1, 2], [2, 2, 1, 2, 1, 3], [2, 2, 1, 3, 1, 2], [2, 3, 1, 2, 1, 2],
    [1, 1, 2, 2, 3, 2], [1, 2, 2, 1, 3, 2], [1, 2, 2, 2, 3, 1], [1, 1, 3, 2, 2, 2],
    [1, 2, 3, 1, 2, 2], [1, 2, 3, 2, 2, 1], [2, 2, 3, 2, 1, 1], [2, 2, 1, 1, 3, 2],
    [2, 2, 1, 2, 3, 1], [2, 1, 3, 2, 1, 2], [2, 2, 3, 1, 1, 2], [3, 1, 2, 1, 3, 1],
    [3, 1, 1, 2, 2, 2], [3, 2, 1, 1, 2, 2], [3, 2, 1, 2, 2, 1], [3, 1, 2, 2, 1, 2],
    [3, 2, 2, 1, 1, 2], [3, 2, 2, 2, 1, 1], [2, 1, 2, 1, 2, 3], [2, 1, 2, 3, 2, 1],
    [2, 3, 2, 1, 2, 1], [1, 1, 1, 3, 2, 3], [1, 3, 1, 1, 2, 3], [1, 3, 1, 3, 2, 1],
    [1, 1, 2, 3, 1, 3], [1, 3, 2, 1, 1, 3], [1, 3, 2, 3, 1, 1], [2, 1, 1, 3, 1, 3],
    [2, 3, 1, 1, 1, 3], [2, 3, 1, 3, 1, 1], [1, 1, 2, 1, 3, 3], [1, 1, 2, 3, 3, 1],
    [1, 3, 2, 1, 3, 1], [1, 1, 3, 1, 2, 3], [1, 1, 3, 3, 2, 1], [1, 3, 3, 1, 2, 1],
    [3, 1, 3, 1, 2, 1], [2, 1, 1, 3, 3, 1], [2, 3, 1, 1, 3, 1], [2, 1, 3, 1, 1, 3],
    [2, 1, 3, 3, 1, 1], [2, 1, 3, 1, 3, 1], [3, 1, 1, 1, 2, 3], [3, 1, 1, 3, 2, 1],
    [3, 3, 1, 1, 2, 1], [3, 1, 2, 1, 1, 3], [3, 1, 2, 3, 1, 1], [3, 3, 2, 1, 1, 1],
    [3, 1, 4, 1, 1, 1], [2, 2, 1, 4, 1, 1], [4, 3, 1, 1, 1, 1], [1, 1, 1, 2, 2, 4],
    [1, 1, 1, 4, 2, 2], [1, 2, 1, 1, 2, 4], [1, 2, 1, 4, 2, 1], [1, 4, 1, 1, 2, 2],
    [1, 4, 1, 2, 2, 1], [1, 1, 2, 2, 1, 4], [1, 1, 2, 4, 1, 2], [1, 2, 2, 1, 1, 4],
    [1, 2, 2, 4, 1, 1], [1, 4, 2, 1, 1, 2], [1, 4, 2, 2, 1, 1], [2, 4, 1, 2, 1, 1],
    [2, 2, 1, 1, 1, 4], [4, 1, 3, 1, 1, 1], [2, 4, 1, 1, 1, 2], [1, 3, 4, 1, 1, 1],
    [1, 1, 1, 2, 4, 2], [1, 2, 1, 1, 4, 2], [1, 2, 1, 2, 4, 1], [1, 1, 4, 2, 1, 2],
    [1, 2, 4, 1, 1, 2], [1, 2, 4, 2, 1, 1], [4, 1, 1, 2, 1, 2], [4, 2, 1, 1, 1, 2],
    [4, 2, 1, 2, 1, 1], [2, 1, 2, 1, 4, 1], [2, 1, 4, 1, 2, 1], [4, 1, 2, 1, 2, 1],
    [1, 1, 1, 1, 4, 3], [1, 1, 1, 3, 4, 1], [1, 3, 1, 1, 4, 1], [1, 1, 4, 1, 1, 3],
    [1, 1, 4, 3, 1, 1], [4, 1, 1, 1, 1, 3], [4, 1, 1, 3, 1, 1], [1, 1, 3, 1, 4, 1],
    [1, 1, 4, 1, 3, 1], [3, 1, 1, 1, 4, 1], [4, 1, 1, 1, 3, 1], [2, 1, 1, 4, 1, 2],
    [2, 1, 1, 2, 1, 4], [2, 1, 1, 2, 3, 2],
];

const STOP_PATTERN: [u8; 7] = [2, 3, 3, 1, 1, 1, 2];

#[derive(Debug, Clone)]
pub struct Code128 {
    /// Alternating bar/space widths starting with a dark bar.
    pub runs: Vec<u8>,
    pub total_modules: usize,
}

impl Code128 {
    /// Encodes printable ASCII (`32..=126`) into a valid ISO/IEC 15417 Code-128B symbol.
    pub fn encode(data: &str) -> Result<Self> {
        if data.is_empty() {
            return Err(VernisError::Parse("Barcode data cannot be empty".into()));
        }
        let mut codes: Vec<usize> = Vec::with_capacity(data.len() + 2);
        // Start Code B = 104
        codes.push(104);
        let mut checksum: usize = 104;
        for (i, b) in data.bytes().enumerate() {
            let v = if (32..=126).contains(&b) {
                (b - 32) as usize
            } else {
                // Gracefully map non-ASCII / control bytes to space so templates never fail
                0usize
            };
            codes.push(v);
            checksum = (checksum + v * (i + 1)) % 103;
        }
        codes.push(checksum);

        let mut runs = Vec::with_capacity(codes.len() * 6 + 7);
        for c in codes {
            runs.extend_from_slice(&PATTERNS[c]);
        }
        runs.extend_from_slice(&STOP_PATTERN);
        let total_modules: usize = runs.iter().map(|&w| w as usize).sum();
        Ok(Self {
            runs,
            total_modules,
        })
    }

    /// Converts the barcode into an analytical vector `Path` scaled to `(x, y, w, h)`.
    pub fn to_path(&self, x: f32, y: f32, w: f32, h: f32) -> VPath {
        let mut p = VPath::new();
        if self.total_modules == 0 || w <= 0.0 || h <= 0.0 {
            return p;
        }
        let mod_w = w / self.total_modules as f32;
        let mut cursor = x;
        for (i, &run) in self.runs.iter().enumerate() {
            let rw = run as f32 * mod_w;
            if i % 2 == 0 {
                // Dark bar
                p.move_to(cursor, y);
                p.line_to(cursor + rw, y);
                p.line_to(cursor + rw, y + h);
                p.line_to(cursor, y + h);
                p.close();
            }
            cursor += rw;
        }
        p
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_code128_table_and_encode() {
        for (idx, pat) in PATTERNS.iter().enumerate() {
            let sum: u8 = pat.iter().sum();
            assert_eq!(sum, 11, "Code-128 pattern {idx} must sum to 11 modules");
            let dark_sum = pat[0] + pat[2] + pat[4];
            assert_eq!(dark_sum % 2, 0, "Code-128 pattern {idx} must have even bar parity");
        }
        let bc = Code128::encode("VRN-2026-042").unwrap();
        // Start(11) + 12 chars * 11 + Checksum(11) + Stop(13) = 167 modules
        assert_eq!(bc.total_modules, 11 + 12 * 11 + 11 + 13);
        let path = bc.to_path(0.0, 0.0, 220.0, 50.0);
        assert!(!path.cmds.is_empty());
    }
}
