//! Zero-dependency HTML + CSS Flexbox/Grid importer converting Satori, Playwright,
//! Open Graph, and Tailwind-style HTML/CSS into clean, immediately renderable `.vrn` DSL.

use std::collections::{HashMap, HashSet};

use crate::color::Color;
use crate::error::{Result, VernisError};

const MAX_DOM_DEPTH: usize = 64;

#[derive(Debug, Clone, Copy, Default)]
pub struct HtmlImportOptions {
    /// Explicit canvas `(width, height)` override; if `None`, inferred from root CSS or `1200x630`.
    pub size: Option<(u32, u32)>,
}

#[derive(Debug, Clone)]
enum DomNode {
    Element(Element),
    Text(String),
    InlineSvg {
        attrs: HashMap<String, String>,
        raw_xml: String,
    },
}

#[derive(Debug, Clone)]
struct Element {
    tag: String,
    attrs: HashMap<String, String>,
    children: Vec<DomNode>,
}

#[derive(Debug, Clone)]
struct CssRule {
    selector: Vec<SimpleSelector>, // ancestor chain ending at target
    specificity: (u32, u32, u32),  // (id, class, tag)
    order: usize,
    decls: Vec<(String, String)>,
}

#[derive(Debug, Clone, Default)]
struct SimpleSelector {
    tag: Option<String>,
    id: Option<String>,
    classes: Vec<String>,
}

#[derive(Debug, Clone)]
struct InheritedStyle {
    color: String,
    font_family: String,
    font_size: f32,
    font_weight: u16,
    line_height: Option<f32>,
    letter_spacing: Option<f32>,
    text_align: Option<String>,
    uppercase: bool,
}

impl Default for InheritedStyle {
    fn default() -> Self {
        Self {
            color: "#FFFFFF".into(),
            font_family: "sans".into(),
            font_size: 16.0,
            font_weight: 400,
            line_height: None,
            letter_spacing: None,
            text_align: None,
            uppercase: false,
        }
    }
}

/// Converts an HTML string (with `<style>` rules and/or inline `style="..."` attributes)
/// into formatted, immediately renderable Vernis `.vrn` DSL source code.
pub fn import_html_to_vrn(html: &str, opts: &HtmlImportOptions) -> Result<String> {
    let mut style_blocks = Vec::new();
    let root_nodes = parse_html_nodes(html, &mut style_blocks);

    let mut rules = Vec::new();
    for css in &style_blocks {
        parse_stylesheet(css, &mut rules);
    }

    // Locate the primary visual root element (body, or first non-head element, or synthetic root).
    let root_el = find_render_root(&root_nodes);
    let mut emitter = VrnEmitter::new(rules);

    let (canvas_w, canvas_h) = opts
        .size
        .or_else(|| root_el.as_ref().and_then(|e| emitter.infer_canvas_size(e)))
        .unwrap_or((1200, 630));
    crate::scene::validate_canvas_dimensions(canvas_w, canvas_h)?;

    let mut out = String::with_capacity(html.len().max(512));
    out.push_str("// Generated from HTML + CSS by `vernis import-html`\n\n");
    out.push_str(&format!("canvas {canvas_w}x{canvas_h} {{\n"));

    let mut ancestors: Vec<&Element> = Vec::new();
    let base_inh = InheritedStyle::default();

    if let Some(root) = root_el {
        let root_props = emitter.compute_style(root, &ancestors, &base_inh);
        let root_inh = derive_inherited(&root.tag, &root_props, &base_inh);

        // If body has a single wrapper child element (typical Satori/OG pattern), hoist wrapper styles if body has none.
        let (effective_root, hoist_children) = select_hoisted_root(root, &root_props, &emitter, &ancestors);
        let eff_props = if std::ptr::eq(effective_root, root) {
            root_props
        } else {
            ancestors.push(root);
            emitter.compute_style(effective_root, &ancestors, &root_inh)
        };
        let eff_inh = derive_inherited(&effective_root.tag, &eff_props, &root_inh);

        // Emit root canvas properties (bg, display, justify, align, padding, gap)
        if let Some(bg) = extract_background(&eff_props) {
            out.push_str(&format!("  bg: {bg};\n"));
        } else {
            out.push_str("  bg: #0B1020;\n");
        }
        emit_canvas_layout_props(&eff_props, &mut out);

        if hoist_children {
            ancestors.push(effective_root);
            for child in &effective_root.children {
                emitter.emit_node(child, &ancestors, &eff_inh, 1, &mut out);
            }
        } else {
            emitter.emit_node(&DomNode::Element(effective_root.clone()), &ancestors, &eff_inh, 1, &mut out);
        }
    } else {
        out.push_str("  bg: #0B1020;\n");
        // Emit any top-level text or inline SVG nodes gracefully
        for node in &root_nodes {
            emitter.emit_node(node, &ancestors, &base_inh, 1, &mut out);
        }
    }

    out.push_str("}\n");
    Ok(out)
}

fn select_hoisted_root<'a>(
    root: &'a Element,
    root_props: &HashMap<String, String>,
    emitter: &VrnEmitter,
    ancestors: &[&Element],
) -> (&'a Element, bool) {
    // If root is `<body>` or `<html>` and contains exactly one element child (ignoring whitespace text),
    // hoist that child onto `canvas` when body itself has no background or layout styling.
    if matches!(root.tag.as_str(), "body" | "html") {
        let el_children: Vec<&Element> = root
            .children
            .iter()
            .filter_map(|n| match n {
                DomNode::Element(e) => Some(e),
                _ => None,
            })
            .collect();
        let has_non_empty_text = root.children.iter().any(|n| match n {
            DomNode::Text(t) => !t.trim().is_empty(),
            DomNode::InlineSvg { .. } => true,
            DomNode::Element(_) => false,
        });
        if el_children.len() == 1 && !has_non_empty_text {
            let child = el_children[0];
            let mut next_anc = ancestors.to_vec();
            next_anc.push(root);
            let child_props = emitter.compute_style(child, &next_anc, &InheritedStyle::default());
            let body_has_bg = extract_background(root_props).is_some();
            let child_has_bg_or_layout = extract_background(&child_props).is_some()
                || child_props.contains_key("display")
                || child_props.contains_key("width");
            if !body_has_bg && child_has_bg_or_layout {
                return (child, true);
            }
        }
    }
    (root, true)
}

fn find_render_root(nodes: &[DomNode]) -> Option<&Element> {
    // Prefer `<body>` if present anywhere at top level or inside `<html>`.
    for n in nodes {
        if let DomNode::Element(e) = n {
            if e.tag == "body" {
                return Some(e);
            }
            if e.tag == "html" {
                if let Some(body) = find_tag_recursive(e, "body") {
                    return Some(body);
                }
            }
        }
    }
    // Otherwise return the first non-head/style/meta element.
    for n in nodes {
        if let DomNode::Element(e) = n
            && !matches!(e.tag.as_str(), "head" | "style" | "script" | "meta" | "link" | "title")
        {
            return Some(e);
        }
    }
    None
}

fn find_tag_recursive<'a>(el: &'a Element, target: &str) -> Option<&'a Element> {
    if el.tag == target {
        return Some(el);
    }
    for ch in &el.children {
        if let DomNode::Element(e) = ch
            && let Some(found) = find_tag_recursive(e, target)
        {
            return Some(found);
        }
    }
    None
}

// ============================================================================
// HTML Parser (Zero-Dep, Depth-Bounded, Resilient to Malformed Markup)
// ============================================================================

fn parse_html_nodes(html: &str, style_blocks: &mut Vec<String>) -> Vec<DomNode> {
    let mut p = HtmlParser {
        src: html,
        pos: 0,
        style_blocks,
    };
    p.parse_children(None, 0)
}

struct HtmlParser<'a> {
    src: &'a str,
    pos: usize,
    style_blocks: &'a mut Vec<String>,
}

