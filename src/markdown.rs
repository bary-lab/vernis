//! Native first-class `markdown` card layer supporting headings (`#`, `##`, `###`),
//! `**bold**`, `*italic*`, `` `inline code` `` rounded pill spans, and `- bullet` lists
//! across PNG, WebP, SVG, PDF 1.7, APNG, and GIF.

use std::fmt::Write;

use crate::canvas::Canvas;
use crate::color::Color;
use crate::font::{is_cjk_char, FontRegistry};
use crate::paint::Paint;
use crate::text::{layout_text, render_text_layout, TextAlign, TextStyle};
use crate::transform::Transform2D;
use crate::vector::{FillRule, LineCap, LineJoin, Path as VPath, StrokeStyle};

#[derive(Debug, Clone)]
pub struct MarkdownStyle {
    pub font_family: String,
    pub code_family: String,
    pub font_size: f32,
    pub weight: u16,
    pub line_height: f32,
    pub item_gap: f32,
    pub text_color: Color,
    pub heading_color: Color,
    pub bold_color: Color,
    pub accent_color: Color,
    pub code_bg: Color,
    pub code_color: Color,
    pub code_border: Color,
    pub opacity: f32,
}

impl Default for MarkdownStyle {
    fn default() -> Self {
        Self {
            font_family: "sans".into(),
            code_family: "mono".into(),
            font_size: 16.0,
            weight: 400,
            line_height: 1.48,
            item_gap: 10.0,
            text_color: Color::from_rgb8(203, 213, 225),
            heading_color: Color::WHITE,
            bold_color: Color::WHITE,
            accent_color: Color::from_rgb8(56, 189, 248),
            code_bg: Color::from_rgba8(56, 189, 248, 42),
            code_color: Color::from_rgb8(186, 230, 253),
            code_border: Color::from_rgba8(125, 211, 252, 92),
            opacity: 1.0,
        }
    }
}

