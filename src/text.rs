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
        }
    }
}

#[derive(Debug, Clone)]
pub struct PositionedGlyph {
    pub ch: char,
    pub font_id: usize,
    pub glyph_id: GlyphId,
    pub x: f32,
    pub baseline_y: f32,
    pub advance: f32,
}

#[derive(Debug, Clone)]
pub struct TextLine {
    pub glyphs: Vec<PositionedGlyph>,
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

/// Shapes and wraps mixed CJK + Latin text with kerning, kinsoku line-breaking, and ellipsis truncation.
pub fn layout_text(
    fonts: &FontRegistry,
    raw_text: &str,
    style: &TextStyle,
    max_width: Option<f32>,
    max_height: Option<f32>,
) -> TextLayout {
    let text = if style.uppercase {
        raw_text.to_uppercase()
    } else {
        raw_text.to_string()
    };

    let primary_id = fonts
        .resolve(&style.font_family, style.weight, style.italic, false)
        .unwrap_or(0);
    let cjk_family_name = style.cjk_family.as_deref().unwrap_or_else(|| {
        let fl = style.font_family.to_ascii_lowercase();
        if fl.contains("serif") || fl.contains("didot") || fl.contains("editorial") || fl.contains("song")
        {
            "cjk-serif"
        } else {
            "cjk-sans"
        }
    });
    let cjk_id = fonts.resolve(cjk_family_name, style.weight, style.italic, true);

    let (asc, desc, _gap) = fonts.font_metrics(primary_id, style.font_size);
    let ascender = if asc > 1.0 { asc } else { style.font_size * 0.82 };
    let descender = if desc < -0.5 { -desc } else { style.font_size * 0.18 };
    let line_step = (style.font_size * style.line_height).max(ascender + descender);

    // Compute effective line limit from `max_lines` and `max_height`
    let mut line_limit = style.max_lines;
    if let Some(mh) = max_height
        && mh > 0.0
    {
        let fit = ((mh + (line_step - (ascender + descender)).max(0.0)) / line_step)
            .floor()
            .max(1.0) as usize;
        line_limit = Some(line_limit.map_or(fit, |l| l.min(fit)));
    }

    // Wrap each hard paragraph (`\n`) into visual lines
    let mut all_lines: Vec<Vec<char>> = Vec::new();
    let max_w = max_width.filter(|&w| w > 1.0);

    for para in text.split('\n') {
        if para.is_empty() {
            all_lines.push(Vec::new());
            continue;
        }
        if let Some(limit_w) = max_w {
            let tokens = tokenize_cjk_latin(para);
            let mut cur_line: Vec<char> = Vec::new();

            for tok in tokens {
                let is_ws = tok.iter().all(|c| c.is_whitespace());
                if is_ws && cur_line.is_empty() {
                    continue;
                }
                if cur_line.is_empty() {
                    let tok_w = measure_chars(fonts, primary_id, cjk_id, &tok, style);
                    if tok_w > limit_w + 1.0 && tok.len() > 1 {
                        // Emergency char-by-char wrap for very long unbroken Latin words/URLs
                        for ch in tok {
                            let mut cand = cur_line.clone();
                            cand.push(ch);
                            let cw = measure_chars(fonts, primary_id, cjk_id, &cand, style);
                            if !cur_line.is_empty() && cw > limit_w + 1.0 {
                                all_lines.push(std::mem::take(&mut cur_line));
                            }
                            cur_line.push(ch);
                        }
                    } else {
                        cur_line.extend_from_slice(&tok);
                    }
                    continue;
                }
                let mut cand = cur_line.clone();
                cand.extend_from_slice(&tok);
                let cand_w = measure_chars(fonts, primary_id, cjk_id, &cand, style);
                if cand_w <= limit_w + 1.0 {
                    cur_line = cand;
                } else if is_ws {
                    trim_trailing_spaces(&mut cur_line);
                    all_lines.push(std::mem::take(&mut cur_line));
                } else {
                    let tok_w = measure_chars(fonts, primary_id, cjk_id, &tok, style);
                    if tok_w > limit_w + 1.0 && tok.len() > 1 {
                        trim_trailing_spaces(&mut cur_line);
                        all_lines.push(std::mem::take(&mut cur_line));
                        for ch in tok {
                            let mut c2 = cur_line.clone();
                            c2.push(ch);
                            let cw = measure_chars(fonts, primary_id, cjk_id, &c2, style);
                            if !cur_line.is_empty() && cw > limit_w + 1.0 {
                                all_lines.push(std::mem::take(&mut cur_line));
                            }
                            cur_line.push(ch);
                        }
                    } else {
                        trim_trailing_spaces(&mut cur_line);
                        all_lines.push(std::mem::take(&mut cur_line));
                        cur_line.extend_from_slice(&tok);
                    }
                }
            }
            if !cur_line.is_empty() {
                trim_trailing_spaces(&mut cur_line);
                all_lines.push(cur_line);
            }
        } else {
            all_lines.push(para.chars().collect());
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
            let ell = ['…'];
            let ell_w = measure_chars(fonts, primary_id, cjk_id, &ell, style);
            if let Some(limit_w) = max_w {
                while !last.is_empty()
                    && measure_chars(fonts, primary_id, cjk_id, last, style) + ell_w > limit_w
                {
                    last.pop();
                    overflow_chars += 1;
                }
            }
            last.push('…');
        }
    }

    // Position glyphs on each line with kerning + optical vertical centering within line_step
    let leading_top = ((line_step - (ascender + descender)) * 0.5).max(0.0);
    let mut positioned_lines: Vec<TextLine> = Vec::with_capacity(all_lines.len());
    let mut max_line_w = 0.0f32;

    for (line_idx, chars) in all_lines.iter().enumerate() {
        let baseline_y = (line_idx as f32) * line_step + leading_top + ascender;
        let mut glyphs = Vec::with_capacity(chars.len());
        let mut pen_x = 0.0f32;
        let mut prev: Option<(usize, GlyphId)> = None;

        for (ci, &ch) in chars.iter().enumerate() {
            if let Some((fid, gid)) = fonts.resolve_char_face(primary_id, cjk_id, ch) {
                if let Some((pfid, pgid)) = prev
                    && pfid == fid
                {
                    pen_x += fonts.kerning(fid, pgid, gid, style.font_size);
                }
                let adv = fonts.glyph_advance(fid, gid, style.font_size, style.weight);
                glyphs.push(PositionedGlyph {
                    ch,
                    font_id: fid,
                    glyph_id: gid,
                    x: pen_x,
                    baseline_y,
                    advance: adv,
                });
                pen_x += adv;
                if ci + 1 < chars.len() {
                    pen_x += style.letter_spacing;
                }
                prev = Some((fid, gid));
            } else {
                pen_x += style.font_size * 0.5;
                prev = None;
            }
        }
        max_line_w = max_line_w.max(pen_x);
        positioned_lines.push(TextLine {
            glyphs,
            width: pen_x,
            baseline_y,
        });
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
/// stroked outlines, and solid or gradient fills.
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

    let paint_w = box_w.max(layout.width).max(1.0);
    let paint_h = box_h.max(layout.height).max(1.0);

    // 1. Render text shadows (composited into tight alpha buffer -> Gaussian blurred -> tinted!)
    if !style.shadows.is_empty() {
        render_text_shadows(canvas, fonts, layout, style, origin_x, origin_y);
    }

    // 2. Render optional stroked outline behind the fill for ultra-crisp poster headlines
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
                if let Some(rg) = fonts.rasterize_glyph(
                    g.font_id,
                    g.glyph_id,
                    style.font_size,
                    style.weight,
                    *stroke_w,
                ) {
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

    // 3. Render main glyph fill (solid or gradient!)
    let sampler = PaintSampler::new(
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
            if let Some(rg) =
                fonts.rasterize_glyph(g.font_id, g.glyph_id, style.font_size, style.weight, 0.0)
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

fn render_text_shadows(
    canvas: &mut Canvas,
    fonts: &FontRegistry,
    layout: &TextLayout,
    style: &TextStyle,
    origin_x: f32,
    origin_y: f32,
) {
    // Compute combined tight glyph bounding box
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
            if let Some(rg) =
                fonts.rasterize_glyph(g.font_id, g.glyph_id, style.font_size, style.weight, 0.0)
            {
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

/// Tokenizes text for CJK + Latin line wrapping with Kinsoku punctuation binding.
fn tokenize_cjk_latin(s: &str) -> Vec<Vec<char>> {
    let chars: Vec<char> = s.chars().collect();
    let mut tokens: Vec<Vec<char>> = Vec::new();
    let mut i = 0usize;

    while i < chars.len() {
        let ch = chars[i];
        if ch.is_whitespace() {
            let mut ws = Vec::new();
            while i < chars.len() && chars[i].is_whitespace() {
                ws.push(chars[i]);
                i += 1;
            }
            tokens.push(ws);
        } else if is_cjk_char(ch) {
            let mut tok = vec![ch];
            i += 1;
            // Bind following kinsoku line-start-forbidden punctuation to this CJK character
            while i < chars.len() && is_kinsoku_no_start(chars[i]) {
                tok.push(chars[i]);
                i += 1;
            }
            // If this char is an opening bracket (no-line-end), bind the next character too
            if is_kinsoku_no_end(ch) && i < chars.len() && !chars[i].is_whitespace() {
                tok.push(chars[i]);
                i += 1;
            }
            tokens.push(tok);
        } else {
            let mut word = Vec::new();
            while i < chars.len() && !chars[i].is_whitespace() && !is_cjk_char(chars[i]) {
                word.push(chars[i]);
                let broke = chars[i] == '-' || chars[i] == '/';
                i += 1;
                if broke {
                    break;
                }
            }
            while i < chars.len() && is_kinsoku_no_start(chars[i]) {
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

fn trim_trailing_spaces(line: &mut Vec<char>) {
    while line.last().is_some_and(|c| c.is_whitespace()) {
        line.pop();
    }
}

fn measure_chars(
    fonts: &FontRegistry,
    primary_id: usize,
    cjk_id: Option<usize>,
    chars: &[char],
    style: &TextStyle,
) -> f32 {
    let mut w = 0.0f32;
    let mut prev: Option<(usize, GlyphId)> = None;
    for (i, &ch) in chars.iter().enumerate() {
        if let Some((fid, gid)) = fonts.resolve_char_face(primary_id, cjk_id, ch) {
            if let Some((pfid, pgid)) = prev
                && pfid == fid
            {
                w += fonts.kerning(fid, pgid, gid, style.font_size);
            }
            w += fonts.glyph_advance(fid, gid, style.font_size, style.weight);
            if i + 1 < chars.len() {
                w += style.letter_spacing;
            }
            prev = Some((fid, gid));
        } else {
            w += style.font_size * 0.5;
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
        // Verify colored pixels were rendered
        let bright_pixels = canvas
            .data
            .chunks_exact(4)
            .filter(|px| px[0] > 80 || px[2] > 180)
            .count();
        assert!(bright_pixels > 400);
    }
}