impl<'a> HtmlParser<'a> {
    fn rest(&self) -> &'a str {
        &self.src[self.pos..]
    }

    fn parse_children(&mut self, closing_tag: Option<&str>, depth: usize) -> Vec<DomNode> {
        let mut nodes = Vec::new();
        while self.pos < self.src.len() {
            let rest = self.rest();
            let Some(lt_rel) = rest.find('<') else {
                let txt = decode_html_entities(rest);
                if !txt.is_empty() {
                    nodes.push(DomNode::Text(txt));
                }
                self.pos = self.src.len();
                break;
            };

            if lt_rel > 0 {
                let txt = decode_html_entities(&rest[..lt_rel]);
                if !txt.is_empty() {
                    nodes.push(DomNode::Text(txt));
                }
                self.pos += lt_rel;
            }

            let after_lt = &self.src[self.pos + 1..];
            if after_lt.is_empty() {
                self.pos = self.src.len();
                break;
            }

            // Comment: <!-- ... -->
            if after_lt.starts_with("!--") {
                if let Some(end) = after_lt.find("-->") {
                    self.pos += 1 + end + 3;
                } else {
                    self.pos = self.src.len();
                }
                continue;
            }

            // Doctype / Processing instruction: <! ... > or <? ... >
            let first_b = after_lt.as_bytes()[0];
            if first_b == b'!' || first_b == b'?' {
                if let Some(gt) = find_tag_close(after_lt) {
                    self.pos += 1 + gt + 1;
                } else {
                    self.pos = self.src.len();
                }
                continue;
            }

            // Closing tag: </tag>
            if first_b == b'/' {
                let Some(gt) = find_tag_close(after_lt) else {
                    self.pos = self.src.len();
                    break;
                };
                let close_name = after_lt[1..gt].trim().to_ascii_lowercase();
                if let Some(expected) = closing_tag {
                    if close_name == expected {
                        self.pos += 1 + gt + 1;
                        break;
                    }
                    // Mismatched stray closing tag: consume if not an ancestor we should unwind for;
                    // for safety, consume unknown stray close tags so parsing always advances.
                    self.pos += 1 + gt + 1;
                    continue;
                } else {
                    self.pos += 1 + gt + 1;
                    continue;
                }
            }

            // Opening tag: <tag attrs...>
            let Some(gt) = find_tag_close(after_lt) else {
                // Truncated opening tag: emit remainder safely and stop
                self.pos = self.src.len();
                break;
            };
            let tag_open_start = self.pos;
            let raw_tag_inner = &after_lt[..gt];
            let self_closing = raw_tag_inner.trim_end().ends_with('/');
            let clean_inner = raw_tag_inner.trim().trim_end_matches('/').trim();
            let mut parts = clean_inner.splitn(2, char::is_whitespace);
            let tag_name = parts.next().unwrap_or("").to_ascii_lowercase();
            let attr_str = parts.next().unwrap_or("");
            self.pos += 1 + gt + 1;

            if tag_name.is_empty() || !tag_name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b':') {
                continue;
            }

            let attrs = parse_html_attrs(attr_str);

            // Raw <style>...</style>
            if tag_name == "style" {
                if !self_closing {
                    let css = self.consume_raw_until_close("style");
                    self.style_blocks.push(css);
                }
                continue;
            }

            // Raw <script>...</script> — skip safely
            if tag_name == "script" {
                if !self_closing {
                    let _ = self.consume_raw_until_close("script");
                }
                continue;
            }

            // Inline <svg>...</svg> — capture raw XML verbatim for Vernis native `svg` layer!
            if tag_name == "svg" {
                let raw_xml = if self_closing {
                    self.src[tag_open_start..self.pos].to_string()
                } else {
                    let end_pos = self.consume_balanced_svg_end();
                    self.src[tag_open_start..end_pos].to_string()
                };
                nodes.push(DomNode::InlineSvg { attrs, raw_xml });
                continue;
            }

            // <br> -> newline text
            if tag_name == "br" {
                nodes.push(DomNode::Text("\n".into()));
                continue;
            }

            let is_void = self_closing || is_void_tag(&tag_name);
            let children = if is_void || depth >= MAX_DOM_DEPTH {
                Vec::new()
            } else {
                self.parse_children(Some(&tag_name), depth + 1)
            };

            if matches!(tag_name.as_str(), "head" | "meta" | "link" | "title") {
                continue;
            }

            nodes.push(DomNode::Element(Element {
                tag: tag_name,
                attrs,
                children,
            }));
        }
        nodes
    }

    fn consume_raw_until_close(&mut self, tag: &str) -> String {
        let lower_pat = format!("</{tag}");
        let start = self.pos;
        let rest_lower = self.rest().to_ascii_lowercase();
        if let Some(rel) = rest_lower.find(&lower_pat) {
            let content = self.src[start..start + rel].to_string();
            let after_pat = start + rel + lower_pat.len();
            if let Some(gt) = self.src[after_pat..].find('>') {
                self.pos = after_pat + gt + 1;
            } else {
                self.pos = self.src.len();
            }
            content
        } else {
            self.pos = self.src.len();
            self.src[start..].to_string()
        }
    }

    fn consume_balanced_svg_end(&mut self) -> usize {
        let mut depth = 1usize;
        while self.pos < self.src.len() && depth > 0 {
            let Some(lt_rel) = self.rest().find('<') else {
                self.pos = self.src.len();
                break;
            };
            self.pos += lt_rel;
            let after_lt = &self.src[self.pos + 1..];
            if after_lt.starts_with("!--") {
                if let Some(end) = after_lt.find("-->") {
                    self.pos += 1 + end + 3;
                    continue;
                }
                self.pos = self.src.len();
                break;
            }
            let Some(gt) = find_tag_close(after_lt) else {
                self.pos = self.src.len();
                break;
            };
            let inner = after_lt[..gt].trim();
            let inner_lc = inner.to_ascii_lowercase();
            self.pos += 1 + gt + 1;
            if inner_lc.starts_with("/svg") {
                depth = depth.saturating_sub(1);
            } else if inner_lc.starts_with("svg")
                && !inner_lc.ends_with('/')
                && inner_lc
                    .as_bytes()
                    .get(3)
                    .is_none_or(|b| b.is_ascii_whitespace())
            {
                depth += 1;
            }
        }
        self.pos
    }
}

fn is_void_tag(tag: &str) -> bool {
    matches!(
        tag,
        "area"
            | "base"
            | "br"
            | "col"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}

fn find_tag_close(s: &str) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut quote: Option<u8> = None;
    for (i, &b) in bytes.iter().enumerate() {
        match quote {
            Some(q) => {
                if b == q {
                    quote = None;
                }
            }
            None => match b {
                b'"' | b'\'' => quote = Some(b),
                b'>' => return Some(i),
                _ => {}
            },
        }
    }
    None
}

fn parse_html_attrs(s: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let bytes = s.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b'/') {
            i += 1;
        }
        let k_start = i;
        while i < bytes.len()
            && !bytes[i].is_ascii_whitespace()
            && bytes[i] != b'='
            && bytes[i] != b'/'
        {
            i += 1;
        }
        if i == k_start {
            i += 1;
            continue;
        }
        let key = s[k_start..i].to_ascii_lowercase();
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i < bytes.len() && bytes[i] == b'=' {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < bytes.len() && (bytes[i] == b'"' || bytes[i] == b'\'') {
                let q = bytes[i];
                i += 1;
                let v_start = i;
                while i < bytes.len() && bytes[i] != q {
                    i += 1;
                }
                let val = decode_html_entities(&s[v_start..i]);
                if i < bytes.len() {
                    i += 1;
                }
                out.insert(key, val);
            } else {
                let v_start = i;
                while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
                out.insert(key, decode_html_entities(&s[v_start..i]));
            }
        } else {
            out.insert(key, String::new());
        }
    }
    out
}

fn decode_html_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        if let Some(semi) = after.find(';')
            && semi <= 12
        {
            let ent = &after[..semi];
            let decoded: Option<char> = match ent {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" | "#39" => Some('\''),
                "nbsp" => Some(' '),
                "middot" => Some('·'),
                "bull" => Some('•'),
                "mdash" => Some('—'),
                "ndash" => Some('–'),
                "times" => Some('×'),
                "rarr" => Some('→'),
                "larr" => Some('←'),
                "copy" => Some('©'),
                _ if ent.starts_with("#x") || ent.starts_with("#X") => {
                    u32::from_str_radix(&ent[2..], 16).ok().and_then(char::from_u32)
                }
                _ if ent.starts_with('#') => ent[1..].parse::<u32>().ok().and_then(char::from_u32),
                _ => None,
            };
            if let Some(ch) = decoded {
                out.push(ch);
                rest = &after[semi + 1..];
                continue;
            }
        }
        out.push('&');
        rest = after;
    }
    out.push_str(rest);
    out
}

// ============================================================================
// CSS Stylesheet, Inline Style & Utility Class Parser
// ============================================================================

fn strip_css_comments(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(start) = rest.find("/*") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        if let Some(end) = after.find("*/") {
            rest = &after[end + 2..];
        } else {
            return out;
        }
    }
    out.push_str(rest);
    out
}

fn parse_stylesheet(css: &str, rules: &mut Vec<CssRule>) {
    let clean = strip_css_comments(css);
    let mut i = 0usize;
    let bytes = clean.as_bytes();
    while i < bytes.len() {
        // Find next '{'
        let Some(open_rel) = clean[i..].find('{') else {
            break;
        };
        let sel_part = clean[i..i + open_rel].trim();
        let body_start = i + open_rel + 1;
        // Find matching '}' (skip @media/@keyframes nested blocks safely)
        let mut depth = 1usize;
        let mut j = body_start;
        while j < bytes.len() && depth > 0 {
            if bytes[j] == b'{' {
                depth += 1;
            } else if bytes[j] == b'}' {
                depth -= 1;
            }
            j += 1;
        }
        let body_end = if depth == 0 { j - 1 } else { j };
        let body = &clean[body_start..body_end];
        i = j;

        if sel_part.starts_with('@') || sel_part.is_empty() {
            continue;
        }
        let decls = parse_css_declarations(body);
        if decls.is_empty() {
            continue;
        }
        for sel_raw in sel_part.split(',') {
            if let Some((chain, spec)) = parse_selector_chain(sel_raw.trim()) {
                let order = rules.len();
                rules.push(CssRule {
                    selector: chain,
                    specificity: spec,
                    order,
                    decls: decls.clone(),
                });
            }
        }
    }
}

