//! Pure-Rust animation director (`vernis animate`) producing seamless looping APNG & GIF89a
//! social/README teaser cards plus studio storyboard preview contact sheets (`--sheet`).

use std::collections::HashMap;
use std::f32::consts::TAU;
use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::blend::{apply_alpha_mask, composite_canvas, BlendMode};
use crate::canvas::Canvas;
use crate::codec::apng::encode_apng;
use crate::codec::gif::encode_gif;
use crate::codec::save_canvas;
use crate::color::Color;
use crate::dsl::parse_scene_with_tokens;
use crate::error::{Result, VernisError};
use crate::font::FontRegistry;
use crate::paint::Paint;
use crate::scene::{render_scene, Layer, LayerKind, Scene};
use crate::text::{layout_text, render_text_layout, TextStyle};
use crate::transform::Transform2D;
use crate::vector::{FillRule, LineCap, LineJoin, Path as VPath, StrokeStyle};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnimFx {
    Orbit,
    Shimmer,
    Pulse,
    Aurora,
}

impl AnimFx {
    pub fn parse(s: &str) -> Result<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "orbit" | "3d" | "spin" => Ok(Self::Orbit),
            "shimmer" | "sheen" | "glass" => Ok(Self::Shimmer),
            "pulse" | "breathe" | "glow" => Ok(Self::Pulse),
            "aurora" | "waves" | "flow" => Ok(Self::Aurora),
            other => Err(VernisError::Cli(format!(
                "Unknown --fx '{other}' (expected orbit|shimmer|pulse|aurora)"
            ))),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Orbit => "orbit",
            Self::Shimmer => "shimmer",
            Self::Pulse => "pulse",
            Self::Aurora => "aurora",
        }
    }
}

#[derive(Debug, Clone)]
pub struct AnimateConfig {
    pub scene_path: PathBuf,
    pub output_path: PathBuf,
    pub frames: usize,
    pub fps: u16,
    pub fx: AnimFx,
    pub scale: f32,
    pub sheet_path: Option<PathBuf>,
    pub params: HashMap<String, String>,
    pub tokens: HashMap<String, String>,
}

#[derive(Debug, Clone)]
pub struct AnimateSummary {
    pub frames: usize,
    pub fps: u16,
    pub width: u32,
    pub height: u32,
    pub fx: AnimFx,
    pub output_path: PathBuf,
    pub output_bytes: usize,
    pub sheet_path: Option<PathBuf>,
    pub elapsed_ms: f64,
}

/// Runs the full `vernis animate` pipeline: parses `.vrn`, renders seamless looping frames,
/// encodes APNG or GIF89a, and optionally saves a studio storyboard contact sheet PNG.
pub fn run_animate(cfg: &AnimateConfig, fonts: &FontRegistry) -> Result<AnimateSummary> {
    let t0 = Instant::now();
    let frame_count = cfg.frames.clamp(2, 120);
    let fps = cfg.fps.clamp(1, 60);

    let src = std::fs::read_to_string(&cfg.scene_path)?;
    let base_dir = cfg.scene_path.parent().unwrap_or_else(|| Path::new("."));
    let scene = parse_scene_with_tokens(&src, &cfg.params, &cfg.tokens, base_dir)?.scaled(cfg.scale)?;

    let frames = render_animation_frames(&scene, fonts, frame_count, cfg.fx)?;
    let ext = cfg
        .output_path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("apng")
        .to_ascii_lowercase();

    let encoded = match ext.as_str() {
        "gif" => encode_gif(&frames, fps)?,
        "apng" | "png" => encode_apng(&frames, fps, 0)?,
        other => {
            return Err(VernisError::Cli(format!(
                "Unsupported animation output extension '.{other}' (expected .apng or .gif)"
            )));
        }
    };

    if let Some(parent) = cfg.output_path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&cfg.output_path, &encoded)?;

    let mut saved_sheet = None;
    if let Some(sheet_p) = &cfg.sheet_path {
        let sheet = build_storyboard_sheet(&frames, fps, cfg.fx, fonts);
        save_canvas(&sheet, sheet_p, 92)?;
        saved_sheet = Some(sheet_p.clone());
    }

    Ok(AnimateSummary {
        frames: frames.len(),
        fps,
        width: scene.width,
        height: scene.height,
        fx: cfg.fx,
        output_path: cfg.output_path.clone(),
        output_bytes: encoded.len(),
        sheet_path: saved_sheet,
        elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0,
    })
}

