use std::fmt::Write as _;

use crate::blend::BlendMode;
use crate::color::Color;
use crate::font::FontRegistry;
use crate::layout::{compute_layout, LayoutBox};
use crate::paint::{GradientStop, Paint};
use crate::scene::{build_layer_path, Layer, LayerKind, Scene};
use crate::vector::PathCmd;

/// Exports a `Scene` into a clean, self-contained SVG document with gradients, clips, filters,
/// blend modes, and multi-line positioned `<text>` / `<tspan>` elements.
pub fn export_svg(scene: &Scene, fonts: &FontRegistry) -> String {
    let layout = compute_layout(
        &scene.root,
        scene.width as f32,
        scene.height as f32,
        fonts,
    );
    let mut defs = String::new();
    let mut body = String::new();
    let mut counter = 0usize;

    // Scene background
    let bg_fill = emit_paint_ref(
        &scene.background,
        &mut defs,
        &mut counter,
        scene.width as f32,
        scene.height as f32,
    );
    if bg_fill != "none" {
        let _ = writeln!(
            body,
            "  <rect width=\"{}\" height=\"{}\" fill=\"{bg_fill}\"/>",
            scene.width, scene.height
        );
    }

    emit_layer(
        &scene.root,
        &layout,
        fonts,
        &mut defs,
        &mut body,
        &mut counter,
        2,
    );

    let mut svg = String::with_capacity(defs.len() + body.len() + 256);
    let _ = writeln!(
        svg,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\" viewBox=\"0 0 {} {}\">",
        scene.width, scene.height, scene.width, scene.height
    );
    if !defs.is_empty() {
        svg.push_str("  <defs>\n");
        svg.push_str(&defs);
        svg.push_str("  </defs>\n");
    }
    svg.push_str(&body);
    svg.push_str("</svg>\n");
    svg
}