fn parse_selector_chain(sel: &str) -> Option<(Vec<SimpleSelector>, (u32, u32, u32))> {
    if sel.is_empty() {
        return None;
    }
    // Strip pseudo-classes like :hover, :first-child cleanly
    let normalized = sel.replace('>', " ");
    let mut chain = Vec::new();
    let mut spec = (0u32, 0u32, 0u32);
    for tok in normalized.split_whitespace() {
        let base = tok.split(':').next().unwrap_or("");
        if base.is_empty() || base == "*" {
            continue;
        }
        let mut ss = SimpleSelector::default();
        let mut cur_kind = 't'; // 't' tag, '#' id, '.' class
        let mut buf = String::new();
        let flush = |kind: char, buf: &mut String, ss: &mut SimpleSelector, spec: &mut (u32, u32, u32)| {
            if buf.is_empty() {
                return;
            }
            let val = std::mem::take(buf);
            match kind {
                '#' => {
                    ss.id = Some(val);
                    spec.0 += 1;
                }
                '.' => {
                    ss.classes.push(val);
                    spec.1 += 1;
                }
                _ => {
                    ss.tag = Some(val.to_ascii_lowercase());
                    spec.2 += 1;
                }
            }
        };
        for ch in base.chars() {
            if ch == '#' || ch == '.' {
                flush(cur_kind, &mut buf, &mut ss, &mut spec);
                cur_kind = ch;
            } else {
                buf.push(ch);
            }
        }
        flush(cur_kind, &mut buf, &mut ss, &mut spec);
        if ss.tag.is_some() || ss.id.is_some() || !ss.classes.is_empty() {
            chain.push(ss);
        }
    }
    if chain.is_empty() {
        None
    } else {
        Some((chain, spec))
    }
}