/// Renders `frame_count` seamlessly looping `Canvas` frames for the given `Scene` and `AnimFx`.
pub fn render_animation_frames(
    scene: &Scene,
    fonts: &FontRegistry,
    frame_count: usize,
    fx: AnimFx,
) -> Result<Vec<Canvas>> {
    let n = frame_count.clamp(2, 120);
    let mut frames = Vec::with_capacity(n);

    match fx {
        AnimFx::Orbit => {
            if has_sculpture(&scene.root) {
                for i in 0..n {
                    let t = (i as f32) / (n as f32);
                    let mut sc = scene.clone();
                    animate_orbit_layer(&mut sc.root, t);
                    let out = render_scene(&sc, fonts)?;
                    frames.push(out.canvas);
                }
            } else {
                // Graceful fallback when scene has no 3D sculpture: apply diagonal glass shimmer
                let base = render_scene(scene, fonts)?;
                let targets = find_shimmer_targets(&base.nodes, scene.width, scene.height);
                for i in 0..n {
                    let t = (i as f32) / (n as f32);
                    let mut c = base.canvas.clone();
                    apply_shimmer_sweep(&mut c, &targets, t);
                    frames.push(c);
                }
            }
        }
        AnimFx::Shimmer => {
            let base = render_scene(scene, fonts)?;
            let targets = find_shimmer_targets(&base.nodes, scene.width, scene.height);
            for i in 0..n {
                let t = (i as f32) / (n as f32);
                let mut c = base.canvas.clone();
                apply_shimmer_sweep(&mut c, &targets, t);
                frames.push(c);
            }
        }
        AnimFx::Aurora => {
            for i in 0..n {
                let t = (i as f32) / (n as f32);
                let mut sc = scene.clone();
                animate_aurora_paint(&mut sc.background, t);
                animate_aurora_layer(&mut sc.root, t);
                let out = render_scene(&sc, fonts)?;
                frames.push(out.canvas);
            }
        }
        AnimFx::Pulse => {
            let has_hero = has_pulse_target(&scene.root);
            for i in 0..n {
                let t = (i as f32) / (n as f32);
                let mut sc = scene.clone();
                let wave = (t * TAU).sin();
                let pulse_01 = 0.5 - 0.5 * (t * TAU).cos();
                if has_hero {
                    animate_pulse_layer(&mut sc.root, wave);
                }
                if let Some(bloom) = &mut sc.grade.bloom {
                    bloom.intensity = (bloom.intensity + 0.14 * pulse_01).clamp(0.0, 1.0);
                }
                let mut out = render_scene(&sc, fonts)?;
                if !has_hero {
                    apply_center_aura_pulse(&mut out.canvas, pulse_01);
                }
                frames.push(out.canvas);
            }
        }
    }

    Ok(frames)
}

fn has_sculpture(layer: &Layer) -> bool {
    if matches!(layer.kind, LayerKind::Sculpture { .. }) {
        return true;
    }
    layer.children.iter().any(has_sculpture)
}

fn animate_orbit_layer(layer: &mut Layer, t: f32) {
    if let LayerKind::Sculpture { spec } = &mut layer.kind {
        spec.yaw_deg += t * 360.0;
        spec.pitch_deg += (t * TAU).sin() * 5.0;
    }
    for ch in &mut layer.children {
        animate_orbit_layer(ch, t);
    }
}

fn has_pulse_target(layer: &Layer) -> bool {
    let is_hero = matches!(layer.kind, LayerKind::Sculpture { .. } | LayerKind::Chart { .. })
        || matches!(layer.role.as_deref(), Some("product" | "hero-subject" | "cta"));
    if is_hero {
        return true;
    }
    layer.children.iter().any(has_pulse_target)
}

fn animate_pulse_layer(layer: &mut Layer, wave: f32) {
    let s = 1.0 + 0.045 * wave;
    if let LayerKind::Sculpture { spec } = &mut layer.kind {
        spec.zoom *= s;
        return;
    }
    if matches!(layer.role.as_deref(), Some("product" | "hero-subject")) {
        layer.transform.scale_x *= s;
        layer.transform.scale_y *= s;
        return;
    }
    for ch in &mut layer.children {
        animate_pulse_layer(ch, wave);
    }
}

