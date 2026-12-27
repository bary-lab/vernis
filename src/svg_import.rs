//! Zero-dependency multi-shape SVG vector importer supporting external `.svg` files and inline
//! `<svg>...</svg>` snippets (`viewBox`, `<path>`, `<circle>`, `<ellipse>`, `<rect>`, `<line>`,
//! `<polygon>`, `<polyline>`, `fill`, `stroke`, `stroke-width`, `stroke-linecap`, `stroke-linejoin`).

use crate::color::Color;
use crate::error::{Result, VernisError};
use crate::vector::{FillRule, LineCap, LineJoin, Path as VPath, StrokeStyle};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SvgPaint {
    Inherit,
    None,
    Color(Color),
}

#[derive(Debug, Clone)]
pub struct SvgShape {
    pub path: VPath,
    pub fill_rule: FillRule,
    pub fill: SvgPaint,
    pub stroke: SvgPaint,
    pub stroke_width: f32,
    pub cap: LineCap,
    pub join: LineJoin,
    pub opacity: f32,
}

#[derive(Debug, Clone)]
pub struct SvgDocument {
    pub view_box: [f32; 4],
    pub shapes: Vec<SvgShape>,
}

/// Parses an inline `<svg>...</svg>` string into an `SvgDocument`.
pub fn parse_svg(xml: &str) -> Result<SvgDocument> {
    let mut view_box = [0.0f32, 0.0, 24.0, 24.0];
    let mut shapes = Vec::new();
    let bytes = xml.as_bytes();
    let mut i = 0usize;

    // Inherited root `<svg>` stroke/fill defaults (common in Lucide / Heroicons!)
    let mut root_fill = SvgPaint::Inherit;
    let mut root_stroke = SvgPaint::None;
    let mut root_stroke_w: f32 = 2.0;
    let mut root_cap = LineCap::Butt;
    let mut root_join = LineJoin::Miter;

    while i < bytes.len() {
        let Some(lt_rel) = xml[i..].find('<') else {
            break;
        };
        i += lt_rel + 1;
        if i >= bytes.len() {
            break;
        }
        // Skip comments, processing instructions, closing tags
        if xml[i..].starts_with("!--") {
            if let Some(end) = xml[i..].find("-->") {
                i += end + 3;
                continue;
            }
            break;
        }
        if matches!(bytes[i], b'/' | b'?' | b'!') {
            if let Some(gt) = xml[i..].find('>') {
                i += gt + 1;
                continue;
            }
            break;
        }
        let Some(gt_rel) = find_tag_end(&xml[i..]) else {
            break;
        };
        let tag_str = &xml[i..i + gt_rel];
        i += gt_rel + 1;

        let tag_clean = tag_str.trim().trim_end_matches('/').trim();
        let mut parts = tag_clean.splitn(2, char::is_whitespace);
        let name = parts.next().unwrap_or("").to_ascii_lowercase();
        let attr_str = parts.next().unwrap_or("");
        let attrs = parse_xml_attrs(attr_str);

        if name == "svg" {
            if let Some(vb) = attr(&attrs, "viewBox").or_else(|| attr(&attrs, "viewbox")) {
                let nums = parse_svg_nums(vb);
                if nums.len() >= 4 {
                    view_box = [nums[0], nums[1], nums[2].max(1e-3), nums[3].max(1e-3)];
                }
            } else if let (Some(ws), Some(hs)) = (attr(&attrs, "width"), attr(&attrs, "height"))
                && let (Some(w), Some(h)) = (parse_svg_nums(ws).first().copied(), parse_svg_nums(hs).first().copied())
            {
                view_box = [0.0, 0.0, w.max(1e-3), h.max(1e-3)];
            }
            if let Some(f) = attr(&attrs, "fill") {
                root_fill = parse_svg_paint(f);
            }
            if let Some(s) = attr(&attrs, "stroke") {
                root_stroke = parse_svg_paint(s);
            }
            if let Some(sw) = attr(&attrs, "stroke-width")
                && let Some(v) = parse_svg_nums(sw).first().copied()
            {
                root_stroke_w = v;
            }
            if let Some(c) = attr(&attrs, "stroke-linecap") {
                root_cap = parse_cap(c);
            }
            if let Some(j) = attr(&attrs, "stroke-linejoin") {
                root_join = parse_join(j);
            }
            continue;
        }

        let maybe_path = match name.as_str() {
            "path" => attr(&attrs, "d").and_then(|d| VPath::from_svg_d(d).ok()),
            "circle" => {
                let cx = attr_f32(&attrs, "cx", 0.0);
                let cy = attr_f32(&attrs, "cy", 0.0);
                let r = attr_f32(&attrs, "r", 0.0);
                (r > 0.0).then(|| VPath::circle(cx, cy, r))
            }
            "ellipse" => {
                let cx = attr_f32(&attrs, "cx", 0.0);
                let cy = attr_f32(&attrs, "cy", 0.0);
                let rx = attr_f32(&attrs, "rx", 0.0);
                let ry = attr_f32(&attrs, "ry", 0.0);
                (rx > 0.0 && ry > 0.0).then(|| VPath::ellipse(cx, cy, rx, ry))
            }
            "rect" => {
                let x = attr_f32(&attrs, "x", 0.0);
                let y = attr_f32(&attrs, "y", 0.0);
                let w = attr_f32(&attrs, "width", 0.0);
                let h = attr_f32(&attrs, "height", 0.0);
                let rx = attr_f32(&attrs, "rx", attr_f32(&attrs, "ry", 0.0));
                (w > 0.0 && h > 0.0).then(|| VPath::rounded_rect(x, y, w, h, [rx; 4], 0.0))
            }
            "line" => {
                let x1 = attr_f32(&attrs, "x1", 0.0);
                let y1 = attr_f32(&attrs, "y1", 0.0);
                let x2 = attr_f32(&attrs, "x2", 0.0);
                let y2 = attr_f32(&attrs, "y2", 0.0);
                let mut p = VPath::new();
                p.move_to(x1, y1);
                p.line_to(x2, y2);
                Some(p)
            }
            "polygon" | "polyline" => attr(&attrs, "points").and_then(|pts_s| {
                let nums = parse_svg_nums(pts_s);
                if nums.len() < 4 {
                    return None;
                }
                let mut p = VPath::new();
                p.move_to(nums[0], nums[1]);
                for pair in nums[2..].chunks_exact(2) {
                    p.line_to(pair[0], pair[1]);
                }
                if name == "polygon" {
                    p.close();
                }
                Some(p)
            }),
            _ => None,
        };

        if let Some(path) = maybe_path {
            let fill = attr(&attrs, "fill").map(parse_svg_paint).unwrap_or(root_fill);
            let stroke = attr(&attrs, "stroke")
                .map(parse_svg_paint)
                .unwrap_or(root_stroke);
            let stroke_width = attr_f32(&attrs, "stroke-width", root_stroke_w);
            let cap = attr(&attrs, "stroke-linecap")
                .map(parse_cap)
                .unwrap_or(root_cap);
            let join = attr(&attrs, "stroke-linejoin")
                .map(parse_join)
                .unwrap_or(root_join);
            let fill_rule = match attr(&attrs, "fill-rule").map(str::to_ascii_lowercase).as_deref() {
                Some("evenodd") => FillRule::EvenOdd,
                _ => FillRule::NonZero,
            };
            let opacity = attr_f32(&attrs, "opacity", 1.0).clamp(0.0, 1.0);
            shapes.push(SvgShape {
                path,
                fill_rule,
                fill,
                stroke,
                stroke_width,
                cap,
                join,
                opacity,
            });
        }
    }

    if shapes.is_empty() {
        return Err(VernisError::Parse(
            "SVG contains no supported vector primitives".into(),
        ));
    }

    Ok(SvgDocument { view_box, shapes })
}