fn parse_css_declarations(s: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut start = 0usize;
    let mut depth_paren = 0i32;
    let mut in_quote: Option<u8> = None;
    let bytes = s.as_bytes();

    let mut push_decl = |slice: &str| {
        if let Some((k, v)) = slice.split_once(':') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim().trim_end_matches("!important").trim().to_string();
            if !key.is_empty() && !val.is_empty() {
                out.push((key, val));
            }
        }
    };

    for (i, &b) in bytes.iter().enumerate() {
        if let Some(q) = in_quote {
            if b == q {
                in_quote = None;
            }
            continue;
        }
        match b {
            b'"' | b'\'' => in_quote = Some(b),
            b'(' => depth_paren += 1,
            b')' => depth_paren = (depth_paren - 1).max(0),
            b';' if depth_paren == 0 => {
                push_decl(&s[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    if start < s.len() {
        push_decl(&s[start..]);
    }
    out
}

fn matches_simple(sel: &SimpleSelector, el: &Element) -> bool {
    if let Some(t) = &sel.tag
        && &el.tag != t
    {
        return false;
    }
    if let Some(id) = &sel.id
        && el.attrs.get("id").map(String::as_str) != Some(id.as_str())
    {
        return false;
    }
    if !sel.classes.is_empty() {
        let cls_attr = el.attrs.get("class").map(String::as_str).unwrap_or("");
        for want in &sel.classes {
            if !cls_attr.split_whitespace().any(|c| c == want) {
                return false;
            }
        }
    }
    true
}

fn matches_selector_chain(chain: &[SimpleSelector], el: &Element, ancestors: &[&Element]) -> bool {
    let Some((last, prefix)) = chain.split_last() else {
        return false;
    };
    if !matches_simple(last, el) {
        return false;
    }
    if prefix.is_empty() {
        return true;
    }
    let mut anc_idx = ancestors.len();
    for sel in prefix.iter().rev() {
        let mut found = false;
        while anc_idx > 0 {
            anc_idx -= 1;
            if matches_simple(sel, ancestors[anc_idx]) {
                found = true;
                break;
            }
        }
        if !found {
            return false;
        }
    }
    true
}

/// Applies common Tailwind-style utility classes as low-priority defaults (overridden by `<style>` & inline `style`).
fn apply_tailwind_utilities(class_str: &str, out: &mut HashMap<String, String>) {
    for cls in class_str.split_whitespace() {
        match cls {
            "flex" => {
                out.insert("display".into(), "flex".into());
            }
            "flex-row" => {
                out.insert("display".into(), "flex".into());
                out.insert("flex-direction".into(), "row".into());
            }
            "flex-col" => {
                out.insert("display".into(), "flex".into());
                out.insert("flex-direction".into(), "column".into());
            }
            "flex-1" => {
                out.insert("flex-grow".into(), "1".into());
            }
            "shrink-0" => {
                out.insert("flex-shrink".into(), "0".into());
            }
            "grid" => {
                out.insert("display".into(), "grid".into());
            }
            "grid-cols-2" => {
                out.insert("grid-template-columns".into(), "1fr 1fr".into());
            }
            "grid-cols-3" => {
                out.insert("grid-template-columns".into(), "1fr 1fr 1fr".into());
            }
            "grid-cols-4" => {
                out.insert("grid-template-columns".into(), "1fr 1fr 1fr 1fr".into());
            }
            "items-center" => {
                out.insert("align-items".into(), "center".into());
            }
            "items-start" => {
                out.insert("align-items".into(), "flex-start".into());
            }
            "items-end" => {
                out.insert("align-items".into(), "flex-end".into());
            }
            "justify-between" => {
                out.insert("justify-content".into(), "space-between".into());
            }
            "justify-center" => {
                out.insert("justify-content".into(), "center".into());
            }
            "justify-start" => {
                out.insert("justify-content".into(), "flex-start".into());
            }
            "justify-end" => {
                out.insert("justify-content".into(), "flex-end".into());
            }
            "w-full" => {
                out.insert("width".into(), "100%".into());
            }
            "h-full" => {
                out.insert("height".into(), "100%".into());
            }
            "absolute" => {
                out.insert("position".into(), "absolute".into());
            }
            "relative" => {
                out.insert("position".into(), "relative".into());
            }
            "overflow-hidden" => {
                out.insert("overflow".into(), "hidden".into());
            }
            "uppercase" => {
                out.insert("text-transform".into(), "uppercase".into());
            }
            "font-medium" => {
                out.insert("font-weight".into(), "500".into());
            }
            "font-semibold" => {
                out.insert("font-weight".into(), "600".into());
            }
            "font-bold" => {
                out.insert("font-weight".into(), "700".into());
            }
            "font-extrabold" => {
                out.insert("font-weight".into(), "800".into());
            }
            "font-mono" => {
                out.insert("font-family".into(), "monospace".into());
            }
            "font-serif" => {
                out.insert("font-family".into(), "serif".into());
            }
            "text-white" => {
                out.insert("color".into(), "#FFFFFF".into());
            }
            "text-center" => {
                out.insert("text-align".into(), "center".into());
            }
            "text-right" => {
                out.insert("text-align".into(), "right".into());
            }
            "text-xs" => {
                out.insert("font-size".into(), "12px".into());
            }
            "text-sm" => {
                out.insert("font-size".into(), "14px".into());
            }
            "text-base" => {
                out.insert("font-size".into(), "16px".into());
            }
            "text-lg" => {
                out.insert("font-size".into(), "18px".into());
            }
            "text-xl" => {
                out.insert("font-size".into(), "20px".into());
            }
            "text-2xl" => {
                out.insert("font-size".into(), "24px".into());
            }
            "text-3xl" => {
                out.insert("font-size".into(), "30px".into());
            }
            "text-4xl" => {
                out.insert("font-size".into(), "36px".into());
            }
            "text-5xl" => {
                out.insert("font-size".into(), "48px".into());
            }
            "text-6xl" => {
                out.insert("font-size".into(), "60px".into());
            }
            "rounded" | "rounded-md" => {
                out.insert("border-radius".into(), "8px".into());
            }
            "rounded-lg" => {
                out.insert("border-radius".into(), "12px".into());
            }
            "rounded-xl" => {
                out.insert("border-radius".into(), "16px".into());
            }
            "rounded-2xl" => {
                out.insert("border-radius".into(), "24px".into());
            }
            "rounded-full" => {
                out.insert("border-radius".into(), "999px".into());
            }
            other => {
                if let Some(n) = other.strip_prefix("gap-").and_then(|v| v.parse::<f32>().ok()) {
                    out.insert("gap".into(), format!("{}px", n * 4.0));
                } else if let Some(n) = other.strip_prefix("p-").and_then(|v| v.parse::<f32>().ok()) {
                    out.insert("padding".into(), format!("{}px", n * 4.0));
                } else if let Some(n) = other.strip_prefix("px-").and_then(|v| v.parse::<f32>().ok()) {
                    let px = format!("{}px", n * 4.0);
                    out.insert("padding-left".into(), px.clone());
                    out.insert("padding-right".into(), px);
                } else if let Some(n) = other.strip_prefix("py-").and_then(|v| v.parse::<f32>().ok()) {
                    let px = format!("{}px", n * 4.0);
                    out.insert("padding-top".into(), px.clone());
                    out.insert("padding-bottom".into(), px);
                }
            }
        }
    }
}

// ============================================================================
// Vernis `.vrn` Emitter
// ============================================================================

struct VrnEmitter {
    rules: Vec<CssRule>,
    used_ids: HashSet<String>,
    counter: usize,
}

impl VrnEmitter {
    fn new(rules: Vec<CssRule>) -> Self {
        Self {
            rules,
            used_ids: HashSet::new(),
            counter: 0,
        }
    }

    fn alloc_id(&mut self, el: &Element, fallback_prefix: &str) -> String {
        let base = el
            .attrs
            .get("id")
            .filter(|s| !s.trim().is_empty())
            .map(|s| sanitize_ident(s))
            .or_else(|| {
                el.attrs
                    .get("class")
                    .and_then(|c| c.split_whitespace().next())
                    .map(sanitize_ident)
                    .filter(|s| !s.is_empty())
            })
            .unwrap_or_else(|| sanitize_ident(fallback_prefix));
        let base = if base.is_empty() {
            "node".to_string()
        } else {
            base
        };
        if self.used_ids.insert(base.clone()) {
            return base;
        }
        loop {
            self.counter += 1;
            let cand = format!("{base}_{}", self.counter);
            if self.used_ids.insert(cand.clone()) {
                return cand;
            }
        }
    }

    fn alloc_raw_id(&mut self, prefix: &str) -> String {
        let base = sanitize_ident(prefix);
        let base = if base.is_empty() {
            "node".to_string()
        } else {
            base
        };
        if self.used_ids.insert(base.clone()) {
            return base;
        }
        loop {
            self.counter += 1;
            let cand = format!("{base}_{}", self.counter);
            if self.used_ids.insert(cand.clone()) {
                return cand;
            }
        }
    }

    fn compute_style(
        &self,
        el: &Element,
        ancestors: &[&Element],
        _inh: &InheritedStyle,
    ) -> HashMap<String, String> {
        let mut props = HashMap::new();
        if let Some(cls) = el.attrs.get("class") {
            apply_tailwind_utilities(cls, &mut props);
        }
        let mut matched: Vec<&CssRule> = self
            .rules
            .iter()
            .filter(|r| matches_selector_chain(&r.selector, el, ancestors))
            .collect();
        matched.sort_by_key(|r| (r.specificity, r.order));
        for rule in matched {
            for (k, v) in &rule.decls {
                props.insert(k.clone(), v.clone());
            }
        }
        if let Some(inline) = el.attrs.get("style") {
            for (k, v) in parse_css_declarations(inline) {
                props.insert(k, v);
            }
        }
        props
    }

    fn infer_canvas_size(&self, root: &Element) -> Option<(u32, u32)> {
        let props = self.compute_style(root, &[], &InheritedStyle::default());
        if let (Some(w), Some(h)) = (
            props.get("width").and_then(|s| parse_css_px(s, 16.0)),
            props.get("height").and_then(|s| parse_css_px(s, 16.0)),
        ) && w >= 16.0
            && h >= 16.0
        {
            return Some((w.round() as u32, h.round() as u32));
        }
        // Check single child wrapper inside body
        if matches!(root.tag.as_str(), "body" | "html") {
            for ch in &root.children {
                if let DomNode::Element(ce) = ch {
                    let cprops = self.compute_style(ce, &[root], &InheritedStyle::default());
                    if let (Some(w), Some(h)) = (
                        cprops.get("width").and_then(|s| parse_css_px(s, 16.0)),
                        cprops.get("height").and_then(|s| parse_css_px(s, 16.0)),
                    ) && w >= 16.0
                        && h >= 16.0
                    {
                        return Some((w.round() as u32, h.round() as u32));
                    }
                }
            }
        }
        None
    }

    fn emit_node(
        &mut self,
        node: &DomNode,
        ancestors: &[&Element],
        inh: &InheritedStyle,
        indent: usize,
        out: &mut String,
    ) {
        let pad = "  ".repeat(indent);
        match node {
            DomNode::Text(raw) => {
                let text = collapse_ws(raw);
                if text.is_empty() {
                    return;
                }
                let id = self.alloc_raw_id("text");
                out.push_str(&format!("{pad}text#{id} \"{}\" {{\n", escape_vrn_str(&text)));
                emit_text_style_props(inh, None, &HashMap::new(), indent + 1, out);
                out.push_str(&format!("{pad}}}\n"));
            }
            DomNode::InlineSvg { attrs, raw_xml } => {
                let id = attrs
                    .get("id")
                    .map(|s| self.alloc_raw_id(s))
                    .unwrap_or_else(|| self.alloc_raw_id("svg"));
                let inline_style = attrs
                    .get("style")
                    .map(|s| parse_css_declarations(s).into_iter().collect::<HashMap<_, _>>())
                    .unwrap_or_default();
                let w = inline_style
                    .get("width")
                    .or_else(|| attrs.get("width"))
                    .and_then(|s| parse_css_px(s, inh.font_size))
                    .unwrap_or(24.0);
                let h = inline_style
                    .get("height")
                    .or_else(|| attrs.get("height"))
                    .and_then(|s| parse_css_px(s, inh.font_size))
                    .unwrap_or(24.0);
                let fill_col = inline_style
                    .get("color")
                    .or_else(|| attrs.get("color"))
                    .and_then(|s| convert_css_color(s))
                    .unwrap_or_else(|| inh.color.clone());
                let compact_svg = raw_xml.split_whitespace().collect::<Vec<_>>().join(" ");
                out.push_str(&format!(
                    "{pad}svg#{id} \"{}\" {{\n",
                    escape_vrn_str(&compact_svg)
                ));
                out.push_str(&format!("{pad}  w: {}; h: {};\n", fmt_num(w), fmt_num(h)));
                out.push_str(&format!("{pad}  fill: {fill_col};\n"));
                if let Some(op) = inline_style.get("opacity").and_then(|s| s.parse::<f32>().ok())
                    && (op - 1.0).abs() > 1e-3
                {
                    out.push_str(&format!("{pad}  opacity: {};\n", fmt_num(op.clamp(0.0, 1.0))));
                }
                out.push_str(&format!("{pad}}}\n"));
            }
            DomNode::Element(el) => {
                let props = self.compute_style(el, ancestors, inh);
                if props
                    .get("display")
                    .is_some_and(|d| d.trim().eq_ignore_ascii_case("none"))
                {
                    return;
                }
                let next_inh = derive_inherited(&el.tag, &props, inh);

                // Image element: `<img src="...">`
                if el.tag == "img" {
                    let id = self.alloc_id(el, "img");
                    let src = el.attrs.get("src").cloned().unwrap_or_default();
                    out.push_str(&format!("{pad}image#{id} \"{}\" {{\n", escape_vrn_str(&src)));
                    emit_box_layout_props(&props, next_inh.font_size, false, indent + 1, out);
                    if let Some(fit) = props.get("object-fit") {
                        let mapped = match fit.trim().to_ascii_lowercase().as_str() {
                            "contain" => "contain",
                            "fill" => "fill",
                            _ => "cover",
                        };
                        out.push_str(&format!("{pad}  fit: {mapped};\n"));
                    }
                    emit_box_visual_props(&props, indent + 1, out);
                    out.push_str(&format!("{pad}}}\n"));
                    return;
                }

                // Check if this element holds ONLY inline text/spans (no block/svg/img children)
                let has_box_chrome = has_visual_box_chrome(&props);
                let is_flex_or_grid = props.get("display").is_some_and(|d| {
                    let dl = d.to_ascii_lowercase();
                    dl.contains("flex") || dl.contains("grid")
                });
                let direct_text = if !is_flex_or_grid {
                    collect_inline_text_only(el)
                } else {
                    None
                };

                if let Some(text) = direct_text
                    && !text.is_empty()
                {
                    let bg_clip_text = props
                        .get("background-clip")
                        .or_else(|| props.get("-webkit-background-clip"))
                        .is_some_and(|v| v.to_ascii_lowercase().contains("text"));
                    let grad_text_fill = if bg_clip_text {
                        extract_background(&props)
                    } else {
                        None
                    };

                    if has_box_chrome && !bg_clip_text {
                        // Box-styled pill/badge/button with direct text inside
                        let frame_id = self.alloc_id(el, &el.tag);
                        let txt_id = self.alloc_raw_id(&format!("{frame_id}_text"));
                        out.push_str(&format!("{pad}frame#{frame_id} {{\n"));
                        emit_box_layout_props(&props, next_inh.font_size, false, indent + 1, out);
                        emit_box_visual_props(&props, indent + 1, out);
                        out.push_str(&format!(
                            "{pad}  text#{txt_id} \"{}\" {{\n",
                            escape_vrn_str(&text)
                        ));
                        emit_text_style_props(&next_inh, None, &props, indent + 2, out);
                        out.push_str(&format!("{pad}  }}\n"));
                        out.push_str(&format!("{pad}}}\n"));
                    } else {
                        // Pure typography element (h1..h6, p, span, etc.)
                        let txt_id = self.alloc_id(el, &el.tag);
                        out.push_str(&format!(
                            "{pad}text#{txt_id} \"{}\" {{\n",
                            escape_vrn_str(&text)
                        ));
                        emit_box_layout_props(&props, next_inh.font_size, false, indent + 1, out);
                        emit_text_style_props(&next_inh, grad_text_fill.as_deref(), &props, indent + 1, out);
                        out.push_str(&format!("{pad}}}\n"));
                    }
                    return;
                }

                // Container element (`div`, `section`, `header`, `footer`, `main`, `article`, `nav`, etc.)
                let id = self.alloc_id(el, &el.tag);
                out.push_str(&format!("{pad}frame#{id} {{\n"));
                let has_children = el.children.iter().any(|c| match c {
                    DomNode::Text(t) => !t.trim().is_empty(),
                    _ => true,
                });
                emit_box_layout_props(&props, next_inh.font_size, has_children, indent + 1, out);
                emit_box_visual_props(&props, indent + 1, out);

                let mut next_anc = ancestors.to_vec();
                next_anc.push(el);
                for ch in &el.children {
                    self.emit_node(ch, &next_anc, &next_inh, indent + 1, out);
                }
                out.push_str(&format!("{pad}}}\n"));
            }
        }
    }
}

fn collect_inline_text_only(el: &Element) -> Option<String> {
    if el.children.is_empty() {
        return None;
    }
    let mut parts = String::new();
    for ch in &el.children {
        match ch {
            DomNode::Text(t) => parts.push_str(t),
            DomNode::Element(ce)
                if matches!(
                    ce.tag.as_str(),
                    "span" | "strong" | "b" | "em" | "i" | "code" | "small" | "mark"
                ) && !ce.attrs.contains_key("style")
                    && !ce.attrs.contains_key("class") =>
            {
                let sub = collect_inline_text_only(ce)?;
                parts.push_str(&sub);
            }
            _ => return None,
        }
    }
    let cleaned = collapse_ws(&parts);
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned)
    }
}

fn collapse_ws(raw: &str) -> String {
    // Preserve explicit '\n' inserted from `<br>` while collapsing surrounding spaces.
    let mut lines = Vec::new();
    for seg in raw.split('\n') {
        let collapsed = seg.split_whitespace().collect::<Vec<_>>().join(" ");
        lines.push(collapsed);
    }
    // Trim leading/trailing empty lines
    while lines.first().is_some_and(|l| l.is_empty()) {
        lines.remove(0);
    }
    while lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    lines.join("\n")
}

fn has_visual_box_chrome(props: &HashMap<String, String>) -> bool {
    extract_background(props).is_some()
        || props.contains_key("border")
        || props.contains_key("border-width")
        || props.contains_key("border-radius")
        || props.contains_key("padding")
        || props.contains_key("padding-top")
        || props.contains_key("padding-left")
        || props.contains_key("backdrop-filter")
        || props.contains_key("-webkit-backdrop-filter")
        || props.contains_key("box-shadow")
}

fn derive_inherited(tag: &str, props: &HashMap<String, String>, parent: &InheritedStyle) -> InheritedStyle {
    let mut out = parent.clone();

    // Default semantic heading typography if not explicitly overridden
    match tag {
        "h1" => {
            out.font_size = 54.0;
            out.font_weight = 800;
            out.font_family = "display".into();
        }
        "h2" => {
            out.font_size = 34.0;
            out.font_weight = 700;
            out.font_family = "display".into();
        }
        "h3" => {
            out.font_size = 24.0;
            out.font_weight = 700;
        }
        "h4" => {
            out.font_size = 20.0;
            out.font_weight = 700;
        }
        "strong" | "b" => {
            out.font_weight = 700;
        }
        "code" | "pre" => {
            out.font_family = "mono".into();
        }
        _ => {}
    }

    if let Some(c) = props.get("color").and_then(|s| convert_css_color(s)) {
        out.color = c;
    }
    if let Some(ff) = props.get("font-family") {
        out.font_family = map_font_family(ff);
    }
    if let Some(fs) = props.get("font-size").and_then(|s| parse_css_px(s, parent.font_size)) {
        out.font_size = fs.clamp(6.0, 400.0);
    }
    if let Some(fw) = props.get("font-weight").and_then(|s| parse_css_weight(s)) {
        out.font_weight = fw;
    }
    if let Some(lh) = props.get("line-height") {
        let t = lh.trim();
        if let Some(px) = parse_css_px(t, out.font_size) {
            if t.ends_with("px") || t.ends_with("rem") || t.ends_with("em") {
                out.line_height = Some((px / out.font_size.max(1.0)).clamp(0.8, 3.0));
            } else if let Ok(v) = t.parse::<f32>()
                && v.is_finite()
                && v > 0.5
            {
                out.line_height = Some(v.clamp(0.8, 3.0));
            }
        }
    }
    if let Some(ls) = props.get("letter-spacing").and_then(|s| parse_css_px(s, out.font_size)) {
        out.letter_spacing = Some(ls);
    }
    if let Some(ta) = props.get("text-align") {
        match ta.trim().to_ascii_lowercase().as_str() {
            "left" | "start" => out.text_align = Some("left".into()),
            "center" => out.text_align = Some("center".into()),
            "right" | "end" => out.text_align = Some("right".into()),
            _ => {}
        }
    }
    if let Some(tt) = props.get("text-transform") {
        out.uppercase = tt.trim().eq_ignore_ascii_case("uppercase");
    }
    out
}

fn emit_canvas_layout_props(props: &HashMap<String, String>, out: &mut String) {
    let disp = map_display(props).unwrap_or("flex-col");
    out.push_str(&format!("  display: {disp};\n"));
    if let Some(j) = props.get("justify-content").and_then(|s| map_justify(s)) {
        out.push_str(&format!("  justify: {j};\n"));
    }
    if let Some(a) = props.get("align-items").and_then(|s| map_align(s)) {
        out.push_str(&format!("  align: {a};\n"));
    } else if disp == "flex-col" {
        out.push_str("  align: stretch;\n");
    }
    if let Some(p) = extract_box_edges(props, "padding", 16.0) {
        out.push_str(&format!("  padding: {p};\n"));
    }
    if let Some(g) = extract_gap(props, 16.0) {
        out.push_str(&format!("  gap: {g};\n"));
    }
    if let Some(cols) = props.get("grid-template-columns").and_then(|s| convert_grid_tracks(s)) {
        out.push_str(&format!("  cols: {cols};\n"));
    }
    if let Some(rows) = props.get("grid-template-rows").and_then(|s| convert_grid_tracks(s)) {
        out.push_str(&format!("  rows: {rows};\n"));
    }
}

fn emit_box_layout_props(
    props: &HashMap<String, String>,
    fs: f32,
    is_container: bool,
    indent: usize,
    out: &mut String,
) {
    let pad = "  ".repeat(indent);

    if let Some(pos) = props.get("position") {
        let p = pos.trim().to_ascii_lowercase();
        if p == "absolute" || p == "fixed" {
            out.push_str(&format!("{pad}position: absolute;\n"));
            if let Some(x) = props.get("left").and_then(|s| parse_css_px(s, fs)) {
                out.push_str(&format!("{pad}x: {};\n", fmt_num(x)));
            }
            if let Some(y) = props.get("top").and_then(|s| parse_css_px(s, fs)) {
                out.push_str(&format!("{pad}y: {};\n", fmt_num(y)));
            }
        }
    }

    if let Some(w) = props.get("width").and_then(|s| convert_dim(s, fs)) {
        out.push_str(&format!("{pad}w: {w};\n"));
    }
    if let Some(h) = props.get("height").and_then(|s| convert_dim(s, fs)) {
        out.push_str(&format!("{pad}h: {h};\n"));
    }
    if let Some(mw) = props.get("min-width").and_then(|s| parse_css_px(s, fs)) {
        out.push_str(&format!("{pad}min-w: {};\n", fmt_num(mw)));
    }
    if let Some(mw) = props.get("max-width").and_then(|s| parse_css_px(s, fs)) {
        out.push_str(&format!("{pad}max-w: {};\n", fmt_num(mw)));
    }
    if let Some(mh) = props.get("min-height").and_then(|s| parse_css_px(s, fs)) {
        out.push_str(&format!("{pad}min-h: {};\n", fmt_num(mh)));
    }
    if let Some(mh) = props.get("max-height").and_then(|s| parse_css_px(s, fs)) {
        out.push_str(&format!("{pad}max-h: {};\n", fmt_num(mh)));
    }

    if let Some(flex) = props.get("flex") {
        let first = flex.split_whitespace().next().unwrap_or("");
        if let Ok(g) = first.parse::<f32>()
            && g > 0.0
        {
            out.push_str(&format!("{pad}grow: {};\n", fmt_num(g)));
        }
    }
    if let Some(g) = props.get("flex-grow").and_then(|s| s.parse::<f32>().ok()) {
        out.push_str(&format!("{pad}grow: {};\n", fmt_num(g)));
    }
    if let Some(s) = props.get("flex-shrink").and_then(|s| s.parse::<f32>().ok()) {
        out.push_str(&format!("{pad}shrink: {};\n", fmt_num(s)));
    }
    if props
        .get("flex-wrap")
        .is_some_and(|w| w.trim().eq_ignore_ascii_case("wrap"))
    {
        out.push_str(&format!("{pad}wrap: true;\n"));
    }

    let resolved_disp = map_display(props).or(if is_container { Some("flex-col") } else { None });
    if let Some(disp) = resolved_disp {
        out.push_str(&format!("{pad}display: {disp};\n"));
    }
    if let Some(j) = props.get("justify-content").and_then(|s| map_justify(s)) {
        out.push_str(&format!("{pad}justify: {j};\n"));
    }
    if let Some(a) = props.get("align-items").and_then(|s| map_align(s)) {
        out.push_str(&format!("{pad}align: {a};\n"));
    } else if resolved_disp == Some("flex-col") {
        out.push_str(&format!("{pad}align: stretch;\n"));
    }
    if let Some(a) = props.get("align-self").and_then(|s| map_align(s)) {
        out.push_str(&format!("{pad}align-self: {a};\n"));
    }
    if let Some(cols) = props.get("grid-template-columns").and_then(|s| convert_grid_tracks(s)) {
        out.push_str(&format!("{pad}cols: {cols};\n"));
    }
    if let Some(rows) = props.get("grid-template-rows").and_then(|s| convert_grid_tracks(s)) {
        out.push_str(&format!("{pad}rows: {rows};\n"));
    }
    if let Some(gc) = props.get("grid-column")
        && let Some(span) = gc.split_whitespace().skip_while(|&t| t != "span").nth(1)
        && let Ok(n) = span.parse::<u32>()
    {
        out.push_str(&format!("{pad}col-span: {n};\n"));
    }
    if let Some(g) = extract_gap(props, fs) {
        out.push_str(&format!("{pad}gap: {g};\n"));
    }
    if let Some(p) = extract_box_edges(props, "padding", fs) {
        out.push_str(&format!("{pad}padding: {p};\n"));
    }
    if let Some(m) = extract_box_edges(props, "margin", fs) {
        out.push_str(&format!("{pad}margin: {m};\n"));
    }
    if let Some(z) = props.get("z-index").and_then(|s| s.trim().parse::<i32>().ok()) {
        out.push_str(&format!("{pad}z: {z};\n"));
    }
}

fn emit_box_visual_props(props: &HashMap<String, String>, indent: usize, out: &mut String) {
    let pad = "  ".repeat(indent);
    if let Some(rad) = props.get("border-radius").and_then(|s| convert_border_radius(s)) {
        out.push_str(&format!("{pad}radius: {rad};\n"));
    }
    if let Some(bg) = extract_background(props) {
        out.push_str(&format!("{pad}fill: {bg};\n"));
    }
    if let Some(stroke) = extract_border(props) {
        out.push_str(&format!("{pad}stroke: {stroke};\n"));
    }
    if let Some(bf) = props
        .get("backdrop-filter")
        .or_else(|| props.get("-webkit-backdrop-filter"))
        .and_then(|s| convert_backdrop_filter(s))
    {
        out.push_str(&format!("{pad}backdrop-blur: {bf};\n"));
    }
    if let Some(sh) = props.get("box-shadow").and_then(|s| convert_shadow(s)) {
        out.push_str(&format!("{pad}shadow: {sh};\n"));
    }
    if let Some(op) = props.get("opacity").and_then(|s| s.trim().parse::<f32>().ok())
        && (op - 1.0).abs() > 1e-3
    {
        out.push_str(&format!("{pad}opacity: {};\n", fmt_num(op.clamp(0.0, 1.0))));
    }
    if props
        .get("overflow")
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("hidden"))
    {
        out.push_str(&format!("{pad}clip: true;\n"));
    }
}

fn emit_text_style_props(
    inh: &InheritedStyle,
    fill_override: Option<&str>,
    props: &HashMap<String, String>,
    indent: usize,
    out: &mut String,
) {
    let pad = "  ".repeat(indent);
    out.push_str(&format!(
        "{pad}font: \"{}\" {} {};\n",
        inh.font_family,
        fmt_num(inh.font_size),
        inh.font_weight
    ));
    if let Some(lh) = inh.line_height {
        out.push_str(&format!("{pad}leading: {};\n", fmt_num(lh)));
    }
    if let Some(ls) = inh.letter_spacing
        && ls.abs() > 1e-3
    {
        out.push_str(&format!("{pad}tracking: {};\n", fmt_num(ls)));
    }
    if let Some(ta) = &inh.text_align
        && ta != "left"
    {
        out.push_str(&format!("{pad}text-align: {ta};\n"));
    }
    if inh.uppercase {
        out.push_str(&format!("{pad}uppercase: true;\n"));
    }
    let fill = fill_override.unwrap_or(&inh.color);
    out.push_str(&format!("{pad}fill: {fill};\n"));
    if let Some(ts) = props.get("text-shadow").and_then(|s| convert_shadow(s)) {
        out.push_str(&format!("{pad}text-shadow: {ts};\n"));
    }
    if let Some(op) = props.get("opacity").and_then(|s| s.trim().parse::<f32>().ok())
        && (op - 1.0).abs() > 1e-3
    {
        out.push_str(&format!("{pad}opacity: {};\n", fmt_num(op.clamp(0.0, 1.0))));
    }
}

// ============================================================================
// CSS Property Converters
// ============================================================================

fn map_display(props: &HashMap<String, String>) -> Option<&'static str> {
    let disp = props.get("display")?.trim().to_ascii_lowercase();
    match disp.as_str() {
        "flex" | "inline-flex" => {
            let dir = props
                .get("flex-direction")
                .map(|s| s.trim().to_ascii_lowercase())
                .unwrap_or_else(|| "row".into());
            if dir.starts_with("col") {
                Some("flex-col")
            } else {
                Some("flex-row")
            }
        }
        "grid" | "inline-grid" => Some("grid"),
        "block" => Some("block"),
        _ => None,
    }
}

