use ttf_parser::GlyphId;

use crate::canvas::Canvas;
use crate::color::{Color, PremulRgba8};
use crate::filter::{gaussian_blur_alpha, EdgeMode, ShadowSpec};
use crate::font::{is_cjk_char, FontRegistry};
use crate::paint::{Paint, PaintSampler};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextAlign {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone)]
pub struct TextStyle {
    pub font_family: String,
    pub cjk_family: Option<String>,
    pub font_size: f32,
    pub weight: u16,
    pub italic: bool,
    pub line_height: f32,
    pub letter_spacing: f32,
    pub align: TextAlign,
    pub fill: Paint,
    pub stroke: Option<(Paint, f32)>,
    pub shadows: Vec<ShadowSpec>,
    pub max_lines: Option<usize>,
    pub ellipsis: bool,
    pub uppercase: bool,
    pub opacity: f32,
    /// Enables inline rich markup (`**bold**`, `[#38BDF8 text]`, `[#38BDF8 bold 1.2x text]`).
    pub rich: bool,
    /// Optional circular arc radius in px for curved typography (vinyl labels, luxury seals).
    pub arc_radius: Option<f32>,
    /// Center angle of the circular text arc in degrees (`-90.0` = top 12 o'clock, `90.0` = bottom 6 o'clock).
    pub arc_angle_deg: f32,
    /// When `true`, curves text along the bottom inner arc left-to-right (right-side-up!).
    pub arc_inside: bool,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            font_family: "sans".to_string(),
            cjk_family: None,
            font_size: 24.0,
            weight: 400,
            italic: false,
            line_height: 1.3,
            letter_spacing: 0.0,
            align: TextAlign::Left,
            fill: Paint::Solid(Color::WHITE),
            stroke: None,
            shadows: Vec::new(),
            max_lines: None,
            ellipsis: true,
            uppercase: false,
            opacity: 1.0,
            rich: false,
            arc_radius: None,
            arc_angle_deg: -90.0,
            arc_inside: false,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct StyledChar {
    ch: char,
    color: Option<Color>,
    weight: Option<u16>,
    size_scale: f32,
}

#[derive(Debug, Clone)]
pub struct PositionedGlyph {
    pub ch: char,
    pub font_id: usize,
    pub glyph_id: GlyphId,
    pub x: f32,
    pub baseline_y: f32,
    pub advance: f32,
    pub color_override: Option<Color>,
    pub weight_override: Option<u16>,
    pub size_scale: f32,
}

#[derive(Debug, Clone)]
pub struct TextLine {
    /// Logical text of this wrapped/truncated visual line, preserved for vector SVG export
    /// even when a headless host lacks local font glyphs for some Unicode/CJK characters.
    pub text: String,
    pub glyphs: Vec<PositionedGlyph>,
    /// Horizontal alignment start offset relative to the text box origin.
    pub x: f32,
    pub width: f32,
    pub baseline_y: f32,
}

#[derive(Debug, Clone)]
pub struct TextLayout {
    pub lines: Vec<TextLine>,
    pub width: f32,
    pub height: f32,
    pub line_step: f32,
    pub ascender: f32,
    /// True if text was truncated by `max_lines` or exceeded `max_height`.
    pub truncated: bool,
    pub overflow_chars: usize,
}

/// Parses optional inline rich text spans when `style.rich == true`:
/// - `**bold text**`
/// - `[#38BDF8 colored text]`
/// - `[#38BDF8 bold 1.25x emphasized text]`
/// - `[0.65x #94A3B8 subtext]`
fn parse_styled_chars(raw: &str, style: &TextStyle) -> Vec<StyledChar> {
    if !style.rich {
        let s = if style.uppercase {
            raw.to_uppercase()
        } else {
            raw.to_string()
        };
        return s
            .chars()
            .map(|ch| StyledChar {
                ch,
                color: None,
                weight: None,
                size_scale: 1.0,
            })
            .collect();
    }

    let mut out = Vec::with_capacity(raw.len());
    let chars: Vec<char> = raw.chars().collect();
    let n = chars.len();
    let mut i = 0usize;

    let push_run = |out: &mut Vec<StyledChar>,
                    slice: &str,
                    color: Option<Color>,
                    weight: Option<u16>,
                    scale: f32| {
        let s = if style.uppercase {
            slice.to_uppercase()
        } else {
            slice.to_string()
        };
        for ch in s.chars() {
            out.push(StyledChar {
                ch,
                color,
                weight,
                size_scale: scale,
            });
        }
    };

    while i < n {
        // Check `**bold**`
        if i + 1 < n && chars[i] == '*' && chars[i + 1] == '*' {
            if let Some(end) = find_double_star(&chars, i + 2) {
                let inner: String = chars[i + 2..end].iter().collect();
                let bold_w = style.weight.max(700);
                push_run(&mut out, &inner, None, Some(bold_w), 1.0);
                i = end + 2;
                continue;
            }
        }

        // Check `[attrs... text]`
        if chars[i] == '[' {
            if let Some(close) = find_char(&chars, i + 1, ']') {
                let inside: String = chars[i + 1..close].iter().collect();
                if let Some((color, weight, scale, body)) = parse_bracket_span(&inside, style.weight)
                {
                    push_run(&mut out, body, color, weight, scale);
                    i = close + 1;
                    continue;
                }
            }
        }

        let mut single = [0u8; 4];
        let s = chars[i].encode_utf8(&mut single);
        push_run(&mut out, s, None, None, 1.0);
        i += 1;
    }

    out
}

fn find_double_star(chars: &[char], from: usize) -> Option<usize> {
    let mut j = from;
    while j + 1 < chars.len() {
        if chars[j] == '*' && chars[j + 1] == '*' {
            return Some(j);
        }
        j += 1;
    }
    None
}

fn find_char(chars: &[char], from: usize, target: char) -> Option<usize> {
    (from..chars.len()).find(|&j| chars[j] == target)
}

fn parse_bracket_span(
    inside: &str,
    base_weight: u16,
) -> Option<(Option<Color>, Option<u16>, f32, &str)> {
    let trimmed = inside.trim_start();
    let mut color: Option<Color> = None;
    let mut weight: Option<u16> = None;
    let mut scale: f32 = 1.0;
    let mut consumed = 0usize;
    let mut matched_any = false;

    let mut rest = trimmed;
    while let Some(ws_pos) = rest.find(char::is_whitespace) {
        let tok = &rest[..ws_pos];
        let mut is_attr = false;
        if (tok.starts_with('#') || tok.starts_with("rgb"))
            && let Ok(c) = Color::parse(tok)
        {
            color = Some(c);
            is_attr = true;
        } else if let Some(num_s) = tok.strip_suffix('x').or_else(|| tok.strip_suffix('X'))
            && let Ok(sc) = num_s.parse::<f32>()
            && (0.2..=4.0).contains(&sc)
        {
            scale = sc;
            is_attr = true;
        } else {
            match tok.to_ascii_lowercase().as_str() {
                "bold" | "b" => {
                    weight = Some(base_weight.max(700));
                    is_attr = true;
                }
                "semibold" | "semi" => {
                    weight = Some(600);
                    is_attr = true;
                }
                "heavy" | "black" => {
                    weight = Some(800);
                    is_attr = true;
                }
                "medium" => {
                    weight = Some(500);
                    is_attr = true;
                }
                "light" => {
                    weight = Some(300);
                    is_attr = true;
                }
                "regular" | "normal" => {
                    weight = Some(400);
                    is_attr = true;
                }
                _ => {
                    if let Ok(w) = tok.parse::<u16>()
                        && (100..=950).contains(&w)
                    {
                        weight = Some(w);
                        is_attr = true;
                    }
                }
            }
        }
        if !is_attr {
            break;
        }
        matched_any = true;
        let after = &rest[ws_pos..];
        let trimmed_after = after.trim_start();
        consumed += rest.len() - trimmed_after.len();
        rest = trimmed_after;
    }

    if !matched_any || rest.is_empty() {
        return None;
    }
    let _ = consumed;
    Some((color, weight, scale, rest))
}

/// Shapes and wraps mixed CJK + Latin text with kerning, kinsoku line-breaking,
/// rich inline spans, curved arc sizing, and ellipsis truncation.
pub fn layout_text(
    fonts: &FontRegistry,
    raw_text: &str,
    style: &TextStyle,
    max_width: Option<f32>,
    max_height: Option<f32>,
) -> TextLayout {
    let styled_all = parse_styled_chars(raw_text, style);

    let primary_id = fonts
        .resolve(&style.font_family, style.weight, style.italic, false)
        .unwrap_or(0);
    let cjk_family_name = style.cjk_family.as_deref().unwrap_or_else(|| {
        let fl = style.font_family.to_ascii_lowercase();
        if fl.contains("serif")
            || fl.contains("didot")
            || fl.contains("editorial")
            || fl.contains("song")
        {
            "cjk-serif"
        } else {
            "cjk-sans"
        }
    });
    let cjk_id = fonts.resolve(cjk_family_name, style.weight, style.italic, true);

    let (asc, desc, _gap) = fonts.font_metrics(primary_id, style.font_size);
    let ascender = if asc > 1.0 {
        asc
    } else {
        style.font_size * 0.82
    };
    let descender = if desc < -0.5 {
        -desc
    } else {
        style.font_size * 0.18
    };
    let line_step = (style.font_size * style.line_height).max(ascender + descender);

    // Compute effective line limit from `max_lines` and `max_height`
    let mut line_limit = style.max_lines;
    if style.arc_radius.is_none()
        && let Some(mh) = max_height
        && mh > 0.0
    {
        let fit = ((mh + (line_step - (ascender + descender)).max(0.0)) / line_step)
            .floor()
            .max(1.0) as usize;
        line_limit = Some(line_limit.map_or(fit, |l| l.min(fit)));
    }

    // Wrap each hard paragraph (`\n`) into visual lines
    let mut all_lines: Vec<Vec<StyledChar>> = Vec::new();
    let max_w = if style.arc_radius.is_some() {
        None
    } else {
        max_width.filter(|&w| w > 1.0)
    };

    for para in split_styled_paragraphs(&styled_all) {
        if para.is_empty() {
            all_lines.push(Vec::new());
            continue;
        }
        if let Some(limit_w) = max_w {
            let tokens = tokenize_cjk_latin_styled(para);
            let mut cur_line: Vec<StyledChar> = Vec::new();

            for tok in tokens {
                let is_ws = tok.iter().all(|c| c.ch.is_whitespace());
                if is_ws && cur_line.is_empty() {
                    continue;
                }
                if cur_line.is_empty() {
                    let tok_w = measure_styled(fonts, primary_id, cjk_id, &tok, style);
                    if tok_w > limit_w + 1.0 && tok.len() > 1 {
                        for sc in tok {
                            let mut cand = cur_line.clone();
                            cand.push(sc);
                            let cw = measure_styled(fonts, primary_id, cjk_id, &cand, style);
                            if !cur_line.is_empty() && cw > limit_w + 1.0 {
                                all_lines.push(std::mem::take(&mut cur_line));
                            }
                            cur_line.push(sc);
                        }
                    } else {
                        cur_line.extend_from_slice(&tok);
                    }
                    continue;
                }
                let mut cand = cur_line.clone();
                cand.extend_from_slice(&tok);
                let cand_w = measure_styled(fonts, primary_id, cjk_id, &cand, style);
                if cand_w <= limit_w + 1.0 {
                    cur_line = cand;
                } else if is_ws {
                    trim_trailing_spaces_styled(&mut cur_line);
                    all_lines.push(std::mem::take(&mut cur_line));
                } else {
                    let tok_w = measure_styled(fonts, primary_id, cjk_id, &tok, style);
                    if tok_w > limit_w + 1.0 && tok.len() > 1 {
                        trim_trailing_spaces_styled(&mut cur_line);
                        all_lines.push(std::mem::take(&mut cur_line));
                        for sc in tok {
                            let mut c2 = cur_line.clone();
                            c2.push(sc);
                            let cw = measure_styled(fonts, primary_id, cjk_id, &c2, style);
                            if !cur_line.is_empty() && cw > limit_w + 1.0 {
                                all_lines.push(std::mem::take(&mut cur_line));
                            }
                            cur_line.push(sc);
                        }
                    } else {
                        trim_trailing_spaces_styled(&mut cur_line);
                        all_lines.push(std::mem::take(&mut cur_line));
                        cur_line.extend_from_slice(&tok);
                    }
                }
            }
            if !cur_line.is_empty() {
                trim_trailing_spaces_styled(&mut cur_line);
                all_lines.push(cur_line);
            }
        } else {
            all_lines.push(para.to_vec());
        }
    }

    // Handle max_lines truncation & ellipsis
    let mut truncated = false;
    let mut overflow_chars = 0usize;
    if let Some(lim) = line_limit
        && all_lines.len() > lim
    {
        truncated = true;
        for dropped in &all_lines[lim..] {
            overflow_chars += dropped.len();
        }
        all_lines.truncate(lim);
        if style.ellipsis
            && let Some(last) = all_lines.last_mut()
        {
            let ell = [StyledChar {
                ch: '…',
                color: None,
                weight: None,
                size_scale: 1.0,
            }];
            let ell_w = measure_styled(fonts, primary_id, cjk_id, &ell, style);
            if let Some(limit_w) = max_w {
                while !last.is_empty()
                    && measure_styled(fonts, primary_id, cjk_id, last, style) + ell_w > limit_w
                {
                    last.pop();
                    overflow_chars += 1;
                }
            }
            last.push(ell[0]);
        }
    }

    // Position glyphs on each line with kerning + per-span weight/scale resolution
    let leading_top = ((line_step - (ascender + descender)) * 0.5).max(0.0);
    let mut positioned_lines: Vec<TextLine> = Vec::with_capacity(all_lines.len());
    let mut max_line_w = 0.0f32;

    for (line_idx, chars) in all_lines.iter().enumerate() {
        let baseline_y = (line_idx as f32) * line_step + leading_top + ascender;
        let mut glyphs = Vec::with_capacity(chars.len());
        let mut pen_x = 0.0f32;
        let mut prev: Option<(usize, GlyphId, f32)> = None;

        for (ci, sc) in chars.iter().enumerate() {
            let eff_w = sc.weight.unwrap_or(style.weight);
            let eff_fs = style.font_size * sc.size_scale;
            let (p_id, c_id) = if sc.weight.is_some() {
                (
                    fonts
                        .resolve(&style.font_family, eff_w, style.italic, false)
                        .unwrap_or(primary_id),
                    fonts.resolve(cjk_family_name, eff_w, style.italic, true).or(cjk_id),
                )
            } else {
                (primary_id, cjk_id)
            };

            if let Some((fid, gid)) = fonts.resolve_char_face(p_id, c_id, sc.ch) {
                if let Some((pfid, pgid, pfs)) = prev
                    && pfid == fid
                    && (pfs - eff_fs).abs() < 0.1
                {
                    pen_x += fonts.kerning(fid, pgid, gid, eff_fs);
                }
                let adv = fonts.glyph_advance(fid, gid, eff_fs, eff_w);
                glyphs.push(PositionedGlyph {
                    ch: sc.ch,
                    font_id: fid,
                    glyph_id: gid,
                    x: pen_x,
                    baseline_y,
                    advance: adv,
                    color_override: sc.color,
                    weight_override: sc.weight,
                    size_scale: sc.size_scale,
                });
                pen_x += adv;
                if ci + 1 < chars.len() {
                    pen_x += style.letter_spacing;
                }
                prev = Some((fid, gid, eff_fs));
            } else {
                pen_x += if is_cjk_char(sc.ch) {
                    eff_fs
                } else {
                    eff_fs * 0.5
                };
                if ci + 1 < chars.len() {
                    pen_x += style.letter_spacing;
                }
                prev = None;
            }
        }
        max_line_w = max_line_w.max(pen_x);
        let text: String = chars.iter().map(|sc| sc.ch).collect();
        positioned_lines.push(TextLine {
            text,
            glyphs,
            x: 0.0,
            width: pen_x,
            baseline_y,
        });
    }

    if let Some(radius) = style.arc_radius {
        let diam = (radius.abs() + style.font_size * 1.2) * 2.0;
        return TextLayout {
            lines: positioned_lines,
            width: diam,
            height: diam,
            line_step,
            ascender,
            truncated,
            overflow_chars,
        };
    }

    let total_w = max_w.unwrap_or(max_line_w).max(max_line_w);
    let total_h = if positioned_lines.is_empty() {
        0.0
    } else {
        (positioned_lines.len() as f32) * line_step
    };

    // Apply horizontal alignment shifts
    for line in &mut positioned_lines {
        let shift = match style.align {
            TextAlign::Left => 0.0,
            TextAlign::Center => ((total_w - line.width) * 0.5).max(0.0),
            TextAlign::Right => (total_w - line.width).max(0.0),
        };
        line.x = shift;
        if shift > 0.0 {
            for g in &mut line.glyphs {
                g.x += shift;
            }
        }
    }

    TextLayout {
        lines: positioned_lines,
        width: max_line_w,
        height: total_h,
        line_step,
        ascender,
        truncated,
        overflow_chars,
    }
}

/// Renders a laid-out `TextLayout` inside `rect = [x, y, w, h]` onto `canvas` with shadows,
/// stroked outlines, rich span color/weight overrides, circular arc curvature, and gradient fills.
pub fn render_text_layout(
    canvas: &mut Canvas,
    fonts: &FontRegistry,
    layout: &TextLayout,
    style: &TextStyle,
    rect: [f32; 4],
) {
    let [origin_x, origin_y, box_w, box_h] = rect;
    if layout.lines.is_empty() || style.opacity <= 1e-4 {
        return;
    }

    if let Some(radius) = style.arc_radius
        && radius.abs() > 4.0
    {
        render_curved_arc_text(canvas, fonts, layout, style, rect, radius.abs());
        return;
    }

    let paint_w = box_w.max(layout.width).max(1.0);
    let paint_h = box_h.max(layout.height).max(1.0);

    // 1. Render text shadows
    if !style.shadows.is_empty() {
        render_text_shadows(canvas, fonts, layout, style, origin_x, origin_y);
    }

    // 2. Render optional stroked outline behind the fill
    if let Some((stroke_paint, stroke_w)) = &style.stroke
        && *stroke_w > 0.05
    {
        let sampler = PaintSampler::new(
            stroke_paint,
            origin_x,
            origin_y,
            paint_w,
            paint_h,
            style.opacity,
        );
        for line in &layout.lines {
            for g in &line.glyphs {
                if g.ch.is_whitespace() {
                    continue;
                }
                let eff_fs = style.font_size * g.size_scale;
                let eff_w = g.weight_override.unwrap_or(style.weight);
                if let Some(rg) =
                    fonts.rasterize_glyph(g.font_id, g.glyph_id, eff_fs, eff_w, *stroke_w)
                {
                    blit_glyph(
                        canvas,
                        &rg.mask,
                        (origin_x + g.x).round() as i32 + rg.offset_x,
                        (origin_y + g.baseline_y).round() as i32 + rg.offset_y,
                        &sampler,
                    );
                }
            }
        }
    }

    // 3. Render main glyph fill (supports solid, gradient, AND per-glyph rich color overrides!)
    let base_sampler = PaintSampler::new(
        &style.fill,
        origin_x,
        origin_y,
        paint_w,
        paint_h,
        style.opacity,
    );
    for line in &layout.lines {
        for g in &line.glyphs {
            if g.ch.is_whitespace() {
                continue;
            }
            let eff_fs = style.font_size * g.size_scale;
            let eff_w = g.weight_override.unwrap_or(style.weight);
            if let Some(rg) = fonts.rasterize_glyph(g.font_id, g.glyph_id, eff_fs, eff_w, 0.0) {
                let gx = (origin_x + g.x).round() as i32 + rg.offset_x;
                let gy = (origin_y + g.baseline_y).round() as i32 + rg.offset_y;
                if let Some(col) = g.color_override {
                    let solid = Paint::Solid(col);
                    let ov_sampler =
                        PaintSampler::new(&solid, origin_x, origin_y, paint_w, paint_h, style.opacity);
                    blit_glyph(canvas, &rg.mask, gx, gy, &ov_sampler);
                } else {
                    blit_glyph(canvas, &rg.mask, gx, gy, &base_sampler);
                }
            }
        }
    }
}

/// Renders true vector-rotated circular/arc typography centered inside `rect`.
fn render_curved_arc_text(
    canvas: &mut Canvas,
    fonts: &FontRegistry,
    layout: &TextLayout,
    style: &TextStyle,
    rect: [f32; 4],
    radius: f32,
) {
    let [origin_x, origin_y, box_w, box_h] = rect;
    let cx = origin_x + box_w * 0.5;
    let cy = origin_y + box_h * 0.5;
    let center_rad = style.arc_angle_deg.to_radians();
    let base_sampler = PaintSampler::new(
        &style.fill,
        origin_x,
        origin_y,
        box_w.max(1.0),
        box_h.max(1.0),
        style.opacity,
    );

    let Some(line) = layout.lines.first() else {
        return;
    };
    let total_w = line.width.max(1.0);
    // Offset radius slightly so optical cap-center rides cleanly on `radius`
    let eff_r = if style.arc_inside {
        radius + style.font_size * 0.32
    } else {
        (radius - style.font_size * 0.28).max(8.0)
    };
    let total_theta = total_w / eff_r;

    for g in &line.glyphs {
        if g.ch.is_whitespace() {
            continue;
        }
        let eff_fs = style.font_size * g.size_scale;
        let eff_w = g.weight_override.unwrap_or(style.weight);
        let mid_s = g.x + g.advance * 0.5;

        let (theta, rot_rad) = if style.arc_inside {
            // Readable left-to-right along bottom inner arc!
            let t = center_rad + total_theta * 0.5 - mid_s / eff_r;
            (t, t - std::f32::consts::FRAC_PI_2)
        } else {
            // Readable clockwise along top outer arc!
            let t = center_rad - total_theta * 0.5 + mid_s / eff_r;
            (t, t + std::f32::consts::FRAC_PI_2)
        };

        let px = cx + eff_r * theta.cos();
        let py = cy + eff_r * theta.sin();

        if let Some((stroke_paint, stroke_w)) = &style.stroke
            && *stroke_w > 0.05
            && let Some(rg) = fonts.rasterize_glyph_rotated(
                g.font_id,
                g.glyph_id,
                eff_fs,
                eff_w,
                *stroke_w,
                rot_rad,
                g.advance,
            )
        {
            let ss = PaintSampler::new(
                stroke_paint,
                origin_x,
                origin_y,
                box_w.max(1.0),
                box_h.max(1.0),
                style.opacity,
            );
            blit_glyph(
                canvas,
                &rg.mask,
                px.round() as i32 + rg.offset_x,
                py.round() as i32 + rg.offset_y,
                &ss,
            );
        }

        if let Some(rg) = fonts.rasterize_glyph_rotated(
            g.font_id,
            g.glyph_id,
            eff_fs,
            eff_w,
            0.0,
            rot_rad,
            g.advance,
        ) {
            let gx = px.round() as i32 + rg.offset_x;
            let gy = py.round() as i32 + rg.offset_y;
            if let Some(col) = g.color_override {
                let solid = Paint::Solid(col);
                let ov = PaintSampler::new(
                    &solid,
                    origin_x,
                    origin_y,
                    box_w.max(1.0),
                    box_h.max(1.0),
                    style.opacity,
                );
                blit_glyph(canvas, &rg.mask, gx, gy, &ov);
            } else {
                blit_glyph(canvas, &rg.mask, gx, gy, &base_sampler);
            }
        }
    }
}

fn render_text_shadows(
    canvas: &mut Canvas,
    fonts: &FontRegistry,
    layout: &TextLayout,
    style: &TextStyle,
    origin_x: f32,
    origin_y: f32,
) {
    let mut min_x = i32::MAX;
    let mut min_y = i32::MAX;
    let mut max_x = i32::MIN;
    let mut max_y = i32::MIN;
    let mut glyphs_drawn = Vec::new();

    for line in &layout.lines {
        for g in &line.glyphs {
            if g.ch.is_whitespace() {
                continue;
            }
            let eff_fs = style.font_size * g.size_scale;
            let eff_w = g.weight_override.unwrap_or(style.weight);
            if let Some(rg) = fonts.rasterize_glyph(g.font_id, g.glyph_id, eff_fs, eff_w, 0.0) {
                let gx = (origin_x + g.x).round() as i32 + rg.offset_x;
                let gy = (origin_y + g.baseline_y).round() as i32 + rg.offset_y;
                min_x = min_x.min(gx);
                min_y = min_y.min(gy);
                max_x = max_x.max(gx + rg.mask.width as i32);
                max_y = max_y.max(gy + rg.mask.height as i32);
                glyphs_drawn.push((gx, gy, rg));
            }
        }
    }
    if glyphs_drawn.is_empty() || max_x <= min_x || max_y <= min_y {
        return;
    }

    for sh in &style.shadows {
        if sh.color.a <= 1e-4 {
            continue;
        }
        let sigma = (sh.blur * 0.5).max(0.0);
        let pad = (sigma * 3.0).ceil() as i32 + 2;
        let bw = (max_x - min_x + pad * 2) as usize;
        let bh = (max_y - min_y + pad * 2) as usize;
        let mut alpha = vec![0u8; bw * bh];

        for (gx, gy, rg) in &glyphs_drawn {
            let bx = (*gx - min_x + pad) as usize;
            let by = (*gy - min_y + pad) as usize;
            let mw = rg.mask.width as usize;
            for ly in 0..rg.mask.height as usize {
                let d_row = (by + ly) * bw + bx;
                let s_row = ly * mw;
                for lx in 0..mw {
                    alpha[d_row + lx] = alpha[d_row + lx].max(rg.mask.data[s_row + lx]);
                }
            }
        }
        if sigma > 0.1 {
            gaussian_blur_alpha(&mut alpha, bw, bh, sigma, EdgeMode::Zero);
        }

        let ox = min_x - pad + sh.offset_x.round() as i32;
        let oy = min_y - pad + sh.offset_y.round() as i32;
        let col: PremulRgba8 = sh.color.mul_alpha(style.opacity).to_premul_rgba8();

        for y in 0..bh {
            let gy = oy + y as i32;
            if gy < 0 || gy >= canvas.height as i32 {
                continue;
            }
            let row_off = y * bw;
            for x in 0..bw {
                let a = alpha[row_off + x];
                if a == 0 {
                    continue;
                }
                let gx = ox + x as i32;
                if gx < 0 || gx >= canvas.width as i32 {
                    continue;
                }
                canvas.blend_pixel_over(gx as u32, gy as u32, col, a);
            }
        }
    }
}

fn blit_glyph(
    canvas: &mut Canvas,
    mask: &crate::vector::AlphaMask,
    dst_x: i32,
    dst_y: i32,
    sampler: &PaintSampler<'_>,
) {
    let mw = mask.width as usize;
    let cw = canvas.width as i32;
    let ch = canvas.height as i32;
    for ly in 0..mask.height as usize {
        let gy = dst_y + ly as i32;
        if gy < 0 || gy >= ch {
            continue;
        }
        let m_row = ly * mw;
        for lx in 0..mw {
            let cov = mask.data[m_row + lx];
            if cov == 0 {
                continue;
            }
            let gx = dst_x + lx as i32;
            if gx < 0 || gx >= cw {
                continue;
            }
            let p = sampler.sample(gx as u32, gy as u32);
            canvas.blend_pixel_over(gx as u32, gy as u32, p, cov);
        }
    }
}

fn split_styled_paragraphs(chars: &[StyledChar]) -> Vec<&[StyledChar]> {
    let mut out = Vec::new();
    let mut start = 0usize;
    for (i, sc) in chars.iter().enumerate() {
        if sc.ch == '\n' {
            out.push(&chars[start..i]);
            start = i + 1;
        }
    }
    out.push(&chars[start..]);
    out
}

/// Tokenizes styled text for CJK + Latin line wrapping with Kinsoku punctuation binding.
fn tokenize_cjk_latin_styled(chars: &[StyledChar]) -> Vec<Vec<StyledChar>> {
    let mut tokens: Vec<Vec<StyledChar>> = Vec::new();
    let mut i = 0usize;

    while i < chars.len() {
        let ch = chars[i].ch;
        if ch.is_whitespace() {
            let mut ws = Vec::new();
            while i < chars.len() && chars[i].ch.is_whitespace() {
                ws.push(chars[i]);
                i += 1;
            }
            tokens.push(ws);
        } else if is_cjk_char(ch) {
            let mut tok = vec![chars[i]];
            i += 1;
            while i < chars.len() && is_kinsoku_no_start(chars[i].ch) {
                tok.push(chars[i]);
                i += 1;
            }
            if is_kinsoku_no_end(ch) && i < chars.len() && !chars[i].ch.is_whitespace() {
                tok.push(chars[i]);
                i += 1;
            }
            tokens.push(tok);
        } else {
            let mut word = Vec::new();
            while i < chars.len() && !chars[i].ch.is_whitespace() && !is_cjk_char(chars[i].ch) {
                word.push(chars[i]);
                let broke = chars[i].ch == '-' || chars[i].ch == '/';
                i += 1;
                if broke {
                    break;
                }
            }
            while i < chars.len() && is_kinsoku_no_start(chars[i].ch) {
                word.push(chars[i]);
                i += 1;
            }
            tokens.push(word);
        }
    }
    tokens
}

fn is_kinsoku_no_start(ch: char) -> bool {
    matches!(
        ch,
        '，' | '。' | '、' | '！' | '？' | '：' | '；' | '）' | '》' | '」' | '』' | '】' | '·'
            | ',' | '.' | '!' | '?' | ':' | ';' | ')' | ']'
    )
}

fn is_kinsoku_no_end(ch: char) -> bool {
    matches!(ch, '（' | '《' | '「' | '『' | '【' | '(' | '[')
}

fn trim_trailing_spaces_styled(line: &mut Vec<StyledChar>) {
    while line.last().is_some_and(|c| c.ch.is_whitespace()) {
        line.pop();
    }
}

fn measure_styled(
    fonts: &FontRegistry,
    primary_id: usize,
    cjk_id: Option<usize>,
    chars: &[StyledChar],
    style: &TextStyle,
) -> f32 {
    let mut w = 0.0f32;
    let mut prev: Option<(usize, GlyphId, f32)> = None;
    for (i, sc) in chars.iter().enumerate() {
        let eff_w = sc.weight.unwrap_or(style.weight);
        let eff_fs = style.font_size * sc.size_scale;
        if let Some((fid, gid)) = fonts.resolve_char_face(primary_id, cjk_id, sc.ch) {
            if let Some((pfid, pgid, pfs)) = prev
                && pfid == fid
                && (pfs - eff_fs).abs() < 0.1
            {
                w += fonts.kerning(fid, pgid, gid, eff_fs);
            }
            w += fonts.glyph_advance(fid, gid, eff_fs, eff_w);
            if i + 1 < chars.len() {
                w += style.letter_spacing;
            }
            prev = Some((fid, gid, eff_fs));
        } else {
            w += if is_cjk_char(sc.ch) {
                eff_fs
            } else {
                eff_fs * 0.5
            };
            if i + 1 < chars.len() {
                w += style.letter_spacing;
            }
            prev = None;
        }
    }
    w
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paint::GradientStop;

    #[test]
    fn test_cjk_latin_wrapping_and_gradient_text() {
        let fonts = FontRegistry::new_system();
        let style = TextStyle {
            font_family: "sans".into(),
            font_size: 36.0,
            weight: 700,
            max_lines: Some(2),
            fill: Paint::LinearGradient {
                angle_deg: 90.0,
                stops: vec![
                    GradientStop {
                        offset: 0.0,
                        color: Color::parse("#38BDF8").unwrap(),
                    },
                    GradientStop {
                        offset: 1.0,
                        color: Color::parse("#A855F7").unwrap(),
                    },
                ],
            },
            ..Default::default()
        };
        let layout = layout_text(
            &fonts,
            "Vernis 2.0 下一代无头海报设计合成引擎，全面取代笨重的工作流！",
            &style,
            Some(360.0),
            None,
        );
        assert_eq!(layout.lines.len(), 2);
        assert!(layout.truncated);

        let mut canvas = Canvas::filled(420, 140, Color::parse("#0B1020").unwrap());
        render_text_layout(&mut canvas, &fonts, &layout, &style, [20.0, 20.0, 360.0, 100.0]);
        let bright_pixels = canvas
            .data
            .chunks_exact(4)
            .filter(|px| px[0] > 80 || px[2] > 180)
            .count();
        assert!(bright_pixels > 400);
    }

    #[test]
    fn test_rich_inline_spans_and_curved_arc_text() {
        let fonts = FontRegistry::new_system();
        let rich_style = TextStyle {
            font_family: "sans".into(),
            font_size: 32.0,
            weight: 400,
            rich: true,
            ..Default::default()
        };
        let layout = layout_text(
            &fonts,
            "Hello [#38BDF8 bold 1.2x Vernis] and **Studio**!",
            &rich_style,
            Some(600.0),
            None,
        );
        let colored = layout.lines[0]
            .glyphs
            .iter()
            .filter(|g| g.color_override.is_some())
            .count();
        let bolded = layout.lines[0]
            .glyphs
            .iter()
            .filter(|g| g.weight_override == Some(700))
            .count();
        assert_eq!(colored, 6); // "Vernis"
        assert_eq!(bolded, 12); // "Vernis" + "Studio"

        // Curved arc text (top outer arc)
        let arc_style = TextStyle {
            font_family: "sans".into(),
            font_size: 16.0,
            weight: 700,
            letter_spacing: 2.0,
            arc_radius: Some(72.0),
            arc_angle_deg: -90.0,
            arc_inside: false,
            ..Default::default()
        };
        let arc_layout = layout_text(&fonts, "SIDE A · 33 RPM", &arc_style, None, None);
        let mut c = Canvas::filled(200, 200, Color::BLACK);
        render_text_layout(&mut c, &fonts, &arc_layout, &arc_style, [0.0, 0.0, 200.0, 200.0]);
        let lit = c.data.chunks_exact(4).filter(|px| px[0] > 80).count();
        assert!(lit > 150, "Curved arc text should render crisp glyphs, got {lit} px");
    }
}
