use std::f32::consts::TAU;
use std::sync::Arc;

use crate::canvas::Canvas;
use crate::color::{Color, PremulRgba8};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GradientStop {
    pub offset: f32,
    pub color: Color,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MeshPoint {
    /// Normalized position within the painted bounds (0.0..=1.0).
    pub x: f32,
    pub y: f32,
    /// Spread radius in normalized units (e.g., 0.35..0.9).
    pub radius: f32,
    pub color: Color,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ImageFit {
    #[default]
    Cover,
    Contain,
    Fill,
    Tile,
}

#[derive(Debug, Clone, Default)]
pub enum Paint {
    #[default]
    None,
    Solid(Color),
    LinearGradient {
        /// CSS-style angle in degrees (0 = bottom->top, 90 = left->right, 135 = TL->BR).
        angle_deg: f32,
        stops: Vec<GradientStop>,
    },
    RadialGradient {
        /// Normalized center `(0.5, 0.5)` and radii `(0.5, 0.5)`.
        cx: f32,
        cy: f32,
        rx: f32,
        ry: f32,
        stops: Vec<GradientStop>,
    },
    ConicGradient {
        cx: f32,
        cy: f32,
        start_angle_deg: f32,
        stops: Vec<GradientStop>,
    },
    MeshGradient {
        base: Color,
        points: Vec<MeshPoint>,
    },
    Image {
        image: Arc<Canvas>,
        fit: ImageFit,
        /// Focal alignment `(0.5, 0.5)` = centered.
        focal_x: f32,
        focal_y: f32,
    },
    DotGrid {
        color: Color,
        spacing: f32,
        radius: f32,
    },
    LineGrid {
        color: Color,
        spacing: f32,
        line_width: f32,
    },
    /// Anisotropic brushed metal micro-streak surface texture (titanium, aluminum, audio gear).
    BrushedMetal {
        base: Color,
        streak: Color,
        angle_deg: f32,
        contrast: f32,
    },
    /// Rotated editorial/risograph halftone dot screen.
    Halftone {
        bg: Color,
        dot: Color,
        spacing: f32,
        angle_deg: f32,
        ratio: f32,
    },
    /// Tactile fine-art cotton rag print paper texture.
    PaperGrain {
        base: Color,
        intensity: f32,
    },
    /// Subtle horizontal scanlines for futuristic/retro editorial cards.
    Scanlines {
        color: Color,
        spacing: f32,
        thickness: f32,
    },
    /// Domain-warped multi-octave fBm flowing liquid-silk / aurora ribbon backdrop.
    SilkWaves {
        base: Color,
        c1: Color,
        c2: Color,
        c3: Color,
        scale: f32,
        angle_deg: f32,
    },
    /// Anti-aliased generative architectural/acoustic topographic contour isoline field.
    Topography {
        bg: Color,
        line_color: Color,
        scale: f32,
        levels: f32,
        line_width: f32,
    },
    /// Shimmering liquid-glass optical caustic light-filament network.
    Caustics {
        base: Color,
        glow: Color,
        scale: f32,
        intensity: f32,
    },
    /// Volumetric atmospheric god-rays / radial studio light shafts.
    RayBurst {
        cx: f32,
        cy: f32,
        color: Color,
        rays: f32,
        twist: f32,
        softness: f32,
    },
    /// Photorealistic optical f/1.4 depth-of-field bokeh light field with bright lens rims.
    Bokeh {
        c1: Color,
        c2: Color,
        count: usize,
        min_r: f32,
        max_r: f32,
        seed: u32,
    },
}

/// Evaluates a `Paint` inside a target rectangle `(x, y, w, h)` with Interleaved Gradient Noise
/// dithering to prevent 8-bit gradient banding on deep dark backgrounds.
pub struct PaintSampler<'a> {
    pub paint: &'a Paint,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub opacity: f32,
    cos_a: f32,
    sin_a: f32,
    grad_len: f32,
    bokeh_orbs: Vec<(f32, f32, f32, Color, f32)>,
}

impl<'a> PaintSampler<'a> {
    pub fn new(paint: &'a Paint, x: f32, y: f32, w: f32, h: f32, opacity: f32) -> Self {
        let (cos_a, sin_a, grad_len) = match paint {
            Paint::LinearGradient { angle_deg, .. } => {
                // CSS linear-gradient angle: 0deg = up (0, -1), 90deg = right (1, 0), 180deg = down (0, 1)
                let rad = angle_deg.to_radians();
                let dx = rad.sin();
                let dy = -rad.cos();
                let len = (w.abs() * dx.abs() + h.abs() * dy.abs()).max(1e-4);
                (dx, dy, len)
            }
            Paint::BrushedMetal { angle_deg, .. }
            | Paint::Halftone { angle_deg, .. }
            | Paint::SilkWaves { angle_deg, .. } => {
                let rad = angle_deg.to_radians();
                (rad.cos(), rad.sin(), 1.0)
            }
            _ => (1.0, 0.0, 1.0),
        };
        let bokeh_orbs = if let Paint::Bokeh {
            c1,
            c2,
            count,
            min_r,
            max_r,
            seed,
        } = paint
        {
            let n = (*count).clamp(1, 96);
            let mut orbs = Vec::with_capacity(n);
            for i in 0..n as i32 {
                let ox = x + hash_2d_u01(i, 1, *seed) * w;
                let oy = y + hash_2d_u01(i, 2, *seed) * h;
                let r = min_r + hash_2d_u01(i, 3, *seed) * (max_r - min_r).max(1.0);
                let ct = hash_2d_u01(i, 4, *seed);
                let col = c1.lerp(*c2, ct);
                let alpha = 0.25 + hash_2d_u01(i, 5, *seed) * 0.55;
                orbs.push((ox, oy, r.max(2.0), col, alpha));
            }
            orbs
        } else {
            Vec::new()
        };
        Self {
            paint,
            x,
            y,
            w: w.max(1e-4),
            h: h.max(1e-4),
            opacity: opacity.clamp(0.0, 1.0),
            cos_a,
            sin_a,
            grad_len,
            bokeh_orbs,
        }
    }

    #[inline]
    pub fn sample(&self, gx: u32, gy: u32) -> PremulRgba8 {
        let px = gx as f32 + 0.5;
        let py = gy as f32 + 0.5;
        match self.paint {
            Paint::None => PremulRgba8::TRANSPARENT,
            Paint::Solid(c) => c.mul_alpha(self.opacity).to_premul_rgba8(),
            Paint::LinearGradient { stops, .. } => {
                let cx = self.x + self.w * 0.5;
                let cy = self.y + self.h * 0.5;
                let proj = (px - cx) * self.cos_a + (py - cy) * self.sin_a;
                let t = (proj / self.grad_len + 0.5).clamp(0.0, 1.0);
                let col = sample_stops(stops, t).mul_alpha(self.opacity);
                dither_to_premul(col, gx, gy)
            }
            Paint::RadialGradient {
                cx,
                cy,
                rx,
                ry,
                stops,
            } => {
                let nx = (px - self.x) / self.w;
                let ny = (py - self.y) / self.h;
                let dx = (nx - *cx) / rx.max(1e-4);
                let dy = (ny - *cy) / ry.max(1e-4);
                let t = (dx * dx + dy * dy).sqrt().clamp(0.0, 1.0);
                let col = sample_stops(stops, t).mul_alpha(self.opacity);
                dither_to_premul(col, gx, gy)
            }
            Paint::ConicGradient {
                cx,
                cy,
                start_angle_deg,
                stops,
            } => {
                let ox = self.x + cx * self.w;
                let oy = self.y + cy * self.h;
                let ang = (py - oy).atan2(px - ox) - (start_angle_deg - 90.0).to_radians();
                let t = ((ang % TAU) + TAU) % TAU / TAU;
                let col = sample_stops(stops, t).mul_alpha(self.opacity);
                dither_to_premul(col, gx, gy)
            }
            Paint::MeshGradient { base, points } => {
                let nx = (px - self.x) / self.w;
                let ny = (py - self.y) / self.h;
                let mut acc = base.to_premul_f32();
                // Layer smooth Gaussian radial blooms over the base color
                for pt in points {
                    let dx = nx - pt.x;
                    let dy = ny - pt.y;
                    let rad = pt.radius.max(0.05);
                    let d2 = (dx * dx + dy * dy) / (rad * rad);
                    if d2 < 6.0 {
                        let w = (-d2 * 1.65).exp() * pt.color.a;
                        let inv = 1.0 - w;
                        acc[0] = pt.color.r * w + acc[0] * inv;
                        acc[1] = pt.color.g * w + acc[1] * inv;
                        acc[2] = pt.color.b * w + acc[2] * inv;
                        acc[3] = (w + acc[3] * inv).min(1.0);
                    }
                }
                let a = (acc[3] * self.opacity).clamp(0.0, 1.0);
                let col = if a > 1e-5 {
                    let inv = 1.0 / acc[3].max(1e-5);
                    Color::new(
                        (acc[0] * inv).clamp(0.0, 1.0),
                        (acc[1] * inv).clamp(0.0, 1.0),
                        (acc[2] * inv).clamp(0.0, 1.0),
                        a,
                    )
                } else {
                    Color::TRANSPARENT
                };
                dither_to_premul(col, gx, gy)
            }
            Paint::Image {
                image,
                fit,
                focal_x,
                focal_y,
            } => {
                let iw = image.width as f32;
                let ih = image.height as f32;
                if iw < 1.0 || ih < 1.0 {
                    return PremulRgba8::TRANSPARENT;
                }
                let lx = px - self.x;
                let ly = py - self.y;
                let (sx, sy) = match fit {
                    ImageFit::Fill => (lx * iw / self.w, ly * ih / self.h),
                    ImageFit::Tile => (lx.rem_euclid(iw), ly.rem_euclid(ih)),
                    ImageFit::Cover => {
                        let scale = (self.w / iw).max(self.h / ih);
                        let disp_w = iw * scale;
                        let disp_h = ih * scale;
                        let ox = (self.w - disp_w) * focal_x;
                        let oy = (self.h - disp_h) * focal_y;
                        ((lx - ox) / scale, (ly - oy) / scale)
                    }
                    ImageFit::Contain => {
                        let scale = (self.w / iw).min(self.h / ih);
                        let disp_w = iw * scale;
                        let disp_h = ih * scale;
                        let ox = (self.w - disp_w) * focal_x;
                        let oy = (self.h - disp_h) * focal_y;
                        let u = (lx - ox) / scale;
                        let v = (ly - oy) / scale;
                        if u < 0.0 || v < 0.0 || u > iw || v > ih {
                            return PremulRgba8::TRANSPARENT;
                        }
                        (u, v)
                    }
                };
                let p = image.sample_bilinear(sx - 0.5, sy - 0.5);
                let op = self.opacity;
                PremulRgba8 {
                    r: ((p[0] * op).clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
                    g: ((p[1] * op).clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
                    b: ((p[2] * op).clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
                    a: ((p[3] * op).clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
                }
            }
            Paint::DotGrid {
                color,
                spacing,
                radius,
            } => {
                let sp = spacing.max(2.0);
                let lx = (px - self.x).rem_euclid(sp) - sp * 0.5;
                let ly = (py - self.y).rem_euclid(sp) - sp * 0.5;
                let d = (lx * lx + ly * ly).sqrt();
                let cov = (*radius + 0.5 - d).clamp(0.0, 1.0);
                if cov <= 0.0 {
                    PremulRgba8::TRANSPARENT
                } else {
                    color.mul_alpha(self.opacity * cov).to_premul_rgba8()
                }
            }
            Paint::LineGrid {
                color,
                spacing,
                line_width,
            } => {
                let sp = spacing.max(2.0);
                let half = (line_width * 0.5).max(0.25);
                let lx = (px - self.x).rem_euclid(sp);
                let ly = (py - self.y).rem_euclid(sp);
                let dx = lx.min(sp - lx);
                let dy = ly.min(sp - ly);
                let d = dx.min(dy);
                let cov = (half + 0.5 - d).clamp(0.0, 1.0);
                if cov <= 0.0 {
                    PremulRgba8::TRANSPARENT
                } else {
                    color.mul_alpha(self.opacity * cov).to_premul_rgba8()
                }
            }
            Paint::BrushedMetal {
                base,
                streak,
                contrast,
                ..
            } => {
                // Rotate coordinates so U runs along brush direction, V runs across micro-grooves
                let lx = px - self.x;
                let ly = py - self.y;
                let u = lx * self.cos_a + ly * self.sin_a;
                let v = -lx * self.sin_a + ly * self.cos_a;
                // Elongated anisotropic multi-frequency value noise
                let n1 = value_noise_2d(u * 0.018, v * 1.35, 11);
                let n2 = value_noise_2d(u * 0.065, v * 2.9, 37) * 0.5;
                let sheen = ((u / self.w.max(1.0) - 0.5) * 2.4).cos().max(0.0) * 0.25;
                let mix_t = ((n1 * 0.68 + n2 * 0.32 - 0.5) * contrast.clamp(0.0, 2.5) + 0.5 + sheen)
                    .clamp(0.0, 1.0);
                let col = base.lerp(*streak, mix_t).mul_alpha(self.opacity);
                dither_to_premul(col, gx, gy)
            }
            Paint::Halftone {
                bg,
                dot,
                spacing,
                ratio,
                ..
            } => {
                let sp = spacing.max(3.0);
                let lx = px - self.x;
                let ly = py - self.y;
                let u = lx * self.cos_a + ly * self.sin_a;
                let v = -lx * self.sin_a + ly * self.cos_a;
                let cx = u.rem_euclid(sp) - sp * 0.5;
                let cy = v.rem_euclid(sp) - sp * 0.5;
                let r = (sp * 0.5 * ratio.clamp(0.05, 0.95)).max(0.4);
                let d = (cx * cx + cy * cy).sqrt();
                let cov = (r + 0.5 - d).clamp(0.0, 1.0);
                let col = bg.lerp(*dot, cov).mul_alpha(self.opacity);
                col.to_premul_rgba8()
            }
            Paint::PaperGrain { base, intensity } => {
                let n_fine = value_noise_2d(px * 0.85, py * 0.85, 101);
                let n_fiber = value_noise_2d(px * 0.16, py * 0.42, 211);
                let n_macro = value_noise_2d(px * 0.04, py * 0.04, 307);
                let delta = ((n_fine * 0.45 + n_fiber * 0.35 + n_macro * 0.20) - 0.5)
                    * intensity.clamp(0.0, 0.5)
                    * 2.0;
                let col = Color::new(
                    (base.r + delta).clamp(0.0, 1.0),
                    (base.g + delta * 0.98).clamp(0.0, 1.0),
                    (base.b + delta * 0.92).clamp(0.0, 1.0),
                    base.a * self.opacity,
                );
                col.to_premul_rgba8()
            }
            Paint::Scanlines {
                color,
                spacing,
                thickness,
            } => {
                let sp = spacing.max(2.0);
                let ly = (py - self.y).rem_euclid(sp);
                let cov = (thickness.max(0.5) - ly).clamp(0.0, 1.0);
                if cov <= 0.0 {
                    PremulRgba8::TRANSPARENT
                } else {
                    color.mul_alpha(self.opacity * cov).to_premul_rgba8()
                }
            }
            Paint::SilkWaves {
                base,
                c1,
                c2,
                c3,
                scale,
                ..
            } => {
                let nx = (px - self.x) / self.w - 0.5;
                let ny = (py - self.y) / self.h - 0.5;
                let sc = scale.max(0.3);
                let u = (nx * self.cos_a + ny * self.sin_a) * sc * 2.2;
                let v = (-nx * self.sin_a + ny * self.cos_a) * sc * 2.2;
                // 2-level Inigo Quilez domain-warped fBm for flowing Cinema 4D liquid-silk ribbons!
                let qx = fbm_4(u, v, 17);
                let qy = fbm_4(u + 5.2, v + 1.3, 43);
                let rx = fbm_4(u + 2.8 * qx + 1.7, v + 2.8 * qy + 9.2, 71);
                let ry = fbm_4(u + 2.8 * qx + 8.3, v + 2.8 * qy + 2.8, 97);
                let f = fbm_4(u + 2.2 * rx, v + 2.2 * ry, 131);

                // Dramatic dark-valley contrast + razor-silky folded specular ridges
                let s1 = ((f - 0.24) / 0.54).clamp(0.0, 1.0);
                let s1 = s1 * s1 * (3.0 - 2.0 * s1);
                let s2 = ((rx - 0.34) / 0.44).clamp(0.0, 1.0);
                let ridge = (1.0 - ((f * 2.3 - 1.15).abs()).min(1.0)).powi(4);
                let crest = (ridge * 0.85 + ((qy - 0.55).max(0.0) * 1.4).powi(2) * 0.45).clamp(0.0, 1.0);

                let mut col = base.lerp(*c1, s1);
                col = col.lerp(*c2, s2 * s2 * 0.92);
                col = col.lerp(*c3, crest * 0.88);
                dither_to_premul(col.mul_alpha(self.opacity), gx, gy)
            }
            Paint::Topography {
                bg,
                line_color,
                scale,
                levels,
                line_width,
            } => {
                let sc = scale.max(0.2);
                let nx = (px - self.x) / self.w * sc * 3.0;
                let ny = (py - self.y) / self.h * sc * 3.0;
                let eps = 0.004 * sc;
                let f0 = fbm_4(nx, ny, 29);
                let fx = fbm_4(nx + eps, ny, 29);
                let fy = fbm_4(nx, ny + eps, 29);
                // Screen-space derivative estimate for uniform razor-sharp anti-aliased contour lines!
                let df_dx = (fx - f0) / eps * (sc * 3.0 / self.w);
                let df_dy = (fy - f0) / eps * (sc * 3.0 / self.h);
                let grad_mag = (df_dx * df_dx + df_dy * df_dy).sqrt().max(1e-5);
                let lvl = levels.clamp(2.0, 48.0);
                let phase = (f0 * lvl).fract();
                let dist_phase = phase.min(1.0 - phase);
                let dist_px = dist_phase / (grad_mag * lvl);
                let half_w = (line_width * 0.5).max(0.4);
                let cov = (half_w + 0.65 - dist_px).clamp(0.0, 1.0);
                if cov <= 0.0 && bg.a <= 1e-4 {
                    PremulRgba8::TRANSPARENT
                } else {
                    let lc = line_color.mul_alpha(cov);
                    // Premultiplied over bg
                    let out_a = lc.a + bg.a * (1.0 - lc.a);
                    let col = if out_a > 1e-5 {
                        Color::new(
                            (lc.r * lc.a + bg.r * bg.a * (1.0 - lc.a)) / out_a,
                            (lc.g * lc.a + bg.g * bg.a * (1.0 - lc.a)) / out_a,
                            (lc.b * lc.a + bg.b * bg.a * (1.0 - lc.a)) / out_a,
                            out_a * self.opacity,
                        )
                    } else {
                        Color::TRANSPARENT
                    };
                    col.to_premul_rgba8()
                }
            }
            Paint::Caustics {
                base,
                glow,
                scale,
                intensity,
            } => {
                let sc = scale.max(0.5);
                let u = (px - self.x) / self.w * sc * 5.0;
                let v = (py - self.y) / self.h * sc * 5.0;
                let w1 = value_noise_2d(u * 0.7, v * 0.7, 53) * 1.4;
                let w2 = value_noise_2d(u * 0.7 + 4.1, v * 0.7 + 2.3, 61) * 1.4;
                let c_a = voronoi_edge(u + w1, v + w2, 73);
                let c_b = voronoi_edge(u * 1.35 - w2 * 0.7, v * 1.35 + w1 * 0.7, 89);
                let fil = ((1.0 - c_a.min(1.0)).powi(5) + (1.0 - c_b.min(1.0)).powi(6) * 0.7)
                    * intensity.clamp(0.0, 2.5);
                let t = fil.clamp(0.0, 1.0);
                let col = Color::new(
                    (base.r + glow.r * t).clamp(0.0, 1.0),
                    (base.g + glow.g * t).clamp(0.0, 1.0),
                    (base.b + glow.b * t).clamp(0.0, 1.0),
                    (base.a + glow.a * t * (1.0 - base.a)).clamp(0.0, 1.0) * self.opacity,
                );
                dither_to_premul(col, gx, gy)
            }
            Paint::RayBurst {
                cx,
                cy,
                color,
                rays,
                twist,
                softness,
            } => {
                let ox = self.x + cx * self.w;
                let oy = self.y + cy * self.h;
                let dx = (px - ox) / self.w.max(self.h);
                let dy = (py - oy) / self.w.max(self.h);
                let dist = (dx * dx + dy * dy).sqrt();
                let ang = dy.atan2(dx) + dist * twist;
                let n1 = rays.round().max(2.0);
                // Exact integer secondary harmonic guarantees C∞ 360° continuity with zero ±π branch-cut seam!
                let n2 = (n1 * 1.5).round().max(n1 + 1.0);
                let beam1 = (ang * n1).sin() * 0.5 + 0.5;
                let beam2 = (ang * n2 + 1.2).cos() * 0.5 + 0.5;
                let beam = (beam1 * 0.62 + beam2 * 0.38)
                    .powf(1.0 + (1.0 - softness.clamp(0.0, 0.95)) * 2.8);
                // Smooth volumetric luminous core (no dark center pinhole!) + soft exponential beam falloff
                let core = (-dist * dist * 22.0).exp() * 0.92;
                let halo = (-dist * dist * 3.8).exp() * 0.32;
                let atten = (-dist * dist * (1.7 + softness * 1.4)).exp();
                let energy = (beam * atten + core + halo).min(1.0);
                let a = (energy * color.a * self.opacity).clamp(0.0, 1.0);
                if a <= 1e-4 {
                    PremulRgba8::TRANSPARENT
                } else {
                    // Slight incandescent white-hot lift right inside the core
                    let hot = (core * 0.55).clamp(0.0, 0.65);
                    let r = color.r + (1.0 - color.r) * hot;
                    let g = color.g + (1.0 - color.g) * hot;
                    let b = color.b + (1.0 - color.b) * hot;
                    dither_to_premul(Color::new(r, g, b, a), gx, gy)
                }
            }
            Paint::Bokeh { .. } => {
                let mut acc_r = 0.0f32;
                let mut acc_g = 0.0f32;
                let mut acc_b = 0.0f32;
                let mut acc_a = 0.0f32;
                for (orb_i, &(ox, oy, rad, col, alpha)) in self.bokeh_orbs.iter().enumerate() {
                    let dx = px - ox;
                    let dy = py - oy;
                    let d2 = dx * dx + dy * dy;
                    let r_pad = rad * 1.25 + 3.0;
                    if d2 > r_pad * r_pad {
                        continue;
                    }
                    let d = d2.sqrt() / rad;
                    // Mix crisp Fresnel-ringed foreground bokeh + dreamy Gaussian out-of-focus background orbs
                    let fill = if orb_i % 3 == 0 {
                        // Soft dreamy background orb
                        (-d * d * 2.4).exp() * alpha * 0.85
                    } else {
                        // Fast prime f/1.4 optical bokeh disk with bright Fresnel ring at d ≈ 0.86
                        let edge = (1.0 - ((d - 0.93) / 0.11).clamp(0.0, 1.0)).powi(2);
                        let ring = (-((d - 0.86) * 8.5).powi(2)).exp() * 0.65;
                        (0.42 + ring) * edge * alpha
                    };
                    if fill > 1e-4 {
                        let w = fill * col.a;
                        acc_r += col.r * w;
                        acc_g += col.g * w;
                        acc_b += col.b * w;
                        acc_a = (acc_a + w * (1.0 - acc_a)).min(1.0);
                    }
                }
                if acc_a <= 1e-4 {
                    PremulRgba8::TRANSPARENT
                } else {
                    let a = (acc_a * self.opacity).clamp(0.0, 1.0);
                    let inv = 1.0 / acc_a.max(1e-5);
                    dither_to_premul(
                        Color::new(
                            (acc_r * inv).clamp(0.0, 1.0),
                            (acc_g * inv).clamp(0.0, 1.0),
                            (acc_b * inv).clamp(0.0, 1.0),
                            a,
                        ),
                        gx,
                        gy,
                    )
                }
            }
        }
    }
}

/// 4-octave rotated fractional Brownian motion (fBm) in `0.0..=1.0`.
#[inline]
fn fbm_4(mut x: f32, mut y: f32, seed: u32) -> f32 {
    let mut val = 0.0f32;
    let mut amp = 0.5f32;
    let mut norm = 0.0f32;
    for oct in 0..4u32 {
        val += amp * value_noise_2d(x, y, seed.wrapping_add(oct * 31));
        norm += amp;
        // Rotate each octave by ~37° to break grid axis alignment
        let nx = 1.6 * x - 1.2 * y + 3.1;
        let ny = 1.2 * x + 1.6 * y + 1.7;
        x = nx;
        y = ny;
        amp *= 0.5;
    }
    val / norm
}

/// Distance to nearest Voronoi cell border (`0.0` right on glowing caustic filament).
#[inline]
fn voronoi_edge(x: f32, y: f32, seed: u32) -> f32 {
    let ix = x.floor() as i32;
    let iy = y.floor() as i32;
    let fx = x - ix as f32;
    let fy = y - iy as f32;
    let mut f1 = 8.0f32;
    let mut f2 = 8.0f32;
    for dy in -1..=1 {
        for dx in -1..=1 {
            let jx = hash_2d_u01(ix + dx, iy + dy, seed);
            let jy = hash_2d_u01(ix + dx, iy + dy, seed.wrapping_add(97));
            let rx = dx as f32 + jx - fx;
            let ry = dy as f32 + jy - fy;
            let d = (rx * rx + ry * ry).sqrt();
            if d < f1 {
                f2 = f1;
                f1 = d;
            } else if d < f2 {
                f2 = d;
            }
        }
    }
    (f2 - f1).max(0.0)
}

#[inline]
fn hash_2d_u01(ix: i32, iy: i32, seed: u32) -> f32 {
    let mut h = (ix as u32)
        .wrapping_mul(374_761_393)
        .wrapping_add((iy as u32).wrapping_mul(668_265_263))
        .wrapping_add(seed.wrapping_mul(1_442_695_041));
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    h ^= h >> 16;
    (h & 0x00FF_FFFF) as f32 / 16_777_215.0
}

#[inline]
fn value_noise_2d(x: f32, y: f32, seed: u32) -> f32 {
    let ix = x.floor() as i32;
    let iy = y.floor() as i32;
    let fx = x - ix as f32;
    let fy = y - iy as f32;
    let ux = fx * fx * (3.0 - 2.0 * fx);
    let uy = fy * fy * (3.0 - 2.0 * fy);
    let n00 = hash_2d_u01(ix, iy, seed);
    let n10 = hash_2d_u01(ix + 1, iy, seed);
    let n01 = hash_2d_u01(ix, iy + 1, seed);
    let n11 = hash_2d_u01(ix + 1, iy + 1, seed);
    let a = n00 + (n10 - n00) * ux;
    let b = n01 + (n11 - n01) * ux;
    a + (b - a) * uy
}

#[inline]
pub fn sample_stops(stops: &[GradientStop], t: f32) -> Color {
    if stops.is_empty() {
        return Color::TRANSPARENT;
    }
    if stops.len() == 1 || t <= stops[0].offset {
        return stops[0].color;
    }
    let last = stops.len() - 1;
    if t >= stops[last].offset {
        return stops[last].color;
    }
    for w in stops.windows(2) {
        if t >= w[0].offset && t <= w[1].offset {
            let span = (w[1].offset - w[0].offset).max(1e-6);
            let local_t = (t - w[0].offset) / span;
            return w[0].color.lerp_premul(w[1].color, local_t);
        }
    }
    stops[last].color
}

/// Jimenez Interleaved Gradient Noise dithering (`[-0.5, +0.5]` LSB) eliminates gradient banding.
#[inline]
fn dither_to_premul(c: Color, gx: u32, gy: u32) -> PremulRgba8 {
    let ign = (52.982_918 * ((0.067_110_56 * gx as f32 + 0.005_837_15 * gy as f32).fract())).fract();
    let d = (ign - 0.5) * 0.9;
    let a = c.a.clamp(0.0, 1.0);
    let r = (c.r.clamp(0.0, 1.0) * a * 255.0 + d + 0.5).clamp(0.0, 255.0) as u8;
    let g = (c.g.clamp(0.0, 1.0) * a * 255.0 + d + 0.5).clamp(0.0, 255.0) as u8;
    let b = (c.b.clamp(0.0, 1.0) * a * 255.0 + d + 0.5).clamp(0.0, 255.0) as u8;
    let a8 = (a * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
    PremulRgba8 {
        r: r.min(a8),
        g: g.min(a8),
        b: b.min(a8),
        a: a8,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_gradients_and_mesh() {
        let g = Paint::LinearGradient {
            angle_deg: 90.0,
            stops: vec![
                GradientStop {
                    offset: 0.0,
                    color: Color::BLACK,
                },
                GradientStop {
                    offset: 1.0,
                    color: Color::WHITE,
                },
            ],
        };
        let s = PaintSampler::new(&g, 0.0, 0.0, 100.0, 50.0, 1.0);
        assert!(s.sample(2, 25).r < 20);
        assert!(s.sample(50, 25).r > 110 && s.sample(50, 25).r < 145);
        assert!(s.sample(98, 25).r > 235);
    }

    #[test]
    fn test_generative_studio_shaders() {
        let paints = [
            Paint::SilkWaves {
                base: Color::from_rgb8(6, 8, 20),
                c1: Color::from_rgb8(30, 27, 75),
                c2: Color::from_rgb8(56, 189, 248),
                c3: Color::from_rgb8(244, 114, 182),
                scale: 1.2,
                angle_deg: 25.0,
            },
            Paint::Topography {
                bg: Color::from_rgb8(10, 14, 24),
                line_color: Color::from_rgb8(56, 189, 248),
                scale: 1.3,
                levels: 14.0,
                line_width: 1.2,
            },
            Paint::Caustics {
                base: Color::from_rgb8(6, 19, 38),
                glow: Color::from_rgb8(56, 189, 248),
                scale: 1.4,
                intensity: 0.9,
            },
            Paint::RayBurst {
                cx: 0.5,
                cy: 0.5,
                color: Color::from_rgb8(245, 198, 122),
                rays: 12.0,
                twist: 0.1,
                softness: 0.5,
            },
            Paint::Bokeh {
                c1: Color::from_rgb8(244, 114, 182),
                c2: Color::from_rgb8(56, 189, 248),
                count: 24,
                min_r: 12.0,
                max_r: 42.0,
                seed: 7,
            },
        ];
        for p in &paints {
            let sampler = PaintSampler::new(p, 0.0, 0.0, 200.0, 200.0, 1.0);
            let mut non_zero = 0usize;
            for y in (0..200).step_by(10) {
                for x in (0..200).step_by(10) {
                    let px = sampler.sample(x, y);
                    if px.a > 0 && (px.r > 0 || px.g > 0 || px.b > 0) {
                        non_zero += 1;
                    }
                }
            }
            assert!(non_zero > 50, "Generative shader produced too few lit pixels");
        }
    }
}