impl MarkdownStyle {
    pub fn scaled(&self, s: f32) -> Self {
        let mut out = self.clone();
        out.font_size *= s;
        out.item_gap *= s;
        out
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InlineKind {
    Normal,
    Bold,
    Italic,
    Code,
}

#[derive(Debug, Clone)]
struct InlineSpan {
    kind: InlineKind,
    text: String,
}

#[derive(Debug, Clone)]
pub struct MdBullet {
    pub cx: f32,
    pub cy: f32,
    pub r: f32,
    pub color: Color,
}

#[derive(Debug, Clone)]
pub struct MdCodePill {
    pub rect: [f32; 4],
    pub radius: f32,
    pub fill: Color,
    pub stroke: Color,
}

#[derive(Debug, Clone)]
pub struct MdRun {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub text: String,
    pub style: TextStyle,
    pub color: Color,
}

#[derive(Debug, Clone)]
pub struct MarkdownLayout {
    pub width: f32,
    pub height: f32,
    pub bullets: Vec<MdBullet>,
    pub pills: Vec<MdCodePill>,
    pub runs: Vec<MdRun>,
}

/// Parses inline Markdown spans (`**bold**`, `*italic*`, `` `code` ``) cleanly without panicking on unclosed delimiters.
fn parse_inline_spans(raw: &str) -> Vec<InlineSpan> {
    let mut out = Vec::new();
    let chars: Vec<char> = raw.chars().collect();
    let n = chars.len();
    let mut i = 0usize;
    let mut plain = String::new();

    let flush_plain = |plain: &mut String, out: &mut Vec<InlineSpan>| {
        if !plain.is_empty() {
            out.push(InlineSpan {
                kind: InlineKind::Normal,
                text: std::mem::take(plain),
            });
        }
    };

    while i < n {
        // Inline code: `...`
        if chars[i] == '`' {
            if let Some(end) = (i + 1..n).find(|&j| chars[j] == '`') {
                flush_plain(&mut plain, &mut out);
                let code: String = chars[i + 1..end].iter().collect();
                if !code.is_empty() {
                    out.push(InlineSpan {
                        kind: InlineKind::Code,
                        text: code,
                    });
                }
                i = end + 1;
                continue;
            }
        }
        // Bold: **...**
        if chars[i] == '*' && i + 1 < n && chars[i + 1] == '*' {
            if let Some(end) = (i + 2..n.saturating_sub(1)).find(|&j| chars[j] == '*' && chars[j + 1] == '*') {
                flush_plain(&mut plain, &mut out);
                let bold: String = chars[i + 2..end].iter().collect();
                if !bold.is_empty() {
                    out.push(InlineSpan {
                        kind: InlineKind::Bold,
                        text: bold,
                    });
                }
                i = end + 2;
                continue;
            }
        }
        // Italic: *...*
        if chars[i] == '*'
            && let Some(end) = (i + 1..n).find(|&j| chars[j] == '*')
            && end > i + 1
        {
            flush_plain(&mut plain, &mut out);
            let ital: String = chars[i + 1..end].iter().collect();
            if !ital.is_empty() {
                out.push(InlineSpan {
                    kind: InlineKind::Italic,
                    text: ital,
                });
            }
            i = end + 1;
            continue;
        }
        plain.push(chars[i]);
        i += 1;
    }
    flush_plain(&mut plain, &mut out);
    out
}

/// Splits non-code spans into word/CJK atomic wrapping tokens while keeping inline code spans intact.
fn tokenize_for_wrap(spans: &[InlineSpan]) -> Vec<(InlineKind, String)> {
    let mut toks = Vec::new();
    for sp in spans {
        if sp.kind == InlineKind::Code {
            toks.push((InlineKind::Code, sp.text.clone()));
            continue;
        }
        let mut cur = String::new();
        for ch in sp.text.chars() {
            if ch.is_whitespace() {
                if !cur.is_empty() {
                    toks.push((sp.kind, std::mem::take(&mut cur)));
                }
                toks.push((sp.kind, " ".into()));
            } else if is_cjk_char(ch) {
                if !cur.is_empty() {
                    toks.push((sp.kind, std::mem::take(&mut cur)));
                }
                toks.push((sp.kind, ch.to_string()));
            } else {
                cur.push(ch);
            }
        }
        if !cur.is_empty() {
            toks.push((sp.kind, cur));
        }
    }
    toks
}

/// Computes exact positioned layout for a Markdown block inside `max_w` (used by Flexbox, Canvas, and SVG).
pub fn layout_markdown(
    fonts: &FontRegistry,
    content: &str,
    style: &MarkdownStyle,
    max_w: Option<f32>,
) -> MarkdownLayout {
    let wrap_w = max_w.unwrap_or(600.0).max(40.0);
    let mut bullets = Vec::new();
    let mut pills = Vec::new();
    let mut runs = Vec::new();

    let mut cur_y = 0.0f32;
    let mut max_line_w = 0.0f32;
    let mut first_block = true;

    for raw_line in content.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            if !first_block {
                cur_y += style.font_size * 0.40;
            }
            continue;
        }

        let (block_kind, body_text) = if let Some(rest) = trimmed.strip_prefix("### ") {
            ("h3", rest.trim())
        } else if let Some(rest) = trimmed.strip_prefix("## ") {
            ("h2", rest.trim())
        } else if let Some(rest) = trimmed.strip_prefix("# ") {
            ("h1", rest.trim())
        } else if let Some(rest) = trimmed.strip_prefix("- ").or_else(|| trimmed.strip_prefix("* ")) {
            ("li", rest.trim())
        } else {
            ("p", trimmed)
        };

        if !first_block {
            cur_y += match block_kind {
                "h1" | "h2" => style.item_gap * 1.15,
                "h3" => style.item_gap * 0.9,
                "li" => style.item_gap * 0.72,
                _ => style.item_gap,
            };
        }
        first_block = false;

        let (base_fs, base_weight, base_color, indent_x, lh) = match block_kind {
            "h1" => (style.font_size * 1.48, 800u16, style.heading_color, 0.0f32, 1.18f32),
            "h2" => (style.font_size * 1.24, 700u16, style.heading_color, 0.0f32, 1.22f32),
            "h3" => (style.font_size * 1.08, 700u16, style.heading_color, 0.0f32, 1.26f32),
            "li" => (
                style.font_size,
                style.weight,
                style.text_color,
                (style.font_size * 1.15).max(16.0),
                style.line_height,
            ),
            _ => (
                style.font_size,
                style.weight,
                style.text_color,
                0.0f32,
                style.line_height,
            ),
        };

        let line_step = base_fs * lh;
        if block_kind == "li" {
            let dot_r = (base_fs * 0.20).clamp(2.6, 5.0);
            bullets.push(MdBullet {
                cx: dot_r + 2.0,
                cy: cur_y + base_fs * 0.62,
                r: dot_r,
                color: style.accent_color,
            });
        }

        let spans = parse_inline_spans(body_text);
        let tokens = tokenize_for_wrap(&spans);
        let line_limit = (wrap_w - indent_x).max(40.0);

        // Wrap tokens into visual lines
        let mut cursor_x = 0.0f32;
        let mut line_y = cur_y;
        let mut line_has_content = false;

        // Track current line's merged non-code runs so adjacent words in the same style share kerning
        struct PendingItem {
            kind: InlineKind,
            x: f32,
            w: f32,
            h: f32,
            text: String,
            tstyle: TextStyle,
            color: Color,
            pill_pad_x: f32,
            pill_pad_y: f32,
        }
        let mut line_items: Vec<PendingItem> = Vec::new();

        let flush_line = |items: &mut Vec<PendingItem>,
                          line_y: f32,
                          indent_x: f32,
                          pills: &mut Vec<MdCodePill>,
                          runs: &mut Vec<MdRun>,
                          max_line_w: &mut f32| {
            let mut end_x = indent_x;
            for it in items.drain(..) {
                let abs_x = indent_x + it.x;
                if it.kind == InlineKind::Code {
                    let pill_h = it.h + it.pill_pad_y * 2.0;
                    let pill_w = it.w + it.pill_pad_x * 2.0;
                    let pill_y = line_y + (base_fs * 0.10) - it.pill_pad_y * 0.35;
                    pills.push(MdCodePill {
                        rect: [abs_x, pill_y, pill_w, pill_h],
                        radius: (pill_h * 0.28).clamp(4.0, 9.0),
                        fill: style.code_bg,
                        stroke: style.code_border,
                    });
                    runs.push(MdRun {
                        x: abs_x + it.pill_pad_x,
                        y: pill_y + it.pill_pad_y,
                        width: it.w,
                        height: it.h,
                        text: it.text,
                        style: it.tstyle,
                        color: it.color,
                    });
                    end_x = end_x.max(abs_x + pill_w);
                } else {
                    runs.push(MdRun {
                        x: abs_x,
                        y: line_y,
                        width: it.w,
                        height: it.h,
                        text: it.text,
                        style: it.tstyle,
                        color: it.color,
                    });
                    end_x = end_x.max(abs_x + it.w);
                }
            }
            *max_line_w = (*max_line_w).max(end_x);
        };

        for (kind, tok) in tokens {
            // Skip leading whitespace at the beginning of a wrapped line
            if !line_has_content && kind != InlineKind::Code && tok.trim().is_empty() {
                continue;
            }

            let (tstyle, color, pill_px, pill_py) = match kind {
                InlineKind::Code => {
                    let cfs = (base_fs * 0.85).max(11.0);
                    let ts = TextStyle {
                        font_family: style.code_family.clone(),
                        font_size: cfs,
                        weight: 600,
                        line_height: 1.15,
                        fill: Paint::Solid(style.code_color),
                        align: TextAlign::Left,
                        opacity: style.opacity,
                        ..Default::default()
                    };
                    (ts, style.code_color, (cfs * 0.42).clamp(4.0, 8.0), (cfs * 0.14).clamp(1.5, 3.5))
                }
                InlineKind::Bold => {
                    let col = if block_kind.starts_with('h') {
                        style.heading_color
                    } else {
                        style.bold_color
                    };
                    let ts = TextStyle {
                        font_family: style.font_family.clone(),
                        font_size: base_fs,
                        weight: base_weight.max(700),
                        line_height: lh,
                        fill: Paint::Solid(col),
                        align: TextAlign::Left,
                        opacity: style.opacity,
                        ..Default::default()
                    };
                    (ts, col, 0.0, 0.0)
                }
                InlineKind::Italic => {
                    let ts = TextStyle {
                        font_family: style.font_family.clone(),
                        font_size: base_fs,
                        weight: base_weight,
                        italic: true,
                        line_height: lh,
                        fill: Paint::Solid(base_color),
                        align: TextAlign::Left,
                        opacity: style.opacity,
                        ..Default::default()
                    };
                    (ts, base_color, 0.0, 0.0)
                }
                InlineKind::Normal => {
                    let ts = TextStyle {
                        font_family: style.font_family.clone(),
                        font_size: base_fs,
                        weight: base_weight,
                        line_height: lh,
                        fill: Paint::Solid(base_color),
                        align: TextAlign::Left,
                        opacity: style.opacity,
                        ..Default::default()
                    };
                    (ts, base_color, 0.0, 0.0)
                }
            };

            let meas = layout_text(fonts, &tok, &tstyle, None, None);
            let tok_w = if tok == " " {
                meas.width.max(base_fs * 0.28)
            } else {
                meas.width
            };
            let full_w = tok_w + pill_px * 2.0;

            if line_has_content && cursor_x + full_w > line_limit + 0.5 && tok != " " {
                flush_line(
                    &mut line_items,
                    line_y,
                    indent_x,
                    &mut pills,
                    &mut runs,
                    &mut max_line_w,
                );
                line_y += line_step;
                cursor_x = 0.0;
                line_has_content = false;
            }

            // Merge consecutive non-code runs of identical kind on the same line for crisp kerning
            if kind != InlineKind::Code
                && let Some(prev) = line_items.last_mut()
                && prev.kind == kind
            {
                prev.text.push_str(&tok);
                let combined = layout_text(fonts, &prev.text, &prev.tstyle, None, None);
                let new_w = if prev.text.ends_with(' ') {
                    combined.width.max(prev.w + tok_w)
                } else {
                    combined.width
                };
                cursor_x = prev.x + new_w;
                prev.w = new_w;
                prev.h = combined.height;
                line_has_content = true;
                continue;
            }

            // Add subtle breathing margin around code pills
            if kind == InlineKind::Code && line_has_content {
                cursor_x += 1.5;
            }

            line_items.push(PendingItem {
                kind,
                x: cursor_x,
                w: tok_w,
                h: meas.height,
                text: tok,
                tstyle,
                color,
                pill_pad_x: pill_px,
                pill_pad_y: pill_py,
            });
            cursor_x += full_w + if kind == InlineKind::Code { 1.5 } else { 0.0 };
            line_has_content = true;
        }

        flush_line(
            &mut line_items,
            line_y,
            indent_x,
            &mut pills,
            &mut runs,
            &mut max_line_w,
        );
        cur_y = line_y + line_step;
    }

