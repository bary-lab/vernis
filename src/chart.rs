//! Native first-class vector data-visualization chart engine (`chart bar|donut|sparkline|ring`).
//! Generates analytical vector paths, smooth Catmull-Rom splines, rounded bars, radial progress
//! rings, and proportional annular donuts rendered cleanly to BOTH Canvas (PNG/WebP/JPEG/PDF)
//! and vector SVG (`<path>`, `<circle>`, `<linearGradient>`, `<text>`).

use std::fmt::Write as _;

use crate::canvas::Canvas;
use crate::codec::svg_export::{emit_paint_ref_pub, path_to_svg_d, xml_escape_pub};
use crate::color::Color;
use crate::error::{Result, VernisError};
use crate::font::FontRegistry;
use crate::paint::{GradientStop, Paint, PaintSampler};
use crate::simd::fill_solid_masked_row;
use crate::text::{layout_text, render_text_layout, TextAlign, TextStyle};
use crate::transform::Transform2D;
use crate::vector::{AlphaMask, FillRule, LineCap, LineJoin, Path as VPath, StrokeStyle};

const DEFAULT_PALETTE: [Color; 6] = [
    Color { r: 56.0 / 255.0, g: 189.0 / 255.0, b: 248.0 / 255.0, a: 1.0 }, // Cyan #38BDF8
    Color { r: 139.0 / 255.0, g: 92.0 / 255.0, b: 246.0 / 255.0, a: 1.0 }, // Violet #8B5CF6
    Color { r: 244.0 / 255.0, g: 114.0 / 255.0, b: 182.0 / 255.0, a: 1.0 }, // Rose #F472B6
    Color { r: 52.0 / 255.0, g: 211.0 / 255.0, b: 153.0 / 255.0, a: 1.0 }, // Emerald #34D399
    Color { r: 251.0 / 255.0, g: 191.0 / 255.0, b: 36.0 / 255.0, a: 1.0 }, // Amber #FBBF24
    Color { r: 96.0 / 255.0, g: 165.0 / 255.0, b: 250.0 / 255.0, a: 1.0 }, // Blue #60A5FA
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ChartKind {
    #[default]
    Bar,
    Donut,
    Sparkline,
    Ring,
}

impl ChartKind {
    pub fn parse(s: &str) -> Result<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "bar" | "bars" | "column" => Ok(Self::Bar),
            "donut" | "doughnut" | "pie" => Ok(Self::Donut),
            "sparkline" | "spark" | "line" | "area" => Ok(Self::Sparkline),
            "ring" | "progress" | "gauge" | "radial" => Ok(Self::Ring),
            other => Err(VernisError::Parse(format!(
                "Unknown chart type '{other}' (expected bar|donut|sparkline|ring)"
            ))),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ChartSpec {
    pub kind: ChartKind,
    pub values: Vec<f32>,
    pub labels: Vec<String>,
    pub colors: Vec<Color>,
    pub accent: Paint,
    pub track_color: Color,
    pub grid_color: Option<Color>,
    pub label_color: Color,
    pub thickness: f32,
    /// Donut gap angle in degrees (default `3.5`) or bar gap ratio `0.0..0.85` (default `0.32`).
    pub gap: f32,
    pub bar_radius: f32,
    pub horizontal: bool,
    pub center_label: Option<String>,
    pub center_sub: Option<String>,
    pub max_value: Option<f32>,
    pub area_opacity: f32,
    pub show_peak: bool,
    pub show_grid: bool,
}

impl Default for ChartSpec {
    fn default() -> Self {
        Self {
            kind: ChartKind::Bar,
            values: Vec::new(),
            labels: Vec::new(),
            colors: Vec::new(),
            accent: Paint::LinearGradient {
                angle_deg: 135.0,
                stops: vec![
                    GradientStop {
                        offset: 0.0,
                        color: DEFAULT_PALETTE[0],
                    },
                    GradientStop {
                        offset: 1.0,
                        color: DEFAULT_PALETTE[1],
                    },
                ],
            },
            track_color: Color::from_rgba8(255, 255, 255, 28),
            grid_color: Some(Color::from_rgba8(255, 255, 255, 22)),
            label_color: Color::from_rgb8(226, 232, 240),
            thickness: 14.0,
            gap: 3.5,
            bar_radius: 7.0,
            horizontal: false,
            center_label: None,
            center_sub: None,
            max_value: None,
            area_opacity: 0.32,
            show_peak: true,
            show_grid: true,
        }
    }
}

impl ChartSpec {
    /// Extracts a representative solid accent color from `self.accent` or `self.colors`.
    fn primary_color(&self) -> Color {
        if let Some(&c) = self.colors.first() {
            return c;
        }
        match &self.accent {
            Paint::Solid(c) => *c,
            Paint::LinearGradient { stops, .. }
            | Paint::RadialGradient { stops, .. }
            | Paint::ConicGradient { stops, .. } => stops
                .first()
                .map_or(DEFAULT_PALETTE[0], |s| s.color),
            _ => DEFAULT_PALETTE[0],
        }
    }

    fn series_color(&self, idx: usize) -> Color {
        if !self.colors.is_empty() {
            self.colors[idx % self.colors.len()]
        } else {
            DEFAULT_PALETTE[idx % DEFAULT_PALETTE.len()]
        }
    }
}

/// Renders a vector `ChartSpec` inside `rect = [x, y, w, h]` onto `dst` with transform `mat`.
pub fn render_chart_to_canvas(
    dst: &mut Canvas,
    fonts: &FontRegistry,
    spec: &ChartSpec,
    rect: [f32; 4],
    mat: &Transform2D,
) {
    let [_, _, w, h] = rect;
    if w < 4.0 || h < 4.0 {
        return;
    }

    match spec.kind {
        ChartKind::Ring => render_ring_canvas(dst, fonts, spec, rect, mat),
        ChartKind::Donut => render_donut_canvas(dst, fonts, spec, rect, mat),
        ChartKind::Bar => render_bar_canvas(dst, fonts, spec, rect, mat),
        ChartKind::Sparkline => render_sparkline_canvas(dst, fonts, spec, rect, mat),
    }
}

/// Emits pure-vector SVG markup for `ChartSpec` inside `rect = [x, y, w, h]`.
pub fn emit_chart_svg(
    spec: &ChartSpec,
    rect: [f32; 4],
    defs: &mut String,
    body: &mut String,
    counter: &mut usize,
    pad: &str,
) {
    let [_, _, w, h] = rect;
    if w < 4.0 || h < 4.0 {
        return;
    }

    match spec.kind {
        ChartKind::Ring => emit_ring_svg(spec, rect, defs, body, counter, pad),
        ChartKind::Donut => emit_donut_svg(spec, rect, defs, body, counter, pad),
        ChartKind::Bar => emit_bar_svg(spec, rect, defs, body, counter, pad),
        ChartKind::Sparkline => emit_sparkline_svg(spec, rect, defs, body, counter, pad),
    }
}

// ============================================================================
// 1. RADIAL KPI PROGRESS RING (`chart ring`)
// ============================================================================

fn render_ring_canvas(
    dst: &mut Canvas,
    fonts: &FontRegistry,
    spec: &ChartSpec,
    rect: [f32; 4],
    mat: &Transform2D,
) {
    let [x, y, w, h] = rect;
    let cx = x + w * 0.5;
    let cy = y + h * 0.5;
    let min_dim = w.min(h);
    let thick = spec.thickness.clamp(2.0, min_dim * 0.28);
    let r = (min_dim * 0.5 - thick * 0.5 - 2.0).max(4.0);

    // Background track ring
    let track = arc_stroke_path(cx, cy, r, 0.0, 360.0, thick, LineCap::Butt);
    fill_path_solid(dst, &track, spec.track_color, mat);

    // Progress arc
    let val = spec.values.first().copied().unwrap_or(0.0).max(0.0);
    let max_v = spec.max_value.unwrap_or(100.0).max(1e-4);
    let frac = (val / max_v).clamp(0.0, 1.0);
    if frac > 0.002 {
        let sweep = (frac * 360.0).min(359.7);
        let arc = arc_stroke_path(cx, cy, r, -90.0, sweep, thick, LineCap::Round);
        fill_path_paint(dst, &arc, &spec.accent, rect, mat);

        // Subtle luminous specular glint at the leading arc tip
        let end_rad = (-90.0 + sweep).to_radians();
        let ex = cx + r * end_rad.cos();
        let ey = cy + r * end_rad.sin();
        let tip = VPath::circle(ex, ey, (thick * 0.24).max(1.5));
        fill_path_solid(dst, &tip, Color::new(1.0, 1.0, 1.0, 0.72), mat);
    }

    render_center_readout_canvas(dst, fonts, spec, cx, cy, r - thick * 0.5);
}

fn emit_ring_svg(
    spec: &ChartSpec,
    rect: [f32; 4],
    defs: &mut String,
    body: &mut String,
    counter: &mut usize,
    pad: &str,
) {
    let [x, y, w, h] = rect;
    let cx = x + w * 0.5;
    let cy = y + h * 0.5;
    let min_dim = w.min(h);
    let thick = spec.thickness.clamp(2.0, min_dim * 0.28);
    let r = (min_dim * 0.5 - thick * 0.5 - 2.0).max(4.0);

    let track_ref = emit_paint_ref_pub(&Paint::Solid(spec.track_color), defs, counter, w, h);
    let track = arc_stroke_path(cx, cy, r, 0.0, 360.0, thick, LineCap::Butt);
    let td = path_to_svg_d(&track.cmds);
    let _ = writeln!(body, "{pad}  <path d=\"{td}\" fill=\"{track_ref}\"/>");

    let val = spec.values.first().copied().unwrap_or(0.0).max(0.0);
    let max_v = spec.max_value.unwrap_or(100.0).max(1e-4);
    let frac = (val / max_v).clamp(0.0, 1.0);
    if frac > 0.002 {
        let sweep = (frac * 360.0).min(359.7);
        let arc = arc_stroke_path(cx, cy, r, -90.0, sweep, thick, LineCap::Round);
        let ad = path_to_svg_d(&arc.cmds);
        let aref = emit_paint_ref_pub(&spec.accent, defs, counter, w, h);
        let _ = writeln!(body, "{pad}  <path d=\"{ad}\" fill=\"{aref}\"/>");
    }

    emit_center_readout_svg(spec, cx, cy, r - thick * 0.5, body, pad);
}

// ============================================================================
// 2. PROPORTIONAL MULTI-SEGMENT DONUT CHART (`chart donut`)
// ============================================================================

fn render_donut_canvas(
    dst: &mut Canvas,
    fonts: &FontRegistry,
    spec: &ChartSpec,
    rect: [f32; 4],
    mat: &Transform2D,
) {
    let [x, y, w, h] = rect;
    let cx = x + w * 0.5;
    let cy = y + h * 0.5;
    let min_dim = w.min(h);
    let thick = spec.thickness.clamp(4.0, min_dim * 0.34);
    let r_outer = (min_dim * 0.5 - 2.0).max(thick + 2.0);
    let r_inner = (r_outer - thick).max(2.0);

    // Subtle track behind gaps
    let track = annular_wedge_path(cx, cy, r_outer, r_inner, -90.0, 270.0);
    fill_path_solid(dst, &track, spec.track_color, mat);

    let positives: Vec<(usize, f32)> = spec
        .values
        .iter()
        .enumerate()
        .filter_map(|(i, &v)| (v.is_finite() && v > 0.0).then_some((i, v)))
        .collect();
    let total: f32 = positives.iter().map(|(_, v)| *v).sum();

    if total > 0.0 {
        let n = positives.len();
        let gap_deg = if n > 1 {
            spec.gap.clamp(0.0, 14.0).min(240.0 / n as f32)
        } else {
            0.0
        };
        let usable_deg = (360.0 - gap_deg * n as f32).max(1.0);
        let mut angle = -90.0f32;

        for (orig_idx, val) in positives {
            let sweep = (val / total) * usable_deg;
            if sweep > 0.25 {
                let wedge = annular_wedge_path(cx, cy, r_outer, r_inner, angle, angle + sweep);
                fill_path_solid(dst, &wedge, spec.series_color(orig_idx), mat);
            }
            angle += sweep + gap_deg;
        }
    }

    render_center_readout_canvas(dst, fonts, spec, cx, cy, r_inner);
}

fn emit_donut_svg(
    spec: &ChartSpec,
    rect: [f32; 4],
    defs: &mut String,
    body: &mut String,
    counter: &mut usize,
    pad: &str,
) {
    let [x, y, w, h] = rect;
    let cx = x + w * 0.5;
    let cy = y + h * 0.5;
    let min_dim = w.min(h);
    let thick = spec.thickness.clamp(4.0, min_dim * 0.34);
    let r_outer = (min_dim * 0.5 - 2.0).max(thick + 2.0);
    let r_inner = (r_outer - thick).max(2.0);

    let positives: Vec<(usize, f32)> = spec
        .values
        .iter()
        .enumerate()
        .filter_map(|(i, &v)| (v.is_finite() && v > 0.0).then_some((i, v)))
        .collect();
    let total: f32 = positives.iter().map(|(_, v)| *v).sum();

    if total > 0.0 {
        let n = positives.len();
        let gap_deg = if n > 1 {
            spec.gap.clamp(0.0, 14.0).min(240.0 / n as f32)
        } else {
            0.0
        };
        let usable_deg = (360.0 - gap_deg * n as f32).max(1.0);
        let mut angle = -90.0f32;

        for (orig_idx, val) in positives {
            let sweep = (val / total) * usable_deg;
            if sweep > 0.25 {
                let wedge = annular_wedge_path(cx, cy, r_outer, r_inner, angle, angle + sweep);
                let wd = path_to_svg_d(&wedge.cmds);
                let col_ref = emit_paint_ref_pub(
                    &Paint::Solid(spec.series_color(orig_idx)),
                    defs,
                    counter,
                    w,
                    h,
                );
                let _ = writeln!(body, "{pad}  <path d=\"{wd}\" fill=\"{col_ref}\"/>");
            }
            angle += sweep + gap_deg;
        }
    }

    emit_center_readout_svg(spec, cx, cy, r_inner, body, pad);
}

// ============================================================================
// 3. STUDIO VERTICAL / HORIZONTAL BAR CHART (`chart bar`)
// ============================================================================

fn render_bar_canvas(
    dst: &mut Canvas,
    fonts: &FontRegistry,
    spec: &ChartSpec,
    rect: [f32; 4],
    mat: &Transform2D,
) {
    let [x, y, w, h] = rect;
    let n = spec.values.len();
    if n == 0 {
        return;
    }
    let max_v = spec
        .max_value
        .unwrap_or_else(|| {
            spec.values
                .iter()
                .copied()
                .filter(|v| v.is_finite())
                .fold(0.0f32, f32::max)
        })
        .max(1e-4);

    if spec.horizontal {
        let label_w = if spec.labels.is_empty() {
            0.0
        } else {
            (w * 0.22).clamp(48.0, 128.0)
        };
        let plot_x = x + label_w;
        let plot_w = (w - label_w - 6.0).max(8.0);
        let slot_h = h / n as f32;
        let gap_ratio = if spec.gap > 0.0 && spec.gap < 0.8 {
            spec.gap
        } else {
            0.34
        };
        let bar_h = (slot_h * (1.0 - gap_ratio)).max(4.0);

        for (i, &val) in spec.values.iter().enumerate() {
            let cy0 = y + (i as f32) * slot_h + (slot_h - bar_h) * 0.5;
            let rad = spec.bar_radius.min(bar_h * 0.5);
            // Track bar
            let tr = VPath::rounded_rect(plot_x, cy0, plot_w, bar_h, [rad; 4], 0.4);
            fill_path_solid(dst, &tr, spec.track_color, mat);

            // Value bar
            let frac = (val.max(0.0) / max_v).clamp(0.0, 1.0);
            let bw = (plot_w * frac).max(if frac > 0.0 { 3.0 } else { 0.0 });
            if bw > 0.5 {
                let r = rad.min(bw * 0.5);
                let bp = VPath::rounded_rect(plot_x, cy0, bw, bar_h, [2.0, r, r, 2.0], 0.4);
                let b_rect = [plot_x, cy0, bw, bar_h];
                if !spec.colors.is_empty() {
                    fill_path_solid(dst, &bp, spec.series_color(i), mat);
                } else {
                    fill_path_paint(dst, &bp, &spec.accent, b_rect, mat);
                }
            }

            if let Some(lbl) = spec.labels.get(i) {
                let ts = TextStyle {
                    font_family: "mono".into(),
                    font_size: (bar_h * 0.56).clamp(10.0, 14.0),
                    weight: 600,
                    align: TextAlign::Left,
                    fill: Paint::Solid(spec.label_color),
                    ..Default::default()
                };
                let tl = layout_text(fonts, lbl, &ts, Some((label_w - 8.0).max(16.0)), None);
                let ly = cy0 + (bar_h - tl.height) * 0.5;
                render_text_layout(dst, fonts, &tl, &ts, [x, ly, (label_w - 8.0).max(16.0), bar_h]);
            }
        }
        return;
    }

    // Vertical bars
    let label_h = if spec.labels.is_empty() { 0.0 } else { 24.0 };
    let top_pad = 8.0f32;
    let plot_h = (h - label_h - top_pad).max(8.0);
    let base_y = y + top_pad + plot_h;

    // 4 subtle horizontal hairline gridlines
    if spec.show_grid
        && let Some(gc) = spec.grid_color
    {
        for step in 0..=3 {
            let gy = y + top_pad + plot_h * (step as f32 / 3.0);
            let line = VPath::rect(x, gy, w, 1.0);
            fill_path_solid(dst, &line, gc, mat);
        }
    }

    let slot_w = w / n as f32;
    let gap_ratio = if spec.gap > 0.0 && spec.gap < 0.8 {
        spec.gap
    } else {
        0.34
    };
    let bar_w = (slot_w * (1.0 - gap_ratio)).max(4.0);

    for (i, &val) in spec.values.iter().enumerate() {
        let bx = x + (i as f32) * slot_w + (slot_w - bar_w) * 0.5;
        let frac = (val.max(0.0) / max_v).clamp(0.0, 1.0);
        let bh = (plot_h * frac).max(if frac > 0.0 { 3.0 } else { 0.0 });
        if bh > 0.5 {
            let by = base_y - bh;
            let r = spec.bar_radius.min(bar_w * 0.48).min(bh * 0.5);
            let bp = VPath::rounded_rect(bx, by, bar_w, bh, [r, r, 2.0, 2.0], 0.45);
            let b_rect = [bx, by, bar_w, bh];
            if !spec.colors.is_empty() {
                fill_path_solid(dst, &bp, spec.series_color(i), mat);
            } else {
                fill_path_paint(dst, &bp, &spec.accent, b_rect, mat);
            }
        }

        if let Some(lbl) = spec.labels.get(i) {
            let ts = TextStyle {
                font_family: "mono".into(),
                font_size: 11.5,
                weight: 600,
                align: TextAlign::Center,
                fill: Paint::Solid(spec.label_color),
                ..Default::default()
            };
            let tl = layout_text(fonts, lbl, &ts, Some(slot_w), None);
            render_text_layout(
                dst,
                fonts,
                &tl,
                &ts,
                [x + (i as f32) * slot_w, base_y + 6.0, slot_w, 18.0],
            );
        }
    }
}

fn emit_bar_svg(
    spec: &ChartSpec,
    rect: [f32; 4],
    defs: &mut String,
    body: &mut String,
    counter: &mut usize,
    pad: &str,
) {
    let [x, y, w, h] = rect;
    let n = spec.values.len();
    if n == 0 {
        return;
    }
    let max_v = spec
        .max_value
        .unwrap_or_else(|| {
            spec.values
                .iter()
                .copied()
                .filter(|v| v.is_finite())
                .fold(0.0f32, f32::max)
        })
        .max(1e-4);

    let accent_ref = emit_paint_ref_pub(&spec.accent, defs, counter, w, h);

    if spec.horizontal {
        let label_w = if spec.labels.is_empty() {
            0.0
        } else {
            (w * 0.22).clamp(48.0, 128.0)
        };
        let plot_x = x + label_w;
        let plot_w = (w - label_w - 6.0).max(8.0);
        let slot_h = h / n as f32;
        let gap_ratio = if spec.gap > 0.0 && spec.gap < 0.8 {
            spec.gap
        } else {
            0.34
        };
        let bar_h = (slot_h * (1.0 - gap_ratio)).max(4.0);
        let track_ref = emit_paint_ref_pub(&Paint::Solid(spec.track_color), defs, counter, w, h);

        for (i, &val) in spec.values.iter().enumerate() {
            let cy0 = y + (i as f32) * slot_h + (slot_h - bar_h) * 0.5;
            let rad = spec.bar_radius.min(bar_h * 0.5);
            let tr = VPath::rounded_rect(plot_x, cy0, plot_w, bar_h, [rad; 4], 0.4);
            let _ = writeln!(
                body,
                "{pad}  <path d=\"{}\" fill=\"{track_ref}\"/>",
                path_to_svg_d(&tr.cmds)
            );
            let frac = (val.max(0.0) / max_v).clamp(0.0, 1.0);
            let bw = (plot_w * frac).max(if frac > 0.0 { 3.0 } else { 0.0 });
            if bw > 0.5 {
                let r = rad.min(bw * 0.5);
                let bp = VPath::rounded_rect(plot_x, cy0, bw, bar_h, [2.0, r, r, 2.0], 0.4);
                let fill_ref = if !spec.colors.is_empty() {
                    emit_paint_ref_pub(&Paint::Solid(spec.series_color(i)), defs, counter, bw, bar_h)
                } else {
                    accent_ref.clone()
                };
                let _ = writeln!(
                    body,
                    "{pad}  <path d=\"{}\" fill=\"{fill_ref}\"/>",
                    path_to_svg_d(&bp.cmds)
                );
            }
            if let Some(lbl) = spec.labels.get(i) {
                let lcol = color_svg_str(spec.label_color);
                let _ = writeln!(
                    body,
                    "{pad}  <text x=\"{:.2}\" y=\"{:.2}\" font-family=\"monospace\" font-size=\"11.5\" font-weight=\"600\" fill=\"{lcol}\">{}</text>",
                    x,
                    cy0 + bar_h * 0.65,
                    xml_escape_pub(lbl)
                );
            }
        }
        return;
    }

    let label_h = if spec.labels.is_empty() { 0.0 } else { 24.0 };
    let top_pad = 8.0f32;
    let plot_h = (h - label_h - top_pad).max(8.0);
    let base_y = y + top_pad + plot_h;

    if spec.show_grid
        && let Some(gc) = spec.grid_color
    {
        let gcol = color_svg_str(gc);
        for step in 0..=3 {
            let gy = y + top_pad + plot_h * (step as f32 / 3.0);
            let _ = writeln!(
                body,
                "{pad}  <line x1=\"{x:.2}\" y1=\"{gy:.2}\" x2=\"{:.2}\" y2=\"{gy:.2}\" stroke=\"{gcol}\" stroke-width=\"1\"/>",
                x + w
            );
        }
    }

    let slot_w = w / n as f32;
    let gap_ratio = if spec.gap > 0.0 && spec.gap < 0.8 {
        spec.gap
    } else {
        0.34
    };
    let bar_w = (slot_w * (1.0 - gap_ratio)).max(4.0);
    let lcol = color_svg_str(spec.label_color);

    for (i, &val) in spec.values.iter().enumerate() {
        let bx = x + (i as f32) * slot_w + (slot_w - bar_w) * 0.5;
        let frac = (val.max(0.0) / max_v).clamp(0.0, 1.0);
        let bh = (plot_h * frac).max(if frac > 0.0 { 3.0 } else { 0.0 });
        if bh > 0.5 {
            let by = base_y - bh;
            let r = spec.bar_radius.min(bar_w * 0.48).min(bh * 0.5);
            let bp = VPath::rounded_rect(bx, by, bar_w, bh, [r, r, 2.0, 2.0], 0.45);
            let fill_ref = if !spec.colors.is_empty() {
                emit_paint_ref_pub(&Paint::Solid(spec.series_color(i)), defs, counter, bar_w, bh)
            } else {
                accent_ref.clone()
            };
            let _ = writeln!(
                body,
                "{pad}  <path d=\"{}\" fill=\"{fill_ref}\"/>",
                path_to_svg_d(&bp.cmds)
            );
        }
        if let Some(lbl) = spec.labels.get(i) {
            let cx = x + (i as f32 + 0.5) * slot_w;
            let _ = writeln!(
                body,
                "{pad}  <text x=\"{cx:.2}\" y=\"{:.2}\" text-anchor=\"middle\" font-family=\"monospace\" font-size=\"11.5\" font-weight=\"600\" fill=\"{lcol}\">{}</text>",
                base_y + 17.0,
                xml_escape_pub(lbl)
            );
        }
    }
}

// ============================================================================
// 4. SMOOTH CUBIC-BÉZIER SPARKLINE WITH AREA GLOW & PEAK DOT (`chart sparkline`)
// ============================================================================

fn sparkline_points(spec: &ChartSpec, rect: [f32; 4]) -> (Vec<(f32, f32)>, usize, f32) {
    let [x, y, w, h] = rect;
    let pad_x = (spec.thickness * 2.5).clamp(6.0, 16.0);
    let pad_top = (spec.thickness * 3.0).clamp(10.0, 20.0);
    let pad_bot = 8.0f32;
    let pw = (w - pad_x * 2.0).max(4.0);
    let ph = (h - pad_top - pad_bot).max(4.0);
    let base_y = y + pad_top + ph;

    let clean: Vec<f32> = spec
        .values
        .iter()
        .copied()
        .map(|v| if v.is_finite() { v } else { 0.0 })
        .collect();
    if clean.is_empty() {
        return (Vec::new(), 0, base_y);
    }

    let min_v = clean.iter().copied().fold(f32::INFINITY, f32::min);
    let max_v = spec
        .max_value
        .unwrap_or_else(|| clean.iter().copied().fold(f32::NEG_INFINITY, f32::max));
    let span = (max_v - min_v).abs();
    let (lo, hi) = if span < 1e-4 {
        (min_v - 1.0, max_v + 1.0)
    } else {
        (min_v - span * 0.08, max_v)
    };
    let denom = (hi - lo).max(1e-4);

    let n = clean.len();
    let mut pts = Vec::with_capacity(n);
    let mut peak_idx = 0usize;
    let mut peak_val = f32::NEG_INFINITY;

    for (i, &v) in clean.iter().enumerate() {
        let tx = if n == 1 {
            0.5
        } else {
            i as f32 / (n - 1) as f32
        };
        let ty = ((v - lo) / denom).clamp(0.0, 1.0);
        let px = x + pad_x + tx * pw;
        let py = base_y - ty * ph;
        pts.push((px, py));
        if v >= peak_val {
            peak_val = v;
            peak_idx = i;
        }
    }
    (pts, peak_idx, base_y)
}

fn build_smooth_spline(pts: &[(f32, f32)], min_y: f32, max_y: f32) -> VPath {
    let mut p = VPath::new();
    if pts.is_empty() {
        return p;
    }
    p.move_to(pts[0].0, pts[0].1);
    if pts.len() == 1 {
        return p;
    }
    let n = pts.len();
    for i in 0..n - 1 {
        let p0 = pts[i.saturating_sub(1)];
        let p1 = pts[i];
        let p2 = pts[i + 1];
        let p3 = pts[(i + 2).min(n - 1)];

        // Smooth Catmull-Rom to Cubic Bézier with clamped Y tangents (zero overshoot!)
        let c1x = p1.0 + (p2.0 - p0.0) / 6.0;
        let c1y = (p1.1 + (p2.1 - p0.1) / 6.0).clamp(min_y, max_y);
        let c2x = p2.0 - (p3.0 - p1.0) / 6.0;
        let c2y = (p2.1 - (p3.1 - p1.1) / 6.0).clamp(min_y, max_y);
        p.cubic_to(c1x, c1y, c2x, c2y, p2.0, p2.1);
    }
    p
}

fn render_sparkline_canvas(
    dst: &mut Canvas,
    _fonts: &FontRegistry,
    spec: &ChartSpec,
    rect: [f32; 4],
    mat: &Transform2D,
) {
    let [x, y, w, h] = rect;
    let (pts, peak_idx, base_y) = sparkline_points(spec, rect);
    if pts.is_empty() {
        return;
    }

    if spec.show_grid
        && let Some(gc) = spec.grid_color
    {
        for step in 0..=2 {
            let gy = y + 12.0 + (base_y - (y + 12.0)) * (step as f32 / 2.0);
            let line = VPath::rect(x, gy, w, 1.0);
            fill_path_solid(dst, &line, gc, mat);
        }
    }

    let stroke_w = spec.thickness.clamp(1.2, 12.0);
    if pts.len() >= 2 {
        let spline = build_smooth_spline(&pts, y + 4.0, base_y);

        // Translucent vertical area-glow fill underneath the curve
        if spec.area_opacity > 0.01 {
            let mut area = spline.clone();
            let last = *pts.last().unwrap();
            let first = pts[0];
            area.line_to(last.0, base_y);
            area.line_to(first.0, base_y);
            area.close();

            let pc = spec.primary_color();
            let area_paint = Paint::LinearGradient {
                angle_deg: 180.0,
                stops: vec![
                    GradientStop {
                        offset: 0.0,
                        color: pc.with_alpha(spec.area_opacity.clamp(0.0, 0.85)),
                    },
                    GradientStop {
                        offset: 1.0,
                        color: pc.with_alpha(0.0),
                    },
                ],
            };
            fill_path_paint(dst, &area, &area_paint, [x, y, w, h], mat);
        }

        // Smooth stroked curve
        let curve = spline.stroke_to_fill(&StrokeStyle {
            width: stroke_w,
            cap: LineCap::Round,
            join: LineJoin::Round,
            ..Default::default()
        });
        fill_path_paint(dst, &curve, &spec.accent, rect, mat);
    }

    // Highlighted peak point with luminous halo + crisp ring
    if spec.show_peak {
        let (px, py) = pts[peak_idx];
        let pc = spec.primary_color();
        let halo = VPath::circle(px, py, (stroke_w * 3.1).max(7.5));
        fill_path_solid(dst, &halo, pc.with_alpha(0.32), mat);
        let ring = VPath::circle(px, py, (stroke_w * 1.7).max(4.5));
        fill_path_solid(dst, &ring, pc, mat);
        let core = VPath::circle(px, py, (stroke_w * 0.95).max(2.6));
        fill_path_solid(dst, &core, Color::WHITE, mat);
    }
}

fn emit_sparkline_svg(
    spec: &ChartSpec,
    rect: [f32; 4],
    defs: &mut String,
    body: &mut String,
    counter: &mut usize,
    pad: &str,
) {
    let [x, y, w, h] = rect;
    let (pts, peak_idx, base_y) = sparkline_points(spec, rect);
    if pts.is_empty() {
        return;
    }

    if spec.show_grid
        && let Some(gc) = spec.grid_color
    {
        let gcol = color_svg_str(gc);
        for step in 0..=2 {
            let gy = y + 12.0 + (base_y - (y + 12.0)) * (step as f32 / 2.0);
            let _ = writeln!(
                body,
                "{pad}  <line x1=\"{x:.2}\" y1=\"{gy:.2}\" x2=\"{:.2}\" y2=\"{gy:.2}\" stroke=\"{gcol}\" stroke-width=\"1\"/>",
                x + w
            );
        }
    }

    let stroke_w = spec.thickness.clamp(1.2, 12.0);
    if pts.len() >= 2 {
        let spline = build_smooth_spline(&pts, y + 4.0, base_y);
        if spec.area_opacity > 0.01 {
            let mut area = spline.clone();
            let last = *pts.last().unwrap();
            let first = pts[0];
            area.line_to(last.0, base_y);
            area.line_to(first.0, base_y);
            area.close();

            let pc = spec.primary_color();
            let area_paint = Paint::LinearGradient {
                angle_deg: 180.0,
                stops: vec![
                    GradientStop {
                        offset: 0.0,
                        color: pc.with_alpha(spec.area_opacity.clamp(0.0, 0.85)),
                    },
                    GradientStop {
                        offset: 1.0,
                        color: pc.with_alpha(0.0),
                    },
                ],
            };
            let aref = emit_paint_ref_pub(&area_paint, defs, counter, w, h);
            let _ = writeln!(
                body,
                "{pad}  <path d=\"{}\" fill=\"{aref}\"/>",
                path_to_svg_d(&area.cmds)
            );
        }

        let sref = emit_paint_ref_pub(&spec.accent, defs, counter, w, h);
        let _ = writeln!(
            body,
            "{pad}  <path d=\"{}\" fill=\"none\" stroke=\"{sref}\" stroke-width=\"{stroke_w:.2}\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/>",
            path_to_svg_d(&spline.cmds)
        );
    }

    if spec.show_peak {
        let (px, py) = pts[peak_idx];
        let pc = spec.primary_color();
        let halo_c = color_svg_str(pc.with_alpha(0.32));
        let ring_c = color_svg_str(pc);
        let _ = writeln!(
            body,
            "{pad}  <circle cx=\"{px:.2}\" cy=\"{py:.2}\" r=\"{:.2}\" fill=\"{halo_c}\"/>",
            (stroke_w * 3.1).max(7.5)
        );
        let _ = writeln!(
            body,
            "{pad}  <circle cx=\"{px:.2}\" cy=\"{py:.2}\" r=\"{:.2}\" fill=\"#FFFFFF\" stroke=\"{ring_c}\" stroke-width=\"2\"/>",
            (stroke_w * 1.1).max(3.0)
        );
    }
}

// ============================================================================
// SHARED ANALYTICAL GEOMETRY & TYPOGRAPHY HELPERS
// ============================================================================

fn render_center_readout_canvas(
    dst: &mut Canvas,
    fonts: &FontRegistry,
    spec: &ChartSpec,
    cx: f32,
    cy: f32,
    inner_r: f32,
) {
    let Some(main_lbl) = &spec.center_label else {
        return;
    };
    let box_w = (inner_r * 1.85).max(32.0);
    let main_fs = (inner_r * 0.44).clamp(13.0, 42.0);
    let main_st = TextStyle {
        font_family: "display".into(),
        font_size: main_fs,
        weight: 800,
        letter_spacing: -0.5,
        align: TextAlign::Center,
        fill: Paint::Solid(spec.label_color),
        ..Default::default()
    };
    let main_tl = layout_text(fonts, main_lbl, &main_st, Some(box_w), None);

    if let Some(sub_lbl) = &spec.center_sub {
        let sub_fs = (inner_r * 0.19).clamp(9.0, 14.0);
        let sub_st = TextStyle {
            font_family: "mono".into(),
            font_size: sub_fs,
            weight: 700,
            letter_spacing: 1.0,
            align: TextAlign::Center,
            fill: Paint::Solid(spec.label_color.with_alpha(0.75)),
            ..Default::default()
        };
        let sub_tl = layout_text(fonts, sub_lbl, &sub_st, Some(box_w), None);
        let total_h = main_tl.height + 2.0 + sub_tl.height;
        let top = cy - total_h * 0.5;
        render_text_layout(dst, fonts, &main_tl, &main_st, [cx - box_w * 0.5, top, box_w, main_tl.height]);
        render_text_layout(
            dst,
            fonts,
            &sub_tl,
            &sub_st,
            [cx - box_w * 0.5, top + main_tl.height + 2.0, box_w, sub_tl.height],
        );
    } else {
        let top = cy - main_tl.height * 0.5;
        render_text_layout(dst, fonts, &main_tl, &main_st, [cx - box_w * 0.5, top, box_w, main_tl.height]);
    }
}

fn emit_center_readout_svg(
    spec: &ChartSpec,
    cx: f32,
    cy: f32,
    inner_r: f32,
    body: &mut String,
    pad: &str,
) {
    let Some(main_lbl) = &spec.center_label else {
        return;
    };
    let main_fs = (inner_r * 0.44).clamp(13.0, 42.0);
    let col = color_svg_str(spec.label_color);
    let y_main = if spec.center_sub.is_some() {
        cy + main_fs * 0.14
    } else {
        cy + main_fs * 0.34
    };
    let _ = writeln!(
        body,
        "{pad}  <text x=\"{cx:.2}\" y=\"{y_main:.2}\" text-anchor=\"middle\" font-family=\"sans-serif\" font-size=\"{main_fs:.1}\" font-weight=\"800\" fill=\"{col}\">{}</text>",
        xml_escape_pub(main_lbl)
    );
    if let Some(sub_lbl) = &spec.center_sub {
        let sub_fs = (inner_r * 0.19).clamp(9.0, 14.0);
        let sub_col = color_svg_str(spec.label_color.with_alpha(0.75));
        let _ = writeln!(
            body,
            "{pad}  <text x=\"{cx:.2}\" y=\"{:.2}\" text-anchor=\"middle\" font-family=\"monospace\" font-size=\"{sub_fs:.1}\" font-weight=\"700\" fill=\"{sub_col}\">{}</text>",
            y_main + sub_fs + 5.0,
            xml_escape_pub(sub_lbl)
        );
    }
}

/// Builds a smooth stroked circular arc path centered at `(cx, cy)` with radius `r`.
fn arc_stroke_path(
    cx: f32,
    cy: f32,
    r: f32,
    start_deg: f32,
    sweep_deg: f32,
    width: f32,
    cap: LineCap,
) -> VPath {
    let mut p = VPath::new();
    append_arc(&mut p, cx, cy, r, start_deg, start_deg + sweep_deg, true);
    if sweep_deg >= 359.9 {
        p.close();
    }
    p.stroke_to_fill(&StrokeStyle {
        width,
        cap,
        join: LineJoin::Round,
        ..Default::default()
    })
}

/// Builds an exact closed annular wedge (donut slice) from `start_deg` to `end_deg`.
fn annular_wedge_path(
    cx: f32,
    cy: f32,
    r_outer: f32,
    r_inner: f32,
    start_deg: f32,
    end_deg: f32,
) -> VPath {
    let mut p = VPath::new();
    append_arc(&mut p, cx, cy, r_outer, start_deg, end_deg, true);
    let er = end_deg.to_radians();
    p.line_to(cx + r_inner * er.cos(), cy + r_inner * er.sin());
    append_arc(&mut p, cx, cy, r_inner, end_deg, start_deg, false);
    p.close();
    p
}

/// Appends a smooth cubic-Bézier circular arc (<= 45° per segment) to `path`.
fn append_arc(
    path: &mut VPath,
    cx: f32,
    cy: f32,
    r: f32,
    start_deg: f32,
    end_deg: f32,
    move_start: bool,
) {
    let sweep = end_deg - start_deg;
    let steps = ((sweep.abs() / 45.0).ceil() as usize).max(1);
    let step_rad = sweep.to_radians() / steps as f32;
    let mut a0 = start_deg.to_radians();

    if move_start {
        path.move_to(cx + r * a0.cos(), cy + r * a0.sin());
    }

    let k = (4.0 / 3.0) * (step_rad * 0.25).tan();
    for _ in 0..steps {
        let a1 = a0 + step_rad;
        let (s0, c0) = a0.sin_cos();
        let (s1, c1) = a1.sin_cos();
        let x0 = cx + r * c0;
        let y0 = cy + r * s0;
        let x3 = cx + r * c1;
        let y3 = cy + r * s1;
        let x1 = x0 - k * r * s0;
        let y1 = y0 + k * r * c0;
        let x2 = x3 + k * r * s1;
        let y2 = y3 - k * r * c1;
        path.cubic_to(x1, y1, x2, y2, x3, y3);
        a0 = a1;
    }
}

fn fill_path_solid(dst: &mut Canvas, path: &VPath, color: Color, mat: &Transform2D) {
    if color.a <= 1e-4 {
        return;
    }
    let mask = path.rasterize_mask(dst.width, dst.height, FillRule::NonZero, mat);
    paint_mask_solid(dst, &mask, color);
}

fn fill_path_paint(dst: &mut Canvas, path: &VPath, paint: &Paint, rect: [f32; 4], mat: &Transform2D) {
    if matches!(paint, Paint::None) {
        return;
    }
    let mask = path.rasterize_mask(dst.width, dst.height, FillRule::NonZero, mat);
    if let Paint::Solid(c) = paint {
        paint_mask_solid(dst, &mask, *c);
        return;
    }
    let sampler = PaintSampler::new(paint, rect[0], rect[1], rect[2].max(1.0), rect[3].max(1.0), 1.0);
    for my in 0..mask.height {
        let dy = mask.y + my as i32;
        if dy < 0 || dy >= dst.height as i32 {
            continue;
        }
        let m_row = (my as usize) * (mask.width as usize);
        for mx in 0..mask.width {
            let cov = mask.data[m_row + mx as usize];
            if cov == 0 {
                continue;
            }
            let dx = mask.x + mx as i32;
            if dx < 0 || dx >= dst.width as i32 {
                continue;
            }
            let px = sampler.sample(dx as u32, dy as u32);
            dst.blend_pixel_over(dx as u32, dy as u32, px, cov);
        }
    }
}

fn paint_mask_solid(dst: &mut Canvas, mask: &AlphaMask, color: Color) {
    let premul = color.to_premul_rgba8().to_bytes();
    if premul[3] == 0 {
        return;
    }
    let x_start = (-mask.x).max(0) as u32;
    let x_end = ((dst.width as i32 - mask.x).min(mask.width as i32)).max(0) as u32;
    if x_start >= x_end {
        return;
    }
    let span_len = (x_end - x_start) as usize;
    let dw = dst.width as usize;
    for my in 0..mask.height {
        let dy = mask.y + my as i32;
        if dy < 0 || dy >= dst.height as i32 {
            continue;
        }
        let m_off = (my as usize) * (mask.width as usize) + x_start as usize;
        let d_off = ((dy as usize) * dw + (mask.x + x_start as i32) as usize) * 4;
        fill_solid_masked_row(
            &mut dst.data[d_off..d_off + span_len * 4],
            premul,
            &mask.data[m_off..m_off + span_len],
        );
    }
}

fn color_svg_str(c: Color) -> String {
    let [r, g, b, _] = c.to_straight_rgba8();
    if c.a >= 0.999 {
        format!("rgb({r},{g},{b})")
    } else {
        format!("rgba({r},{g},{b},{:.3})", c.a)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_all_four_vector_chart_types_render_and_export_svg() {
        let fonts = FontRegistry::new_system();
        let cases = [
            ChartSpec {
                kind: ChartKind::Ring,
                values: vec![88.0],
                center_label: Some("88%".into()),
                center_sub: Some("SCORE".into()),
                ..Default::default()
            },
            ChartSpec {
                kind: ChartKind::Bar,
                values: vec![24.0, 56.0, 42.0, 88.0, 74.0],
                labels: vec!["Q1".into(), "Q2".into(), "Q3".into(), "Q4".into(), "Q5".into()],
                ..Default::default()
            },
            ChartSpec {
                kind: ChartKind::Sparkline,
                values: vec![12.0, 30.0, 22.0, 58.0, 49.0, 92.0],
                thickness: 3.0,
                ..Default::default()
            },
            ChartSpec {
                kind: ChartKind::Donut,
                values: vec![45.0, 30.0, 15.0, 10.0],
                thickness: 22.0,
                center_label: Some("$4.8B".into()),
                ..Default::default()
            },
        ];

        for spec in &cases {
            let mut canvas = Canvas::filled(260, 200, Color::from_rgb8(8, 12, 24));
            render_chart_to_canvas(
                &mut canvas,
                &fonts,
                spec,
                [10.0, 10.0, 240.0, 180.0],
                &Transform2D::IDENTITY,
            );
            let lit = canvas
                .data
                .chunks_exact(4)
                .filter(|px| px[0] > 40 || px[1] > 80 || px[2] > 120)
                .count();
            assert!(
                lit > 180,
                "Expected chart {:?} to paint visible vector pixels, got {lit}",
                spec.kind
            );

            let mut defs = String::new();
            let mut body = String::new();
            let mut counter = 0usize;
            emit_chart_svg(spec, [10.0, 10.0, 240.0, 180.0], &mut defs, &mut body, &mut counter, "  ");
            assert!(
                body.contains("<path d=\"M"),
                "Expected vector SVG path for chart {:?}, got: {body}",
                spec.kind
            );
        }
    }
}