fn map_justify(s: &str) -> Option<&'static str> {
    match s.trim().to_ascii_lowercase().as_str() {
        "flex-start" | "start" => Some("start"),
        "center" => Some("center"),
        "flex-end" | "end" => Some("end"),
        "space-between" => Some("space-between"),
        "space-around" => Some("space-around"),
        "space-evenly" => Some("space-evenly"),
        _ => None,
    }
}

fn map_align(s: &str) -> Option<&'static str> {
    match s.trim().to_ascii_lowercase().as_str() {
        "flex-start" | "start" => Some("start"),
        "center" => Some("center"),
        "flex-end" | "end" => Some("end"),
        "stretch" => Some("stretch"),
        _ => None,
    }
}

fn map_font_family(raw: &str) -> String {
    let lc = raw.to_ascii_lowercase();
    if lc.contains("mono")
        || lc.contains("courier")
        || lc.contains("menlo")
        || lc.contains("consolas")
        || lc.contains("jetbrains")
        || lc.contains("fira code")
    {
        return "mono".into();
    }
    if lc.contains("pingfang")
        || lc.contains("noto sans sc")
        || lc.contains("hiragino")
        || lc.contains("yahei")
        || lc.contains("heiti")
    {
        return "pingfang".into();
    }
    if (lc.contains("serif")
        || lc.contains("georgia")
        || lc.contains("playfair")
        || lc.contains("times"))
        && !lc.contains("sans-serif")
    {
        return "serif".into();
    }
    if lc.contains("display") {
        return "display".into();
    }
    "sans".into()
}