    MarkdownLayout {
        width: max_line_w.min(wrap_w),
        height: cur_y.max(style.font_size),
        bullets,
        pills,
        runs,
    }
}

/// Renders a laid-out `MarkdownLayout` directly onto a Vernis `Canvas` (PNG/WebP/PDF/APNG/GIF).
pub fn render_markdown_to_canvas(
    dst: &mut Canvas,
    fonts: &FontRegistry,
    content: &str,
    style: &MarkdownStyle,
    rect: [f32; 4],
    mat: &Transform2D,
) {
    if style.opacity <= 1e-4 {
        return;
    }
    let [ox, oy, w, _h] = rect;
    let layout = layout_markdown(fonts, content, style, Some(w));

    // 1. Bullet dots
    for b in &layout.bullets {
        let p = VPath::circle(ox + b.cx, oy + b.cy, b.r);
        let col = b.color.mul_alpha(style.opacity).to_premul_rgba8();
        p.fill_onto(dst, FillRule::NonZero, mat, |_, _| col);
    }

    // 2. Inline code pill backgrounds + crisp borders
    let st = StrokeStyle {
        width: 1.0,
        cap: LineCap::Round,
        join: LineJoin::Round,
        miter_limit: 4.0,
        dash_array: Vec::new(),
        dash_offset: 0.0,
    };
    for pill in &layout.pills {
        let [px, py, pw, ph] = pill.rect;
        let path = VPath::rounded_rect(ox + px, oy + py, pw, ph, [pill.radius; 4], 0.5);
        let fill_c = pill.fill.mul_alpha(style.opacity).to_premul_rgba8();
        path.fill_onto(dst, FillRule::NonZero, mat, |_, _| fill_c);
        if pill.stroke.a > 0.01 {
            let stroke_c = pill.stroke.mul_alpha(style.opacity).to_premul_rgba8();
            path.stroke_to_fill(&st)
                .fill_onto(dst, FillRule::NonZero, mat, |_, _| stroke_c);
        }
    }

    // 3. Styled typography runs
    for run in &layout.runs {
        let tl = layout_text(fonts, &run.text, &run.style, None, None);
        let rx = ox + run.x;
        let ry = oy + run.y;
        render_text_layout(
            dst,
            fonts,
            &tl,
            &run.style,
            [rx, ry, run.width.max(4.0), run.height.max(4.0)],
        );
    }
}