#[allow(clippy::too_many_arguments)]
fn emit_layer(
    layer: &Layer,
    lbox: &LayoutBox,
    fonts: &FontRegistry,
    defs: &mut String,
    body: &mut String,
    counter: &mut usize,
    indent: usize,
) {
    if !layer.visible || layer.opacity <= 1e-4 {
        return;
    }
    let pad = " ".repeat(indent);

    // Optional group wrapper for opacity / blend / blur / transform / clip
    let mut filter_attr = String::new();
    if layer.blur > 0.1 || !layer.shadows.is_empty() {
        *counter += 1;
        let fid = format!("flt_{counter}");
        let _ = writeln!(defs, "    <filter id=\"{fid}\" x=\"-40%\" y=\"-40%\" width=\"180%\" height=\"180%\">");
        if layer.blur > 0.1 {
            let _ = writeln!(
                defs,
                "      <feGaussianBlur stdDeviation=\"{:.2}\"/>",
                layer.blur * 0.5
            );
        }
        for sh in layer.shadows.iter().filter(|s| !s.inset) {
            let [r, g, b, _] = sh.color.to_straight_rgba8();
            let _ = writeln!(
                defs,
                "      <feDropShadow dx=\"{:.2}\" dy=\"{:.2}\" stdDeviation=\"{:.2}\" flood-color=\"rgb({r},{g},{b})\" flood-opacity=\"{:.3}\"/>",
                sh.offset_x, sh.offset_y, sh.blur * 0.5, sh.color.a
            );
        }
        defs.push_str("    </filter>\n");
        filter_attr = format!(" filter=\"url(#{fid})\"");
    }

    let mut clip_attr = String::new();
    if layer.clip_children
        && let Some((path, _)) = build_layer_path(layer, lbox)
    {
        *counter += 1;
        let cid = format!("clip_{counter}");
        let d = path_to_svg_d(&path.cmds);
        let _ = writeln!(
            defs,
            "    <clipPath id=\"{cid}\"><path d=\"{d}\"/></clipPath>"
        );
        clip_attr = format!(" clip-path=\"url(#{cid})\"");
    }

    let style_attr = if layer.blend_mode != BlendMode::Normal {
        format!(" style=\"mix-blend-mode:{}\"", layer.blend_mode.svg_name())
    } else {
        String::new()
    };
    let op_attr = if layer.opacity < 0.999 {
        format!(" opacity=\"{:.3}\"", layer.opacity)
    } else {
        String::new()
    };
    let transform_attr = if !layer.transform.is_identity() {
        let m = layer.transform.to_matrix(lbox.x, lbox.y, lbox.w, lbox.h);
        format!(
            " transform=\"matrix({:.4} {:.4} {:.4} {:.4} {:.2} {:.2})\"",
            m.a, m.b, m.c, m.d, m.tx, m.ty
        )
    } else {
        String::new()
    };

    let id_attr = if !layer.id.is_empty() {
        format!(" id=\"{}\"", xml_escape(&layer.id))
    } else {
        String::new()
    };

    let _ = writeln!(
        body,
        "{pad}<g{id_attr}{op_attr}{style_attr}{filter_attr}{transform_attr}>"
    );

    // Emit fills & strokes
    let shape_d = build_layer_path(layer, lbox).map(|(p, _)| path_to_svg_d(&p.cmds));
    match &layer.kind {
        LayerKind::Text { style, .. } => {
            if let Some(d) = &shape_d {
                for f in &layer.fills {
                    let fref = emit_paint_ref(f, defs, counter, lbox.w, lbox.h);
                    if fref != "none" {
                        let _ = writeln!(body, "{pad}  <path d=\"{d}\" fill=\"{fref}\"/>");
                    }
                }
            }
            if let Some(tl) = &lbox.text_layout {
                let fref = emit_paint_ref(&style.fill, defs, counter, lbox.w, lbox.h);
                let stroke_attr = if let Some((sp, sw)) = &style.stroke {
                    let sref = emit_paint_ref(sp, defs, counter, lbox.w, lbox.h);
                    format!(" stroke=\"{sref}\" stroke-width=\"{sw:.2}\" paint-order=\"stroke fill\"")
                } else {
                    String::new()
                };
                let tx = lbox.x + layer.layout.padding[3];
                let ty = lbox.y + layer.layout.padding[0];
                let italic = if style.italic { " font-style=\"italic\"" } else { "" };
                let ls = if style.letter_spacing.abs() > 0.01 {
                    format!(" letter-spacing=\"{:.2}\"", style.letter_spacing)
                } else {
                    String::new()
                };
                let _ = writeln!(
                    body,
                    "{pad}  <text font-family=\"{}\" font-size=\"{:.2}\" font-weight=\"{}\"{italic}{ls} fill=\"{fref}\"{stroke_attr}>",
                    xml_escape(&style.font_family),
                    style.font_size,
                    style.weight
                );
                for line in &tl.lines {
                    let lx = tx + line.x;
                    let ly = ty + line.baseline_y;
                    let _ = writeln!(
                        body,
                        "{pad}    <tspan x=\"{lx:.2}\" y=\"{ly:.2}\">{}</tspan>",
                        xml_escape(&line.text)
                    );
                }
                let _ = writeln!(body, "{pad}  </text>");
            }
        }
        LayerKind::Qr {
            data,
            dot_radius,
            fg,
        } => {
            if let Some(d) = &shape_d {
                for f in &layer.fills {
                    let fref = emit_paint_ref(f, defs, counter, lbox.w, lbox.h);
                    if fref != "none" {
                        let _ = writeln!(body, "{pad}  <path d=\"{d}\" fill=\"{fref}\"/>");
                    }
                }
            }
            if let Ok(matrix) = crate::qr::QrMatrix::encode(data) {
                let pad_l = layer.layout.padding[3];
                let pad_t = layer.layout.padding[0];
                let pad_r = layer.layout.padding[1];
                let pad_b = layer.layout.padding[2];
                let qpath = matrix.to_path(
                    lbox.x + pad_l,
                    lbox.y + pad_t,
                    (lbox.w - pad_l - pad_r).max(8.0),
                    (lbox.h - pad_t - pad_b).max(8.0),
                    *dot_radius,
                );
                let qd = path_to_svg_d(&qpath.cmds);
                let fref = emit_paint_ref(fg, defs, counter, lbox.w, lbox.h);
                let _ = writeln!(body, "{pad}  <path d=\"{qd}\" fill=\"{fref}\"/>");
            }
        }
        LayerKind::Barcode { data, fg } => {
            if let Some(d) = &shape_d {
                for f in &layer.fills {
                    let fref = emit_paint_ref(f, defs, counter, lbox.w, lbox.h);
                    if fref != "none" {
                        let _ = writeln!(body, "{pad}  <path d=\"{d}\" fill=\"{fref}\"/>");
                    }
                }
            }
            if let Ok(bc) = crate::barcode::Code128::encode(data) {
                let pad_l = layer.layout.padding[3];
                let pad_t = layer.layout.padding[0];
                let pad_r = layer.layout.padding[1];
                let pad_b = layer.layout.padding[2];
                let bpath = bc.to_path(
                    lbox.x + pad_l,
                    lbox.y + pad_t,
                    (lbox.w - pad_l - pad_r).max(16.0),
                    (lbox.h - pad_t - pad_b).max(8.0),
                );
                let bd = path_to_svg_d(&bpath.cmds);
                let fref = emit_paint_ref(fg, defs, counter, lbox.w, lbox.h);
                let _ = writeln!(body, "{pad}  <path d=\"{bd}\" fill=\"{fref}\"/>");
            }
        }
        LayerKind::Chart { spec } => {
            if let Some(d) = &shape_d {
                for f in &layer.fills {
                    let fref = emit_paint_ref(f, defs, counter, lbox.w, lbox.h);
                    if fref != "none" {
                        let _ = writeln!(body, "{pad}  <path d=\"{d}\" fill=\"{fref}\"/>");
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
            crate::chart::emit_chart_svg(spec, crect, defs, body, counter, &pad);
        }
        LayerKind::Markdown { content, style } => {
            if let Some(d) = &shape_d {
                for f in &layer.fills {
                    let fref = emit_paint_ref(f, defs, counter, lbox.w, lbox.h);
                    if fref != "none" {
                        let _ = writeln!(body, "{pad}  <path d=\"{d}\" fill=\"{fref}\"/>");
                    }
                }
                if let Some(st) = &layer.stroke {
                    let sref = emit_paint_ref(&st.paint, defs, counter, lbox.w, lbox.h);
                    let _ = writeln!(
                        body,
                        "{pad}  <path d=\"{d}\" fill=\"none\" stroke=\"{sref}\" stroke-width=\"{:.2}\"/>",
                        st.width
                    );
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
            crate::markdown::emit_markdown_svg(fonts, content, style, mrect, body, &pad);
        }
        _ => {
            if let Some(d) = &shape_d {
                for f in &layer.fills {
                    let fref = emit_paint_ref(f, defs, counter, lbox.w, lbox.h);
                    if fref != "none" {
                        let _ = writeln!(body, "{pad}  <path d=\"{d}\" fill=\"{fref}\"/>");
                    }
                }
                if let Some(st) = &layer.stroke {
                    let sref = emit_paint_ref(&st.paint, defs, counter, lbox.w, lbox.h);
                    let dash = if st.dash_array.is_empty() {
                        String::new()
                    } else {
                        let list: Vec<String> =
                            st.dash_array.iter().map(|v| format!("{v:.2}")).collect();
                        format!(" stroke-dasharray=\"{}\"", list.join(" "))
                    };
                    let _ = writeln!(
                        body,
                        "{pad}  <path d=\"{d}\" fill=\"none\" stroke=\"{sref}\" stroke-width=\"{:.2}\"{dash}/>",
                        st.width
                    );
                }
            }
        }
    }

    // Children (optionally wrapped in clipPath)
    let mut order: Vec<usize> = layer
        .children
        .iter()
        .enumerate()
        .filter(|(_, c)| c.visible && !c.is_mask)
        .map(|(i, _)| i)
        .collect();
    order.sort_by_key(|&i| layer.children[i].z_index);

    if !order.is_empty() {
        if !clip_attr.is_empty() {
            let _ = writeln!(body, "{pad}  <g{clip_attr}>");
            for idx in order {
                emit_layer(
                    &layer.children[idx],
                    &lbox.children[idx],
                    fonts,
                    defs,
                    body,
                    counter,
                    indent + 4,
                );
            }
            let _ = writeln!(body, "{pad}  </g>");
        } else {
            for idx in order {
                emit_layer(
                    &layer.children[idx],
                    &lbox.children[idx],
                    fonts,
                    defs,
                    body,
                    counter,
                    indent + 2,
                );
            }
        }
    }

    let _ = writeln!(body, "{pad}</g>");
}

pub(crate) fn emit_paint_ref_pub(
    paint: &Paint,
    defs: &mut String,
    counter: &mut usize,
    w: f32,
    h: f32,
) -> String {
    emit_paint_ref(paint, defs, counter, w, h)
}

pub(crate) fn xml_escape_pub(s: &str) -> String {
    xml_escape(s)
}

fn emit_paint_ref(
    paint: &Paint,
    defs: &mut String,
    counter: &mut usize,
    _w: f32,
    _h: f32,
) -> String {
    match paint {
        Paint::None => "none".to_string(),
        Paint::Solid(c) => css_rgba(*c),
        Paint::LinearGradient { angle_deg, stops } => {
            *counter += 1;
            let gid = format!("lg_{counter}");
            let rad = angle_deg.to_radians();
            let dx = rad.sin() * 0.5;
            let dy = -rad.cos() * 0.5;
            let _ = writeln!(
                defs,
                "    <linearGradient id=\"{gid}\" x1=\"{:.1}%\" y1=\"{:.1}%\" x2=\"{:.1}%\" y2=\"{:.1}%\">",
                (0.5 - dx) * 100.0,
                (0.5 - dy) * 100.0,
                (0.5 + dx) * 100.0,
                (0.5 + dy) * 100.0
            );
            emit_stops(defs, stops);
            defs.push_str("    </linearGradient>\n");
            format!("url(#{gid})")
        }
        Paint::RadialGradient { cx, cy, rx, stops, .. } => {
            *counter += 1;
            let gid = format!("rg_{counter}");
            let _ = writeln!(
                defs,
                "    <radialGradient id=\"{gid}\" cx=\"{:.1}%\" cy=\"{:.1}%\" r=\"{:.1}%\">",
                cx * 100.0,
                cy * 100.0,
                rx * 100.0
            );
            emit_stops(defs, stops);
            defs.push_str("    </radialGradient>\n");
            format!("url(#{gid})")
        }
        Paint::ConicGradient { stops, .. } => stops
            .first()
            .map_or_else(|| "none".into(), |s| css_rgba(s.color)),
        Paint::MeshGradient { base, .. } => css_rgba(*base),
        Paint::DotGrid { color, spacing, radius } => {
            *counter += 1;
            let pid = format!("dot_{counter}");
            let _ = writeln!(
                defs,
                "    <pattern id=\"{pid}\" width=\"{spacing:.1}\" height=\"{spacing:.1}\" patternUnits=\"userSpaceOnUse\">"
            );
            let _ = writeln!(
                defs,
                "      <circle cx=\"{:.2}\" cy=\"{:.2}\" r=\"{radius:.2}\" fill=\"{}\"/>",
                spacing * 0.5,
                spacing * 0.5,
                css_rgba(*color)
            );
            defs.push_str("    </pattern>\n");
            format!("url(#{pid})")
        }
        Paint::LineGrid {
            color,
            spacing,
            line_width,
        } => {
            *counter += 1;
            let pid = format!("grid_{counter}");
            let _ = writeln!(
                defs,
                "    <pattern id=\"{pid}\" width=\"{spacing:.1}\" height=\"{spacing:.1}\" patternUnits=\"userSpaceOnUse\">"
            );
            let _ = writeln!(
                defs,
                "      <path d=\"M {spacing:.1} 0 L 0 0 0 {spacing:.1}\" fill=\"none\" stroke=\"{}\" stroke-width=\"{line_width:.2}\"/>",
                css_rgba(*color)
            );
            defs.push_str("    </pattern>\n");
            format!("url(#{pid})")
        }
        Paint::BrushedMetal { base, streak, .. } => css_rgba(base.lerp(*streak, 0.35)),
        Paint::Halftone {
            bg,
            dot,
            spacing,
            angle_deg,
            ratio,
        } => {
            *counter += 1;
            let pid = format!("ht_{counter}");
            let r = (spacing * 0.5 * ratio.clamp(0.05, 0.95)).max(0.5);
            let _ = writeln!(
                defs,
                "    <pattern id=\"{pid}\" width=\"{spacing:.1}\" height=\"{spacing:.1}\" patternUnits=\"userSpaceOnUse\" patternTransform=\"rotate({angle_deg:.1})\">"
            );
            let _ = writeln!(
                defs,
                "      <rect width=\"{spacing:.1}\" height=\"{spacing:.1}\" fill=\"{}\"/>",
                css_rgba(*bg)
            );
            let _ = writeln!(
                defs,
                "      <circle cx=\"{:.2}\" cy=\"{:.2}\" r=\"{r:.2}\" fill=\"{}\"/>",
                spacing * 0.5,
                spacing * 0.5,
                css_rgba(*dot)
            );
            defs.push_str("    </pattern>\n");
            format!("url(#{pid})")
        }
        Paint::PaperGrain { base, .. } => css_rgba(*base),
        Paint::Scanlines {
            color,
            spacing,
            thickness,
        } => {
            *counter += 1;
            let pid = format!("scan_{counter}");
            let _ = writeln!(
                defs,
                "    <pattern id=\"{pid}\" width=\"4\" height=\"{spacing:.1}\" patternUnits=\"userSpaceOnUse\">"
            );
            let _ = writeln!(
                defs,
                "      <rect width=\"4\" height=\"{thickness:.2}\" fill=\"{}\"/>",
                css_rgba(*color)
            );
            defs.push_str("    </pattern>\n");
            format!("url(#{pid})")
        }
        Paint::SilkWaves { base, .. } => css_rgba(*base),
        Paint::Topography { bg, .. } => css_rgba(*bg),
        Paint::Caustics { base, .. } => css_rgba(*base),
        Paint::RayBurst { color, .. } => css_rgba(*color),
        Paint::Bokeh { c1, .. } => css_rgba(*c1),
        Paint::Image { .. } => "none".to_string(),
    }
}

fn emit_stops(defs: &mut String, stops: &[GradientStop]) {
    for s in stops {
        let [r, g, b, _] = s.color.to_straight_rgba8();
        let _ = writeln!(
            defs,
            "      <stop offset=\"{:.1}%\" stop-color=\"rgb({r},{g},{b})\" stop-opacity=\"{:.3}\"/>",
            s.offset * 100.0,
            s.color.a
        );
    }
}

fn css_rgba(c: Color) -> String {
    let [r, g, b, a] = c.to_straight_rgba8();
    if a == 255 {
        format!("#{r:02X}{g:02X}{b:02X}")
    } else {
        format!("rgba({r},{g},{b},{:.3})", c.a)
    }
}

pub(crate) fn path_to_svg_d(cmds: &[PathCmd]) -> String {
    let mut s = String::new();
    for cmd in cmds {
        match *cmd {
            PathCmd::MoveTo(x, y) => {
                let _ = write!(s, "M{x:.2} {y:.2} ");
            }
            PathCmd::LineTo(x, y) => {
                let _ = write!(s, "L{x:.2} {y:.2} ");
            }
            PathCmd::QuadTo(cx, cy, x, y) => {
                let _ = write!(s, "Q{cx:.2} {cy:.2} {x:.2} {y:.2} ");
            }
            PathCmd::CubicTo(c1x, c1y, c2x, c2y, x, y) => {
                let _ = write!(s, "C{c1x:.2} {c1y:.2} {c2x:.2} {c2y:.2} {x:.2} {y:.2} ");
            }
            PathCmd::Close => s.push_str("Z "),
        }
    }
    s.trim_end().to_string()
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsl::parse_scene;
    use std::collections::HashMap;
    use std::path::Path;

    #[test]
    fn test_svg_export_contains_gradients_and_text() {
        let src = r##"
            canvas 400x200 {
                bg: linear(90deg, #0F172A, #1E293B);
                text#t "Hello 设计师" {
                    font: "sans" 32 700;
                    fill: #FFFFFF;
                }
            }
        "##;
        let scene = parse_scene(src, &HashMap::new(), Path::new(".")).unwrap();
        let fonts = FontRegistry::new_system();
        let svg = export_svg(&scene, &fonts);
        assert!(svg.contains("<svg "));
        assert!(svg.contains("<linearGradient"));
        assert!(svg.contains("Hello 设计师"));
    }

    #[test]
    fn test_svg_export_preserves_cjk_without_local_fonts() {
        let src = r##"
            canvas 400x200 {
                bg: linear(90deg, #0F172A, #1E293B);
                text#t "Hello 设计师" {
                    position: absolute;
                    x: 20; y: 40; w: 360;
                    font: "PingFang SC" 32 700;
                    text-align: center;
                    fill: #FFFFFF;
                }
            }
        "##;
        let scene = parse_scene(src, &HashMap::new(), Path::new(".")).unwrap();
        // Empty registry simulates a minimal headless Linux host with zero CJK/local fonts:
        // SVG export must still preserve all Unicode/CJK characters inside <tspan>.
        let empty_fonts = FontRegistry::empty();
        let svg = export_svg(&scene, &empty_fonts);
        assert!(svg.contains("<svg "));
        assert!(svg.contains("<linearGradient"));
        assert!(
            svg.contains(">Hello 设计师</tspan>"),
            "Expected full CJK text preserved in SVG <tspan>, got:\n{svg}"
        );
    }
}