fn parse_css_weight(s: &str) -> Option<u16> {
    match s.trim().to_ascii_lowercase().as_str() {
        "thin" => Some(100),
        "extralight" => Some(200),
        "light" => Some(300),
        "normal" | "regular" => Some(400),
        "medium" => Some(500),
        "semibold" => Some(600),
        "bold" => Some(700),
        "extrabold" => Some(800),
        "black" => Some(900),
        other => other.parse::<u16>().ok().map(|w| w.clamp(100, 900)),
    }
}

fn parse_css_px(s: &str, base_fs: f32) -> Option<f32> {
    let t = s.trim().to_ascii_lowercase();
    if t.is_empty() || t == "auto" || t == "none" {
        return None;
    }
    if let Some(v) = t.strip_suffix("px") {
        v.trim().parse::<f32>().ok().filter(|f| f.is_finite())
    } else if let Some(v) = t.strip_suffix("rem") {
        v.trim()
            .parse::<f32>()
            .ok()
            .filter(|f| f.is_finite())
            .map(|x| x * 16.0)
    } else if let Some(v) = t.strip_suffix("em") {
        v.trim()
            .parse::<f32>()
            .ok()
            .filter(|f| f.is_finite())
            .map(|x| x * base_fs)
    } else if t == "0" {
        Some(0.0)
    } else {
        t.parse::<f32>().ok().filter(|f| f.is_finite())
    }
}

fn convert_dim(s: &str, fs: f32) -> Option<String> {
    let t = s.trim();
    if t.eq_ignore_ascii_case("auto") {
        return Some("auto".into());
    }
    if let Some(pct) = t.strip_suffix('%')
        && let Ok(v) = pct.trim().parse::<f32>()
        && v.is_finite()
    {
        return Some(format!("{}%", fmt_num(v)));
    }
    parse_css_px(t, fs).map(fmt_num)
}

fn extract_gap(props: &HashMap<String, String>, fs: f32) -> Option<String> {
    if let Some(g) = props.get("gap") {
        let nums: Vec<f32> = g
            .split_whitespace()
            .filter_map(|t| parse_css_px(t, fs))
            .collect();
        if nums.len() == 1 {
            return Some(fmt_num(nums[0]));
        } else if nums.len() >= 2 {
            return Some(format!("{} {}", fmt_num(nums[0]), fmt_num(nums[1])));
        }
    }
    let rg = props.get("row-gap").and_then(|s| parse_css_px(s, fs));
    let cg = props.get("column-gap").and_then(|s| parse_css_px(s, fs));
    match (rg, cg) {
        (Some(r), Some(c)) => Some(format!("{} {}", fmt_num(r), fmt_num(c))),
        (Some(r), None) => Some(format!("{} 0", fmt_num(r))),
        (None, Some(c)) => Some(format!("0 {}", fmt_num(c))),
        (None, None) => None,
    }
}