impl SvgShape {
    pub fn stroke_style(&self, scale: f32) -> StrokeStyle {
        StrokeStyle {
            width: (self.stroke_width * scale).max(0.5),
            cap: self.cap,
            join: self.join,
            miter_limit: 4.0,
            dash_array: Vec::new(),
            dash_offset: 0.0,
        }
    }
}

fn find_tag_end(s: &str) -> Option<usize> {
    let mut quote: Option<u8> = None;
    for (idx, b) in s.bytes().enumerate() {
        if let Some(q) = quote {
            if b == q {
                quote = None;
            }
        } else if b == b'"' || b == b'\'' {
            quote = Some(b);
        } else if b == b'>' {
            return Some(idx);
        }
    }
    None
}

fn parse_xml_attrs(s: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let bytes = s.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b'/') {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let k_start = i;
        while i < bytes.len()
            && !bytes[i].is_ascii_whitespace()
            && bytes[i] != b'='
            && bytes[i] != b'/'
        {
            i += 1;
        }
        let key = s[k_start..i].to_ascii_lowercase();
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        if bytes[i] != b'=' {
            if i == k_start {
                i += 1;
            }
            continue;
        }
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let q = bytes[i];
        if q == b'"' || q == b'\'' {
            i += 1;
            let v_start = i;
            while i < bytes.len() && bytes[i] != q {
                i += 1;
            }
            let val = s[v_start..i].to_string();
            if i < bytes.len() {
                i += 1;
            }
            if !key.is_empty() {
                out.push((key, val));
            }
        } else {
            let v_start = i;
            while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'/' {
                i += 1;
            }
            let val = s[v_start..i].to_string();
            if !key.is_empty() && !val.is_empty() {
                out.push((key, val));
            }
        }
    }
    out
}

