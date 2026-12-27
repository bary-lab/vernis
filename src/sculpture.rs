//! Physically-Based Multi-Core 3D Raymarched Studio Sculpture Renderer (`sculpture#id "..."`).
//! Produces Octane/Cinema-4D quality 3D studio hero objects (iridescent liquid-glass torus knots,
//! 3D sculpted flagship headphones, liquid-chrome acoustic spheres, brutalist glass pavilions,
//! gyroscopic titanium rings) with GGX microfacet speculars, Schlick Fresnel thin-film iridescence,
//! studio softbox HDRI environment lighting, soft raymarched shadows, AO, and 2×2 edge AA.

use std::f32::consts::{PI, TAU};

use crate::canvas::Canvas;
use crate::color::Color;
use crate::error::{Result, VernisError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SculptureKind {
    #[default]
    TorusKnot,
    Headphones,
    ChromeOrb,
    PrismArch,
    CrystalRings,
    LiquidRibbon,
}

impl SculptureKind {
    pub fn parse(s: &str) -> Result<Self> {
        match s.trim().to_ascii_lowercase().replace('_', "-").as_str() {
            "torus-knot" | "knot" | "ribbon-knot" => Ok(Self::TorusKnot),
            "headphones" | "acoustic-monolith" | "headphone" => Ok(Self::Headphones),
            "chrome-orb" | "mercury" | "sonic-orb" => Ok(Self::ChromeOrb),
            "prism-arch" | "arch" | "pavilion" | "brutalist" => Ok(Self::PrismArch),
            "crystal-rings" | "rings" | "gyro" => Ok(Self::CrystalRings),
            "liquid-ribbon" | "wave" | "mobius" => Ok(Self::LiquidRibbon),
            _ => Err(VernisError::Parse(format!(
                "Unknown sculpture '{s}' (available: torus-knot, headphones, chrome-orb, prism-arch, crystal-rings, liquid-ribbon)"
            ))),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SculptureMaterial {
    #[default]
    IridescentGlass,
    BrushedTitanium,
    LiquidChrome,
    ObsidianGold,
    MatteCeramic,
}

impl SculptureMaterial {
    pub fn parse(s: &str) -> Result<Self> {
        match s.trim().to_ascii_lowercase().replace('_', "-").as_str() {
            "iridescent" | "glass" | "iridescent-glass" | "liquid-glass" => {
                Ok(Self::IridescentGlass)
            }
            "titanium" | "brushed-titanium" | "gold" | "bronze" => Ok(Self::BrushedTitanium),
            "chrome" | "liquid-chrome" | "mercury" | "silver" => Ok(Self::LiquidChrome),
            "obsidian" | "obsidian-gold" | "dark" => Ok(Self::ObsidianGold),
            "ceramic" | "concrete" | "matte" | "travertine" => Ok(Self::MatteCeramic),
            _ => Err(VernisError::Parse(format!(
                "Unknown sculpture material '{s}' (available: glass, titanium, chrome, obsidian-gold, ceramic)"
            ))),
        }
    }
}

#[derive(Debug, Clone)]
pub struct SculptureSpec {
    pub kind: SculptureKind,
    pub material: SculptureMaterial,
    pub primary: Color,
    pub secondary: Color,
    pub accent: Color,
    pub yaw_deg: f32,
    pub pitch_deg: f32,
    pub zoom: f32,
    pub roughness: f32,
}

impl Default for SculptureSpec {
    fn default() -> Self {
        Self {
            kind: SculptureKind::TorusKnot,
            material: SculptureMaterial::IridescentGlass,
            primary: Color::from_rgb8(56, 189, 248),
            secondary: Color::from_rgb8(139, 92, 246),
            accent: Color::from_rgb8(244, 63, 94),
            yaw_deg: 24.0,
            pitch_deg: 16.0,
            zoom: 1.0,
            roughness: 0.16,
        }
    }
}

#[derive(Clone, Copy)]
struct Vec3(f32, f32, f32);

impl Vec3 {
    #[inline]
    fn new(x: f32, y: f32, z: f32) -> Self {
        Self(x, y, z)
    }
    #[inline]
    fn add(self, o: Self) -> Self {
        Self(self.0 + o.0, self.1 + o.1, self.2 + o.2)
    }
    #[inline]
    fn sub(self, o: Self) -> Self {
        Self(self.0 - o.0, self.1 - o.1, self.2 - o.2)
    }
    #[inline]
    fn mul(self, s: f32) -> Self {
        Self(self.0 * s, self.1 * s, self.2 * s)
    }
    #[inline]
    fn mul_v(self, o: Self) -> Self {
        Self(self.0 * o.0, self.1 * o.1, self.2 * o.2)
    }
    #[inline]
    fn dot(self, o: Self) -> f32 {
        self.0 * o.0 + self.1 * o.1 + self.2 * o.2
    }
    #[inline]
    fn cross(self, o: Self) -> Self {
        Self(
            self.1 * o.2 - self.2 * o.1,
            self.2 * o.0 - self.0 * o.2,
            self.0 * o.1 - self.1 * o.0,
        )
    }
    #[inline]
    fn len(self) -> f32 {
        self.dot(self).sqrt()
    }
    #[inline]
    fn norm(self) -> Self {
        let l = self.len().max(1e-6);
        self.mul(1.0 / l)
    }
    #[inline]
    fn abs(self) -> Self {
        Self(self.0.abs(), self.1.abs(), self.2.abs())
    }
    #[inline]
    fn max_s(self, s: f32) -> Self {
        Self(self.0.max(s), self.1.max(s), self.2.max(s))
    }
    #[inline]
    fn reflect(self, n: Self) -> Self {
        self.sub(n.mul(2.0 * self.dot(n)))
    }
    #[inline]
    fn mix(self, o: Self, t: f32) -> Self {
        let tc = t.clamp(0.0, 1.0);
        Self(
            self.0 + (o.0 - self.0) * tc,
            self.1 + (o.1 - self.1) * tc,
            self.2 + (o.2 - self.2) * tc,
        )
    }
    #[inline]
    fn rot_y(self, rad: f32) -> Self {
        let (s, c) = rad.sin_cos();
        Self(c * self.0 + s * self.2, self.1, -s * self.0 + c * self.2)
    }
    #[inline]
    fn rot_x(self, rad: f32) -> Self {
        let (s, c) = rad.sin_cos();
        Self(self.0, c * self.1 - s * self.2, s * self.1 + c * self.2)
    }
    #[inline]
    fn rot_z(self, rad: f32) -> Self {
        let (s, c) = rad.sin_cos();
        Self(c * self.0 - s * self.1, s * self.0 + c * self.1, self.2)
    }
}

/// Renders a 3D PBR raymarched studio sculpture into a premultiplied RGBA8 `Canvas`
/// with transparent background and adaptive 2×2 edge anti-aliasing.
pub fn render_sculpture(w: u32, h: u32, spec: &SculptureSpec) -> Canvas {
    let mut canvas = Canvas::new(w, h);
    if w == 0 || h == 0 {
        return canvas;
    }
    let wf = w as f32;
    let hf = h as f32;
    let min_dim = wf.min(hf).max(1.0);
    let yaw = spec.yaw_deg.to_radians();
    let pitch = spec.pitch_deg.to_radians();
    let cam_dist = 3.55 / spec.zoom.clamp(0.4, 2.5);

    // Camera positioned on sphere around origin looking at (0,0,0)
    let ro = Vec3::new(0.0, 0.0, cam_dist).rot_x(-pitch).rot_y(yaw);
    let fwd = Vec3::new(0.0, 0.0, 0.0).sub(ro).norm();
    let right = fwd.cross(Vec3::new(0.0, 1.0, 0.0)).norm();
    let up = right.cross(fwd).norm();

    // Convert sRGB palette colors to true linear space before PBR shading (prevents washed-out double-gamma!)
    let to_lin = |c: Color| Vec3::new(c.r.powf(2.2), c.g.powf(2.2), c.b.powf(2.2));
    let c1 = to_lin(spec.primary);
    let c2 = to_lin(spec.secondary);
    let c3 = to_lin(spec.accent);
    let fov = 1.68f32;

    canvas.parallel_rows_mut(|y, row| {
        for x in 0..w {
            let mut acc = [0.0f32; 4];
            // Trace center ray first; if near silhouette edge or hit, run 2×2 supersampling for silky edges!
            let ux0 = ((x as f32 + 0.5) - wf * 0.5) / min_dim * 2.0;
            let uy0 = -((y as f32 + 0.5) - hf * 0.5) / min_dim * 2.0;
            let rd0 = fwd.mul(fov).add(right.mul(ux0)).add(up.mul(uy0)).norm();

            // Fast bounding-sphere reject (radius 1.78 covers all 6 sculptures!)
            let b = ro.dot(rd0);
            let c_sphere = ro.dot(ro) - 1.78 * 1.78;
            if b * b - c_sphere < -0.15 {
                continue;
            }

            let center = trace_pixel(ro, rd0, spec, c1, c2, c3);
            if center[3] <= 0.001 {
                // Check slightly jittered sub-sample only when close to silhouette
                let mut edge_hit = false;
                for &(ox, oy) in &[(-0.35f32, -0.35f32), (0.35, 0.35)] {
                    let ux = ((x as f32 + 0.5 + ox) - wf * 0.5) / min_dim * 2.0;
                    let uy = -((y as f32 + 0.5 + oy) - hf * 0.5) / min_dim * 2.0;
                    let rd = fwd.mul(fov).add(right.mul(ux)).add(up.mul(uy)).norm();
                    let s = trace_pixel(ro, rd, spec, c1, c2, c3);
                    if s[3] > 0.01 {
                        edge_hit = true;
                        break;
                    }
                }
                if !edge_hit {
                    continue;
                }
            }

            // 2×2 rotated-grid supersampling for razor-sharp studio speculars and anti-aliased silhouettes
            const OFFSETS: [(f32, f32); 4] = [
                (-0.28, -0.18),
                (0.18, -0.28),
                (-0.18, 0.28),
                (0.28, 0.18),
            ];
            for &(ox, oy) in &OFFSETS {
                let ux = ((x as f32 + 0.5 + ox) - wf * 0.5) / min_dim * 2.0;
                let uy = -((y as f32 + 0.5 + oy) - hf * 0.5) / min_dim * 2.0;
                let rd = fwd.mul(fov).add(right.mul(ux)).add(up.mul(uy)).norm();
                let s = trace_pixel(ro, rd, spec, c1, c2, c3);
                acc[0] += s[0];
                acc[1] += s[1];
                acc[2] += s[2];
                acc[3] += s[3];
            }
            let r = (acc[0] * 0.25).clamp(0.0, 1.0);
            let g = (acc[1] * 0.25).clamp(0.0, 1.0);
            let bl = (acc[2] * 0.25).clamp(0.0, 1.0);
            let a = (acc[3] * 0.25).clamp(0.0, 1.0);
            if a > 1e-4 {
                // Jimenez IGN micro-dither to prevent 8-bit banding on silky chrome/glass gradients
                let ign = (52.982_918 * ((0.067_110_56 * x as f32 + 0.005_837_15 * y as f32).fract()))
                    .fract();
                let d = (ign - 0.5) * 0.75;
                let a8 = (a * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
                let off = (x as usize) * 4;
                row[off] = ((r * 255.0 + d + 0.5).clamp(0.0, a8 as f32)) as u8;
                row[off + 1] = ((g * 255.0 + d + 0.5).clamp(0.0, a8 as f32)) as u8;
                row[off + 2] = ((bl * 255.0 + d + 0.5).clamp(0.0, a8 as f32)) as u8;
                row[off + 3] = a8;
            }
        }
    });

    canvas
}

/// Traces a single ray against the selected 3D sculpture SDF and shades with PBR lighting.
/// Returns premultiplied `[r, g, b, a]` in `0.0..=1.0`.
#[inline]
fn trace_pixel(
    ro: Vec3,
    rd: Vec3,
    spec: &SculptureSpec,
    c1: Vec3,
    c2: Vec3,
    c3: Vec3,
) -> [f32; 4] {
    let mut t = 0.0f32;
    let mut hit = false;
    let mut mat_id = 0u8;

    for _ in 0..56 {
        let p = ro.add(rd.mul(t));
        let (d, mid) = map_sdf(p, spec.kind);
        if d < 0.0018 {
            hit = true;
            mat_id = mid;
            break;
        }
        t += d * 0.88;
        if t > 8.0 {
            break;
        }
    }

    if !hit {
        return [0.0, 0.0, 0.0, 0.0];
    }

    let pos = ro.add(rd.mul(t));
    let n = calc_normal(pos, spec.kind);
    let view = rd.mul(-1.0);
    let ndv = n.dot(view).clamp(0.0, 1.0);
    let refl = rd.reflect(n);

    // 3-tap analytical Ambient Occlusion
    let mut ao = 1.0f32;
    for (step_i, step_d) in [0.05f32, 0.14, 0.30].iter().enumerate() {
        let (sd, _) = map_sdf(pos.add(n.mul(*step_d)), spec.kind);
        ao -= (step_d - sd).max(0.0) * (1.25 / (step_i as f32 + 1.0));
    }
    ao = ao.clamp(0.22, 1.0);

    // 3-Point Photographic Studio Softbox Lighting Rig
    let key_dir = Vec3::new(0.62, 0.72, 0.55).norm();
    let fill_dir = Vec3::new(-0.78, 0.28, 0.45).norm();
    let rim_dir = Vec3::new(-0.18, 0.65, -0.78).norm();

    let key_sh = soft_shadow(pos.add(n.mul(0.012)), key_dir, spec.kind);
    let diff_key = n.dot(key_dir).max(0.0) * key_sh;
    let diff_fill = n.dot(fill_dir).max(0.0);
    let diff_rim = n.dot(rim_dir).max(0.0);

    let rough = spec.roughness.clamp(0.04, 0.95);
    let spec_pow = (2.0 / (rough * rough) - 1.5).clamp(6.0, 220.0);

    let h_key = key_dir.add(view).norm();
    let h_fill = fill_dir.add(view).norm();
    let h_rim = rim_dir.add(view).norm();
    let sp_key = n.dot(h_key).max(0.0).powf(spec_pow) * key_sh;
    let sp_fill = n.dot(h_fill).max(0.0).powf(spec_pow * 0.45);
    let sp_rim = n.dot(h_rim).max(0.0).powf(spec_pow * 0.65);

    // Studio HDRI softbox environment map reflection
    let env = sample_studio_env(refl, c1, c2, c3);
    let fresnel = 0.04 + 0.96 * (1.0 - ndv).powi(4);

    // Thin-film iridescent rainbow spectral shift based on view angle + position
    let irid_phase = (1.0 - ndv) * 4.2 + pos.0 * 0.9 + pos.1 * 0.7;
    let irid = Vec3::new(
        0.55 + 0.45 * (irid_phase).cos(),
        0.55 + 0.45 * (irid_phase + 2.094).cos(),
        0.55 + 0.45 * (irid_phase + 4.188).cos(),
    );

    // Material-specific physically-inspired shading (supports multi-material parts via `mat_id`!)
    let (mut col, alpha) = match (spec.material, mat_id) {
        // Material ID 2 on Headphones = plush dark lambskin ear cushions / leather headband pad
        (_, 2) => {
            let leather = Vec3::new(0.018, 0.015, 0.014);
            let grain = (pos.0 * 110.0).sin() * (pos.1 * 110.0).cos() * 0.004;
            let base = leather.add(Vec3::new(grain, grain, grain));
            let c = base
                .mul(0.22 + diff_key * 1.15 + diff_fill * 0.30)
                .add(Vec3::new(0.95, 0.85, 0.72).mul(sp_key * 0.10 + fresnel * 0.14))
                .mul(ao);
            (c, 1.0)
        }
        // Material ID 3 on Headphones = deep anodized micro-perforated acoustic grille + golden planar sheen
        (_, 3) => {
            let dot_g = ((pos.1 * 56.0).sin().abs() * (pos.2 * 56.0).sin().abs()).powf(0.6);
            let dark = Vec3::new(0.012, 0.010, 0.009).mix(c1.mul(0.24), dot_g * 0.55);
            let c = dark
                .mul(0.28 + diff_key * 0.90 + diff_fill * 0.35)
                .add(c1.mul(sp_key * 0.55 + fresnel * 0.42))
                .mul(ao);
            (c, 1.0)
        }
        // Material ID 4 on PrismArch = radiant refractive glass prism piercing brutalist concrete!
        (_, 4) => {
            let glass_tint = c2.mix(c3, (pos.1 * 0.55 + 0.5).clamp(0.0, 1.0)).mix(irid, 0.32);
            let internal = sample_studio_env(rd.sub(n.mul(0.35)).norm(), c2, c3, Vec3::new(1.0, 0.95, 0.9));
            let c = internal
                .mul_v(glass_tint)
                .mul(0.75)
                .add(env.mul_v(irid).mul(fresnel * 1.25))
                .add(Vec3::new(1.0, 0.98, 0.96).mul(sp_key * 2.0 + sp_rim * 1.1));
            (c, (0.78 + fresnel * 0.22).clamp(0.0, 1.0))
        }
        (SculptureMaterial::IridescentGlass, _) => {
            // Deep obsidian-crystal interior with electric thin-film Fresnel refraction & luminous rim glow!
            let grad_t = (pos.0 * 0.48 + pos.1 * 0.42 + 0.5).clamp(0.0, 1.0);
            let body_col = c1.mix(c2, grad_t).mix(c3, (1.0 - ndv).powi(2) * 0.65);
            let refr = sample_studio_env(rd.sub(n.mul(0.32)).norm(), c1, c2, c3);
            let deep_core = body_col.mul(0.10 + diff_key * 0.18 + diff_rim * 0.48);
            let sheen = irid.mul_v(body_col.mix(env, 0.65)).mul(fresnel * 2.1);
            let c = deep_core
                .add(refr.mul_v(body_col).mul(0.45))
                .add(sheen)
                .add(Vec3::new(1.0, 0.99, 1.0).mul(sp_key * 2.4 + sp_fill * 0.55 + sp_rim * 1.2))
                .mul(0.38 + 0.62 * ao);
            (c, (0.90 + fresnel * 0.10).clamp(0.0, 1.0))
        }
        (SculptureMaterial::BrushedTitanium, _) => {
            // Rich satin anodized champagne-titanium / B&O machined bronze metal!
            let brush = ((pos.1 * 210.0 + pos.0 * 18.0).sin() * 0.5 + 0.5) * 0.12;
            let metal = c1.mix(c2, 0.35 + brush);
            let dark_metal = metal.mul(0.24);
            let spec_col = metal.mix(Vec3::new(1.0, 0.97, 0.90), 0.45);
            let c = dark_metal
                .mul(0.20 + diff_key * 0.95 + diff_fill * 0.32 + diff_rim * 0.45)
                .add(env.mul_v(metal).mul(0.48 + fresnel * 0.68))
                .add(spec_col.mul(sp_key * 1.9 + sp_fill * 0.45 + sp_rim * 1.05))
                .mul(ao);
            (c, 1.0)
        }
        (SculptureMaterial::LiquidChrome, _) => {
            let chrome_env = sample_studio_env(refl, c1, c2, c3);
            let tint = Vec3::new(0.86, 0.89, 0.95).mix(irid, fresnel * 0.32);
            let c = chrome_env
                .mul_v(tint)
                .mul(0.82)
                .add(c1.mul(diff_rim * 0.42))
                .add(Vec3::new(1.0, 1.0, 1.0).mul(sp_key * 2.4 + sp_fill * 0.55 + sp_rim * 1.15))
                .mul(0.42 + 0.58 * ao);
            (c, 1.0)
        }
        (SculptureMaterial::ObsidianGold, _) => {
            let base = if mat_id == 1 {
                c1
            } else {
                Vec3::new(0.022, 0.025, 0.036)
            };
            let c = base
                .mul(0.20 + diff_key * 0.85 + diff_fill * 0.30)
                .add(env.mul_v(c1.mix(c2, 0.45)).mul(fresnel * 1.15))
                .add(c1.mix(Vec3::new(1.0, 0.95, 0.85), 0.48).mul(sp_key * 1.85 + sp_rim * 1.05))
                .mul(ao);
            (c, 1.0)
        }
        (SculptureMaterial::MatteCeramic, _) => {
            // Dramatic museum travertine concrete with crisp directional shadows and warm key light!
            let micro = ((pos.0 * 84.0 + pos.2 * 62.0).sin() * (pos.1 * 96.0).cos()) * 0.018;
            let stone = c1.mul(0.62).add(Vec3::new(micro, micro, micro * 0.9));
            let c = stone
                .mul(0.18 + diff_key * 1.15 + diff_fill * 0.24 + diff_rim * 0.18)
                .add(c2.mul(diff_fill * 0.08))
                .add(Vec3::new(1.0, 0.97, 0.92).mul(sp_key * 0.22 + fresnel * 0.12))
                .mul(ao * ao.sqrt());
            (c, 1.0)
        }
    };

    // ACES Filmic Tone Mapping for luminous non-clipping specular highlights
    col = Vec3::new(aces_tone(col.0), aces_tone(col.1), aces_tone(col.2));
    // Gamma encode linear -> sRGB
    let sr = col.0.clamp(0.0, 1.0).powf(1.0 / 2.15);
    let sg = col.1.clamp(0.0, 1.0).powf(1.0 / 2.15);
    let sb = col.2.clamp(0.0, 1.0).powf(1.0 / 2.15);
    [sr * alpha, sg * alpha, sb * alpha, alpha]
}

#[inline]
fn aces_tone(x: f32) -> f32 {
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    ((x * (a * x + b)) / (x * (c * x + d) + e)).clamp(0.0, 1.0)
}

/// Studio softbox HDRI procedural environment map (overhead main strip light + colored side bounce cards).
#[inline]
fn sample_studio_env(dir: Vec3, c1: Vec3, c2: Vec3, c3: Vec3) -> Vec3 {
    let up_t = (dir.1 * 0.5 + 0.5).clamp(0.0, 1.0);
    let base = Vec3::new(0.05, 0.06, 0.10).mix(Vec3::new(0.18, 0.22, 0.30), up_t);

    // Overhead crisp rectangular studio softbox strip
    let sb_top = ((-((dir.1 - 0.82).powi(2) * 18.0 + dir.0.powi(2) * 3.5)).exp()) * 2.4;
    // Left primary colored bounce softbox
    let sb_left = ((-((dir.0 + 0.78).powi(2) * 8.0 + (dir.1 - 0.22).powi(2) * 6.0)).exp()) * 1.85;
    // Right secondary colored rim softbox
    let sb_right = ((-((dir.0 - 0.80).powi(2) * 8.0 + (dir.1 + 0.10).powi(2) * 6.0)).exp()) * 1.75;
    // Lower back accent bounce
    let sb_back = ((-((dir.2 + 0.75).powi(2) * 7.0 + (dir.1 + 0.35).powi(2) * 6.0)).exp()) * 1.35;

    base.add(Vec3::new(1.0, 0.99, 0.97).mul(sb_top))
        .add(c1.mul(sb_left))
        .add(c2.mul(sb_right))
        .add(c3.mul(sb_back))
}

#[inline]
fn calc_normal(p: Vec3, kind: SculptureKind) -> Vec3 {
    const E: f32 = 0.0022;
    let d1 = map_sdf(p.add(Vec3::new(E, -E, -E)), kind).0;
    let d2 = map_sdf(p.add(Vec3::new(-E, -E, E)), kind).0;
    let d3 = map_sdf(p.add(Vec3::new(-E, E, -E)), kind).0;
    let d4 = map_sdf(p.add(Vec3::new(E, E, E)), kind).0;
    Vec3::new(d1 - d2 - d3 + d4, -d1 - d2 + d3 + d4, -d1 + d2 - d3 + d4).norm()
}

#[inline]
fn soft_shadow(ro: Vec3, rd: Vec3, kind: SculptureKind) -> f32 {
    let mut res = 1.0f32;
    let mut t = 0.04f32;
    for _ in 0..18 {
        let (h, _) = map_sdf(ro.add(rd.mul(t)), kind);
        if h < 0.0015 {
            return 0.18;
        }
        res = res.min(7.5 * h / t);
        t += h.clamp(0.03, 0.25);
        if t > 3.2 {
            break;
        }
    }
    res.clamp(0.18, 1.0)
}

#[inline]
fn smin(a: f32, b: f32, k: f32) -> f32 {
    let h = (k - (a - b).abs()).max(0.0) / k;
    a.min(b) - h * h * k * 0.25
}

#[inline]
fn sd_box(p: Vec3, b: Vec3) -> f32 {
    let q = p.abs().sub(b);
    q.max_s(0.0).len() + q.0.max(q.1.max(q.2)).min(0.0)
}

#[inline]
fn sd_round_box(p: Vec3, b: Vec3, r: f32) -> f32 {
    sd_box(p, b) - r
}

#[inline]
fn sd_torus(p: Vec3, major_r: f32, minor_r: f32) -> f32 {
    let qx = (p.0 * p.0 + p.2 * p.2).sqrt() - major_r;
    (qx * qx + p.1 * p.1).sqrt() - minor_r
}

#[inline]
fn sd_capsule(p: Vec3, a: Vec3, b: Vec3, r: f32) -> f32 {
    let pa = p.sub(a);
    let ba = b.sub(a);
    let h = (pa.dot(ba) / ba.dot(ba).max(1e-6)).clamp(0.0, 1.0);
    pa.sub(ba.mul(h)).len() - r
}

#[inline]
fn sd_cylinder_x(p: Vec3, r: f32, half_len: f32) -> f32 {
    let dyz = (p.1 * p.1 + p.2 * p.2).sqrt() - r;
    let dx = p.0.abs() - half_len;
    dyz.max(dx).min(0.0) + (dyz.max(0.0).powi(2) + dx.max(0.0).powi(2)).sqrt()
}

/// Evaluates the signed distance and material part ID `(distance, mat_id)` for each 3D hero sculpture.
#[inline]
fn map_sdf(p: Vec3, kind: SculptureKind) -> (f32, u8) {
    match kind {
        SculptureKind::TorusKnot => {
            // Seamless braided 3-strand twisted obsidian-glass infinity torus (zero branch-cut!)
            let ang = p.2.atan2(p.0);
            let r_xz = (p.0 * p.0 + p.2 * p.2).sqrt();
            let qx = r_xz - 0.86;
            let qy = p.1;
            let twist = ang * 2.0; // exact integer harmonic -> 100% seamless around full 2*PI!
            let (st, ct) = twist.sin_cos();
            let rx = qx * ct - qy * st;
            let ry = qx * st + qy * ct;
            // 3 smooth braided strands arranged at 120° around the torus core
            let mut knot = 1e9f32;
            for k in 0..3 {
                let a = (k as f32) * (TAU / 3.0);
                let cx = 0.23 * a.cos();
                let cy = 0.23 * a.sin();
                let d = ((rx - cx).powi(2) + (ry - cy).powi(2)).sqrt() - 0.145;
                knot = smin(knot, d, 0.06);
            }
            let knot_scaled = knot * 0.58;
            // Inner floating glass core orb
            let core = p.len() - 0.24;
            if core < knot_scaled {
                (core, 1)
            } else {
                (knot_scaled, 0)
            }
        }
        SculptureKind::Headphones => {
            // True 3D Sculpted Bang & Olufsen / Apple AirPods Max Flagship Planar Headphones!
            let q = Vec3::new(p.0.abs(), p.1, p.2);

            // 1. Wide sculpted ergonomic arched titanium headband
            let hb_p = Vec3::new(q.0, q.1 - 0.18, q.2);
            let r_xy = (hb_p.0 * hb_p.0 + hb_p.1 * hb_p.1).sqrt();
            let band_arc = ((r_xy - 0.90).powi(2) + (hb_p.2 * 0.50).powi(2)).sqrt() - 0.068;
            let band = band_arc.max(-hb_p.1 - 0.16);

            // 2. Inner saddle-leather headband cushion (mat 2)
            let pad_arc = ((r_xy - 0.81).powi(2) + (hb_p.2 * 0.68).powi(2)).sqrt() - 0.052;
            let pad = pad_arc.max(-hb_p.1 + 0.14);

            // 3. Sleek tapered CNC titanium telescoping stem + cylindrical swivel yoke
            let yoke = sd_capsule(
                q,
                Vec3::new(0.90, -0.02, 0.0),
                Vec3::new(0.82, -0.58, 0.0),
                0.036,
            );
            let slider = sd_capsule(
                q,
                Vec3::new(0.90, 0.04, 0.0),
                Vec3::new(0.88, -0.18, 0.0),
                0.052,
            );
            let metal_band = smin(smin(band, slider, 0.03), yoke, 0.025);

            // 4. Sculpted oval anodized aluminum-titanium outer earcup shell (smooth elliptical dome!)
            let cup_p = q.sub(Vec3::new(0.70, -0.60, 0.0)).rot_z(0.16);
            // Smooth oval dome: stretched ellipsoid shell
            let dome = (Vec3::new(cup_p.0 * 1.55 - 0.12, cup_p.1 * 0.82, cup_p.2 * 1.06).len() - 0.34) * 0.62;
            let cup_flat = dome.max(-cup_p.0 - 0.02).max(cup_p.0 - 0.24);
            // Precision recessed oval acoustic open-back grille (mat 3)
            let grille_cut = (Vec3::new(cup_p.1 * 0.90, cup_p.2 * 1.18, 0.0).len() - 0.24).max(-cup_p.0 + 0.15);
            let cup_shell = cup_flat.max(-grille_cut);
            let grille_plate = (Vec3::new(cup_p.1 * 0.92, cup_p.2 * 1.20, 0.0).len() - 0.235)
                .max((cup_p.0 - 0.175).abs() - 0.025);
            // Machined outer champagne ring bevel around acoustic grille
            let trim_ring = sd_torus(
                Vec3::new(cup_p.1 * 0.92, cup_p.0 - 0.19, cup_p.2 * 1.20),
                0.245,
                0.024,
            );
            let metal = smin(metal_band, cup_shell, 0.03).min(trim_ring);

            // 5. Plush contoured lambskin memory-foam oval earpad torus (mat 2)
            let pad_p = Vec3::new(cup_p.0 + 0.12, cup_p.1 * 0.82, cup_p.2 * 1.06);
            let ear_cushion = sd_torus(Vec3::new(pad_p.1, pad_p.0, pad_p.2), 0.26, 0.118);
            let ear_back = sd_cylinder_x(
                Vec3::new(cup_p.0 + 0.03, cup_p.1 * 0.82, cup_p.2 * 1.06),
                0.25,
                0.04,
            );
            let leather = pad.min(ear_cushion).min(ear_back);

            if grille_plate < metal && grille_plate < leather {
                (grille_plate, 3)
            } else if leather < metal {
                (leather, 2)
            } else {
                (metal, 0)
            }
        }
        SculptureKind::ChromeOrb => {
            // Sculpted Liquid-Chrome Harmonic Soundwave Sphere + Tilted Orbiting Halo Ring
            let r_base = p.len();
            let disp = ((p.0 * 7.5).sin() * (p.1 * 7.5).cos() * (p.2 * 7.5).sin()) * 0.095
                + ((p.1 * 18.0).sin()) * 0.024;
            let orb = (r_base - 0.78 + disp) * 0.72;
            let rp = p.rot_x(0.62).rot_z(-0.42);
            let ring = sd_torus(rp, 1.16, 0.052);
            let ring2 = sd_torus(p.rot_x(-0.45).rot_z(0.55), 1.02, 0.024);
            let rings = ring.min(ring2);
            if rings < orb {
                (rings, 1)
            } else {
                (orb, 0)
            }
        }
        SculptureKind::PrismArch => {
            // Monumental Brutalist Travertine Pavilion Arches piercing a Refractive Glass Cube!
            let base_slab = sd_round_box(p.sub(Vec3::new(0.0, -0.78, 0.0)), Vec3::new(1.05, 0.10, 0.72), 0.02);
            // Main cantilevered brutalist monolith frame with circular portal cutout
            let wall = sd_round_box(p.sub(Vec3::new(-0.12, 0.05, -0.08)), Vec3::new(0.76, 0.78, 0.18), 0.025);
            let portal = ((p.0 + 0.12).powi(2) + (p.1 + 0.05).powi(2)).sqrt() - 0.42;
            let arch = wall.max(-portal);
            // Architectural colonnade fins
            let col_r = sd_round_box(p.sub(Vec3::new(0.78, -0.06, -0.22)), Vec3::new(0.11, 0.68, 0.24), 0.02);
            let beam = sd_round_box(p.sub(Vec3::new(0.22, 0.72, -0.10)), Vec3::new(0.88, 0.09, 0.30), 0.02);
            let concrete = base_slab.min(arch).min(col_r).min(beam);

            // Floating tilted refractive glass prism piercing the circular arch!
            let gp = p.sub(Vec3::new(0.16, 0.04, 0.26)).rot_y(0.45).rot_x(0.32);
            let glass_cube = sd_round_box(gp, Vec3::new(0.34, 0.34, 0.34), 0.045);

            if glass_cube < concrete {
                (glass_cube, 4)
            } else {
                (concrete, 0)
            }
        }
        SculptureKind::CrystalRings => {
            // 3 Interlocking Gyroscopic Precision Chamfered Rings + Luminous Core
            let r1 = sd_torus(p.rot_x(0.55).rot_z(0.25), 1.05, 0.085);
            let r2 = sd_torus(p.rot_y(0.85).rot_x(-0.62), 0.80, 0.072);
            let r3 = sd_torus(p.rot_z(1.15).rot_x(0.95), 0.54, 0.058);
            let core = p.len() - 0.24;
            let rings = r1.min(r2).min(r3);
            if core < rings {
                (core, 1)
            } else {
                (rings, 0)
            }
        }
        SculptureKind::LiquidRibbon => {
            // Seamless flowing 3D double-helix liquid wave sculpture (zero branch cut!)
            let ang = p.2.atan2(p.0);
            let r = (p.0 * p.0 + p.2 * p.2).sqrt();
            let wave_y = (ang * 2.0).sin() * 0.30;
            let qx = r - 0.90;
            let qy = p.1 - wave_y;
            let (st, ct) = (ang + PI * 0.25).sin_cos();
            let rx = qx * ct - qy * st;
            let ry = qx * st + qy * ct;
            let ribbon = sd_round_box(Vec3::new(rx, ry, 0.0), Vec3::new(0.048, 0.30, 0.0), 0.048) * 0.62;
            let accent_r = ((r - 0.90).powi(2) + (p.1 + wave_y * 0.85).powi(2)).sqrt() - 0.055;
            if accent_r < ribbon {
                (accent_r, 1)
            } else {
                (ribbon, 0)
            }
        }
    }
}

#[allow(dead_code)]
fn _tau_keep() -> f32 {
    TAU
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_raymarched_sculptures_render_alpha_and_shading() {
        for kind in [
            SculptureKind::TorusKnot,
            SculptureKind::Headphones,
            SculptureKind::ChromeOrb,
            SculptureKind::PrismArch,
        ] {
            let spec = SculptureSpec {
                kind,
                ..Default::default()
            };
            let c = render_sculpture(96, 96, &spec);
            let opaque = c.data.chunks_exact(4).filter(|p| p[3] > 200).count();
            let transparent = c.data.chunks_exact(4).filter(|p| p[3] == 0).count();
            assert!(opaque > 500, "{kind:?} should render opaque sculpture pixels, got {opaque}");
            assert!(transparent > 500, "{kind:?} should preserve transparent studio margin");
        }
    }
}