fn animate_aurora_paint(paint: &mut Paint, t: f32) {
    let ang = t * TAU;
    match paint {
        Paint::SilkWaves {
            angle_deg, scale, ..
        } => {
            *angle_deg += 18.0 * ang.sin();
            *scale = (*scale * (1.0 + 0.08 * ang.cos())).max(0.2);
        }
        Paint::Topography { scale, .. } => {
            *scale = (*scale * (1.0 + 0.07 * ang.sin())).max(0.2);
        }
        Paint::Caustics {
            scale, intensity, ..
        } => {
            *scale = (*scale * (1.0 + 0.09 * ang.sin())).max(0.2);
            *intensity = (*intensity * (1.0 + 0.16 * ang.cos())).clamp(0.05, 2.0);
        }
        Paint::RayBurst { twist, .. } => {
            *twist += 0.22 * ang.sin();
        }
        Paint::MeshGradient { points, .. } => {
            for (idx, pt) in points.iter_mut().enumerate() {
                let phase = ang + (idx as f32) * 1.4;
                pt.x = (pt.x + 0.055 * phase.cos()).clamp(0.0, 1.0);
                pt.y = (pt.y + 0.055 * phase.sin()).clamp(0.0, 1.0);
            }
        }
        Paint::LinearGradient { angle_deg, .. } => {
            *angle_deg += 14.0 * ang.sin();
        }
        _ => {}
    }
}

fn animate_aurora_layer(layer: &mut Layer, t: f32) {
    for f in &mut layer.fills {
        animate_aurora_paint(f, t);
    }
    for ch in &mut layer.children {
        animate_aurora_layer(ch, t);
    }
}

fn find_shimmer_targets(nodes: &[crate::scene::ComputedNode], cw: u32, ch: u32) -> Vec<[f32; 4]> {
    let mut rects: Vec<[f32; 4]> = nodes
        .iter()
        .filter(|n| {
            matches!(n.role.as_deref(), Some("product" | "card" | "cta"))
                && n.rect[2] >= 60.0
                && n.rect[3] >= 60.0
        })
        .map(|n| n.rect)
        .collect();
    if rects.is_empty() {
        rects.push([0.0, 0.0, cw as f32, ch as f32]);
    }
    rects
}

fn apply_shimmer_sweep(canvas: &mut Canvas, rects: &[[f32; 4]], t: f32) {
    let cw = canvas.width as i32;
    let ch = canvas.height as i32;
    // Sweep diagonal band from -0.35 to +1.35 across normalized (0.72*u + 0.28*v)
    let sweep = -0.35 + t * 1.70;
    let inv_sigma2 = 1.0 / (0.105 * 0.105);

    for &[rx, ry, rw, rh] in rects {
        let x0 = (rx.floor() as i32).clamp(0, cw);
        let y0 = (ry.floor() as i32).clamp(0, ch);
        let x1 = ((rx + rw).ceil() as i32).clamp(x0, cw);
        let y1 = ((ry + rh).ceil() as i32).clamp(y0, ch);
        let inv_w = 1.0 / rw.max(1.0);
        let inv_h = 1.0 / rh.max(1.0);

        for py in y0..y1 {
            let v = (py as f32 - ry) * inv_h;
            for px in x0..x1 {
                let u = (px as f32 - rx) * inv_w;
                let diag = u * 0.72 + v * 0.28;
                let dist = diag - sweep;
                let g = (-dist * dist * inv_sigma2).exp();
                if g < 0.01 {
                    continue;
                }
                // Soft elliptical edge fade inside target card so corners stay smooth
                let ex = (u - 0.5) * 2.0;
                let ey = (v - 0.5) * 2.0;
                let edge_fade = (1.0 - (ex * ex).max(ey * ey).powf(4.0)).clamp(0.0, 1.0);
                let boost = g * edge_fade * 0.28;
                if boost <= 0.002 {
                    continue;
                }
                let off = ((py as usize) * (canvas.width as usize) + (px as usize)) * 4;
                // Luminous cool-white liquid glass sheen additive lift
                let r = (canvas.data[off] as f32 + 210.0 * boost).min(255.0) as u8;
                let gr = (canvas.data[off + 1] as f32 + 235.0 * boost).min(255.0) as u8;
                let b = (canvas.data[off + 2] as f32 + 255.0 * boost).min(255.0) as u8;
                canvas.data[off] = r;
                canvas.data[off + 1] = gr;
                canvas.data[off + 2] = b;
            }
        }
    }
}

