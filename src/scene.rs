use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::barcode::Code128;
use crate::blend::{apply_alpha_mask, apply_canvas_mask, composite_canvas, BlendMode};
use crate::canvas::{num_threads, Canvas};
use crate::chart::{render_chart_to_canvas, ChartSpec};
use crate::codec::load_image;
use crate::color::Color;
use crate::error::{Result, VernisError};
use crate::filter::{
    apply_backdrop_blur, gaussian_blur_canvas, render_drop_shadow, render_inner_shadow,
    BackdropBlurSpec, EdgeMode, ShadowSpec,
};
use crate::font::FontRegistry;
use crate::grading::{apply_color_grade, ColorGrade};
use crate::layout::{compute_layout, LayoutBox, LayoutStyle};
use crate::markdown::{render_markdown_to_canvas, MarkdownStyle};
use crate::paint::{ImageFit, Paint, PaintSampler};
use crate::qr::QrMatrix;
use crate::sculpture::{render_sculpture, SculptureSpec};
use crate::simd::{fill_solid_masked_row, lerp_masked_row};
use crate::svg_import::{parse_svg, SvgPaint};
use crate::text::{render_text_layout, TextStyle};
use crate::transform::{Homography3x3, Transform2D};
use crate::vector::{AlphaMask, FillRule, LineCap, LineJoin, Path as VPath, StrokeStyle};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StrokeAlign {
    #[default]
    Center,
    Inside,
    Outside,
}

#[derive(Debug, Clone)]
pub struct LayerStroke {
    pub paint: Paint,
    pub width: f32,
    pub align: StrokeAlign,
    pub cap: LineCap,
    pub join: LineJoin,
    pub dash_array: Vec<f32>,
    pub dash_offset: f32,
}