fn attr<'a>(attrs: &'a [(String, String)], key: &str) -> Option<&'a str> {
    let k = key.to_ascii_lowercase();
    attrs.iter().find(|(ak, _)| ak == &k).map(|(_, v)| v.as_str())
}

fn attr_f32(attrs: &[(String, String)], key: &str, default: f32) -> f32 {
    attr(attrs, key)
        .and_then(|v| parse_svg_nums(v).first().copied())
        .unwrap_or(default)
}

fn parse_svg_nums(s: &str) -> Vec<f32> {
    s.replace(',', " ")
        .split_whitespace()
        .filter_map(|tok| tok.trim_end_matches("px").parse::<f32>().ok())
        .filter(|v| v.is_finite())
        .collect()
}

fn parse_svg_paint(s: &str) -> SvgPaint {
    let t = s.trim();
    if t.eq_ignore_ascii_case("none") || t.eq_ignore_ascii_case("transparent") {
        return SvgPaint::None;
    }
    if t.eq_ignore_ascii_case("currentcolor") {
        return SvgPaint::Inherit;
    }
    Color::parse(t).map_or(SvgPaint::Inherit, SvgPaint::Color)
}

fn parse_cap(s: &str) -> LineCap {
    match s.trim().to_ascii_lowercase().as_str() {
        "round" => LineCap::Round,
        "square" => LineCap::Square,
        _ => LineCap::Butt,
    }
}

fn parse_join(s: &str) -> LineJoin {
    match s.trim().to_ascii_lowercase().as_str() {
        "round" => LineJoin::Round,
        "bevel" => LineJoin::Bevel,
        _ => LineJoin::Miter,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_inline_svg_icon() {
        let icon = r##"<svg viewBox="0 0 24 24" fill="none" stroke="#38BDF8" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9"/><path d="M9 12l2 2 4-4"/></svg>"##;
        let doc = parse_svg(icon).unwrap();
        assert_eq!(doc.view_box, [0.0, 0.0, 24.0, 24.0]);
        assert_eq!(doc.shapes.len(), 2);
        assert!(matches!(doc.shapes[0].stroke, SvgPaint::Color(_)));
        assert_eq!(doc.shapes[0].fill, SvgPaint::None);
    }
}
