use std::path::Path;
use std::sync::Arc;

use crate::canvas::Canvas;
use crate::color::Color;
use crate::error::{Result, VernisError};

/// Adobe / DaVinci Resolve `.cube` 3D LUT with tetrahedral interpolation.
#[derive(Debug, Clone)]
pub struct Lut3D {
    pub title: String,
    pub size: usize,
    pub domain_min: [f32; 3],
    pub domain_max: [f32; 3],
    /// Stored in `.cube` standard order: R varies fastest, then G, then B (`index = (b * size + g) * size + r`).
    pub table: Vec<[f32; 3]>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LevelsSpec {
    pub in_black: f32,
    pub gamma: f32,
    pub in_white: f32,
    pub out_black: f32,
    pub out_white: f32,
}

impl Default for LevelsSpec {
    fn default() -> Self {
        Self {
            in_black: 0.0,
            gamma: 1.0,
            in_white: 1.0,
            out_black: 0.0,
            out_white: 1.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VignetteSpec {
    /// Strength in `0.0..=1.5` (typical editorial: `0.25..0.55`).
    pub strength: f32,
    /// Normalized inner radius where darkening begins (`0.3..0.85`).
    pub radius: f32,
    /// Smoothness falloff (`0.15..0.8`).
    pub softness: f32,
    pub color: Color,
}

impl Default for VignetteSpec {
    fn default() -> Self {
        Self {
            strength: 0.35,
            radius: 0.55,
            softness: 0.45,
            color: Color::BLACK,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FilmGrainSpec {
    /// Grain intensity `0.0..=0.25` (subtle studio grain: `0.02..0.05`, analog editorial: `0.06..0.12`).
    pub amount: f32,
    /// Grain texel scale (`1.0` = crisp fine 35mm, `2.0` = chunky medium-format).
    pub size: f32,
    pub monochrome: bool,
    pub seed: u32,
}

impl Default for FilmGrainSpec {
    fn default() -> Self {
        Self {
            amount: 0.04,
            size: 1.0,
            monochrome: true,
            seed: 42,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ColorGrade {
    pub exposure: f32,
    pub brightness: f32,
    pub contrast: f32,
    pub levels: Option<LevelsSpec>,
    pub saturation: Option<f32>,
    pub vibrance: f32,
    pub temperature: f32,
    pub tint: f32,
    pub hue_rotate_deg: f32,
    pub duotone: Option<(Color, Color)>,
    pub vignette: Option<VignetteSpec>,
    pub grain: Option<FilmGrainSpec>,
    pub lut: Option<(Arc<Lut3D>, f32)>,
}

impl ColorGrade {
    pub fn is_noop(&self) -> bool {
        self.exposure.abs() < 1e-4
            && self.brightness.abs() < 1e-4
            && self.contrast.abs() < 1e-4
            && self.levels.is_none()
            && self.saturation.is_none_or(|s| (s - 1.0).abs() < 1e-4)
            && self.vibrance.abs() < 1e-4
            && self.temperature.abs() < 1e-4
            && self.tint.abs() < 1e-4
            && self.hue_rotate_deg.abs() < 1e-4
            && self.duotone.is_none()
            && self.vignette.is_none()
            && self.grain.is_none()
            && self.lut.is_none()
    }
}

impl Lut3D {
    pub fn from_cube_file(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)?;
        Self::from_cube_str(&text)
    }

    pub fn from_cube_str(text: &str) -> Result<Self> {
        let mut title = String::from("Untitled LUT");
        let mut size = 0usize;
        let mut domain_min = [0.0f32; 3];
        let mut domain_max = [1.0f32; 3];
        let mut table: Vec<[f32; 3]> = Vec::new();

        for raw_line in text.lines() {
            let line = raw_line.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            if let Some(rest) = line.strip_prefix("TITLE") {
                title = rest.trim().trim_matches('"').to_string();
            } else if let Some(rest) = line.strip_prefix("LUT_3D_SIZE") {
                size = rest
                    .trim()
                    .parse::<usize>()
                    .map_err(|_| VernisError::Parse(format!("Invalid LUT_3D_SIZE: '{line}'")))?;
                if !(2..=129).contains(&size) {
                    return Err(VernisError::Parse(format!(
                        "Unsupported LUT_3D_SIZE {size} (expected 2..=129)"
                    )));
                }
                table.reserve(size * size * size);
            } else if let Some(rest) = line.strip_prefix("DOMAIN_MIN") {
                domain_min = parse_vec3(rest)?;
            } else if let Some(rest) = line.strip_prefix("DOMAIN_MAX") {
                domain_max = parse_vec3(rest)?;
            } else if line.starts_with("LUT_1D_SIZE") {
                return Err(VernisError::Parse(
                    "1D .cube LUTs are not supported; expected LUT_3D_SIZE".into(),
                ));
            } else {
                let rgb = parse_vec3(line)?;
                table.push(rgb);
            }
        }

        let expected = size * size * size;
        if size == 0 || table.len() != expected {
            return Err(VernisError::Parse(format!(
                "Invalid .cube LUT: expected {expected} entries for size {size}, found {}",
                table.len()
            )));
        }

        Ok(Self {
            title,
            size,
            domain_min,
            domain_max,
            table,
        })
    }

    /// Generates a built-in curated cinema/editorial 17^3 3D LUT by preset name.
    pub fn from_preset(name: &str) -> Result<Self> {
        let key = name.trim().to_ascii_lowercase().replace('_', "-");
        let size = 17usize;
        let mut table = Vec::with_capacity(size * size * size);
        let denom = (size - 1) as f32;

        for bi in 0..size {
            let b = bi as f32 / denom;
            for gi in 0..size {
                let g = gi as f32 / denom;
                for ri in 0..size {
                    let r = ri as f32 / denom;
                    let out = match key.as_str() {
                        "kodak-portra" | "portra" => {
                            // Lifted velvety blacks, warm golden highlights, refined midtones
                            let s = |v: f32| {
                                let lifted = 0.025 + v * 0.96;
                                lifted + 0.04 * (lifted * std::f32::consts::PI).sin()
                            };
                            let rr = (s(r) * 1.03 + 0.015 * g).clamp(0.0, 1.0);
                            let gg = (s(g) * 1.00 + 0.008 * r).clamp(0.0, 1.0);
                            let bb = (s(b) * 0.94 + 0.03 * (1.0 - b)).clamp(0.0, 1.0);
                            [rr, gg, bb]
                        }
                        "cinestill-800t" | "cinestill" => {
                            // Cool cyan shadows, amber tungsten highlights
                            let l = 0.2126 * r + 0.7152 * g + 0.0722 * b;
                            let shadow = (1.0 - l).powf(1.6);
                            let high = l.powf(1.6);
                            let rr = (r * 0.96 - 0.06 * shadow + 0.11 * high).clamp(0.0, 1.0);
                            let gg = (g * 1.01 + 0.03 * shadow + 0.02 * high).clamp(0.0, 1.0);
                            let bb = (b * 1.04 + 0.09 * shadow - 0.07 * high).clamp(0.0, 1.0);
                            [rr, gg, bb]
                        }
                        "teal-orange" | "cinema" => {
                            let l = 0.2126 * r + 0.7152 * g + 0.0722 * b;
                            let sc = |v: f32| v * v * (3.0 - 2.0 * v);
                            let rr = (0.75 * r + 0.25 * sc(r) + 0.08 * l - 0.05 * (1.0 - l))
                                .clamp(0.0, 1.0);
                            let gg = (0.8 * g + 0.2 * sc(g) + 0.01 * (1.0 - l)).clamp(0.0, 1.0);
                            let bb = (0.75 * b + 0.25 * sc(b) + 0.09 * (1.0 - l) - 0.07 * l)
                                .clamp(0.0, 1.0);
                            [rr, gg, bb]
                        }
                        "fuji-velvia" | "velvia" => {
                            // Deep rich filmic contrast + emerald & warm magenta saturation
                            let sc = |v: f32| v * v * (3.0 - 2.0 * v) * 0.35 + v * 0.65;
                            let l = 0.2126 * r + 0.7152 * g + 0.0722 * b;
                            let rr = sc(l + (r - l) * 1.24).clamp(0.0, 1.0);
                            let gg = sc(l + (g - l) * 1.28).clamp(0.0, 1.0);
                            let bb = sc(l + (b - l) * 1.18).clamp(0.0, 1.0);
                            [rr, gg, bb]
                        }
                        "editorial-matte" | "matte" => {
                            // Luxury print matte curve: lifted toe, rolled-off peak highlights, warm paper tint
                            let matte = |v: f32| (0.045 + v * 0.89).clamp(0.0, 1.0);
                            let l = 0.2126 * r + 0.7152 * g + 0.0722 * b;
                            let rr = matte(l + (r - l) * 0.86 + 0.015).clamp(0.0, 1.0);
                            let gg = matte(l + (g - l) * 0.86 + 0.005).clamp(0.0, 1.0);
                            let bb = matte(l + (b - l) * 0.84 - 0.012).clamp(0.0, 1.0);
                            [rr, gg, bb]
                        }
                        "noir-silver" | "noir" => {
                            let l = (0.28 * r + 0.62 * g + 0.10 * b).clamp(0.0, 1.0);
                            let s = (l * l * (3.0 - 2.0 * l) * 0.6 + l * 0.4).clamp(0.0, 1.0);
                            // Subtle selenium cool-silver tint
                            [(s * 0.98).clamp(0.0, 1.0), s, (s * 1.03).clamp(0.0, 1.0)]
                        }
                        _ => {
                            return Err(VernisError::Parse(format!(
                                "Unknown LUT preset '{name}' (available: kodak-portra, cinestill-800t, teal-orange, fuji-velvia, editorial-matte, noir-silver)"
                            )));
                        }
                    };
                    table.push(out);
                }
            }
        }

        Ok(Self {
            title: format!("Vernis Preset: {key}"),
            size,
            domain_min: [0.0, 0.0, 0.0],
            domain_max: [1.0, 1.0, 1.0],
            table,
        })
    }

    /// Exports this LUT to standard Adobe `.cube` text format.
    pub fn to_cube_string(&self) -> String {
        let mut s = String::with_capacity(self.table.len() * 24 + 64);
        s.push_str(&format!("TITLE \"{}\"\n", self.title));
        s.push_str(&format!("LUT_3D_SIZE {}\n", self.size));
        s.push_str(&format!(
            "DOMAIN_MIN {:.4} {:.4} {:.4}\n",
            self.domain_min[0], self.domain_min[1], self.domain_min[2]
        ));
        s.push_str(&format!(
            "DOMAIN_MAX {:.4} {:.4} {:.4}\n",
            self.domain_max[0], self.domain_max[1], self.domain_max[2]
        ));
        for &[r, g, b] in &self.table {
            s.push_str(&format!("{r:.6} {g:.6} {b:.6}\n"));
        }
        s
    }

    #[inline]
    fn at(&self, r: usize, g: usize, b: usize) -> [f32; 3] {
        self.table[(b * self.size + g) * self.size + r]
    }

    /// High-precision tetrahedral interpolation (DaVinci Resolve / OpenColorIO standard).
    #[inline]
    pub fn sample_tetrahedral(&self, rgb: [f32; 3]) -> [f32; 3] {
        let n = (self.size - 1) as f32;
        let rn = ((rgb[0] - self.domain_min[0]) / (self.domain_max[0] - self.domain_min[0]).max(1e-6))
            .clamp(0.0, 1.0)
            * n;
        let gn = ((rgb[1] - self.domain_min[1]) / (self.domain_max[1] - self.domain_min[1]).max(1e-6))
            .clamp(0.0, 1.0)
            * n;
        let bn = ((rgb[2] - self.domain_min[2]) / (self.domain_max[2] - self.domain_min[2]).max(1e-6))
            .clamp(0.0, 1.0)
            * n;

        let r0 = (rn.floor() as usize).min(self.size - 1);
        let g0 = (gn.floor() as usize).min(self.size - 1);
        let b0 = (bn.floor() as usize).min(self.size - 1);
        let r1 = (r0 + 1).min(self.size - 1);
        let g1 = (g0 + 1).min(self.size - 1);
        let b1 = (b0 + 1).min(self.size - 1);

        let fr = rn - r0 as f32;
        let fg = gn - g0 as f32;
        let fb = bn - b0 as f32;

        let c000 = self.at(r0, g0, b0);
        let c111 = self.at(r1, g1, b1);

        let (c1, c2, w1, w2, w3) = if fr >= fg {
            if fg >= fb {
                // fr >= fg >= fb
                (self.at(r1, g0, b0), self.at(r1, g1, b0), fr - fg, fg - fb, fb)
            } else if fr >= fb {
                // fr >= fb > fg
                (self.at(r1, g0, b0), self.at(r1, g0, b1), fr - fb, fb - fg, fg)
            } else {
                // fb > fr >= fg
                (self.at(r0, g0, b1), self.at(r1, g0, b1), fb - fr, fr - fg, fg)
            }
        } else if fb > fg {
            // fb > fg > fr
            (self.at(r0, g0, b1), self.at(r0, g1, b1), fb - fg, fg - fr, fr)
        } else if fb > fr {
            // fg >= fb > fr
            (self.at(r0, g1, b0), self.at(r0, g1, b1), fg - fb, fb - fr, fr)
        } else {
            // fg > fr >= fb
            (self.at(r0, g1, b0), self.at(r1, g1, b0), fg - fr, fr - fb, fb)
        };

        let w0 = 1.0 - w1 - w2 - w3;
        [
            (w0 * c000[0] + w1 * c1[0] + w2 * c2[0] + w3 * c111[0]).clamp(0.0, 1.0),
            (w0 * c000[1] + w1 * c1[1] + w2 * c2[1] + w3 * c111[1]).clamp(0.0, 1.0),
            (w0 * c000[2] + w1 * c1[2] + w2 * c2[2] + w3 * c111[2]).clamp(0.0, 1.0),
        ]
    }
}

/// Applies the full color grading pipeline in parallel across all CPU cores.
pub fn apply_color_grade(canvas: &mut Canvas, grade: &ColorGrade) {
    if grade.is_noop() || canvas.width == 0 || canvas.height == 0 {
        return;
    }
    if crate::gpu::try_color_grade(canvas, grade) {
        return;
    }
    let w = canvas.width as f32;
    let h = canvas.height as f32;
    let exposure_mul = 2.0f32.powf(grade.exposure);
    let contrast_fac = if grade.contrast >= 0.0 {
        1.0 + grade.contrast * 1.5
    } else {
        (1.0 + grade.contrast).max(0.0)
    };
    let hue_rad = grade.hue_rotate_deg.to_radians();
    let (hue_sin, hue_cos) = hue_rad.sin_cos();
    let do_hue = grade.hue_rotate_deg.abs() > 1e-3;

    canvas.parallel_rows_mut(|y, row| {
        let ny = ((y as f32 + 0.5) / h) * 2.0 - 1.0;
        for (x, px) in row.chunks_exact_mut(4).enumerate() {
            let a8 = px[3];
            if a8 == 0 {
                continue;
            }
            let af = a8 as f32 / 255.0;
            let inv_a = 1.0 / af;
            let mut r = (px[0] as f32 / 255.0) * inv_a;
            let mut g = (px[1] as f32 / 255.0) * inv_a;
            let mut b = (px[2] as f32 / 255.0) * inv_a;

            // 1. Exposure + Brightness + Contrast
            if grade.exposure.abs() > 1e-4 {
                r *= exposure_mul;
                g *= exposure_mul;
                b *= exposure_mul;
            }
            if grade.brightness.abs() > 1e-4 {
                r += grade.brightness;
                g += grade.brightness;
                b += grade.brightness;
            }
            if grade.contrast.abs() > 1e-4 {
                r = (r - 0.5) * contrast_fac + 0.5;
                g = (g - 0.5) * contrast_fac + 0.5;
                b = (b - 0.5) * contrast_fac + 0.5;
            }

            // 2. Photoshop Levels
            if let Some(lv) = &grade.levels {
                let in_span = (lv.in_white - lv.in_black).max(1e-4);
                let inv_gamma = 1.0 / lv.gamma.clamp(0.1, 10.0);
                let out_span = lv.out_white - lv.out_black;
                let map_lv = |v: f32| {
                    let t = ((v - lv.in_black) / in_span).clamp(0.0, 1.0).powf(inv_gamma);
                    (lv.out_black + t * out_span).clamp(0.0, 1.0)
                };
                r = map_lv(r);
                g = map_lv(g);
                b = map_lv(b);
            }

            // 3. White Balance (Temperature & Tint)
            if grade.temperature.abs() > 1e-4 || grade.tint.abs() > 1e-4 {
                r += grade.temperature * 0.14 + grade.tint * 0.05;
                g -= grade.tint * 0.08;
                b -= grade.temperature * 0.14 - grade.tint * 0.05;
            }

            // 4. Saturation & Smart Vibrance
            if let Some(sat) = grade.saturation
                && (sat - 1.0).abs() > 1e-4
            {
                let l = 0.2126 * r + 0.7152 * g + 0.0722 * b;
                r = l + (r - l) * sat;
                g = l + (g - l) * sat;
                b = l + (b - l) * sat;
            }
            if grade.vibrance.abs() > 1e-4 {
                let mx = r.max(g).max(b);
                let mn = r.min(g).min(b);
                let cur_sat = mx - mn;
                let boost = 1.0 + grade.vibrance * (1.0 - cur_sat);
                let l = 0.2126 * r + 0.7152 * g + 0.0722 * b;
                r = l + (r - l) * boost;
                g = l + (g - l) * boost;
                b = l + (b - l) * boost;
            }

            // 5. Hue rotation (Rodrigues around luma axis (1,1,1)/sqrt(3))
            if do_hue {
                let [nr, ng, nb] = rotate_hue_rgb(r, g, b, hue_cos, hue_sin);
                r = nr;
                g = ng;
                b = nb;
            }

            r = r.clamp(0.0, 1.0);
            g = g.clamp(0.0, 1.0);
            b = b.clamp(0.0, 1.0);

            // 6. Duotone Gradient Map
            if let Some((dark, light)) = &grade.duotone {
                let l = (0.2126 * r + 0.7152 * g + 0.0722 * b).clamp(0.0, 1.0);
                let mapped = dark.lerp(*light, l);
                r = mapped.r;
                g = mapped.g;
                b = mapped.b;
            }

            // 7. 3D LUT (Tetrahedral)
            if let Some((lut, intensity)) = &grade.lut {
                let graded = lut.sample_tetrahedral([r, g, b]);
                let t = intensity.clamp(0.0, 1.0);
                r += (graded[0] - r) * t;
                g += (graded[1] - g) * t;
                b += (graded[2] - b) * t;
            }

            // 8. Optical Vignette
            if let Some(vig) = &grade.vignette {
                let nx = ((x as f32 + 0.5) / w) * 2.0 - 1.0;
                let dist = (nx * nx + ny * ny).sqrt();
                let edge0 = vig.radius;
                let edge1 = (vig.radius + vig.softness.max(0.05)).max(edge0 + 0.01);
                let t = ((dist - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
                let smooth = t * t * (3.0 - 2.0 * t);
                let mix = (smooth * vig.strength).clamp(0.0, 1.0);
                r = r * (1.0 - mix) + vig.color.r * mix;
                g = g * (1.0 - mix) + vig.color.g * mix;
                b = b * (1.0 - mix) + vig.color.b * mix;
            }

            // 9. Photographic Midtone-Weighted Film Grain
            if let Some(gr) = &grade.grain
                && gr.amount > 1e-4
            {
                let scale = gr.size.max(0.5);
                let gx = (x as f32 / scale).floor() as u32;
                let gy = (y as f32 / scale).floor() as u32;
                let l = 0.2126 * r + 0.7152 * g + 0.0722 * b;
                // Silver-halide response peaks in midtones, rolls off softly in blacks & whites
                let weight = (0.35 + 2.6 * l * (1.0 - l)).min(1.0) * gr.amount;
                if gr.monochrome {
                    let n = tri_noise(gx, gy, gr.seed) * weight;
                    r += n;
                    g += n;
                    b += n;
                } else {
                    r += tri_noise(gx, gy, gr.seed) * weight;
                    g += tri_noise(gx, gy, gr.seed.wrapping_add(1013)) * weight;
                    b += tri_noise(gx, gy, gr.seed.wrapping_add(2027)) * weight;
                }
            }

            px[0] = (r.clamp(0.0, 1.0) * af * 255.0 + 0.5) as u8;
            px[1] = (g.clamp(0.0, 1.0) * af * 255.0 + 0.5) as u8;
            px[2] = (b.clamp(0.0, 1.0) * af * 255.0 + 0.5) as u8;
        }
    });
}

#[inline]
fn rotate_hue_rgb(r: f32, g: f32, b: f32, cos_a: f32, sin_a: f32) -> [f32; 3] {
    let k = 1.0 / 3.0;
    let sq = (1.0f32 / 3.0).sqrt();
    let m00 = cos_a + (1.0 - cos_a) * k;
    let m01 = k * (1.0 - cos_a) - sq * sin_a;
    let m02 = k * (1.0 - cos_a) + sq * sin_a;
    let m10 = k * (1.0 - cos_a) + sq * sin_a;
    let m11 = cos_a + k * (1.0 - cos_a);
    let m12 = k * (1.0 - cos_a) - sq * sin_a;
    let m20 = k * (1.0 - cos_a) - sq * sin_a;
    let m21 = k * (1.0 - cos_a) + sq * sin_a;
    let m22 = cos_a + k * (1.0 - cos_a);
    [
        r * m00 + g * m01 + b * m02,
        r * m10 + g * m11 + b * m12,
        r * m20 + g * m21 + b * m22,
    ]
}

/// Triangular-distributed pseudo-random noise in `[-1.0, 1.0]` (resembles Gaussian grain without harsh uniform hiss).
#[inline]
fn tri_noise(x: u32, y: u32, seed: u32) -> f32 {
    let u1 = hash_u01(x, y, seed);
    let u2 = hash_u01(x.wrapping_add(17), y.wrapping_add(31), seed.wrapping_add(7919));
    u1 - u2
}

#[inline]
fn hash_u01(x: u32, y: u32, seed: u32) -> f32 {
    let mut h = x
        .wrapping_mul(374_761_393)
        .wrapping_add(y.wrapping_mul(668_265_263))
        .wrapping_add(seed.wrapping_mul(1_442_695_041));
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    h ^= h >> 16;
    (h & 0x00FF_FFFF) as f32 / 16_777_215.0
}

fn parse_vec3(s: &str) -> Result<[f32; 3]> {
    let nums: Vec<f32> = s
        .split_whitespace()
        .map(|tok| {
            tok.parse::<f32>()
                .map_err(|_| VernisError::Parse(format!("Invalid LUT float '{tok}'")))
        })
        .collect::<Result<Vec<_>>>()?;
    if nums.len() != 3 {
        return Err(VernisError::Parse(format!(
            "Expected 3 floats in .cube line, got '{}'",
            s
        )));
    }
    Ok([nums[0], nums[1], nums[2]])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_lut_preset_cube_roundtrip_and_tetrahedral() {
        let lut = Lut3D::from_preset("kodak-portra").unwrap();
        let cube_txt = lut.to_cube_string();
        let parsed = Lut3D::from_cube_str(&cube_txt).unwrap();
        assert_eq!(parsed.size, 17);
        let mid = parsed.sample_tetrahedral([0.5, 0.5, 0.5]);
        assert!(mid[0] > mid[2]); // warm golden bias
    }

    #[test]
    fn test_color_grade_pipeline() {
        let mut c = Canvas::filled(64, 64, Color::from_rgb8(120, 120, 120));
        let lut = Arc::new(Lut3D::from_preset("cinestill-800t").unwrap());
        let grade = ColorGrade {
            contrast: 0.2,
            vignette: Some(VignetteSpec::default()),
            grain: Some(FilmGrainSpec::default()),
            lut: Some((lut, 0.8)),
            ..Default::default()
        };
        apply_color_grade(&mut c, &grade);
        // Corners darkened by vignette compared to center
        let center_l = c.get_pixel(32, 32).r as u32 + c.get_pixel(32, 32).g as u32;
        let corner_l = c.get_pixel(1, 1).r as u32 + c.get_pixel(1, 1).g as u32;
        assert!(center_l > corner_l);
    }
}
