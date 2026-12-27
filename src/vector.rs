use std::f32::consts::{FRAC_PI_2, PI, TAU};

use crate::canvas::Canvas;
use crate::color::PremulRgba8;
use crate::error::{Result, VernisError};
use crate::transform::Transform2D;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FillRule {
    #[default]
    NonZero,
    EvenOdd,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LineCap {
    #[default]
    Butt,
    Round,
    Square,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LineJoin {
    #[default]
    Miter,
    Round,
    Bevel,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StrokeStyle {
    pub width: f32,
    pub cap: LineCap,
    pub join: LineJoin,
    pub miter_limit: f32,
    pub dash_array: Vec<f32>,
    pub dash_offset: f32,
}

impl Default for StrokeStyle {
    fn default() -> Self {
        Self {
            width: 1.0,
            cap: LineCap::Butt,
            join: LineJoin::Miter,
            miter_limit: 4.0,
            dash_array: Vec::new(),
            dash_offset: 0.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PathCmd {
    MoveTo(f32, f32),
    LineTo(f32, f32),
    QuadTo(f32, f32, f32, f32),
    CubicTo(f32, f32, f32, f32, f32, f32),
    Close,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Path {
    pub cmds: Vec<PathCmd>,
}

/// Coverage mask produced by analytical rasterization.
#[derive(Debug, Clone)]
pub struct AlphaMask {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

impl AlphaMask {
    pub fn empty() -> Self {
        Self {
            x: 0,
            y: 0,
            width: 0,
            height: 0,
            data: Vec::new(),
        }
    }

    /// Exact subpixel anti-aliased `AlphaMask` for an axis-aligned rectangle without edge rasterization.
    pub fn from_axis_aligned_rect(
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        clip_w: u32,
        clip_h: u32,
    ) -> Self {
        if w <= 0.0 || h <= 0.0 || clip_w == 0 || clip_h == 0 {
            return Self::empty();
        }
        let rx0 = x;
        let ry0 = y;
        let rx1 = x + w;
        let ry1 = y + h;
        let bx0 = (rx0.floor() as i32).clamp(0, clip_w as i32);
        let by0 = (ry0.floor() as i32).clamp(0, clip_h as i32);
        let bx1 = (rx1.ceil() as i32).clamp(0, clip_w as i32);
        let by1 = (ry1.ceil() as i32).clamp(0, clip_h as i32);
        if bx1 <= bx0 || by1 <= by0 {
            return Self::empty();
        }
        let mw = (bx1 - bx0) as usize;
        let mh = (by1 - by0) as usize;
        let mut data = vec![255u8; mw * mh];

        let left_cov = ((bx0 as f32 + 1.0).min(rx1) - rx0.max(bx0 as f32)).clamp(0.0, 1.0);
        let right_cov = (rx1.min(bx1 as f32) - (bx1 as f32 - 1.0).max(rx0)).clamp(0.0, 1.0);
        let top_cov = ((by0 as f32 + 1.0).min(ry1) - ry0.max(by0 as f32)).clamp(0.0, 1.0);
        let bot_cov = (ry1.min(by1 as f32) - (by1 as f32 - 1.0).max(ry0)).clamp(0.0, 1.0);

        for ly in 0..mh {
            let cy = if mh == 1 {
                (ry1.min(by1 as f32) - ry0.max(by0 as f32)).clamp(0.0, 1.0)
            } else if ly == 0 {
                top_cov
            } else if ly == mh - 1 {
                bot_cov
            } else {
                1.0
            };
            let row_off = ly * mw;
            if cy < 0.999 {
                let c8 = (cy * 255.0 + 0.5) as u8;
                data[row_off..row_off + mw].fill(c8);
            }
            if mw == 1 {
                let cx = (rx1.min(bx1 as f32) - rx0.max(bx0 as f32)).clamp(0.0, 1.0);
                data[row_off] = (cx * cy * 255.0 + 0.5) as u8;
            } else {
                if left_cov < 0.999 {
                    data[row_off] = (left_cov * cy * 255.0 + 0.5) as u8;
                }
                if right_cov < 0.999 {
                    data[row_off + mw - 1] = (right_cov * cy * 255.0 + 0.5) as u8;
                }
            }
        }
        Self {
            x: bx0,
            y: by0,
            width: mw as u32,
            height: mh as u32,
            data,
        }
    }

    #[inline]
    pub fn sample(&self, gx: i32, gy: i32) -> u8 {
        let lx = gx - self.x;
        let ly = gy - self.y;
        if lx < 0 || ly < 0 || lx >= self.width as i32 || ly >= self.height as i32 {
            return 0;
        }
        self.data[(ly as usize) * (self.width as usize) + (lx as usize)]
    }
}

impl Path {
    pub fn new() -> Self {
        Self { cmds: Vec::new() }
    }

    pub fn move_to(&mut self, x: f32, y: f32) -> &mut Self {
        self.cmds.push(PathCmd::MoveTo(x, y));
        self
    }

    pub fn line_to(&mut self, x: f32, y: f32) -> &mut Self {
        self.cmds.push(PathCmd::LineTo(x, y));
        self
    }

    pub fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) -> &mut Self {
        self.cmds.push(PathCmd::QuadTo(cx, cy, x, y));
        self
    }

    pub fn cubic_to(
        &mut self,
        c1x: f32,
        c1y: f32,
        c2x: f32,
        c2y: f32,
        x: f32,
        y: f32,
    ) -> &mut Self {
        self.cmds.push(PathCmd::CubicTo(c1x, c1y, c2x, c2y, x, y));
        self
    }

    pub fn close(&mut self) -> &mut Self {
        self.cmds.push(PathCmd::Close);
        self
    }

    pub fn rect(x: f32, y: f32, w: f32, h: f32) -> Self {
        let mut p = Self::new();
        if w <= 0.0 || h <= 0.0 {
            return p;
        }
        p.move_to(x, y)
            .line_to(x + w, y)
            .line_to(x + w, y + h)
            .line_to(x, y + h)
            .close();
        p
    }

    /// Rounded rectangle with per-corner radii `[tl, tr, br, bl]` and optional Apple/Figma
    /// continuous corner smoothing (`smoothing` in `0.0..=1.0`, `0.0` = circular arc, `0.6` = iOS squircle).
    pub fn rounded_rect(x: f32, y: f32, w: f32, h: f32, radii: [f32; 4], smoothing: f32) -> Self {
        let mut p = Self::new();
        if w <= 0.0 || h <= 0.0 {
            return p;
        }
        let mut r = [
            radii[0].max(0.0),
            radii[1].max(0.0),
            radii[2].max(0.0),
            radii[3].max(0.0),
        ];
        // CSS-compliant proportional corner radius clamping
        let top = r[0] + r[1];
        let bot = r[3] + r[2];
        let left = r[0] + r[3];
        let right = r[1] + r[2];
        let mut scale = 1.0f32;
        if top > w {
            scale = scale.min(w / top);
        }
        if bot > w {
            scale = scale.min(w / bot);
        }
        if left > h {
            scale = scale.min(h / left);
        }
        if right > h {
            scale = scale.min(h / right);
        }
        for ri in &mut r {
            *ri *= scale;
        }

        if r[0] < 1e-4 && r[1] < 1e-4 && r[2] < 1e-4 && r[3] < 1e-4 {
            return Self::rect(x, y, w, h);
        }

        let s = smoothing.clamp(0.0, 1.0);
        // Classic circle Bezier constant k = 0.55228475; Apple squircle shifts tangent handles outward
        // and extends shoulder transition for smooth G2 curvature.
        let k_base = 0.552_284_8_f32;
        let k = k_base + s * 0.16;
        let shoulder = 1.0 + s * 0.28;

        let clamp_shoulder = |rad: f32, max_span: f32| -> f32 { (rad * shoulder).min(max_span * 0.5) };

        let tl_x = clamp_shoulder(r[0], w);
        let tl_y = clamp_shoulder(r[0], h);
        let tr_x = clamp_shoulder(r[1], w);
        let tr_y = clamp_shoulder(r[1], h);
        let br_x = clamp_shoulder(r[2], w);
        let br_y = clamp_shoulder(r[2], h);
        let bl_x = clamp_shoulder(r[3], w);
        let bl_y = clamp_shoulder(r[3], h);

        let x2 = x + w;
        let y2 = y + h;

        p.move_to(x + tl_x, y);
        // Top edge -> Top-Right corner
        p.line_to(x2 - tr_x, y);
        if r[1] > 1e-4 {
            p.cubic_to(
                x2 - tr_x + tr_x * k,
                y,
                x2,
                y + tr_y - tr_y * k,
                x2,
                y + tr_y,
            );
        }
        // Right edge -> Bottom-Right corner
        p.line_to(x2, y2 - br_y);
        if r[2] > 1e-4 {
            p.cubic_to(
                x2,
                y2 - br_y + br_y * k,
                x2 - br_x + br_x * k,
                y2,
                x2 - br_x,
                y2,
            );
        }
        // Bottom edge -> Bottom-Left corner
        p.line_to(x + bl_x, y2);
        if r[3] > 1e-4 {
            p.cubic_to(
                x + bl_x - bl_x * k,
                y2,
                x,
                y2 - bl_y + bl_y * k,
                x,
                y2 - bl_y,
            );
        }
        // Left edge -> Top-Left corner
        p.line_to(x, y + tl_y);
        if r[0] > 1e-4 {
            p.cubic_to(
                x,
                y + tl_y - tl_y * k,
                x + tl_x - tl_x * k,
                y,
                x + tl_x,
                y,
            );
        }
        p.close();
        p
    }

    pub fn circle(cx: f32, cy: f32, r: f32) -> Self {
        Self::ellipse(cx, cy, r, r)
    }

    pub fn ellipse(cx: f32, cy: f32, rx: f32, ry: f32) -> Self {
        let mut p = Self::new();
        if rx <= 0.0 || ry <= 0.0 {
            return p;
        }
        const K: f32 = 0.552_284_8;
        let kx = rx * K;
        let ky = ry * K;
        p.move_to(cx + rx, cy)
            .cubic_to(cx + rx, cy + ky, cx + kx, cy + ry, cx, cy + ry)
            .cubic_to(cx - kx, cy + ry, cx - rx, cy + ky, cx - rx, cy)
            .cubic_to(cx - rx, cy - ky, cx - kx, cy - ry, cx, cy - ry)
            .cubic_to(cx + kx, cy - ry, cx + rx, cy - ky, cx + rx, cy)
            .close();
        p
    }

    pub fn polygon(points: &[(f32, f32)], closed: bool) -> Self {
        let mut p = Self::new();
        if let Some(&(x0, y0)) = points.first() {
            p.move_to(x0, y0);
            for &(x, y) in &points[1..] {
                p.line_to(x, y);
            }
            if closed {
                p.close();
            }
        }
        p
    }

    pub fn star(cx: f32, cy: f32, outer_r: f32, inner_r: f32, points: usize) -> Self {
        let n = points.max(3);
        let mut pts = Vec::with_capacity(n * 2);
        for i in 0..(n * 2) {
            let r = if i % 2 == 0 { outer_r } else { inner_r };
            let angle = -FRAC_PI_2 + (i as f32) * PI / (n as f32);
            pts.push((cx + r * angle.cos(), cy + r * angle.sin()));
        }
        Self::polygon(&pts, true)
    }

    /// Parses full SVG path syntax (`M/m, L/l, H/h, V/v, C/c, S/s, Q/q, T/t, A/a, Z/z`).
    pub fn from_svg_d(d: &str) -> Result<Self> {
        let mut p = Path::new();
        let mut lexer = SvgPathLexer::new(d);
        let mut cx = 0.0f32;
        let mut cy = 0.0f32;
        let mut sx = 0.0f32;
        let mut sy = 0.0f32;
        let mut last_ctrl: Option<(f32, f32)> = None;
        let mut last_cmd = '\0';
        let mut cur_cmd = '\0';

        while let Some(tok) = lexer.peek_kind() {
            let cmd = if tok == SvgTok::Cmd {
                lexer.next_cmd().unwrap()
            } else if cur_cmd != '\0' {
                match cur_cmd {
                    'M' => 'L',
                    'm' => 'l',
                    other => other,
                }
            } else {
                return Err(VernisError::Parse(format!(
                    "Expected SVG path command in '{d}'"
                )));
            };
            cur_cmd = cmd;

            match cmd {
                'M' | 'm' => {
                    let x = lexer.next_num()?;
                    let y = lexer.next_num()?;
                    if cmd == 'm' {
                        cx += x;
                        cy += y;
                    } else {
                        cx = x;
                        cy = y;
                    }
                    sx = cx;
                    sy = cy;
                    p.move_to(cx, cy);
                    last_ctrl = None;
                }
                'L' | 'l' => {
                    let x = lexer.next_num()?;
                    let y = lexer.next_num()?;
                    if cmd == 'l' {
                        cx += x;
                        cy += y;
                    } else {
                        cx = x;
                        cy = y;
                    }
                    p.line_to(cx, cy);
                    last_ctrl = None;
                }
                'H' | 'h' => {
                    let x = lexer.next_num()?;
                    cx = if cmd == 'h' { cx + x } else { x };
                    p.line_to(cx, cy);
                    last_ctrl = None;
                }
                'V' | 'v' => {
                    let y = lexer.next_num()?;
                    cy = if cmd == 'v' { cy + y } else { y };
                    p.line_to(cx, cy);
                    last_ctrl = None;
                }
                'C' | 'c' => {
                    let (x1, y1) = (lexer.next_num()?, lexer.next_num()?);
                    let (x2, y2) = (lexer.next_num()?, lexer.next_num()?);
                    let (x, y) = (lexer.next_num()?, lexer.next_num()?);
                    let (ax1, ay1, ax2, ay2, ax, ay) = if cmd == 'c' {
                        (cx + x1, cy + y1, cx + x2, cy + y2, cx + x, cy + y)
                    } else {
                        (x1, y1, x2, y2, x, y)
                    };
                    p.cubic_to(ax1, ay1, ax2, ay2, ax, ay);
                    last_ctrl = Some((ax2, ay2));
                    cx = ax;
                    cy = ay;
                }
                'S' | 's' => {
                    let (x2, y2) = (lexer.next_num()?, lexer.next_num()?);
                    let (x, y) = (lexer.next_num()?, lexer.next_num()?);
                    let (ax1, ay1) = match last_cmd {
                        'C' | 'c' | 'S' | 's' => {
                            let (px, py) = last_ctrl.unwrap_or((cx, cy));
                            (2.0 * cx - px, 2.0 * cy - py)
                        }
                        _ => (cx, cy),
                    };
                    let (ax2, ay2, ax, ay) = if cmd == 's' {
                        (cx + x2, cy + y2, cx + x, cy + y)
                    } else {
                        (x2, y2, x, y)
                    };
                    p.cubic_to(ax1, ay1, ax2, ay2, ax, ay);
                    last_ctrl = Some((ax2, ay2));
                    cx = ax;
                    cy = ay;
                }
                'Q' | 'q' => {
                    let (x1, y1) = (lexer.next_num()?, lexer.next_num()?);
                    let (x, y) = (lexer.next_num()?, lexer.next_num()?);
                    let (ax1, ay1, ax, ay) = if cmd == 'q' {
                        (cx + x1, cy + y1, cx + x, cy + y)
                    } else {
                        (x1, y1, x, y)
                    };
                    p.quad_to(ax1, ay1, ax, ay);
                    last_ctrl = Some((ax1, ay1));
                    cx = ax;
                    cy = ay;
                }
                'T' | 't' => {
                    let (x, y) = (lexer.next_num()?, lexer.next_num()?);
                    let (ax1, ay1) = match last_cmd {
                        'Q' | 'q' | 'T' | 't' => {
                            let (px, py) = last_ctrl.unwrap_or((cx, cy));
                            (2.0 * cx - px, 2.0 * cy - py)
                        }
                        _ => (cx, cy),
                    };
                    let (ax, ay) = if cmd == 't' { (cx + x, cy + y) } else { (x, y) };
                    p.quad_to(ax1, ay1, ax, ay);
                    last_ctrl = Some((ax1, ay1));
                    cx = ax;
                    cy = ay;
                }
                'A' | 'a' => {
                    let rx = lexer.next_num()?;
                    let ry = lexer.next_num()?;
                    let x_rot = lexer.next_num()?;
                    let large_arc = lexer.next_flag()?;
                    let sweep = lexer.next_flag()?;
                    let x = lexer.next_num()?;
                    let y = lexer.next_num()?;
                    let (ax, ay) = if cmd == 'a' { (cx + x, cy + y) } else { (x, y) };
                    arc_to_cubics(&mut p, cx, cy, rx, ry, x_rot, large_arc, sweep, ax, ay);
                    cx = ax;
                    cy = ay;
                    last_ctrl = None;
                }
                'Z' | 'z' => {
                    p.close();
                    cx = sx;
                    cy = sy;
                    last_ctrl = None;
                    cur_cmd = '\0';
                }
                other => {
                    return Err(VernisError::Parse(format!(
                        "Unsupported SVG path command '{other}'"
                    )));
                }
            }
            last_cmd = cmd;
        }
        Ok(p)
    }

    pub fn transformed(&self, t: &Transform2D) -> Path {
        if t.is_identity() {
            return self.clone();
        }
        let mut out = Path {
            cmds: Vec::with_capacity(self.cmds.len()),
        };
        for &cmd in &self.cmds {
            out.cmds.push(match cmd {
                PathCmd::MoveTo(x, y) => {
                    let (nx, ny) = t.map_point(x, y);
                    PathCmd::MoveTo(nx, ny)
                }
                PathCmd::LineTo(x, y) => {
                    let (nx, ny) = t.map_point(x, y);
                    PathCmd::LineTo(nx, ny)
                }
                PathCmd::QuadTo(cx, cy, x, y) => {
                    let (ncx, ncy) = t.map_point(cx, cy);
                    let (nx, ny) = t.map_point(x, y);
                    PathCmd::QuadTo(ncx, ncy, nx, ny)
                }
                PathCmd::CubicTo(c1x, c1y, c2x, c2y, x, y) => {
                    let (nc1x, nc1y) = t.map_point(c1x, c1y);
                    let (nc2x, nc2y) = t.map_point(c2x, c2y);
                    let (nx, ny) = t.map_point(x, y);
                    PathCmd::CubicTo(nc1x, nc1y, nc2x, nc2y, nx, ny)
                }
                PathCmd::Close => PathCmd::Close,
            });
        }
        out
    }

    /// Flattens the path into closed/open polylines with sub-pixel tolerance `tol`.
    pub fn flatten(&self, tol: f32) -> Vec<(Vec<(f32, f32)>, bool)> {
        let mut subpaths: Vec<(Vec<(f32, f32)>, bool)> = Vec::new();
        let mut cur: Vec<(f32, f32)> = Vec::new();
        let mut cx = 0.0f32;
        let mut cy = 0.0f32;
        let mut sx = 0.0f32;
        let mut sy = 0.0f32;

        for &cmd in &self.cmds {
            match cmd {
                PathCmd::MoveTo(x, y) => {
                    if cur.len() >= 2 {
                        subpaths.push((std::mem::take(&mut cur), false));
                    } else {
                        cur.clear();
                    }
                    cur.push((x, y));
                    cx = x;
                    cy = y;
                    sx = x;
                    sy = y;
                }
                PathCmd::LineTo(x, y) => {
                    if cur.is_empty() {
                        cur.push((cx, cy));
                    }
                    if (x - cx).abs() > 1e-5 || (y - cy).abs() > 1e-5 {
                        cur.push((x, y));
                    }
                    cx = x;
                    cy = y;
                }
                PathCmd::QuadTo(qx, qy, x, y) => {
                    if cur.is_empty() {
                        cur.push((cx, cy));
                    }
                    flatten_quad(cx, cy, qx, qy, x, y, tol, &mut cur, 0);
                    cx = x;
                    cy = y;
                }
                PathCmd::CubicTo(c1x, c1y, c2x, c2y, x, y) => {
                    if cur.is_empty() {
                        cur.push((cx, cy));
                    }
                    flatten_cubic(cx, cy, c1x, c1y, c2x, c2y, x, y, tol, &mut cur, 0);
                    cx = x;
                    cy = y;
                }
                PathCmd::Close => {
                    if !cur.is_empty() {
                        if (cx - sx).abs() > 1e-4 || (cy - sy).abs() > 1e-4 {
                            cur.push((sx, sy));
                        }
                        if cur.len() >= 2 {
                            subpaths.push((std::mem::take(&mut cur), true));
                        } else {
                            cur.clear();
                        }
                    }
                    cx = sx;
                    cy = sy;
                }
            }
        }
        if cur.len() >= 2 {
            subpaths.push((cur, false));
        }
        subpaths
    }

    /// Expands a stroked path (with caps, joins, miter limit, and optional dashes) into a filled `Path`.
    pub fn stroke_to_fill(&self, style: &StrokeStyle) -> Path {
        let half = style.width * 0.5;
        if half <= 1e-4 {
            return Path::new();
        }
        let flattened = self.flatten(0.15);
        let mut out = Path::new();

        for (raw_pts, raw_closed) in flattened {
            let pieces = if style.dash_array.is_empty() {
                vec![(raw_pts, raw_closed)]
            } else {
                dash_polyline(&raw_pts, raw_closed, &style.dash_array, style.dash_offset)
            };

            for (pts, closed) in pieces {
                stroke_single_polyline(&mut out, &pts, closed, half, style);
            }
        }
        out
    }

    /// Computes exact analytical area-coverage `AlphaMask` clipped to `(clip_w, clip_h)`.
    pub fn rasterize_mask(
        &self,
        clip_w: u32,
        clip_h: u32,
        fill_rule: FillRule,
        transform: &Transform2D,
    ) -> AlphaMask {
        let tpath = self.transformed(transform);
        let subpaths = tpath.flatten(0.15);
        if subpaths.is_empty() || clip_w == 0 || clip_h == 0 {
            return AlphaMask::empty();
        }

        // Gather all directed edges and tight bounding box
        let mut edges: Vec<(f32, f32, f32, f32)> = Vec::new();
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;

        for (pts, _) in &subpaths {
            if pts.len() < 2 {
                continue;
            }
            for w in pts.windows(2) {
                let (x0, y0) = w[0];
                let (x1, y1) = w[1];
                min_x = min_x.min(x0).min(x1);
                min_y = min_y.min(y0).min(y1);
                max_x = max_x.max(x0).max(x1);
                max_y = max_y.max(y0).max(y1);
                if (y1 - y0).abs() > 1e-6 {
                    edges.push((x0, y0, x1, y1));
                }
            }
            // Implicitly close subpath for filling
            let first = pts[0];
            let last = *pts.last().unwrap();
            if (last.1 - first.1).abs() > 1e-6 {
                edges.push((last.0, last.1, first.0, first.1));
            }
        }

        if edges.is_empty() {
            return AlphaMask::empty();
        }

        let bx0 = (min_x.floor() as i32).clamp(0, clip_w as i32);
        let by0 = (min_y.floor() as i32).clamp(0, clip_h as i32);
        let bx1 = (max_x.ceil() as i32).clamp(0, clip_w as i32);
        let by1 = (max_y.ceil() as i32).clamp(0, clip_h as i32);
        if bx1 <= bx0 || by1 <= by0 {
            return AlphaMask::empty();
        }

        let mw = (bx1 - bx0) as usize;
        let mh = (by1 - by0) as usize;
        // Analytical scanline area+cover accumulator (FreeType / fontdue method)
        // Extra column on right absorbs runoff cleanly.
        let stride = mw + 1;
        let mut area = vec![0.0f32; stride * mh];
        let mut cover = vec![0.0f32; stride * mh];

        for (mut x0, mut y0, mut x1, mut y1) in edges {
            let dir = if y1 > y0 {
                1.0f32
            } else {
                std::mem::swap(&mut x0, &mut x1);
                std::mem::swap(&mut y0, &mut y1);
                -1.0f32
            };

            if y1 <= by0 as f32 || y0 >= by1 as f32 {
                continue;
            }
            let dy_total = y1 - y0;
            let dx_dy = (x1 - x0) / dy_total;

            // Clip vertically to [by0, by1]
            if y0 < by0 as f32 {
                x0 += (by0 as f32 - y0) * dx_dy;
                y0 = by0 as f32;
            }
            if y1 > by1 as f32 {
                x1 -= (y1 - by1 as f32) * dx_dy;
                y1 = by1 as f32;
            }

            let y_start = y0.floor() as i32;
            let y_end = (y1.ceil() as i32).min(by1);
            let mut cur_y = y0;
            let mut cur_x = x0;

            for iy in y_start..y_end {
                if iy < by0 || iy >= by1 {
                    continue;
                }
                let next_y = ((iy + 1) as f32).min(y1);
                let seg_dy = next_y - cur_y;
                if seg_dy <= 1e-7 {
                    cur_y = next_y;
                    continue;
                }
                let next_x = if next_y >= y1 {
                    x1
                } else {
                    cur_x + seg_dy * dx_dy
                };

                let row_off = ((iy - by0) as usize) * stride;
                rasterize_scanline_segment(
                    &mut area[row_off..row_off + stride],
                    &mut cover[row_off..row_off + stride],
                    cur_x - bx0 as f32,
                    next_x - bx0 as f32,
                    seg_dy * dir,
                    mw,
                );

                cur_y = next_y;
                cur_x = next_x;
            }
        }

        let mut data = vec![0u8; mw * mh];
        for row in 0..mh {
            let off = row * stride;
            let out_off = row * mw;
            let mut acc_cover = 0.0f32;
            for col in 0..mw {
                let cov = acc_cover + area[off + col];
                acc_cover += cover[off + col];
                let alpha = match fill_rule {
                    FillRule::NonZero => cov.abs().min(1.0),
                    FillRule::EvenOdd => {
                        let m = cov.abs() % 2.0;
                        if m > 1.0 { 2.0 - m } else { m }
                    }
                };
                data[out_off + col] = (alpha * 255.0 + 0.5) as u8;
            }
        }

        AlphaMask {
            x: bx0,
            y: by0,
            width: mw as u32,
            height: mh as u32,
            data,
        }
    }

    /// Convenience helper: fills this path onto `canvas` using a pixel-shader closure.
    pub fn fill_onto<F>(
        &self,
        canvas: &mut Canvas,
        fill_rule: FillRule,
        transform: &Transform2D,
        paint: F,
    ) where
        F: Fn(u32, u32) -> PremulRgba8,
    {
        let mask = self.rasterize_mask(canvas.width, canvas.height, fill_rule, transform);
        if mask.width == 0 || mask.height == 0 {
            return;
        }
        for ly in 0..mask.height {
            let gy = (mask.y + ly as i32) as u32;
            let row_off = (ly as usize) * (mask.width as usize);
            for lx in 0..mask.width {
                let cov = mask.data[row_off + lx as usize];
                if cov > 0 {
                    let gx = (mask.x + lx as i32) as u32;
                    canvas.blend_pixel_over(gx, gy, paint(gx, gy), cov);
                }
            }
        }
    }
}

/// Exact analytical trapezoidal cell contribution of a monotonic edge segment across a single scanline.
#[inline]
fn rasterize_scanline_segment(
    area: &mut [f32],
    cover: &mut [f32],
    x0: f32,
    x1: f32,
    signed_dy: f32,
    mw: usize,
) {
    let (xa, xb) = if x0 <= x1 { (x0, x1) } else { (x1, x0) };
    // Entirely to the right of mask -> zero contribution
    if xa >= mw as f32 {
        return;
    }
    // Entirely to the left of mask -> adds full vertical coverage to column 0
    if xb <= 0.0 {
        cover[0] += signed_dy;
        area[0] += signed_dy;
        return;
    }

    // Left-of-mask portion adds full winding to column 0
    let mut cur_x = xa;
    let total_dx = xb - xa;
    let mut remaining_dy = signed_dy;

    if cur_x < 0.0 {
        let frac = (-cur_x) / total_dx;
        let part_dy = signed_dy * frac;
        cover[0] += part_dy;
        area[0] += part_dy;
        remaining_dy -= part_dy;
        cur_x = 0.0;
    }

    let ix0 = (cur_x.floor() as usize).min(mw - 1);
    let xb_clamped = xb.min(mw as f32);
    let ix1 = ((xb_clamped.ceil() as usize).saturating_sub(1)).min(mw - 1);

    if ix0 == ix1 || total_dx < 1e-6 {
        let mid = 0.5 * (cur_x + xb_clamped) - ix0 as f32;
        let right_frac = (1.0 - mid).clamp(0.0, 1.0);
        area[ix0] += remaining_dy * right_frac;
        cover[ix0] += remaining_dy;
        return;
    }

    let dy_per_dx = signed_dy / total_dx;
    for col in ix0..=ix1 {
        let cell_right = ((col + 1) as f32).min(xb_clamped);
        let seg_dx = (cell_right - cur_x).max(0.0);
        if seg_dx > 0.0 {
            let part_dy = seg_dx * dy_per_dx;
            let mid = 0.5 * (cur_x + cell_right) - col as f32;
            let right_frac = (1.0 - mid).clamp(0.0, 1.0);
            area[col] += part_dy * right_frac;
            cover[col] += part_dy;
            cur_x = cell_right;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn flatten_quad(
    x0: f32,
    y0: f32,
    cx: f32,
    cy: f32,
    x1: f32,
    y1: f32,
    tol: f32,
    out: &mut Vec<(f32, f32)>,
    depth: u8,
) {
    let mx = 0.5 * (x0 + x1);
    let my = 0.5 * (y0 + y1);
    let dx = cx - mx;
    let dy = cy - my;
    if depth >= 10 || dx * dx + dy * dy <= tol * tol {
        out.push((x1, y1));
        return;
    }
    let q0x = 0.5 * (x0 + cx);
    let q0y = 0.5 * (y0 + cy);
    let q1x = 0.5 * (cx + x1);
    let q1y = 0.5 * (cy + y1);
    let midx = 0.5 * (q0x + q1x);
    let midy = 0.5 * (q0y + q1y);
    flatten_quad(x0, y0, q0x, q0y, midx, midy, tol, out, depth + 1);
    flatten_quad(midx, midy, q1x, q1y, x1, y1, tol, out, depth + 1);
}

#[allow(clippy::too_many_arguments)]
fn flatten_cubic(
    x0: f32,
    y0: f32,
    c1x: f32,
    c1y: f32,
    c2x: f32,
    c2y: f32,
    x1: f32,
    y1: f32,
    tol: f32,
    out: &mut Vec<(f32, f32)>,
    depth: u8,
) {
    let d1 = point_line_dist_sq(c1x, c1y, x0, y0, x1, y1);
    let d2 = point_line_dist_sq(c2x, c2y, x0, y0, x1, y1);
    if depth >= 10 || d1.max(d2) <= tol * tol {
        out.push((x1, y1));
        return;
    }
    let p01x = 0.5 * (x0 + c1x);
    let p01y = 0.5 * (y0 + c1y);
    let p12x = 0.5 * (c1x + c2x);
    let p12y = 0.5 * (c1y + c2y);
    let p23x = 0.5 * (c2x + x1);
    let p23y = 0.5 * (c2y + y1);

    let p012x = 0.5 * (p01x + p12x);
    let p012y = 0.5 * (p01y + p12y);
    let p123x = 0.5 * (p12x + p23x);
    let p123y = 0.5 * (p12y + p23y);

    let midx = 0.5 * (p012x + p123x);
    let midy = 0.5 * (p012y + p123y);

    flatten_cubic(x0, y0, p01x, p01y, p012x, p012y, midx, midy, tol, out, depth + 1);
    flatten_cubic(midx, midy, p123x, p123y, p23x, p23y, x1, y1, tol, out, depth + 1);
}

#[inline]
fn point_line_dist_sq(px: f32, py: f32, x0: f32, y0: f32, x1: f32, y1: f32) -> f32 {
    let dx = x1 - x0;
    let dy = y1 - y0;
    let len_sq = dx * dx + dy * dy;
    if len_sq < 1e-8 {
        let ex = px - x0;
        let ey = py - y0;
        return ex * ex + ey * ey;
    }
    let cross = (px - x0) * dy - (py - y0) * dx;
    (cross * cross) / len_sq
}

fn dash_polyline(
    pts: &[(f32, f32)],
    closed: bool,
    dash_array: &[f32],
    dash_offset: f32,
) -> Vec<(Vec<(f32, f32)>, bool)> {
    let pattern: Vec<f32> = if dash_array.len() % 2 == 1 {
        dash_array.iter().chain(dash_array.iter()).copied().collect()
    } else {
        dash_array.to_vec()
    };
    let total_pat: f32 = pattern.iter().sum();
    if total_pat <= 1e-4 || pts.len() < 2 {
        return vec![(pts.to_vec(), closed)];
    }

    let mut offset = ((dash_offset % total_pat) + total_pat) % total_pat;
    let mut pat_idx = 0usize;
    while offset >= pattern[pat_idx] {
        offset -= pattern[pat_idx];
        pat_idx = (pat_idx + 1) % pattern.len();
    }
    let mut drawing = pat_idx % 2 == 0;
    let mut rem = pattern[pat_idx] - offset;

    let mut result: Vec<(Vec<(f32, f32)>, bool)> = Vec::new();
    let mut cur: Vec<(f32, f32)> = Vec::new();

    for w in pts.windows(2) {
        let mut a = w[0];
        let b = w[1];
        let dx = b.0 - a.0;
        let dy = b.1 - a.1;
        let mut seg_len = (dx * dx + dy * dy).sqrt();
        if seg_len < 1e-5 {
            continue;
        }
        let ux = dx / seg_len;
        let uy = dy / seg_len;

        while seg_len > 1e-5 {
            if seg_len >= rem {
                let next = (a.0 + ux * rem, a.1 + uy * rem);
                if drawing {
                    if cur.is_empty() {
                        cur.push(a);
                    }
                    cur.push(next);
                    result.push((std::mem::take(&mut cur), false));
                }
                a = next;
                seg_len -= rem;
                pat_idx = (pat_idx + 1) % pattern.len();
                drawing = pat_idx % 2 == 0;
                rem = pattern[pat_idx];
            } else {
                if drawing {
                    if cur.is_empty() {
                        cur.push(a);
                    }
                    cur.push(b);
                }
                rem -= seg_len;
                seg_len = 0.0;
            }
        }
    }
    if cur.len() >= 2 {
        result.push((cur, false));
    }
    result
}

fn stroke_single_polyline(
    out: &mut Path,
    pts: &[(f32, f32)],
    closed: bool,
    half: f32,
    style: &StrokeStyle,
) {
    // Deduplicate consecutive identical points
    let mut clean: Vec<(f32, f32)> = Vec::with_capacity(pts.len());
    for &pt in pts {
        if clean
            .last()
            .is_none_or(|&(lx, ly)| (pt.0 - lx).abs() > 1e-3 || (pt.1 - ly).abs() > 1e-3)
        {
            clean.push(pt);
        }
    }
    if closed && clean.len() >= 2 {
        let f = clean[0];
        let l = *clean.last().unwrap();
        if (f.0 - l.0).abs() < 1e-3 && (f.1 - l.1).abs() < 1e-3 {
            clean.pop();
        }
    }
    if clean.len() < 2 {
        return;
    }

    let n = clean.len();
    let seg_count = if closed { n } else { n - 1 };

    // Unit tangent & left-normal (-uy, ux) for each segment
    let mut normals: Vec<(f32, f32)> = Vec::with_capacity(seg_count);
    let mut tangents: Vec<(f32, f32)> = Vec::with_capacity(seg_count);
    for i in 0..seg_count {
        let a = clean[i];
        let b = clean[(i + 1) % n];
        let dx = b.0 - a.0;
        let dy = b.1 - a.1;
        let len = (dx * dx + dy * dy).sqrt().max(1e-6);
        let ux = dx / len;
        let uy = dy / len;
        tangents.push((ux, uy));
        normals.push((-uy, ux));
    }

    // Build seamless continuous left & right offset contours so curved thick strokes have ZERO slits!
    let mut left_pts: Vec<(f32, f32)> = Vec::with_capacity(n * 2);
    let mut right_pts: Vec<(f32, f32)> = Vec::with_capacity(n * 2);

    let push_join = |side_pts: &mut Vec<(f32, f32)>,
                     p: (f32, f32),
                     n1: (f32, f32),
                     n2: (f32, f32),
                     sign: f32,
                     is_outer: bool| {
        let a1 = (n1.0 * sign, n1.1 * sign);
        let a2 = (n2.0 * sign, n2.1 * sign);
        let dot = (a1.0 * a2.0 + a1.1 * a2.1).clamp(-1.0, 1.0);
        // Almost colinear (smooth flattened curve vertex): exact bisector miter!
        if dot > 0.96 || !is_outer {
            let bx = a1.0 + a2.0;
            let by = a1.1 + a2.1;
            let blen = (bx * bx + by * by).sqrt();
            if blen > 1e-4 {
                let scale = (half / (0.5 * (1.0 + dot)).sqrt().max(0.25)).min(half * style.miter_limit.max(1.5));
                side_pts.push((p.0 + (bx / blen) * scale, p.1 + (by / blen) * scale));
                return;
            }
        }
        match style.join {
            LineJoin::Round => {
                let ang1 = a1.1.atan2(a1.0);
                let mut ang2 = a2.1.atan2(a2.0);
                let mut diff = ang2 - ang1;
                while diff > PI {
                    diff -= TAU;
                }
                while diff < -PI {
                    diff += TAU;
                }
                ang2 = ang1 + diff;
                let steps = ((diff.abs() * half * 0.5).ceil() as usize).clamp(2, 12);
                for s in 0..=steps {
                    let t = s as f32 / steps as f32;
                    let a = ang1 + (ang2 - ang1) * t;
                    side_pts.push((p.0 + a.cos() * half, p.1 + a.sin() * half));
                }
            }
            LineJoin::Bevel => {
                side_pts.push((p.0 + a1.0 * half, p.1 + a1.1 * half));
                side_pts.push((p.0 + a2.0 * half, p.1 + a2.1 * half));
            }
            LineJoin::Miter => {
                let denom = (0.5 * (1.0 + dot)).max(1e-5);
                let miter_ratio = 1.0 / denom.sqrt();
                if miter_ratio <= style.miter_limit {
                    let bx = a1.0 + a2.0;
                    let by = a1.1 + a2.1;
                    let blen = (bx * bx + by * by).sqrt().max(1e-5);
                    let scale = half * miter_ratio;
                    side_pts.push((p.0 + (bx / blen) * scale, p.1 + (by / blen) * scale));
                } else {
                    side_pts.push((p.0 + a1.0 * half, p.1 + a1.1 * half));
                    side_pts.push((p.0 + a2.0 * half, p.1 + a2.1 * half));
                }
            }
        }
    };

    if closed {
        for i in 0..n {
            let prev = (i + n - 1) % n;
            let n1 = normals[prev];
            let n2 = normals[i];
            let cross = n1.0 * n2.1 - n1.1 * n2.0;
            push_join(&mut left_pts, clean[i], n1, n2, 1.0, cross < 0.0);
            push_join(&mut right_pts, clean[i], n1, n2, -1.0, cross > 0.0);
        }
        // Emit outer contour forward, inner contour reversed (opposite winding -> clean ring!)
        if let Some(&first) = left_pts.first() {
            out.move_to(first.0, first.1);
            for &pt in &left_pts[1..] {
                out.line_to(pt.0, pt.1);
            }
            out.close();
        }
        if let Some(&last) = right_pts.last() {
            out.move_to(last.0, last.1);
            for &pt in right_pts.iter().rev().skip(1) {
                out.line_to(pt.0, pt.1);
            }
            out.close();
        }
    } else {
        // Start vertex
        let n0 = normals[0];
        let t0 = tangents[0];
        let p0 = clean[0];
        match style.cap {
            LineCap::Square => {
                left_pts.push((p0.0 + (n0.0 - t0.0) * half, p0.1 + (n0.1 - t0.1) * half));
                right_pts.push((p0.0 + (-n0.0 - t0.0) * half, p0.1 + (-n0.1 - t0.1) * half));
            }
            LineCap::Butt | LineCap::Round => {
                left_pts.push((p0.0 + n0.0 * half, p0.1 + n0.1 * half));
                right_pts.push((p0.0 - n0.0 * half, p0.1 - n0.1 * half));
            }
        }

        // Interior vertices
        for i in 1..(n - 1) {
            let n1 = normals[i - 1];
            let n2 = normals[i];
            let cross = n1.0 * n2.1 - n1.1 * n2.0;
            push_join(&mut left_pts, clean[i], n1, n2, 1.0, cross < 0.0);
            push_join(&mut right_pts, clean[i], n1, n2, -1.0, cross > 0.0);
        }

        // End vertex
        let n_end = normals[seg_count - 1];
        let t_end = tangents[seg_count - 1];
        let p_end = clean[n - 1];
        match style.cap {
            LineCap::Square => {
                left_pts.push((p_end.0 + (n_end.0 + t_end.0) * half, p_end.1 + (n_end.1 + t_end.1) * half));
                right_pts.push((p_end.0 + (-n_end.0 + t_end.0) * half, p_end.1 + (-n_end.1 + t_end.1) * half));
            }
            LineCap::Butt | LineCap::Round => {
                left_pts.push((p_end.0 + n_end.0 * half, p_end.1 + n_end.1 * half));
                right_pts.push((p_end.0 - n_end.0 * half, p_end.1 - n_end.1 * half));
            }
        }

        // Assemble single continuous closed ribbon: left forward -> end cap -> right backward -> start cap
        out.move_to(left_pts[0].0, left_pts[0].1);
        for &pt in &left_pts[1..] {
            out.line_to(pt.0, pt.1);
        }
        if style.cap == LineCap::Round {
            let start_ang = n_end.1.atan2(n_end.0);
            let steps = ((half * 0.8).ceil() as usize).clamp(6, 20);
            for s in 1..steps {
                let a = start_ang - PI * (s as f32 / steps as f32);
                out.line_to(p_end.0 + a.cos() * half, p_end.1 + a.sin() * half);
            }
        }
        for &pt in right_pts.iter().rev() {
            out.line_to(pt.0, pt.1);
        }
        if style.cap == LineCap::Round {
            let start_ang = (-n0.1).atan2(-n0.0);
            let steps = ((half * 0.8).ceil() as usize).clamp(6, 20);
            for s in 1..steps {
                let a = start_ang - PI * (s as f32 / steps as f32);
                out.line_to(p0.0 + a.cos() * half, p0.1 + a.sin() * half);
            }
        }
        out.close();
    }
}

/// Converts an SVG elliptical arc command into 1..=4 cubic Bézier segments (W3C F.6.5/F.6.6).
#[allow(clippy::too_many_arguments)]
fn arc_to_cubics(
    out: &mut Path,
    x1: f32,
    y1: f32,
    mut rx: f32,
    mut ry: f32,
    phi_deg: f32,
    large_arc: bool,
    sweep: bool,
    x2: f32,
    y2: f32,
) {
    if (x1 - x2).abs() < 1e-5 && (y1 - y2).abs() < 1e-5 {
        return;
    }
    rx = rx.abs();
    ry = ry.abs();
    if rx < 1e-5 || ry < 1e-5 {
        out.line_to(x2, y2);
        return;
    }

    let phi = phi_deg.to_radians();
    let (sin_p, cos_p) = phi.sin_cos();
    let dx2 = (x1 - x2) * 0.5;
    let dy2 = (y1 - y2) * 0.5;
    let x1p = cos_p * dx2 + sin_p * dy2;
    let y1p = -sin_p * dx2 + cos_p * dy2;

    let lambda = (x1p * x1p) / (rx * rx) + (y1p * y1p) / (ry * ry);
    if lambda > 1.0 {
        let s = lambda.sqrt();
        rx *= s;
        ry *= s;
    }

    let rx2 = rx * rx;
    let ry2 = ry * ry;
    let x1p2 = x1p * x1p;
    let y1p2 = y1p * y1p;
    let num = (rx2 * ry2 - rx2 * y1p2 - ry2 * x1p2).max(0.0);
    let den = (rx2 * y1p2 + ry2 * x1p2).max(1e-12);
    let sign = if large_arc == sweep { -1.0 } else { 1.0 };
    let coef = sign * (num / den).sqrt();
    let cxp = coef * (rx * y1p / ry);
    let cyp = coef * (-ry * x1p / rx);

    let cx = cos_p * cxp - sin_p * cyp + (x1 + x2) * 0.5;
    let cy = sin_p * cxp + cos_p * cyp + (y1 + y2) * 0.5;

    let angle_between = |ux: f32, uy: f32, vx: f32, vy: f32| -> f32 {
        let dot = ux * vx + uy * vy;
        let len = ((ux * ux + uy * uy) * (vx * vx + vy * vy)).sqrt().max(1e-12);
        let mut ang = (dot / len).clamp(-1.0, 1.0).acos();
        if ux * vy - uy * vx < 0.0 {
            ang = -ang;
        }
        ang
    };

    let ux = (x1p - cxp) / rx;
    let uy = (y1p - cyp) / ry;
    let vx = (-x1p - cxp) / rx;
    let vy = (-y1p - cyp) / ry;
    let theta1 = angle_between(1.0, 0.0, ux, uy);
    let mut dtheta = angle_between(ux, uy, vx, vy);
    if !sweep && dtheta > 0.0 {
        dtheta -= TAU;
    } else if sweep && dtheta < 0.0 {
        dtheta += TAU;
    }

    let segs = (dtheta.abs() / FRAC_PI_2).ceil().max(1.0) as usize;
    let delta = dtheta / segs as f32;
    let alpha = (4.0 / 3.0) * (delta * 0.25).tan();

    let map = |x: f32, y: f32| -> (f32, f32) {
        let sx = x * rx;
        let sy = y * ry;
        (cos_p * sx - sin_p * sy + cx, sin_p * sx + cos_p * sy + cy)
    };

    let mut t = theta1;
    for _ in 0..segs {
        let t2 = t + delta;
        let (st1, ct1) = t.sin_cos();
        let (st2, ct2) = t2.sin_cos();
        let (c1x, c1y) = map(ct1 - alpha * st1, st1 + alpha * ct1);
        let (c2x, c2y) = map(ct2 + alpha * st2, st2 - alpha * ct2);
        let (ex, ey) = map(ct2, st2);
        out.cubic_to(c1x, c1y, c2x, c2y, ex, ey);
        t = t2;
    }
}

#[derive(PartialEq, Eq)]
enum SvgTok {
    Cmd,
    Num,
}

struct SvgPathLexer<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> SvgPathLexer<'a> {
    fn new(s: &'a str) -> Self {
        Self {
            bytes: s.as_bytes(),
            pos: 0,
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b.is_ascii_whitespace() || b == b',' {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn peek_kind(&mut self) -> Option<SvgTok> {
        self.skip_ws();
        let &b = self.bytes.get(self.pos)?;
        if b.is_ascii_alphabetic() {
            Some(SvgTok::Cmd)
        } else {
            Some(SvgTok::Num)
        }
    }

    fn next_cmd(&mut self) -> Option<char> {
        self.skip_ws();
        let &b = self.bytes.get(self.pos)?;
        if b.is_ascii_alphabetic() {
            self.pos += 1;
            Some(b as char)
        } else {
            None
        }
    }

    fn next_flag(&mut self) -> Result<bool> {
        self.skip_ws();
        let &b = self
            .bytes
            .get(self.pos)
            .ok_or_else(|| VernisError::Parse("Unexpected end of SVG arc flag".into()))?;
        match b {
            b'0' => {
                self.pos += 1;
                Ok(false)
            }
            b'1' => {
                self.pos += 1;
                Ok(true)
            }
            _ => Err(VernisError::Parse(format!(
                "Invalid SVG arc flag '{}'",
                b as char
            ))),
        }
    }

    fn next_num(&mut self) -> Result<f32> {
        self.skip_ws();
        let start = self.pos;
        if self.pos < self.bytes.len() && (self.bytes[self.pos] == b'+' || self.bytes[self.pos] == b'-')
        {
            self.pos += 1;
        }
        let mut has_dot = false;
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b.is_ascii_digit() {
                self.pos += 1;
            } else if b == b'.' && !has_dot {
                has_dot = true;
                self.pos += 1;
            } else {
                break;
            }
        }
        if self.pos < self.bytes.len() && (self.bytes[self.pos] == b'e' || self.bytes[self.pos] == b'E')
        {
            self.pos += 1;
            if self.pos < self.bytes.len()
                && (self.bytes[self.pos] == b'+' || self.bytes[self.pos] == b'-')
            {
                self.pos += 1;
            }
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
        }
        if self.pos == start {
            return Err(VernisError::Parse("Expected number in SVG path".into()));
        }
        let s = std::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| VernisError::Parse("Invalid UTF-8 in SVG path".into()))?;
        let v = s
            .parse::<f32>()
            .map_err(|_| VernisError::Parse(format!("Invalid SVG number '{s}'")))?;
        if !v.is_finite() {
            return Err(VernisError::Parse(format!(
                "Non-finite SVG number '{s}'"
            )));
        }
        Ok(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::Color;

    #[test]
    fn test_circle_and_squircle_rasterization() {
        let mut c = Canvas::filled(100, 100, Color::BLACK);
        let white = Color::WHITE.to_premul_rgba8();
        let circle = Path::circle(50.0, 50.0, 30.0);
        circle.fill_onto(&mut c, FillRule::NonZero, &Transform2D::IDENTITY, |_, _| white);
        // Center is white, corner is black, edge has smooth AA coverage
        assert_eq!(c.get_pixel(50, 50).r, 255);
        assert_eq!(c.get_pixel(5, 5).r, 0);

        let sq = Path::rounded_rect(10.0, 10.0, 80.0, 80.0, [24.0; 4], 0.6);
        let mask = sq.rasterize_mask(100, 100, FillRule::NonZero, &Transform2D::IDENTITY);
        assert_eq!(mask.sample(50, 50), 255);
        assert_eq!(mask.sample(11, 11), 0); // rounded corner outside
    }

    #[test]
    fn test_svg_path_and_dashed_stroke() {
        let p = Path::from_svg_d("M 10 50 A 40 40 0 1 1 90 50 L 90 90 Z").unwrap();
        let mask = p.rasterize_mask(120, 120, FillRule::NonZero, &Transform2D::IDENTITY);
        assert!(mask.width > 60 && mask.height > 60);

        let style = StrokeStyle {
            width: 6.0,
            cap: LineCap::Round,
            join: LineJoin::Round,
            dash_array: vec![12.0, 6.0],
            ..Default::default()
        };
        let stroked = p.stroke_to_fill(&style);
        let smask = stroked.rasterize_mask(120, 120, FillRule::NonZero, &Transform2D::IDENTITY);
        assert!(smask.data.iter().any(|&v| v > 200));
    }
}