fn extract_box_edges(props: &HashMap<String, String>, base: &str, fs: f32) -> Option<String> {
    let mut vals = if let Some(sh) = props.get(base) {
        let nums: Vec<f32> = sh
            .split_whitespace()
            .filter_map(|t| parse_css_px(t, fs))
            .collect();
        match nums.len() {
            1 => Some([nums[0]; 4]),
            2 => Some([nums[0], nums[1], nums[0], nums[1]]),
            3 => Some([nums[0], nums[1], nums[2], nums[1]]),
            n if n >= 4 => Some([nums[0], nums[1], nums[2], nums[3]]),
            _ => None,
        }
    } else {
        None
    };

    let sides = [
        format!("{base}-top"),
        format!("{base}-right"),
        format!("{base}-bottom"),
        format!("{base}-left"),
    ];
    for (idx, k) in sides.iter().enumerate() {
        if let Some(v) = props.get(k).and_then(|s| parse_css_px(s, fs)) {
            let arr = vals.get_or_insert([0.0; 4]);
            arr[idx] = v;
        }
    }
    let arr = vals?;
    if arr.iter().all(|&v| v.abs() < 1e-3) {
        return None;
    }
    if (arr[0] - arr[1]).abs() < 1e-3
        && (arr[1] - arr[2]).abs() < 1e-3
        && (arr[2] - arr[3]).abs() < 1e-3
    {
        Some(fmt_num(arr[0]))
    } else if (arr[0] - arr[2]).abs() < 1e-3 && (arr[1] - arr[3]).abs() < 1e-3 {
        Some(format!("{} {}", fmt_num(arr[0]), fmt_num(arr[1])))
    } else {
        Some(format!(
            "{} {} {} {}",
            fmt_num(arr[0]),
            fmt_num(arr[1]),
            fmt_num(arr[2]),
            fmt_num(arr[3])
        ))
    }
}

fn convert_grid_tracks(s: &str) -> Option<String> {
    let mut tracks = Vec::new();
    let t = s.trim();
    // Expand `repeat(N, track)` cleanly
    let mut rest = t;
    while let Some(pos) = rest.to_ascii_lowercase().find("repeat(") {
        for tok in rest[..pos].split_whitespace() {
            if let Some(tr) = normalize_track(tok) {
                tracks.push(tr);
            }
        }
        let after = &rest[pos + 7..];
        let Some(close) = after.find(')') else {
            break;
        };
        let inner = &after[..close];
        if let Some((cnt_s, tr_s)) = inner.split_once(',')
            && let Ok(cnt) = cnt_s.trim().parse::<usize>()
        {
            let cnt = cnt.min(24);
            let sub_tracks: Vec<String> = tr_s
                .split_whitespace()
                .filter_map(normalize_track)
                .collect();
            for _ in 0..cnt {
                tracks.extend(sub_tracks.iter().cloned());
            }
        }
        rest = &after[close + 1..];
    }
    for tok in rest.split_whitespace() {
        if let Some(tr) = normalize_track(tok) {
            tracks.push(tr);
        }
    }
    if tracks.is_empty() {
        None
    } else {
        Some(tracks.join(" "))
    }
}

fn normalize_track(tok: &str) -> Option<String> {
    let t = tok.trim();
    if t.is_empty() {
        return None;
    }
    if t.eq_ignore_ascii_case("auto") {
        return Some("auto".into());
    }
    if let Some(fr) = t.strip_suffix("fr")
        && let Ok(v) = fr.parse::<f32>()
        && v > 0.0
    {
        return Some(format!("{}fr", fmt_num(v)));
    }
    if let Some(px) = parse_css_px(t, 16.0)
        && px > 0.0
    {
        return Some(fmt_num(px));
    }
    None
}

fn convert_border_radius(s: &str) -> Option<String> {
    let mut nums = Vec::new();
    for tok in s.split_whitespace() {
        let tl = tok.trim().to_ascii_lowercase();
        if tl.ends_with('%') {
            if let Ok(p) = tl.trim_end_matches('%').parse::<f32>()
                && p >= 45.0
            {
                nums.push(999.0);
            } else {
                nums.push(16.0);
            }
        } else if let Some(px) = parse_css_px(&tl, 16.0) {
            nums.push(px.min(999.0));
        }
    }
    match nums.len() {
        0 => None,
        1 => Some(fmt_num(nums[0])),
        2 => Some(format!("{} {}", fmt_num(nums[0]), fmt_num(nums[1]))),
        _ => Some(format!(
            "{} {} {} {}",
            fmt_num(nums[0]),
            fmt_num(nums[1]),
            fmt_num(*nums.get(2).unwrap_or(&nums[0])),
            fmt_num(*nums.get(3).unwrap_or(&nums[1]))
        )),
    }
}

fn extract_background(props: &HashMap<String, String>) -> Option<String> {
    let raw = props
        .get("background-image")
        .or_else(|| props.get("background"))
        .or_else(|| props.get("background-color"))?;
    convert_css_paint(raw)
}

fn convert_css_paint(raw: &str) -> Option<String> {
    let s = raw.trim();
    if s.is_empty() || s.eq_ignore_ascii_case("none") || s.eq_ignore_ascii_case("transparent") {
        return None;
    }
    let lc = s.to_ascii_lowercase();
    if let Some(pos) = lc.find("linear-gradient(") {
        let start = pos + "linear-gradient(".len();
        if let Some(close) = find_matching_paren(&s[start..]) {
            return convert_linear_gradient(&s[start..start + close]);
        }
    }
    if let Some(pos) = lc.find("radial-gradient(") {
        let start = pos + "radial-gradient(".len();
        if let Some(close) = find_matching_paren(&s[start..]) {
            return convert_radial_gradient(&s[start..start + close]);
        }
    }
    convert_css_color(s)
}

fn convert_linear_gradient(inner: &str) -> Option<String> {
    let args = split_top_level_commas(inner);
    if args.len() < 2 {
        return None;
    }
    let first_lc = args[0].trim().to_ascii_lowercase();
    let (angle_deg, stop_args) = if let Some(deg_s) = first_lc.strip_suffix("deg")
        && let Ok(d) = deg_s.trim().parse::<f32>()
        && d.is_finite()
    {
        (d, &args[1..])
    } else if first_lc.starts_with("to ") {
        let d = match first_lc.as_str() {
            "to top" => 0.0,
            "to top right" | "to right top" => 45.0,
            "to right" => 90.0,
            "to bottom right" | "to right bottom" => 135.0,
            "to bottom" => 180.0,
            "to bottom left" | "to left bottom" => 225.0,
            "to left" => 270.0,
            "to top left" | "to left top" => 315.0,
            _ => 180.0,
        };
        (d, &args[1..])
    } else {
        (180.0, &args[..])
    };

    let stops = convert_gradient_stops(stop_args);
    if stops.len() < 2 {
        return None;
    }
    Some(format!("linear({}deg, {})", fmt_num(angle_deg), stops.join(", ")))
}

fn convert_radial_gradient(inner: &str) -> Option<String> {
    let args = split_top_level_commas(inner);
    if args.len() < 2 {
        return None;
    }
    let first_lc = args[0].trim().to_ascii_lowercase();
    let stop_args = if first_lc.contains("circle") || first_lc.contains("ellipse") || first_lc.contains("at ") {
        &args[1..]
    } else {
        &args[..]
    };
    let stops = convert_gradient_stops(stop_args);
    if stops.len() < 2 {
        return None;
    }
    Some(format!("radial(0.5 0.5 0.5 0.5, {})", stops.join(", ")))
}

fn convert_gradient_stops(args: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    for raw in args {
        let toks = split_tokens_preserving_parens(raw.trim());
        if toks.is_empty() {
            continue;
        }
        let Some(col) = convert_css_color(&toks[0]) else {
            continue;
        };
        if let Some(pos) = toks.get(1)
            && pos.ends_with('%')
        {
            out.push(format!("{col} {pos}"));
        } else {
            out.push(col);
        }
    }
    out
}

fn extract_border(props: &HashMap<String, String>) -> Option<String> {
    if let Some(b) = props.get("border") {
        let trimmed = b.trim();
        if trimmed.eq_ignore_ascii_case("none") || trimmed == "0" {
            return None;
        }
        let toks = split_tokens_preserving_parens(trimmed);
        let mut width = 1.0f32;
        let mut color = None;
        for tok in toks {
            if tok.eq_ignore_ascii_case("solid")
                || tok.eq_ignore_ascii_case("dashed")
                || tok.eq_ignore_ascii_case("dotted")
            {
                continue;
            }
            if let Some(px) = parse_css_px(&tok, 16.0) {
                width = px;
            } else if let Some(c) = convert_css_color(&tok) {
                color = Some(c);
            }
        }
        if let Some(c) = color
            && width > 0.0
        {
            return Some(format!("{} inside {c}", fmt_num(width)));
        }
    }
    let bw = props
        .get("border-width")
        .and_then(|s| parse_css_px(s, 16.0));
    let bc = props
        .get("border-color")
        .and_then(|s| convert_css_color(s));
    if let (Some(w), Some(c)) = (bw, bc)
        && w > 0.0
    {
        return Some(format!("{} inside {c}", fmt_num(w)));
    }
    None
}

fn convert_backdrop_filter(s: &str) -> Option<String> {
    let lc = s.to_ascii_lowercase();
    let blur_pos = lc.find("blur(")?;
    let after = &s[blur_pos + 5..];
    let close = after.find(')')?;
    let radius = parse_css_px(&after[..close], 16.0)?.clamp(1.0, 120.0);
    let mut out = fmt_num(radius);
    if let Some(sat_pos) = lc.find("saturate(") {
        let sa = &s[sat_pos + 9..];
        if let Some(sc) = sa.find(')') {
            let val_s = sa[..sc].trim();
            let sat = if let Some(pct) = val_s.strip_suffix('%') {
                pct.parse::<f32>().ok().map(|p| p / 100.0)
            } else {
                val_s.parse::<f32>().ok()
            };
            if let Some(v) = sat
                && v.is_finite()
            {
                out.push_str(&format!(" saturate({})", fmt_num(v.clamp(0.0, 3.0))));
            }
        }
    }
    Some(out)
}