impl Default for LayerStroke {
    fn default() -> Self {
        Self {
            paint: Paint::Solid(Color::WHITE),
            width: 1.0,
            align: StrokeAlign::Inside,
            cap: LineCap::Butt,
            join: LineJoin::Miter,
            dash_array: Vec::new(),
            dash_offset: 0.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct LayerTransform {
    pub translate_x: f32,
    pub translate_y: f32,
    pub rotate_deg: f32,
    pub rotate_x_deg: f32,
    pub rotate_y_deg: f32,
    /// Virtual camera focal distance in px for 3D perspective (default 1200.0).
    pub perspective: f32,
    /// Optional optical fresnel/specular sheen intensity across 3D-tilted surfaces (`0.0..=1.0`).
    pub sheen: f32,
    pub scale_x: f32,
    pub scale_y: f32,
    pub skew_x: f32,
    pub skew_y: f32,
    /// Normalized pivot `[0.5, 0.5]` = center of layer box.
    pub pivot: [f32; 2],
}

impl LayerTransform {
    pub fn identity() -> Self {
        Self {
            translate_x: 0.0,
            translate_y: 0.0,
            rotate_deg: 0.0,
            rotate_x_deg: 0.0,
            rotate_y_deg: 0.0,
            perspective: 1200.0,
            sheen: 0.0,
            scale_x: 1.0,
            scale_y: 1.0,
            skew_x: 0.0,
            skew_y: 0.0,
            pivot: [0.5, 0.5],
        }
    }

    pub fn has_3d_perspective(&self) -> bool {
        self.rotate_x_deg.abs() > 1e-3 || self.rotate_y_deg.abs() > 1e-3
    }

    pub fn is_identity(&self) -> bool {
        self.translate_x.abs() < 1e-4
            && self.translate_y.abs() < 1e-4
            && self.rotate_deg.abs() < 1e-4
            && !self.has_3d_perspective()
            && (self.scale_x - 1.0).abs() < 1e-4
            && (self.scale_y - 1.0).abs() < 1e-4
            && self.skew_x.abs() < 1e-4
            && self.skew_y.abs() < 1e-4
    }

    pub fn to_homography(&self, x: f32, y: f32, w: f32, h: f32) -> Homography3x3 {
        let px = x + w * self.pivot[0];
        let py = y + h * self.pivot[1];
        let d = if self.perspective > 10.0 {
            self.perspective
        } else {
            1200.0
        };
        Homography3x3::from_perspective_3d(
            px,
            py,
            self.rotate_x_deg,
            self.rotate_y_deg,
            self.rotate_deg,
            d,
            self.scale_x,
            self.scale_y,
            self.translate_x,
            self.translate_y,
        )
    }

    pub fn to_matrix(&self, x: f32, y: f32, w: f32, h: f32) -> Transform2D {
        if self.is_identity() {
            return Transform2D::IDENTITY;
        }
        let px = x + w * self.pivot[0];
        let py = y + h * self.pivot[1];
        Transform2D::translate(px + self.translate_x, py + self.translate_y)
            .concat(&Transform2D::rotate_deg(self.rotate_deg))
            .concat(&Transform2D::skew_deg(self.skew_x, self.skew_y))
            .concat(&Transform2D::scale(self.scale_x, self.scale_y))
            .concat(&Transform2D::translate(-px, -py))
    }
}

#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
pub enum LayerKind {
    Frame,
    Circle,
    Ellipse,
    Star {
        points: usize,
        inner_ratio: f32,
    },
    Path {
        d: String,
        fill_rule: FillRule,
        view_box: Option<[f32; 4]>,
    },
    Text {
        content: String,
        style: TextStyle,
    },
    Image {
        src: String,
        fit: ImageFit,
        focal: [f32; 2],
    },
    /// Scannable ISO/IEC 18004 vector QR code (`qr#code "https://..."`).
    Qr {
        data: String,
        /// Dot corner rounding ratio `0.0..=0.48` (0 = sharp classic squares, 0.35 = modern squircle dots).
        dot_radius: f32,
        /// Foreground paint for dark QR modules (defaults to white/dark contrasting with container `bg:`).
        fg: Paint,
    },
    /// Scannable ISO/IEC 15417 Code-128B vector barcode (`barcode#ean "VRN-2026-042"`).
    Barcode {
        data: String,
        fg: Paint,
    },
    /// Multi-shape SVG icon/illustration from file path or inline `<svg>...</svg>` string.
    Svg {
        source: String,
    },
    /// Physically-Based Multi-Core 3D Raymarched Studio Sculpture (`sculpture#hero "torus-knot"`).
    Sculpture {
        spec: SculptureSpec,
    },
    /// First-class native vector data-viz chart (`chart#kpi "bar|donut|sparkline|ring"`).
    Chart {
        spec: ChartSpec,
    },
    /// Native rich Markdown card layer (`markdown#features "## Title\n- **Bold** \`code\`"`).
    Markdown {
        content: String,
        style: MarkdownStyle,
    },
}

#[derive(Debug, Clone)]
pub struct Layer {
    pub id: String,
    pub kind: LayerKind,
    pub layout: LayoutStyle,
    pub fills: Vec<Paint>,
    pub stroke: Option<LayerStroke>,
    pub corner_radii: [f32; 4],
    pub corner_smoothing: f32,
    pub opacity: f32,
    pub blend_mode: BlendMode,
    pub transform: LayerTransform,
    pub clip_children: bool,
    /// When `true`, this layer serves as an alpha/luminance mask for its parent's siblings.
    pub is_mask: bool,
    pub mask_luminance: bool,
    pub mask_invert: bool,
    pub blur: f32,
    pub backdrop_blur: Option<BackdropBlurSpec>,
    pub shadows: Vec<ShadowSpec>,
    pub grade: ColorGrade,
    pub z_index: i32,
    pub visible: bool,
    pub role: Option<String>,
    pub children: Vec<Layer>,
}

impl Default for Layer {
    fn default() -> Self {
        Self {
            id: String::new(),
            kind: LayerKind::Frame,
            layout: LayoutStyle::default(),
            fills: Vec::new(),
            stroke: None,
            corner_radii: [0.0; 4],
            corner_smoothing: 0.0,
            opacity: 1.0,
            blend_mode: BlendMode::Normal,
            transform: LayerTransform::identity(),
            clip_children: false,
            is_mask: false,
            mask_luminance: false,
            mask_invert: false,
            blur: 0.0,
            backdrop_blur: None,
            shadows: Vec::new(),
            grade: ColorGrade::default(),
            z_index: 0,
            visible: true,
            role: None,
            children: Vec::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Scene {
    pub width: u32,
    pub height: u32,
    pub background: Paint,
    pub grade: ColorGrade,
    pub root: Layer,
    pub base_dir: PathBuf,
    pub metadata: HashMap<String, String>,
}

impl Scene {
    pub fn new(width: u32, height: u32) -> Self {
        let mut root = Layer {
            id: "root".to_string(),
            ..Default::default()
        };
        root.layout.width = crate::layout::Dim::Px(width as f32);
        root.layout.height = crate::layout::Dim::Px(height as f32);
        Self {
            width,
            height,
            background: Paint::Solid(Color::BLACK),
            grade: ColorGrade::default(),
            root,
            base_dir: PathBuf::from("."),
            metadata: HashMap::new(),
        }
    }

    /// Returns a native HiDPI / Retina scaled clone of this `Scene` (e.g., `2.0` for @2x, `3.0` for @3x).
    /// Scales layout geometry, OpenType font sizes, strokes, blurs, shadows, optical refraction,
    /// patterns, and 3D sculpture bounds BEFORE layout/rasterization for razor-sharp native Retina output.
    pub fn scaled(&self, scale: f32) -> Result<Self> {
        if !scale.is_finite() || scale <= 0.0 || scale > 16.0 {
            return Err(VernisError::Layout(format!(
                "Invalid render scale '{scale}' (expected finite value in (0.0, 16.0])"
            )));
        }
        if (scale - 1.0).abs() < 1e-4 {
            return Ok(self.clone());
        }
        let new_w = ((self.width as f32) * scale).round().max(1.0) as u32;
        let new_h = ((self.height as f32) * scale).round().max(1.0) as u32;
        validate_canvas_dimensions(new_w, new_h)?;

        let mut out = self.clone();
        out.width = new_w;
        out.height = new_h;
        scale_paint(&mut out.background, scale);
        scale_grade(&mut out.grade, scale);
        scale_layer(&mut out.root, scale);
        out.root.layout.width = crate::layout::Dim::Px(new_w as f32);
        out.root.layout.height = crate::layout::Dim::Px(new_h as f32);
        Ok(out)
    }
}

fn scale_paint(paint: &mut Paint, s: f32) {
    match paint {
        Paint::DotGrid {
            spacing, radius, ..
        } => {
            *spacing *= s;
            *radius *= s;
        }
        Paint::LineGrid {
            spacing,
            line_width,
            ..
        } => {
            *spacing *= s;
            *line_width *= s;
        }
        Paint::Halftone { spacing, .. } => {
            *spacing *= s;
        }
        Paint::Scanlines {
            spacing, thickness, ..
        } => {
            *spacing *= s;
            *thickness *= s;
        }
        Paint::Topography { line_width, .. } => {
            *line_width *= s;
        }
        Paint::Bokeh { min_r, max_r, .. } => {
            *min_r *= s;
            *max_r *= s;
        }
        _ => {}
    }
}

fn scale_grade(grade: &mut ColorGrade, s: f32) {
    if let Some(b) = &mut grade.bloom {
        b.radius *= s;
    }
    grade.chromatic_aberration *= s;
    if let Some(sh) = &mut grade.sharpen {
        sh.radius *= s;
    }
    if let Some(g) = &mut grade.grain {
        g.size *= s;
    }
}

fn scale_shadow(sh: &mut ShadowSpec, s: f32) {
    sh.offset_x *= s;
    sh.offset_y *= s;
    sh.blur *= s;
    sh.spread *= s;
}

fn scale_layer(layer: &mut Layer, s: f32) {
    use crate::layout::{Dim, TrackSize};

    layer.layout.x *= s;
    layer.layout.y *= s;
    if let Dim::Px(v) = &mut layer.layout.width {
        *v *= s;
    }
    if let Dim::Px(v) = &mut layer.layout.height {
        *v *= s;
    }
    if let Some(v) = &mut layer.layout.min_w {
        *v *= s;
    }
    if let Some(v) = &mut layer.layout.max_w {
        *v *= s;
    }
    if let Some(v) = &mut layer.layout.min_h {
        *v *= s;
    }
    if let Some(v) = &mut layer.layout.max_h {
        *v *= s;
    }
    layer.layout.gap[0] *= s;
    layer.layout.gap[1] *= s;
    for p in &mut layer.layout.padding {
        *p *= s;
    }
    for m in &mut layer.layout.margin {
        *m *= s;
    }
    for tr in &mut layer.layout.grid_cols {
        if let TrackSize::Px(v) = tr {
            *v *= s;
        }
    }
    for tr in &mut layer.layout.grid_rows {
        if let TrackSize::Px(v) = tr {
            *v *= s;
        }
    }

    for fill in &mut layer.fills {
        scale_paint(fill, s);
    }
    if let Some(st) = &mut layer.stroke {
        st.width *= s;
        scale_paint(&mut st.paint, s);
        for d in &mut st.dash_array {
            *d *= s;
        }
        st.dash_offset *= s;
    }
    for r in &mut layer.corner_radii {
        *r *= s;
    }
    layer.transform.translate_x *= s;
    layer.transform.translate_y *= s;
    layer.transform.perspective *= s;
    layer.blur *= s;
    if let Some(bb) = &mut layer.backdrop_blur {
        bb.radius *= s;
        bb.refract *= s;
    }
    for sh in &mut layer.shadows {
        scale_shadow(sh, s);
    }
    scale_grade(&mut layer.grade, s);

    match &mut layer.kind {
        LayerKind::Text { style, .. } => {
            style.font_size *= s;
            style.letter_spacing *= s;
            scale_paint(&mut style.fill, s);
            if let Some((sp, sw)) = &mut style.stroke {
                scale_paint(sp, s);
                *sw *= s;
            }
            for sh in &mut style.shadows {
                scale_shadow(sh, s);
            }
            if let Some(r) = &mut style.arc_radius {
                *r *= s;
            }
        }
        LayerKind::Path { d, view_box, .. } => {
            if view_box.is_none()
                && let Ok(p) = VPath::from_svg_d(d)
            {
                let scaled = p.transformed(&Transform2D::scale(s, s));
                *d = crate::codec::svg_export::path_to_svg_d(&scaled.cmds);
            }
        }
        LayerKind::Qr { fg, .. } | LayerKind::Barcode { fg, .. } => {
            scale_paint(fg, s);
        }
        LayerKind::Chart { spec } => {
            spec.thickness *= s;
            spec.bar_radius *= s;
            scale_paint(&mut spec.accent, s);
        }
        LayerKind::Markdown { style, .. } => {
            *style = style.scaled(s);
        }
        _ => {}
    }

    for child in &mut layer.children {
        scale_layer(child, s);
    }
}

/// Flattened layout & text telemetry recorded during rendering for `vernis eval` and SVG export.
#[derive(Debug, Clone)]
pub struct ComputedNode {
    pub id: String,
    pub parent_id: String,
    pub kind_tag: &'static str,
    pub role: Option<String>,
    pub rect: [f32; 4],
    /// Optional 4-corner projected screen-space quad `[TL, TR, BR, BL]` when inside a rotated/3D container.
    pub screen_quad: Option<[(f32, f32); 4]>,
    pub text_content: Option<String>,
    pub text_color: Option<Color>,
    pub font_size: Option<f32>,
    pub font_weight: Option<u16>,
    pub truncated: bool,
    pub overflow_chars: usize,
    pub text_bounds_height: f32,
    pub is_curved_arc: bool,
    pub has_backdrop_blur: bool,
    pub opacity: f32,
    pub is_mask: bool,
}

#[derive(Debug, Clone)]
pub struct RenderOutput {
    pub canvas: Canvas,
    pub layout: LayoutBox,
    pub nodes: Vec<ComputedNode>,
}

pub struct RenderContext<'a> {
    pub fonts: &'a FontRegistry,
    pub base_dir: &'a Path,
    image_cache: Mutex<HashMap<PathBuf, Arc<Canvas>>>,
}

impl<'a> RenderContext<'a> {
    pub fn new(fonts: &'a FontRegistry, base_dir: &'a Path) -> Self {
        Self {
            fonts,
            base_dir,
            image_cache: Mutex::new(HashMap::new()),
        }
    }

    pub fn load_cached_image(&self, src: &str) -> Result<Arc<Canvas>> {
        let p = Path::new(src);
        let full = if p.is_absolute() {
            p.to_path_buf()
        } else {
            self.base_dir.join(p)
        };
        if let Ok(guard) = self.image_cache.lock()
            && let Some(hit) = guard.get(&full)
        {
            return Ok(Arc::clone(hit));
        }
        let img = Arc::new(load_image(&full)?);
        if let Ok(mut guard) = self.image_cache.lock() {
            guard.insert(full, Arc::clone(&img));
        }
        Ok(img)
    }
}

/// Maximum supported canvas dimension per axis (16K wide/tall).
pub const MAX_CANVAS_DIM: u32 = 16_384;
/// Maximum supported canvas area in pixels (64 MP; comfortably covers 8K UHD 33.2 MP).
pub const MAX_CANVAS_PIXELS: u64 = 67_108_864;

/// Validates canvas dimensions so zero-sized or OOM-inducing extreme sizes fail cleanly.
pub fn validate_canvas_dimensions(width: u32, height: u32) -> Result<()> {
    if width == 0 || height == 0 {
        return Err(VernisError::Layout(format!(
            "Canvas dimensions must be >= 1x1, got {width}x{height}"
        )));
    }
    if width > MAX_CANVAS_DIM || height > MAX_CANVAS_DIM {
        return Err(VernisError::Layout(format!(
            "Canvas dimension {width}x{height} exceeds maximum supported {MAX_CANVAS_DIM}px per axis"
        )));
    }
    let pixels = (width as u64).saturating_mul(height as u64);
    if pixels > MAX_CANVAS_PIXELS {
        return Err(VernisError::Layout(format!(
            "Canvas area {width}x{height} ({pixels} px) exceeds maximum supported {MAX_CANVAS_PIXELS} px"
        )));
    }
    Ok(())
}

/// Renders an entire `Scene` to a premultiplied RGBA8 `Canvas` plus full audit telemetry.
pub fn render_scene(scene: &Scene, fonts: &FontRegistry) -> Result<RenderOutput> {
    validate_canvas_dimensions(scene.width, scene.height)?;
    let ctx = RenderContext::new(fonts, &scene.base_dir);
    let mut canvas = Canvas::new(scene.width, scene.height);

    // 1. Paint scene background (GPU compute fast path for 4K/8K MeshGradient, else multi-core CPU)
    if let Paint::MeshGradient { base, points } = &scene.background
        && crate::gpu::try_render_mesh_bg(&mut canvas, *base, points)
    {
        // Rendered directly on GPU!
    } else if !matches!(scene.background, Paint::None) {
        let sampler = PaintSampler::new(
            &scene.background,
            0.0,
            0.0,
            scene.width as f32,
            scene.height as f32,
            1.0,
        );
        let w = scene.width;
        canvas.parallel_rows_mut(|y, row| {
            for x in 0..w {
                let p = sampler.sample(x, y).to_bytes();
                let off = (x as usize) * 4;
                row[off..off + 4].copy_from_slice(&p);
            }
        });
    }

    // 2. Compute Flexbox / Grid / Anchor layout
    let layout = compute_layout(
        &scene.root,
        scene.width as f32,
        scene.height as f32,
        fonts,
    );

    // 3. Collect computed node metrics & render layer tree recursively
    let mut nodes = Vec::new();
    render_layer(
        &scene.root,
        &layout,
        &mut canvas,
        &ctx,
        "",
        (0.0, 0.0),
        &mut nodes,
    )?;

    // 4. Apply scene-level finishing color grade (3D LUT, Levels, Vignette, Film Grain)
    apply_color_grade(&mut canvas, &scene.grade);

    Ok(RenderOutput {
        canvas,
        layout,
        nodes,
    })
}

fn render_layer(
    layer: &Layer,
    lbox: &LayoutBox,
    dst: &mut Canvas,
    ctx: &RenderContext<'_>,
    parent_id: &str,
    record_off: (f32, f32),
    nodes: &mut Vec<ComputedNode>,
) -> Result<()> {
    if !layer.visible || layer.opacity <= 1e-4 {
        return Ok(());
    }

    record_node(layer, lbox, parent_id, record_off, nodes);

    let needs_3d = layer.transform.has_3d_perspective();
    let is_sculpture_pure_flip = matches!(layer.kind, LayerKind::Sculpture { .. })
        && layer.children.is_empty()
        && !needs_3d
        && layer.transform.rotate_deg.abs() < 1e-4
        && layer.transform.skew_x.abs() < 1e-4
        && layer.transform.skew_y.abs() < 1e-4
        && (layer.transform.scale_x.abs() - 1.0).abs() < 1e-4
        && (layer.transform.scale_y.abs() - 1.0).abs() < 1e-4
        && layer.transform.translate_x.abs() < 1e-4
        && layer.transform.translate_y.abs() < 1e-4;
    let needs_group_transform = (!layer.transform.is_identity()
        && (!layer.children.is_empty()
            || (matches!(layer.kind, LayerKind::Sculpture { .. }) && !is_sculpture_pure_flip)))
        || needs_3d;
    let needs_isolated = layer.blend_mode != BlendMode::Normal
        || layer.opacity < 0.999
        || layer.blur > 0.1
        || !layer.grade.is_noop()
        || has_mask_child(layer)
        || needs_group_transform;

    if needs_isolated {
        // Fast tight-ROI isolation for single-shape blurred/blended layers (e.g., aurora orbs, glows):
        // Avoids allocating & blurring the full canvas (up to 10x-30x faster at 1080p/4K/8K!).
        let can_crop_roi = layer.children.is_empty()
            && !needs_group_transform
            && !needs_3d
            && layer.backdrop_blur.is_none()
            && layer.grade.is_noop();
        if can_crop_roi {
            let mat = layer.transform.to_matrix(lbox.x, lbox.y, lbox.w, lbox.h);
            let (mx, my, mw, mh) = mat.map_bounds(lbox.x, lbox.y, lbox.w, lbox.h);
            let pad = (layer.blur * 1.6).ceil() as i32 + 12;
            let x0 = (mx.floor() as i32 - pad).max(0);
            let y0 = (my.floor() as i32 - pad).max(0);
            let x1 = ((mx + mw).ceil() as i32 + pad).min(dst.width as i32);
            let y1 = ((my + mh).ceil() as i32 + pad).min(dst.height as i32);
            if x1 <= x0 || y1 <= y0 {
                return Ok(());
            }
            let rw = (x1 - x0) as u32;
            let rh = (y1 - y0) as u32;
            let mut roi = Canvas::new(rw, rh);
            let mut shifted_box = lbox.clone();
            shifted_box.x -= x0 as f32;
            shifted_box.y -= y0 as f32;
            render_layer_contents(
                layer,
                &shifted_box,
                &mut roi,
                ctx,
                (record_off.0 + x0 as f32, record_off.1 + y0 as f32),
                nodes,
                false,
            )?;
            if layer.blur > 0.1 {
                gaussian_blur_canvas(&mut roi, layer.blur * 0.5, EdgeMode::Zero);
            }
            composite_canvas(dst, &roi, x0, y0, layer.opacity, layer.blend_mode, None);
            return Ok(());
        }

        let mut isolated = Canvas::new(dst.width, dst.height);
        // If this isolated layer uses backdrop blur, apply backdrop blur directly onto `dst` first
        // using its transformed (affine OR 3D-projected) shape mask so frosted glass reflects true background!
        if let Some(bb) = &layer.backdrop_blur
            && let Some((shape_path, fill_rule)) = build_layer_path(layer, lbox)
        {
            if needs_3d {
                let raw_mask = shape_path.rasterize_mask(
                    dst.width,
                    dst.height,
                    fill_rule,
                    &Transform2D::IDENTITY,
                );
                let h = layer.transform.to_homography(lbox.x, lbox.y, lbox.w, lbox.h);
                let warped_mask = warp_mask_perspective(&raw_mask, &h, dst.width, dst.height);
                apply_backdrop_blur(dst, &warped_mask, bb);
            } else {
                let mat = layer.transform.to_matrix(lbox.x, lbox.y, lbox.w, lbox.h);
                let mask = shape_path.rasterize_mask(dst.width, dst.height, fill_rule, &mat);
                apply_backdrop_blur(dst, &mask, bb);
            }
        }

        if needs_group_transform {
            // Render layer + children un-transformed into `isolated`, then warp the whole group together!
            let start_node_idx = nodes.len();
            let mut local_layer = layer.clone();
            local_layer.transform = LayerTransform::identity();
            render_layer_contents(&local_layer, lbox, &mut isolated, ctx, record_off, nodes, false)?;
            if needs_3d {
                let h = layer.transform.to_homography(lbox.x, lbox.y, lbox.w, lbox.h);
                isolated = warp_canvas_perspective(&isolated, &h, lbox, layer.transform.sheen);
                // Record exact projected 4-corner screen quad for descendants so `vernis eval`
                // samples true background pixels without AABB inflation false overlaps!
                let h_screen = layer.transform.to_homography(
                    lbox.x + record_off.0,
                    lbox.y + record_off.1,
                    lbox.w,
                    lbox.h,
                );
                for n in &mut nodes[start_node_idx..] {
                    let [x, y, w, ht] = n.rect;
                    let base_q = n
                        .screen_quad
                        .unwrap_or([(x, y), (x + w, y), (x + w, y + ht), (x, y + ht)]);
                    let mut proj = [(0.0f32, 0.0f32); 4];
                    let mut ok = true;
                    for (dst_p, &(px, py)) in proj.iter_mut().zip(base_q.iter()) {
                        if let Some(mp) = h_screen.map_point(px, py) {
                            *dst_p = mp;
                        } else {
                            ok = false;
                        }
                    }
                    if ok {
                        n.screen_quad = Some(proj);
                    }
                }
            } else {
                let mat = layer.transform.to_matrix(lbox.x, lbox.y, lbox.w, lbox.h);
                isolated = warp_canvas_affine(&isolated, &mat);
                let mat_screen = layer.transform.to_matrix(
                    lbox.x + record_off.0,
                    lbox.y + record_off.1,
                    lbox.w,
                    lbox.h,
                );
                for n in &mut nodes[start_node_idx..] {
                    let [x, y, w, ht] = n.rect;
                    let base_q = n
                        .screen_quad
                        .unwrap_or([(x, y), (x + w, y), (x + w, y + ht), (x, y + ht)]);
                    let proj = [
                        mat_screen.map_point(base_q[0].0, base_q[0].1),
                        mat_screen.map_point(base_q[1].0, base_q[1].1),
                        mat_screen.map_point(base_q[2].0, base_q[2].1),
                        mat_screen.map_point(base_q[3].0, base_q[3].1),
                    ];
                    n.screen_quad = Some(proj);
                }
            }
        } else {
            render_layer_contents(layer, lbox, &mut isolated, ctx, record_off, nodes, false)?;
        }

        // Apply child mask if present
        if let Some((mask_idx, mask_child)) = layer
            .children
            .iter()
            .enumerate()
            .find(|(_, c)| c.visible && c.is_mask)
        {
            let mut mask_canvas = Canvas::new(dst.width, dst.height);
            render_layer_contents(
                mask_child,
                &lbox.children[mask_idx],
                &mut mask_canvas,
                ctx,
                record_off,
                nodes,
                false,
            )?;
            apply_canvas_mask(
                &mut isolated,
                &mask_canvas,
                mask_child.mask_luminance,
                mask_child.mask_invert,
            );
        }

        if layer.blur > 0.1 {
            gaussian_blur_canvas(&mut isolated, layer.blur * 0.5, EdgeMode::Zero);
        }
        apply_color_grade(&mut isolated, &layer.grade);

        composite_canvas(dst, &isolated, 0, 0, layer.opacity, layer.blend_mode, None);
        return Ok(());
    }

    render_layer_contents(layer, lbox, dst, ctx, record_off, nodes, true)
}

fn render_layer_contents(
    layer: &Layer,
    lbox: &LayoutBox,
    dst: &mut Canvas,
    ctx: &RenderContext<'_>,
    record_off: (f32, f32),
    nodes: &mut Vec<ComputedNode>,
    allow_backdrop_blur: bool,
) -> Result<()> {
    let mat = layer.transform.to_matrix(lbox.x, lbox.y, lbox.w, lbox.h);
    let has_visible_children = layer.children.iter().any(|c| c.visible && !c.is_mask);
    let has_stroke = layer.stroke.as_ref().is_some_and(|s| s.width > 0.05);
    let needs_shape_mask = !layer.fills.is_empty()
        || matches!(
            layer.kind,
            LayerKind::Image { .. }
                | LayerKind::Qr { .. }
                | LayerKind::Barcode { .. }
                | LayerKind::Svg { .. }
                | LayerKind::Chart { .. }
                | LayerKind::Markdown { .. }
        )
        || (!layer.shadows.is_empty() && !matches!(layer.kind, LayerKind::Sculpture { .. }))
        || (allow_backdrop_blur && layer.backdrop_blur.is_some())
        || (layer.clip_children && has_visible_children)
        || (has_stroke
            && layer
                .stroke
                .as_ref()
                .is_some_and(|s| s.align != StrokeAlign::Center));

    let shape = if needs_shape_mask || has_stroke {
        build_layer_path(layer, lbox)
    } else {
        None
    };

    let shape_mask: Option<AlphaMask> = if needs_shape_mask {
        let is_plain_rect = matches!(
            layer.kind,
            LayerKind::Frame | LayerKind::Image { .. } | LayerKind::Text { .. }
        ) && layer.corner_radii.iter().all(|&r| r <= 1e-3)
            && mat.is_identity();
        if is_plain_rect {
            Some(AlphaMask::from_axis_aligned_rect(
                lbox.x, lbox.y, lbox.w, lbox.h, dst.width, dst.height,
            ))
        } else {
            shape
                .as_ref()
                .map(|(p, rule)| p.rasterize_mask(dst.width, dst.height, *rule, &mat))
        }
    } else {
        None
    };

    // 1. Outer drop shadows (behind fill & backdrop blur)
    if let Some(mask) = &shape_mask {
        for sh in layer.shadows.iter().filter(|s| !s.inset) {
            render_drop_shadow(dst, mask, sh);
        }
    }

    // 2. True Backdrop Blur (Frosted Glass)
    if allow_backdrop_blur
        && let (Some(bb), Some(mask)) = (&layer.backdrop_blur, &shape_mask)
    {
        apply_backdrop_blur(dst, mask, bb);
    }

    // 3. Fills (supports stacked multiple fills + Image layer!)
    match &layer.kind {
        LayerKind::Image { src, fit, focal } => {
            if let Ok(img) = ctx.load_cached_image(src)
                && let Some(mask) = &shape_mask
            {
                let paint = Paint::Image {
                    image: img,
                    fit: *fit,
                    focal_x: focal[0],
                    focal_y: focal[1],
                };
                paint_mask(dst, mask, &paint, lbox);
            }
        }
        LayerKind::Text { style, .. } => {
            // Optional background fill behind text box if `fills` specified
            if let Some(mask) = &shape_mask {
                for fill in &layer.fills {
                    if !matches!(fill, Paint::None) {
                        paint_mask(dst, mask, fill, lbox);
                    }
                }
            }
            if let Some(tl) = &lbox.text_layout {
                let pad_l = layer.layout.padding[3];
                let pad_t = layer.layout.padding[0];
                let pad_r = layer.layout.padding[1];
                let pad_b = layer.layout.padding[2];
                let tx = lbox.x + pad_l;
                let ty = lbox.y + pad_t;
                let tw = (lbox.w - pad_l - pad_r).max(1.0);
                let th = (lbox.h - pad_t - pad_b).max(1.0);
                render_text_layout(dst, ctx.fonts, tl, style, [tx, ty, tw, th]);
            }
        }
        LayerKind::Qr {
            data,
            dot_radius,
            fg,
        } => {
            // Optional card background fill (`bg:`)
            if let Some(mask) = &shape_mask {
                for fill in &layer.fills {
                    if !matches!(fill, Paint::None) {
                        paint_mask(dst, mask, fill, lbox);
                    }
                }
            }
            if let Ok(matrix) = QrMatrix::encode(data) {
                let pad_l = layer.layout.padding[3];
                let pad_t = layer.layout.padding[0];
                let pad_r = layer.layout.padding[1];
                let pad_b = layer.layout.padding[2];
                let qx = lbox.x + pad_l;
                let qy = lbox.y + pad_t;
                let qw = (lbox.w - pad_l - pad_r).max(8.0);
                let qh = (lbox.h - pad_t - pad_b).max(8.0);
                let qr_path = matrix.to_path(qx, qy, qw, qh, *dot_radius);
                let qr_mask = qr_path.rasterize_mask(dst.width, dst.height, FillRule::NonZero, &mat);
                let paint = if matches!(fg, Paint::None) {
                    Paint::Solid(Color::WHITE)
                } else {
                    fg.clone()
                };
                paint_mask(dst, &qr_mask, &paint, lbox);
            }
        }
        LayerKind::Barcode { data, fg } => {
            if let Some(mask) = &shape_mask {
                for fill in &layer.fills {
                    if !matches!(fill, Paint::None) {
                        paint_mask(dst, mask, fill, lbox);
                    }
                }
            }
            if let Ok(bc) = Code128::encode(data) {
                let pad_l = layer.layout.padding[3];
                let pad_t = layer.layout.padding[0];
                let pad_r = layer.layout.padding[1];
                let pad_b = layer.layout.padding[2];
                let bx = lbox.x + pad_l;
                let by = lbox.y + pad_t;
                let bw = (lbox.w - pad_l - pad_r).max(16.0);
                let bh = (lbox.h - pad_t - pad_b).max(8.0);
                let bc_path = bc.to_path(bx, by, bw, bh);
                let bc_mask = bc_path.rasterize_mask(dst.width, dst.height, FillRule::NonZero, &mat);
                let paint = if matches!(fg, Paint::None) {
                    Paint::Solid(Color::WHITE)
                } else {
                    fg.clone()
                };
                paint_mask(dst, &bc_mask, &paint, lbox);
            }
        }
        LayerKind::Chart { spec } => {
            if let Some(mask) = &shape_mask {
                for fill in &layer.fills {
                    if !matches!(fill, Paint::None) {
                        paint_mask(dst, mask, fill, lbox);
                    }
                }
            }
            let pad_l = layer.layout.padding[3];
            let pad_t = layer.layout.padding[0];
            let pad_r = layer.layout.padding[1];
            let pad_b = layer.layout.padding[2];
            let crect = [
                lbox.x + pad_l,
                lbox.y + pad_t,
                (lbox.w - pad_l - pad_r).max(4.0),
                (lbox.h - pad_t - pad_b).max(4.0),
            ];
            render_chart_to_canvas(dst, ctx.fonts, spec, crect, &mat);
        }
        LayerKind::Markdown { content, style } => {
            if let Some(mask) = &shape_mask {
                for fill in &layer.fills {
                    if !matches!(fill, Paint::None) {
                        paint_mask(dst, mask, fill, lbox);
                    }
                }
            }
            let pad_l = layer.layout.padding[3];
            let pad_t = layer.layout.padding[0];
            let pad_r = layer.layout.padding[1];
            let pad_b = layer.layout.padding[2];
            let mrect = [
                lbox.x + pad_l,
                lbox.y + pad_t,
                (lbox.w - pad_l - pad_r).max(16.0),
                (lbox.h - pad_t - pad_b).max(16.0),
            ];
            render_markdown_to_canvas(dst, ctx.fonts, content, style, mrect, &mat);
        }
        LayerKind::Svg { source } => {
            let xml = if source.trim_start().starts_with('<') {
                Some(source.clone())
            } else {
                let p = Path::new(source);
                let full = if p.is_absolute() {
                    p.to_path_buf()
                } else {
                    ctx.base_dir.join(p)
                };
                std::fs::read_to_string(full).ok()
            };
            if let Some(xml_str) = xml
                && let Ok(doc) = parse_svg(&xml_str)
            {
                let [vx, vy, vw, vh] = doc.view_box;
                let scale = (lbox.w / vw.max(1e-4)).min(lbox.h / vh.max(1e-4));
                let ox = lbox.x + (lbox.w - vw * scale) * 0.5;
                let oy = lbox.y + (lbox.h - vh * scale) * 0.5;
                let fit_xform = mat
                    .concat(&Transform2D::translate(ox, oy))
                    .concat(&Transform2D::scale(scale, scale))
                    .concat(&Transform2D::translate(-vx, -vy));
                let default_fill = layer
                    .fills
                    .first()
                    .cloned()
                    .unwrap_or(Paint::Solid(Color::WHITE));
                let default_stroke = layer
                    .stroke
                    .as_ref()
                    .map(|s| s.paint.clone())
                    .unwrap_or_else(|| default_fill.clone());

                for sh in &doc.shapes {
                    match sh.fill {
                        SvgPaint::None => {}
                        SvgPaint::Inherit => {
                            let m = sh
                                .path
                                .rasterize_mask(dst.width, dst.height, sh.fill_rule, &fit_xform);
                            paint_mask(dst, &m, &default_fill, lbox);
                        }
                        SvgPaint::Color(c) => {
                            let m = sh
                                .path
                                .rasterize_mask(dst.width, dst.height, sh.fill_rule, &fit_xform);
                            paint_mask(dst, &m, &Paint::Solid(c.mul_alpha(sh.opacity)), lbox);
                        }
                    }
                    match sh.stroke {
                        SvgPaint::None => {}
                        SvgPaint::Inherit => {
                            let s_path = sh
                                .path
                                .transformed(&fit_xform)
                                .stroke_to_fill(&sh.stroke_style(scale));
                            let m = s_path.rasterize_mask(
                                dst.width,
                                dst.height,
                                FillRule::NonZero,
                                &Transform2D::IDENTITY,
                            );
                            paint_mask(dst, &m, &default_stroke, lbox);
                        }
                        SvgPaint::Color(c) => {
                            let s_path = sh
                                .path
                                .transformed(&fit_xform)
                                .stroke_to_fill(&sh.stroke_style(scale));
                            let m = s_path.rasterize_mask(
                                dst.width,
                                dst.height,
                                FillRule::NonZero,
                                &Transform2D::IDENTITY,
                            );
                            paint_mask(dst, &m, &Paint::Solid(c.mul_alpha(sh.opacity)), lbox);
                        }
                    }
                }
            }
        }
        LayerKind::Sculpture { spec } => {
            let sw = lbox.w.round().max(1.0) as u32;
            let sh = lbox.h.round().max(1.0) as u32;
            let mut rendered = render_sculpture(sw, sh, spec);
            // Local lossless axis flips (e.g., `scale: 1 -1` glossy studio floor mirror reflections!)
            if layer.transform.scale_y < 0.0 {
                let row_bytes = (sw as usize) * 4;
                let mut tmp_row = vec![0u8; row_bytes];
                for y in 0..(sh as usize / 2) {
                    let top = y * row_bytes;
                    let bot = (sh as usize - 1 - y) * row_bytes;
                    tmp_row.copy_from_slice(&rendered.data[top..top + row_bytes]);
                    rendered.data.copy_within(bot..bot + row_bytes, top);
                    rendered.data[bot..bot + row_bytes].copy_from_slice(&tmp_row);
                }
            }
            if layer.transform.scale_x < 0.0 {
                let swu = sw as usize;
                for y in 0..sh as usize {
                    let row = &mut rendered.data[y * swu * 4..(y + 1) * swu * 4];
                    for x in 0..(swu / 2) {
                        let a = x * 4;
                        let b = (swu - 1 - x) * 4;
                        for c in 0..4 {
                            row.swap(a + c, b + c);
                        }
                    }
                }
            }
            let ox = lbox.x.round() as i32;
            let oy = lbox.y.round() as i32;
            // Render optional outer drop shadows from the sculpture's exact 3D rendered silhouette!
            if !layer.shadows.is_empty() {
                let mut smask = AlphaMask {
                    x: ox,
                    y: oy,
                    width: sw,
                    height: sh,
                    data: vec![0u8; (sw as usize) * (sh as usize)],
                };
                for (i, px) in rendered.data.chunks_exact(4).enumerate() {
                    smask.data[i] = px[3];
                }
                for sh_spec in layer.shadows.iter().filter(|s| !s.inset) {
                    render_drop_shadow(dst, &smask, sh_spec);
                }
            }
            composite_canvas(dst, &rendered, ox, oy, 1.0, BlendMode::Normal, None);
        }
        _ => {
            if let Some(mask) = &shape_mask {
                for fill in &layer.fills {
                    if !matches!(fill, Paint::None) {
                        paint_mask(dst, mask, fill, lbox);
                    }
                }
            }
        }
    }

    // 4. Children (sorted by z_index stably, optionally clipped to this layer's anti-aliased shape!)
    let mut order: Vec<usize> = layer
        .children
        .iter()
        .enumerate()
        .filter(|(_, c)| c.visible && !c.is_mask)
        .map(|(i, _)| i)
        .collect();
    order.sort_by_key(|&i| layer.children[i].z_index);

    if !order.is_empty() {
        if layer.clip_children
            && let Some(mask) = &shape_mask
        {
            // Tight-ROI clipped sub-canvas: crops only the clipped shape's bounding box from `dst`
            // (avoiding cloning the entire poster canvas!), preserving nested backdrop blur accuracy!
            let x0 = mask.x.max(0);
            let y0 = mask.y.max(0);
            let x1 = (mask.x + mask.width as i32).min(dst.width as i32);
            let y1 = (mask.y + mask.height as i32).min(dst.height as i32);
            if x1 > x0 && y1 > y0 {
                let rw = (x1 - x0) as u32;
                let rh = (y1 - y0) as u32;
                let mut sub = dst.crop(x0, y0, rw, rh);
                let child_rec_off = (record_off.0 + x0 as f32, record_off.1 + y0 as f32);
                for idx in order {
                    let mut child_box = lbox.children[idx].clone();
                    shift_layout_box(&mut child_box, -(x0 as f32), -(y0 as f32));
                    render_layer(
                        &layer.children[idx],
                        &child_box,
                        &mut sub,
                        ctx,
                        &layer.id,
                        child_rec_off,
                        nodes,
                    )?;
                }
                // Blit `sub` back into `dst` modulated by `mask` via NEON SIMD!
                let dw = dst.width as usize;
                let sw = sub.width as usize;
                let mw = mask.width as usize;
                let lx0 = (x0 - mask.x) as usize;
                let span = (x1 - x0) as usize;
                for gy in y0..y1 {
                    let ly = (gy - mask.y) as usize;
                    let sy = (gy - y0) as usize;
                    let m_slice = &mask.data[ly * mw + lx0..ly * mw + lx0 + span];
                    let s_off = sy * sw * 4;
                    let d_off = (gy as usize * dw + x0 as usize) * 4;
                    lerp_masked_row(
                        &mut dst.data[d_off..d_off + span * 4],
                        &sub.data[s_off..s_off + span * 4],
                        m_slice,
                    );
                }
            }
        } else {
            for idx in order {
                render_layer(
                    &layer.children[idx],
                    &lbox.children[idx],
                    dst,
                    ctx,
                    &layer.id,
                    record_off,
                    nodes,
                )?;
            }
        }
    }

    // 5. Inner shadows (above fill & clipped content, inside shape mask)
    if let Some(mask) = &shape_mask {
        for sh in layer.shadows.iter().filter(|s| s.inset) {
            render_inner_shadow(dst, mask, sh);
        }
    }

    // 6. Layer Stroke (supports Center / Inside / Outside alignment + gradient specular glass borders!)
    if let (Some(stroke), Some((path, _))) = (&layer.stroke, &shape)
        && stroke.width > 0.05
    {
        let eff_width = match stroke.align {
            StrokeAlign::Center => stroke.width,
            StrokeAlign::Inside | StrokeAlign::Outside => stroke.width * 2.0,
        };
        let s_style = StrokeStyle {
            width: eff_width,
            cap: stroke.cap,
            join: stroke.join,
            miter_limit: 4.0,
            dash_array: stroke.dash_array.clone(),
            dash_offset: stroke.dash_offset,
        };
        let stroked_path = path.stroke_to_fill(&s_style);
        let mut smask = stroked_path.rasterize_mask(dst.width, dst.height, FillRule::NonZero, &mat);
        if let Some(base_mask) = &shape_mask {
            match stroke.align {
                StrokeAlign::Center => {}
                StrokeAlign::Inside => {
                    // Intersect stroke mask with interior shape mask
                    for ly in 0..smask.height as usize {
                        let gy = smask.y + ly as i32;
                        let row = ly * smask.width as usize;
                        for lx in 0..smask.width as usize {
                            let gx = smask.x + lx as i32;
                            let inside = base_mask.sample(gx, gy) as u32;
                            smask.data[row + lx] =
                                ((smask.data[row + lx] as u32 * inside + 127) / 255) as u8;
                        }
                    }
                }
                StrokeAlign::Outside => {
                    // Subtract interior shape mask
                    for ly in 0..smask.height as usize {
                        let gy = smask.y + ly as i32;
                        let row = ly * smask.width as usize;
                        for lx in 0..smask.width as usize {
                            let gx = smask.x + lx as i32;
                            let outside = (255 - base_mask.sample(gx, gy)) as u32;
                            smask.data[row + lx] =
                                ((smask.data[row + lx] as u32 * outside + 127) / 255) as u8;
                        }
                    }
                }
            }
        }
        paint_mask(dst, &smask, &stroke.paint, lbox);
    }

    Ok(())
}

fn shift_layout_box(b: &mut LayoutBox, dx: f32, dy: f32) {
    b.x += dx;
    b.y += dy;
    for child in &mut b.children {
        shift_layout_box(child, dx, dy);
    }
}

fn paint_mask(dst: &mut Canvas, mask: &AlphaMask, paint: &Paint, lbox: &LayoutBox) {
    if mask.width == 0 || mask.height == 0 || matches!(paint, Paint::None) {
        return;
    }
    let gx0 = mask.x.max(0);
    let gy0 = mask.y.max(0);
    let gx1 = (mask.x + mask.width as i32).min(dst.width as i32);
    let gy1 = (mask.y + mask.height as i32).min(dst.height as i32);
    if gx1 <= gx0 || gy1 <= gy0 {
        return;
    }
    let lx0 = (gx0 - mask.x) as usize;
    let span = (gx1 - gx0) as usize;
    let rows = (gy1 - gy0) as usize;
    let mw = mask.width as usize;
    let dw = dst.width as usize;

    // Ultra-fast NEON SIMD path for solid paints (multi-core for large shapes)
    if let Paint::Solid(c) = paint {
        let col = c.to_premul_rgba8().to_bytes();
        if col[3] == 0 {
            return;
        }
        let threads = num_threads();
        if threads > 1 && rows * span >= 32_768 && rows >= 32 {
            let slice_start = (gy0 as usize) * dw * 4;
            let slice_end = (gy1 as usize) * dw * 4;
            let dst_slice = &mut dst.data[slice_start..slice_end];
            let rows_per_chunk = rows.div_ceil(threads);
            let mask_data = &mask.data;
            let mask_y = mask.y;
            std::thread::scope(|s| {
                for (chunk_idx, band) in dst_slice.chunks_mut(rows_per_chunk * dw * 4).enumerate() {
                    let y_start = gy0 + (chunk_idx * rows_per_chunk) as i32;
                    let band_rows = band.len() / (dw * 4);
                    s.spawn(move || {
                        for dy in 0..band_rows {
                            let gy = y_start + dy as i32;
                            let ly = (gy - mask_y) as usize;
                            let m_slice = &mask_data[ly * mw + lx0..ly * mw + lx0 + span];
                            let d_off = dy * dw * 4 + (gx0 as usize) * 4;
                            fill_solid_masked_row(&mut band[d_off..d_off + span * 4], col, m_slice);
                        }
                    });
                }
            });
        } else {
            for gy in gy0..gy1 {
                let ly = (gy - mask.y) as usize;
                let m_slice = &mask.data[ly * mw + lx0..ly * mw + lx0 + span];
                let d_off = (gy as usize * dw + gx0 as usize) * 4;
                fill_solid_masked_row(&mut dst.data[d_off..d_off + span * 4], col, m_slice);
            }
        }
        return;
    }

    let sampler = PaintSampler::new(paint, lbox.x, lbox.y, lbox.w, lbox.h, 1.0);
    let threads = num_threads();
    if threads > 1 && rows * span >= 24_576 && rows >= 32 {
        let slice_start = (gy0 as usize) * dw * 4;
        let slice_end = (gy1 as usize) * dw * 4;
        let dst_slice = &mut dst.data[slice_start..slice_end];
        let rows_per_chunk = rows.div_ceil(threads);
        let mask_data = &mask.data;
        let mask_y = mask.y;
        let sampler_ref = &sampler;
        std::thread::scope(|s| {
            for (chunk_idx, band) in dst_slice.chunks_mut(rows_per_chunk * dw * 4).enumerate() {
                let y_start = gy0 + (chunk_idx * rows_per_chunk) as i32;
                let band_rows = band.len() / (dw * 4);
                s.spawn(move || {
                    for dy in 0..band_rows {
                        let gy = (y_start + dy as i32) as u32;
                        let ly = (gy as i32 - mask_y) as usize;
                        let m_row = ly * mw + lx0;
                        let d_row = dy * dw * 4 + (gx0 as usize) * 4;
                        for dx in 0..span {
                            let cov = mask_data[m_row + dx];
                            if cov > 0 {
                                let gx = gx0 as u32 + dx as u32;
                                let src = sampler_ref.sample(gx, gy);
                                blend_pixel_into_slice(&mut band[d_row + dx * 4..d_row + dx * 4 + 4], src, cov);
                            }
                        }
                    }
                });
            }
        });
    } else {
        for gy in gy0..gy1 {
            let ly = (gy - mask.y) as usize;
            let row = ly * mw + lx0;
            for dx in 0..span {
                let cov = mask.data[row + dx];
                if cov > 0 {
                    let gx = (gx0 + dx as i32) as u32;
                    dst.blend_pixel_over(gx, gy as u32, sampler.sample(gx, gy as u32), cov);
                }
            }
        }
    }
}

#[inline]
fn blend_pixel_into_slice(dst: &mut [u8], src: crate::color::PremulRgba8, coverage: u8) {
    if coverage == 0 || src.a == 0 {
        return;
    }
    let cov = coverage as u32;
    let sr = (src.r as u32 * cov + 127) / 255;
    let sg = (src.g as u32 * cov + 127) / 255;
    let sb = (src.b as u32 * cov + 127) / 255;
    let sa = (src.a as u32 * cov + 127) / 255;
    if sa == 255 {
        dst[0] = sr as u8;
        dst[1] = sg as u8;
        dst[2] = sb as u8;
        dst[3] = 255;
        return;
    }
    let inv = 255 - sa;
    dst[0] = (sr + (dst[0] as u32 * inv + 127) / 255).min(255) as u8;
    dst[1] = (sg + (dst[1] as u32 * inv + 127) / 255).min(255) as u8;
    dst[2] = (sb + (dst[2] as u32 * inv + 127) / 255).min(255) as u8;
    dst[3] = (sa + (dst[3] as u32 * inv + 127) / 255).min(255) as u8;
}

pub fn build_layer_path(layer: &Layer, lbox: &LayoutBox) -> Option<(VPath, FillRule)> {
    if lbox.w <= 0.0 || lbox.h <= 0.0 {
        return None;
    }
    match &layer.kind {
        LayerKind::Frame
        | LayerKind::Image { .. }
        | LayerKind::Text { .. }
        | LayerKind::Qr { .. }
        | LayerKind::Barcode { .. }
        | LayerKind::Svg { .. }
        | LayerKind::Sculpture { .. }
        | LayerKind::Chart { .. }
        | LayerKind::Markdown { .. } => Some((
            VPath::rounded_rect(
                lbox.x,
                lbox.y,
                lbox.w,
                lbox.h,
                layer.corner_radii,
                layer.corner_smoothing,
            ),
            FillRule::NonZero,
        )),
        LayerKind::Circle => {
            let r = lbox.w.min(lbox.h) * 0.5;
            Some((
                VPath::circle(lbox.x + lbox.w * 0.5, lbox.y + lbox.h * 0.5, r),
                FillRule::NonZero,
            ))
        }
        LayerKind::Ellipse => Some((
            VPath::ellipse(
                lbox.x + lbox.w * 0.5,
                lbox.y + lbox.h * 0.5,
                lbox.w * 0.5,
                lbox.h * 0.5,
            ),
            FillRule::NonZero,
        )),
        LayerKind::Star {
            points,
            inner_ratio,
        } => {
            let outer = lbox.w.min(lbox.h) * 0.5;
            Some((
                VPath::star(
                    lbox.x + lbox.w * 0.5,
                    lbox.y + lbox.h * 0.5,
                    outer,
                    outer * inner_ratio.clamp(0.1, 0.95),
                    *points,
                ),
                FillRule::NonZero,
            ))
        }
        LayerKind::Path {
            d,
            fill_rule,
            view_box,
        } => {
            let raw = VPath::from_svg_d(d).ok()?;
            let fitted = if let Some([vx, vy, vw, vh]) = view_box {
                let sx = lbox.w / vw.max(1e-4);
                let sy = lbox.h / vh.max(1e-4);
                let t = Transform2D::translate(lbox.x, lbox.y)
                    .concat(&Transform2D::scale(sx, sy))
                    .concat(&Transform2D::translate(-vx, -vy));
                raw.transformed(&t)
            } else {
                raw.transformed(&Transform2D::translate(lbox.x, lbox.y))
            };
            Some((fitted, *fill_rule))
        }
    }
}

fn has_mask_child(layer: &Layer) -> bool {
    layer.children.iter().any(|c| c.visible && c.is_mask)
}

fn record_node(
    layer: &Layer,
    lbox: &LayoutBox,
    parent_id: &str,
    record_off: (f32, f32),
    nodes: &mut Vec<ComputedNode>,
) {
    let kind_tag = match &layer.kind {
        LayerKind::Frame => "frame",
        LayerKind::Circle => "circle",
        LayerKind::Ellipse => "ellipse",
        LayerKind::Star { .. } => "star",
        LayerKind::Path { .. } => "path",
        LayerKind::Text { .. } => "text",
        LayerKind::Image { .. } => "image",
        LayerKind::Qr { .. } => "qr",
        LayerKind::Barcode { .. } => "barcode",
        LayerKind::Svg { .. } => "svg",
        LayerKind::Sculpture { .. } => "sculpture",
        LayerKind::Chart { .. } => "chart",
        LayerKind::Markdown { .. } => "markdown",
    };
    let (text_content, text_color, font_size, font_weight, is_curved_arc) = match &layer.kind {
        LayerKind::Text { content, style } => {
            let approx_color = match &style.fill {
                Paint::Solid(c) => Some(*c),
                Paint::LinearGradient { stops, .. }
                | Paint::RadialGradient { stops, .. }
                | Paint::ConicGradient { stops, .. } => stops.first().map(|s| s.color),
                _ => Some(Color::WHITE),
            };
            (
                Some(content.clone()),
                approx_color,
                Some(style.font_size),
                Some(style.weight),
                style.arc_radius.is_some(),
            )
        }
        LayerKind::Markdown { content, style } => (
            Some(content.clone()),
            Some(style.text_color),
            Some(style.font_size),
            Some(style.weight),
            false,
        ),
        LayerKind::Qr { fg, .. } => {
            let approx_color = match fg {
                Paint::Solid(c) => Some(*c),
                Paint::LinearGradient { stops, .. }
                | Paint::RadialGradient { stops, .. }
                | Paint::ConicGradient { stops, .. } => stops.first().map(|s| s.color),
                _ => Some(Color::WHITE),
            };
            (None, approx_color, None, None, false)
        }
        _ => (None, None, None, None, false),
    };
    let (truncated, overflow_chars, text_bounds_height) = match &lbox.text_layout {
        Some(tl) => (tl.truncated, tl.overflow_chars, tl.height),
        None => (false, 0, 0.0),
    };

    nodes.push(ComputedNode {
        id: layer.id.clone(),
        parent_id: parent_id.to_string(),
        kind_tag,
        role: layer.role.clone(),
        rect: [
            lbox.x + record_off.0,
            lbox.y + record_off.1,
            lbox.w,
            lbox.h,
        ],
        screen_quad: None,
        text_content,
        text_color,
        font_size,
        font_weight,
        truncated,
        overflow_chars,
        text_bounds_height,
        is_curved_arc,
        has_backdrop_blur: layer.backdrop_blur.is_some(),
        opacity: layer.opacity,
        is_mask: layer.is_mask,
    });
}

/// Warps an entire layer group canvas through a 3D perspective `Homography3x3` with bilinear
/// sampling and optional realistic optical diagonal glass specular sheen.
fn warp_canvas_perspective(
    src: &Canvas,
    h: &Homography3x3,
    lbox: &LayoutBox,
    sheen: f32,
) -> Canvas {
    let Some(inv) = h.invert() else {
        return src.clone();
    };
    let w = src.width;
    let ht = src.height;
    let mut out = Canvas::new(w, ht);
    let sw = w as f32;
    let sh = ht as f32;
    let sheen_clamped = sheen.clamp(0.0, 1.0);
    let lx0 = lbox.x;
    let ly0 = lbox.y;
    let inv_lw = 1.0 / lbox.w.max(1.0);
    let inv_lh = 1.0 / lbox.h.max(1.0);

    out.parallel_rows_mut(|y, row| {
        let dy = y as f32 + 0.5;
        for x in 0..w {
            let dx = x as f32 + 0.5;
            let Some((sx, sy)) = inv.map_point(dx, dy) else {
                continue;
            };
            if sx < -0.5 || sy < -0.5 || sx > sw + 0.5 || sy > sh + 0.5 {
                continue;
            }
            let mut p = src.sample_bilinear(sx - 0.5, sy - 0.5);
            if p[3] > 1e-4 {
                if sheen_clamped > 1e-3 {
                    // Subtle optical diagonal studio specular highlight across tilted 3D glass plane
                    let u = ((sx - lx0) * inv_lw).clamp(0.0, 1.0);
                    let v = ((sy - ly0) * inv_lh).clamp(0.0, 1.0);
                    let diag = (u * 0.72 + v * 0.58 - 0.34).abs();
                    let band = (-(diag * diag) / 0.028).exp() * sheen_clamped * 0.42;
                    let rim = (1.0 - (u + v) * 0.55).clamp(0.0, 1.0).powi(3) * sheen_clamped * 0.22;
                    let lift = (band + rim) * p[3];
                    p[0] = (p[0] + lift).min(p[3]);
                    p[1] = (p[1] + lift).min(p[3]);
                    p[2] = (p[2] + lift * 1.04).min(p[3]);
                }
                let off = (x as usize) * 4;
                row[off] = (p[0].clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                row[off + 1] = (p[1].clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                row[off + 2] = (p[2].clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                row[off + 3] = (p[3].clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            }
        }
    });
    out
}

/// Warps an `AlphaMask` through a 3D perspective `Homography3x3` for exact 3D-tilted backdrop blur.
fn warp_mask_perspective(
    mask: &AlphaMask,
    h: &Homography3x3,
    clip_w: u32,
    clip_h: u32,
) -> AlphaMask {
    if mask.width == 0 || mask.height == 0 {
        return AlphaMask::empty();
    }
    let Some(inv) = h.invert() else {
        return mask.clone();
    };
    let (bx, by, bw, bh) = h.map_bounds(
        mask.x as f32,
        mask.y as f32,
        mask.width as f32,
        mask.height as f32,
    );
    let x0 = (bx.floor() as i32 - 1).clamp(0, clip_w as i32);
    let y0 = (by.floor() as i32 - 1).clamp(0, clip_h as i32);
    let x1 = ((bx + bw).ceil() as i32 + 1).clamp(0, clip_w as i32);
    let y1 = ((by + bh).ceil() as i32 + 1).clamp(0, clip_h as i32);
    if x1 <= x0 || y1 <= y0 {
        return AlphaMask::empty();
    }
    let out_w = (x1 - x0) as usize;
    let out_h = (y1 - y0) as usize;
    let mut data = vec![0u8; out_w * out_h];
    for ly in 0..out_h {
        let dy = (y0 + ly as i32) as f32 + 0.5;
        let row = ly * out_w;
        for lx in 0..out_w {
            let dx = (x0 + lx as i32) as f32 + 0.5;
            if let Some((sx, sy)) = inv.map_point(dx, dy) {
                // Bilinear sample from source mask
                let fx = sx - 0.5 - mask.x as f32;
                let fy = sy - 0.5 - mask.y as f32;
                let ix = fx.floor() as i32;
                let iy = fy.floor() as i32;
                let tx = fx - ix as f32;
                let ty = fy - iy as f32;
                let s00 = mask.sample(mask.x + ix, mask.y + iy) as f32;
                let s10 = mask.sample(mask.x + ix + 1, mask.y + iy) as f32;
                let s01 = mask.sample(mask.x + ix, mask.y + iy + 1) as f32;
                let s11 = mask.sample(mask.x + ix + 1, mask.y + iy + 1) as f32;
                let top = s00 + (s10 - s00) * tx;
                let bot = s01 + (s11 - s01) * tx;
                let v = top + (bot - top) * ty;
                data[row + lx] = (v + 0.5).clamp(0.0, 255.0) as u8;
            }
        }
    }
    AlphaMask {
        x: x0,
        y: y0,
        width: out_w as u32,
        height: out_h as u32,
        data,
    }
}

/// Warps an entire layer group canvas through an affine `Transform2D` with bilinear filtering.
fn warp_canvas_affine(src: &Canvas, mat: &Transform2D) -> Canvas {
    let Some(inv) = mat.invert() else {
        return src.clone();
    };
    let w = src.width;
    let h = src.height;
    let mut out = Canvas::new(w, h);
    let sw = w as f32;
    let sh = h as f32;
    out.parallel_rows_mut(|y, row| {
        let dy = y as f32 + 0.5;
        for x in 0..w {
            let dx = x as f32 + 0.5;
            let (sx, sy) = inv.map_point(dx, dy);
            if sx < -0.5 || sy < -0.5 || sx > sw + 0.5 || sy > sh + 0.5 {
                continue;
            }
            let p = src.sample_bilinear(sx - 0.5, sy - 0.5);
            if p[3] > 1e-4 {
                let off = (x as usize) * 4;
                row[off] = (p[0].clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                row[off + 1] = (p[1].clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                row[off + 2] = (p[2].clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                row[off + 3] = (p[3].clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            }
        }
    });
    out
}

/// Helper used by mask layers if explicitly masking an arbitrary buffer.
pub fn mask_canvas_with_path(canvas: &mut Canvas, path: &VPath, transform: &Transform2D) {
    let mask = path.rasterize_mask(canvas.width, canvas.height, FillRule::NonZero, transform);
    apply_alpha_mask(canvas, &mask);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{Align, Dim, DisplayMode, Justify};
    use crate::paint::GradientStop;

    #[test]
    fn test_scene_flexbox_glass_and_text_render() {
        let fonts = FontRegistry::new_system();
        let mut scene = Scene::new(600, 320);
        scene.background = Paint::LinearGradient {
            angle_deg: 135.0,
            stops: vec![
                GradientStop {
                    offset: 0.0,
                    color: Color::parse("#090D1A").unwrap(),
                },
                GradientStop {
                    offset: 1.0,
                    color: Color::parse("#1E1B4B").unwrap(),
                },
            ],
        };
        scene.root.layout.display = DisplayMode::FlexCol;
        scene.root.layout.justify = Justify::Center;
        scene.root.layout.align_items = Align::Center;
        scene.root.layout.padding = [24.0; 4];

        let mut card = Layer {
            id: "glass_card".into(),
            kind: LayerKind::Frame,
            corner_radii: [24.0; 4],
            corner_smoothing: 0.6,
            fills: vec![Paint::Solid(Color::new(1.0, 1.0, 1.0, 0.12))],
            backdrop_blur: Some(BackdropBlurSpec::default()),
            ..Default::default()
        };
        card.layout.width = Dim::Px(460.0);
        card.layout.padding = [28.0; 4];
        card.layout.display = DisplayMode::FlexCol;

        let title = Layer {
            id: "title".into(),
            kind: LayerKind::Text {
                content: "Vernis 视觉引擎".into(),
                style: TextStyle {
                    font_size: 40.0,
                    weight: 700,
                    ..Default::default()
                },
            },
            ..Default::default()
        };
        card.children.push(title);
        scene.root.children.push(card);

        let out = render_scene(&scene, &fonts).unwrap();
        assert_eq!(out.canvas.width, 600);
        assert_eq!(out.nodes.len(), 3);
        let card_node = out.nodes.iter().find(|n| n.id == "glass_card").unwrap();
        assert!((card_node.rect[0] - 70.0).abs() < 1.5);
    }
}