/// Emits pure-vector SVG markup (`<circle>`, `<rect>`, `<text>`) for a `markdown` layer.
pub fn emit_markdown_svg(
    fonts: &FontRegistry,
    content: &str,
    style: &MarkdownStyle,
    rect: [f32; 4],
    body: &mut String,
    pad: &str,
) {
    let [ox, oy, w, _h] = rect;
    let layout = layout_markdown(fonts, content, style, Some(w));

    for b in &layout.bullets {
        let _ = writeln!(
            body,
            "{pad}  <circle cx=\"{:.2}\" cy=\"{:.2}\" r=\"{:.2}\" fill=\"{}\"/>",
            ox + b.cx,
            oy + b.cy,
            b.r,
            b.color.to_hex()
        );
    }

    for pill in &layout.pills {
        let [px, py, pw, ph] = pill.rect;
        let _ = writeln!(
            body,
            "{pad}  <rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" rx=\"{:.2}\" fill=\"{}\" fill-opacity=\"{:.3}\" stroke=\"{}\" stroke-opacity=\"{:.3}\" stroke-width=\"1\"/>",
            ox + px,
            oy + py,
            pw,
            ph,
            pill.radius,
            pill.fill.to_hex_rgb(),
            pill.fill.a,
            pill.stroke.to_hex_rgb(),
            pill.stroke.a,
        );
    }

    for run in &layout.runs {
        let tl = layout_text(fonts, &run.text, &run.style, None, None);
        let fam = match run.style.font_family.as_str() {
            "mono" => "ui-monospace, SFMono-Regular, Menlo, monospace",
            "serif" => "Georgia, serif",
            _ => "system-ui, -apple-system, 'PingFang SC', sans-serif",
        };
        let italic_attr = if run.style.italic {
            " font-style=\"italic\""
        } else {
            ""
        };
        let baseline = oy + run.y + tl.ascender;
        let _ = writeln!(
            body,
            "{pad}  <text x=\"{:.2}\" y=\"{:.2}\" font-family=\"{fam}\" font-size=\"{:.2}\" font-weight=\"{}\"{italic_attr} fill=\"{}\">{}</text>",
            ox + run.x,
            baseline,
            run.style.font_size,
            run.style.weight,
            run.color.to_hex(),
            xml_escape(&run.text)
        );
    }
}

fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

trait ColorRgbHex {
    fn to_hex_rgb(self) -> String;
}

impl ColorRgbHex for Color {
    fn to_hex_rgb(self) -> String {
        let [r, g, b, _] = self.to_straight_rgba8();
        format!("#{r:02X}{g:02X}{b:02X}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_markdown_renders_headings_bold_italic_code_pills_and_bullets_to_canvas_and_svg() {
        let fonts = FontRegistry::new_system();
        let md = "## Ship Faster\n- **Zero Chrome** with *pure Rust* layout\n- Run `vernis animate` & `@palette`";
        let style = MarkdownStyle::default();
        let layout = layout_markdown(&fonts, md, &style, Some(480.0));

        assert_eq!(layout.bullets.len(), 2, "Expected 2 bullet dots");
        assert_eq!(layout.pills.len(), 2, "Expected 2 inline code pills");
        assert!(layout.height > 80.0);

        let mut canvas = Canvas::filled(520, 220, Color::from_rgb8(10, 14, 24));
        render_markdown_to_canvas(
            &mut canvas,
            &fonts,
            md,
            &style,
            [20.0, 20.0, 480.0, 180.0],
            &Transform2D::IDENTITY,
        );
        // Verify non-background pixels were painted
        let non_bg = canvas
            .data
            .chunks_exact(4)
            .filter(|px| px[0] != 10 || px[1] != 14 || px[2] != 24)
            .count();
        assert!(non_bg > 500, "Expected markdown to paint visible glyphs/pills/bullets");

        let mut svg = String::new();
        emit_markdown_svg(&fonts, md, &style, [20.0, 20.0, 480.0, 180.0], &mut svg, "  ");
        assert!(svg.contains("<circle "));
        assert!(svg.contains("<rect "));
        assert!(svg.contains("Ship Faster"));
        assert!(svg.contains("vernis animate"));
        assert!(svg.contains("font-style=\"italic\""));
    }
}