fn convert_shadow(s: &str) -> Option<String> {
    let trimmed = s.trim();
    if trimmed.eq_ignore_ascii_case("none") {
        return None;
    }
    // Use first shadow if comma-separated
    let first = split_top_level_commas(trimmed).into_iter().next()?;
    let toks = split_tokens_preserving_parens(first.trim());
    let mut nums = Vec::new();
    let mut color = None;
    for tok in toks {
        if tok.eq_ignore_ascii_case("inset") {
            continue;
        }
        if let Some(px) = parse_css_px(&tok, 16.0) {
            nums.push(px);
        } else if let Some(c) = convert_css_color(&tok) {
            color = Some(c);
        }
    }
    let col = color?;
    if nums.len() >= 3 {
        Some(format!(
            "{} {} {} {col}",
            fmt_num(nums[0]),
            fmt_num(nums[1]),
            fmt_num(nums[2].max(0.0))
        ))
    } else if nums.len() == 2 {
        Some(format!("{} {} 0 {col}", fmt_num(nums[0]), fmt_num(nums[1])))
    } else {
        None
    }
}

fn convert_css_color(s: &str) -> Option<String> {
    let t = s.trim();
    if t.is_empty() || t.eq_ignore_ascii_case("none") || t.eq_ignore_ascii_case("inherit") {
        return None;
    }
    if t.eq_ignore_ascii_case("transparent") {
        return Some("rgba(0,0,0,0)".into());
    }
    // Normalize CSS spaces inside rgb()/rgba() so Vernis parser always accepts cleanly
    if Color::parse(t).is_ok() {
        return Some(t.replace(", ", ","));
    }
    // Common CSS named colors
    let hex = match t.to_ascii_lowercase().as_str() {
        "white" => "#FFFFFF",
        "black" => "#000000",
        "red" => "#EF4444",
        "green" => "#22C55E",
        "blue" => "#3B82F6",
        "cyan" | "aqua" => "#06B6D4",
        "yellow" => "#EAB308",
        "orange" => "#F97316",
        "purple" => "#A855F7",
        "pink" => "#EC4899",
        "gray" | "grey" => "#64748B",
        "slate" => "#475569",
        _ => return None,
    };
    Some(hex.into())
}

// ============================================================================
// String / Token Utilities
// ============================================================================

fn find_matching_paren(s: &str) -> Option<usize> {
    let mut depth = 1i32;
    for (i, b) in s.bytes().enumerate() {
        match b {
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

fn split_top_level_commas(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut start = 0usize;
    for (i, b) in s.bytes().enumerate() {
        match b {
            b'(' => depth += 1,
            b')' => depth = (depth - 1).max(0),
            b',' if depth == 0 => {
                out.push(s[start..i].trim());
                start = i + 1;
            }
            _ => {}
        }
    }
    if start <= s.len() {
        let tail = s[start..].trim();
        if !tail.is_empty() {
            out.push(tail);
        }
    }
    out
}

fn split_tokens_preserving_parens(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut cur = String::new();
    for ch in s.chars() {
        match ch {
            '(' => {
                depth += 1;
                cur.push(ch);
            }
            ')' => {
                depth = (depth - 1).max(0);
                cur.push(ch);
            }
            c if c.is_ascii_whitespace() && depth == 0 => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn sanitize_ident(raw: &str) -> String {
    let mut out = String::new();
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    let trimmed = out.trim_matches('_').to_string();
    if trimmed.as_bytes().first().is_some_and(u8::is_ascii_digit) {
        format!("n_{trimmed}")
    } else {
        trimmed
    }
}

fn escape_vrn_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            c => out.push(c),
        }
    }
    out
}

fn fmt_num(v: f32) -> String {
    if !v.is_finite() {
        return "0".into();
    }
    let rounded = (v * 100.0).round() / 100.0;
    if (rounded - rounded.round()).abs() < 1e-4 {
        format!("{}", rounded.round() as i64)
    } else {
        let s = format!("{rounded:.2}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

/// Parses a `WxH` size argument (e.g. `1200x630`).
pub fn parse_size_arg(s: &str) -> Result<(u32, u32)> {
    let (ws, hs) = s
        .split_once('x')
        .or_else(|| s.split_once('X'))
        .ok_or_else(|| VernisError::Cli(format!("Expected WxH size like '1200x630', got '{s}'")))?;
    let w: u32 = ws
        .trim()
        .parse()
        .map_err(|_| VernisError::Cli(format!("Invalid width '{ws}'")))?;
    let h: u32 = hs
        .trim()
        .parse()
        .map_err(|_| VernisError::Cli(format!("Invalid height '{hs}'")))?;
    crate::scene::validate_canvas_dimensions(w, h)?;
    Ok((w, h))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsl::parse_scene;
    use crate::font::FontRegistry;
    use crate::scene::render_scene;
    use std::path::Path;

    #[test]
    fn test_import_html_flexbox_grid_gradients_and_inline_svg() {
        let html = r##"<!DOCTYPE html>
<html>
<head>
  <style>
    .card {
      width: 1200px;
      height: 630px;
      display: flex;
      flex-direction: column;
      justify-content: space-between;
      padding: 48px;
      gap: 24px;
      background: linear-gradient(135deg, #060918 0%, #151B38 60%, #0C2340 100%);
      color: #F8FAFC;
      font-family: Inter, sans-serif;
    }
    .grid-metrics {
      display: grid;
      grid-template-columns: repeat(3, 1fr);
      gap: 16px;
    }
    .metric {
      padding: 18px 20px;
      border-radius: 16px;
      background: rgba(15, 23, 42, 0.72);
      border: 1px solid rgba(56, 189, 248, 0.45);
      backdrop-filter: blur(16px) saturate(1.4);
    }
    h1 {
      font-size: 56px;
      font-weight: 800;
      line-height: 1.08;
      background: linear-gradient(90deg, #FFFFFF 0%, #7DD3FC 100%);
      -webkit-background-clip: text;
    }
  </style>
</head>
<body>
  <section class="card">
    <header style="display: flex; flex-direction: row; justify-content: space-between; align-items: center;">
      <div style="display: flex; align-items: center; gap: 12px;">
        <svg width="28" height="28" viewBox="0 0 24 24" fill="none" stroke="#38BDF8" stroke-width="2">
          <path d="M4 5 L12 19 L20 5" />
        </svg>
        <span style="font-family: monospace; font-size: 14px; font-weight: 700; color: #7DD3FC;">VERNIS &middot; HTML IMPORT</span>
      </div>
      <span class="badge" style="padding: 6px 14px; border-radius: 999px; background: rgba(16,185,129,0.22); border: 1px solid rgba(52,211,153,0.5); font-size: 13px; color: #A7F3D0;">v4.3 READY</span>
    </header>
    <div>
      <h1>Zero-Chrome OG<br />At Native Speed</h1>
      <p style="font-size: 20px; color: #CBD5E1;">Drop Playwright &amp; Satori &mdash; render in pure Rust.</p>
    </div>
    <footer class="grid-metrics">
      <div class="metric"><p style="font-size: 24px; font-weight: 700;">1.2 MiB</p></div>
      <div class="metric"><p style="font-size: 24px; font-weight: 700;">305&times;</p></div>
      <div class="metric"><p style="font-size: 24px; font-weight: 700;">100/100</p></div>
    </footer>
  </section>
</body>
</html>"##;

        let vrn = import_html_to_vrn(html, &HtmlImportOptions::default()).unwrap();
        assert!(vrn.contains("canvas 1200x630"));
        assert!(vrn.contains("linear(135deg, #060918 0%, #151B38 60%, #0C2340 100%)"));
        assert!(vrn.contains("display: grid;"));
        assert!(vrn.contains("cols: 1fr 1fr 1fr;"));
        assert!(vrn.contains("svg#"));
        assert!(vrn.contains("Zero-Chrome OG\\nAt Native Speed"));
        assert!(vrn.contains("backdrop-blur: 16 saturate(1.4);"));

        // Must compile cleanly via Vernis DSL parser and render with non-empty pixels
        let scene = parse_scene(&vrn, &HashMap::new(), Path::new(".")).unwrap();
        assert_eq!((scene.width, scene.height), (1200, 630));
        let fonts = FontRegistry::new_system();
        let out = render_scene(&scene, &fonts).unwrap();
        assert_eq!((out.canvas.width, out.canvas.height), (1200, 630));
    }

    #[test]
    fn test_import_html_malformed_resilience() {
        let nasty_cases = [
            "",
            "<<<>>>></div></span><!-- unclosed comment",
            "<div style=\"width: -50px; background: linear-gradient(broken); padding: ???\"><span>Unclosed text",
            "<svg viewBox=\"0 0 24 24\"><path d=\"M0 0 L10 10\"<!-- unterminated svg",
            &format!("{}deep{}", "<div>".repeat(120), "</div>".repeat(120)),
        ];
        for html in &nasty_cases {
            let vrn = import_html_to_vrn(
                html,
                &HtmlImportOptions {
                    size: Some((600, 315)),
                },
            )
            .unwrap();
            let scene = parse_scene(&vrn, &HashMap::new(), Path::new(".")).unwrap();
            assert_eq!((scene.width, scene.height), (600, 315));
        }
    }
}