fn apply_center_aura_pulse(canvas: &mut Canvas, pulse_01: f32) {
    let strength = 0.14 * pulse_01;
    if strength <= 0.002 {
        return;
    }
    let w = canvas.width as f32;
    let h = canvas.height as f32;
    let cx = w * 0.5;
    let cy = h * 0.5;
    let inv_r = 1.0 / (w.min(h) * 0.52).max(1.0);
    for py in 0..canvas.height {
        let dy = (py as f32 - cy) * inv_r;
        for px in 0..canvas.width {
            let dx = (px as f32 - cx) * inv_r;
            let d2 = dx * dx + dy * dy;
            if d2 >= 1.2 {
                continue;
            }
            let lift = (-d2 * 2.4).exp() * strength;
            let off = ((py as usize) * (canvas.width as usize) + (px as usize)) * 4;
            canvas.data[off] = (canvas.data[off] as f32 + 160.0 * lift).min(255.0) as u8;
            canvas.data[off + 1] = (canvas.data[off + 1] as f32 + 200.0 * lift).min(255.0) as u8;
            canvas.data[off + 2] = (canvas.data[off + 2] as f32 + 255.0 * lift).min(255.0) as u8;
        }
    }
}

/// Builds a sleek multi-frame studio storyboard sheet (4×2 or 3×2 grid) for instant visual review.
pub fn build_storyboard_sheet(
    frames: &[Canvas],
    fps: u16,
    fx: AnimFx,
    fonts: &FontRegistry,
) -> Canvas {
    let total = frames.len();
    let (cols, pick_count) = if total >= 8 {
        (4usize, 8usize)
    } else if total >= 6 {
        (3usize, 6usize)
    } else {
        (total.clamp(1, 4), total.max(1))
    };
    let rows = pick_count.div_ceil(cols);

    let mut picked: Vec<(usize, &Canvas)> = Vec::with_capacity(pick_count);
    for k in 0..pick_count {
        let idx = if pick_count == 1 {
            0
        } else {
            (k * (total - 1)) / (pick_count - 1)
        };
        picked.push((idx, &frames[idx]));
    }

    let fw = frames[0].width.max(1);
    let fh = frames[0].height.max(1);
    let tile_w = 420u32;
    let tile_h = ((tile_w as f32) * (fh as f32 / fw as f32)).round().clamp(140.0, 560.0) as u32;

    let pad = 36u32;
    let gap = 22u32;
    let header_h = 74u32;
    let label_h = 30u32;

    let sheet_w = pad * 2 + (cols as u32) * tile_w + ((cols.saturating_sub(1)) as u32) * gap;
    let sheet_h =
        pad * 2 + header_h + (rows as u32) * (tile_h + label_h) + ((rows.saturating_sub(1)) as u32) * gap;

    let mut sheet = Canvas::filled(sheet_w, sheet_h, Color::from_rgb8(9, 12, 22));

    // Title header
    let title = format!(
        "VERNIS ANIMATION STORYBOARD  ·  FX: {}  ·  {} FRAMES @ {} FPS ({}x{})",
        fx.as_str().to_ascii_uppercase(),
        total,
        fps,
        fw,
        fh
    );
    let title_style = TextStyle {
        font_family: "mono".into(),
        font_size: 20.0,
        weight: 700,
        fill: Paint::Solid(Color::from_rgb8(240, 249, 255)),
        ..Default::default()
    };
    let tl = layout_text(fonts, &title, &title_style, Some((sheet_w - pad * 2) as f32), None);
    render_text_layout(
        &mut sheet,
        fonts,
        &tl,
        &title_style,
        [pad as f32, (pad + 10) as f32, (sheet_w - pad * 2) as f32, 30.0],
    );

    let sub = format!(
        "Showing {pick_count} keyframes across 1 full seamless loop ({:.2}s duration) — APNG / GIF89a",
        total as f32 / (fps.max(1) as f32)
    );
    let sub_style = TextStyle {
        font_family: "sans".into(),
        font_size: 14.5,
        weight: 400,
        fill: Paint::Solid(Color::from_rgb8(148, 163, 184)),
        ..Default::default()
    };
    let sl = layout_text(fonts, &sub, &sub_style, Some((sheet_w - pad * 2) as f32), None);
    render_text_layout(
        &mut sheet,
        fonts,
        &sl,
        &sub_style,
        [pad as f32, (pad + 38) as f32, (sheet_w - pad * 2) as f32, 24.0],
    );

    let border_st = StrokeStyle {
        width: 1.5,
        cap: LineCap::Round,
        join: LineJoin::Round,
        miter_limit: 4.0,
        dash_array: Vec::new(),
        dash_offset: 0.0,
    };
    let border_col = Color::from_rgba8(148, 163, 184, 72).to_premul_rgba8();

    let lbl_style = TextStyle {
        font_family: "mono".into(),
        font_size: 13.0,
        weight: 700,
        fill: Paint::Solid(Color::from_rgb8(125, 211, 252)),
        ..Default::default()
    };

    for (k, (frame_idx, frame)) in picked.iter().enumerate() {
        let col = k % cols;
        let row = k / cols;
        let tx = pad + (col as u32) * (tile_w + gap);
        let ty = pad + header_h + (row as u32) * (tile_h + label_h + gap);

        let mut scaled = frame.resize(tile_w, tile_h);
        let rmask = VPath::rounded_rect(0.0, 0.0, tile_w as f32, tile_h as f32, [14.0; 4], 0.6)
            .rasterize_mask(tile_w, tile_h, FillRule::NonZero, &Transform2D::IDENTITY);
        apply_alpha_mask(&mut scaled, &rmask);
        composite_canvas(&mut sheet, &scaled, tx as i32, ty as i32, 1.0, BlendMode::Normal, None);

        // Crisp rounded tile frame
        let bp = VPath::rounded_rect(
            tx as f32,
            ty as f32,
            tile_w as f32,
            tile_h as f32,
            [14.0; 4],
            0.6,
        );
        bp.stroke_to_fill(&border_st)
            .fill_onto(&mut sheet, FillRule::NonZero, &Transform2D::IDENTITY, |_, _| border_col);

        let sec = (*frame_idx as f32) / (fps.max(1) as f32);
        let pct = ((*frame_idx as f32) / (total.max(1) as f32) * 100.0).round() as u32;
        let cap = format!("FRAME {:02}/{:02}  ·  {:.2}s  ({pct}%)", frame_idx + 1, total, sec);
        let cl = layout_text(fonts, &cap, &lbl_style, Some(tile_w as f32), None);
        render_text_layout(
            &mut sheet,
            fonts,
            &cl,
            &lbl_style,
            [(tx + 4) as f32, (ty + tile_h + 7) as f32, tile_w as f32, 22.0],
        );
    }

    sheet
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsl::parse_scene;

    #[test]
    fn test_animate_all_four_fx_produce_valid_apng_gif_and_sheet() {
        let dsl = r##"
            canvas 160x100 {
                bg: silk-waves(#060918, #1D1545, #0284C7, #EC4899, 1.1, 20deg);
                sculpture#orb "torus-knot" {
                    position: absolute; anchor: center; w: 68; h: 68;
                    material: "glass"; primary: #38BDF8; secondary: #8B5CF6; accent: #F472B6;
                    role: "product";
                }
            }
        "##;
        let scene = parse_scene(dsl, &HashMap::new(), Path::new(".")).unwrap();
        let fonts = FontRegistry::new_system();

        for fx in [AnimFx::Orbit, AnimFx::Shimmer, AnimFx::Pulse, AnimFx::Aurora] {
            let frames = render_animation_frames(&scene, &fonts, 4, fx).unwrap();
            assert_eq!(frames.len(), 4);
            // Frames should actually animate (frame 0 != frame 1 at peak phase t=0.25)
            assert_ne!(
                frames[0].data,
                frames[1].data,
                "Expected fx '{}' to animate visibly between frames",
                fx.as_str()
            );
            let apng = encode_apng(&frames, 12, 0).unwrap();
            assert!(apng.windows(4).any(|w| w == b"acTL"));
            assert!(apng.windows(4).any(|w| w == b"fdAT"));

            let gif = encode_gif(&frames, 12).unwrap();
            assert!(gif.starts_with(b"GIF89a"));
            assert!(gif.windows(11).any(|w| w == b"NETSCAPE2.0"));
        }

        let frames = render_animation_frames(&scene, &fonts, 6, AnimFx::Shimmer).unwrap();
        let sheet = build_storyboard_sheet(&frames, 12, AnimFx::Shimmer, &fonts);
        assert!(sheet.width > 1000 && sheet.height > 400);
    }
}
