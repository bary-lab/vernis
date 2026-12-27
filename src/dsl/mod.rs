pub mod csv;
pub mod json;
pub mod palette;
pub mod tokens;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::blend::BlendMode;
use crate::chart::{ChartKind, ChartSpec};
use crate::color::Color;
use crate::error::{Result, VernisError};
use crate::filter::{BackdropBlurSpec, ShadowSpec};
use crate::grading::{
    BloomSpec, ColorGrade, FilmGrainSpec, LevelsSpec, Lut3D, SharpenSpec, VignetteSpec,
};
use crate::layout::{Align, Anchor, Dim, DisplayMode, Justify, PositionMode, TrackSize};
use crate::markdown::MarkdownStyle;
use crate::paint::{GradientStop, ImageFit, MeshPoint, Paint};
use crate::scene::{Layer, LayerKind, LayerStroke, Scene, StrokeAlign};
use crate::sculpture::{SculptureKind, SculptureMaterial, SculptureSpec};
use crate::text::{TextAlign, TextStyle};
use crate::vector::{FillRule, LineCap, LineJoin};

/// Parses a Vernis `.vrn` pipeline DSL source string into a `Scene`, interpolating
/// `{{param | default}}` placeholders, `@tokens` W3C Design Tokens, and `$var` bindings.
pub fn parse_scene(
    source: &str,
    params: &HashMap<String, String>,
    base_dir: &Path,
) -> Result<Scene> {
    parse_scene_with_tokens(source, params, &HashMap::new(), base_dir)
}

/// Parses a Vernis `.vrn` DSL source string with preloaded W3C Design Tokens / CLI `--tokens` variables.
pub fn parse_scene_with_tokens(
    source: &str,
    params: &HashMap<String, String>,
    preloaded_tokens: &HashMap<String, String>,
    base_dir: &Path,
) -> Result<Scene> {
    let interpolated = interpolate_templates(source, params);
    let cleaned = strip_comments(&interpolated);
    let mut p = DslParser::new(&cleaned, base_dir);
    for (k, v) in preloaded_tokens {
        p.vars.insert(k.clone(), v.clone());
    }
    p.parse_document()
}

/// Interpolates `{{key}}` and `{{key | default}}` template placeholders.
pub fn interpolate_templates(src: &str, params: &HashMap<String, String>) -> String {
    let mut out = String::with_capacity(src.len());
    let bytes = src.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if i + 1 < bytes.len() && bytes[i] == b'{' && bytes[i + 1] == b'{' {
            if let Some(end_rel) = src[i + 2..].find("}}") {
                let inner = &src[i + 2..i + 2 + end_rel];
                let (key, default_val) = match inner.split_once('|') {
                    Some((k, d)) => (k.trim(), Some(d.trim())),
                    None => (inner.trim(), None),
                };
                if let Some(val) = params.get(key) {
                    // If default was quoted string, wrap param cleanly in quotes if not already quoted
                    let want_quotes = default_val.is_some_and(|d| d.starts_with('"') && d.ends_with('"'));
                    if want_quotes && !(val.starts_with('"') && val.ends_with('"')) {
                        out.push('"');
                        for ch in val.chars() {
                            match ch {
                                '"' => out.push_str("\\\""),
                                '\\' => out.push_str("\\\\"),
                                '\n' => out.push_str("\\n"),
                                c => out.push(c),
                            }
                        }
                        out.push('"');
                    } else {
                        out.push_str(val);
                    }
                } else if let Some(def) = default_val {
                    out.push_str(def);
                }
                i += end_rel + 4;
                continue;
            }
        }
        let ch = src[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Strips `//` line comments and `/* ... */` block comments outside of double-quoted strings.
fn strip_comments(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let chars: Vec<char> = src.chars().collect();
    let mut i = 0usize;
    let mut in_str = false;

    while i < chars.len() {
        let ch = chars[i];
        if in_str {
            out.push(ch);
            if ch == '\\' && i + 1 < chars.len() {
                out.push(chars[i + 1]);
                i += 2;
                continue;
            }
            if ch == '"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        if ch == '"' {
            in_str = true;
            out.push(ch);
            i += 1;
        } else if ch == '/' && chars.get(i + 1) == Some(&'/') {
            i += 2;
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
        } else if ch == '/' && chars.get(i + 1) == Some(&'*') {
            i += 2;
            while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                i += 1;
            }
            i = (i + 2).min(chars.len());
        } else {
            out.push(ch);
            i += 1;
        }
    }
    out
}

struct DslParser<'a> {
    src: &'a str,
    bytes: &'a [u8],
    pos: usize,
    base_dir: PathBuf,
    vars: HashMap<String, String>,
    styles: HashMap<String, Vec<(String, String)>>,
    auto_id_counter: usize,
}

impl<'a> DslParser<'a> {
    fn new(src: &'a str, base_dir: &Path) -> Self {
        Self {
            src,
            bytes: src.as_bytes(),
            pos: 0,
            base_dir: base_dir.to_path_buf(),
            vars: HashMap::new(),
            styles: HashMap::new(),
            auto_id_counter: 0,
        }
    }

    fn next_auto_id(&mut self, prefix: &str) -> String {
        self.auto_id_counter += 1;
        format!("{prefix}_{}", self.auto_id_counter)
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.bytes.get(self.pos).copied()
    }

    fn starts_with(&mut self, lit: &str) -> bool {
        self.skip_ws();
        self.src[self.pos..].starts_with(lit)
    }

    fn consume_ident(&mut self) -> Result<String> {
        self.skip_ws();
        let start = self.pos;
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b.is_ascii_alphanumeric() || b == b'_' || b == b'-' {
                self.pos += 1;
            } else {
                break;
            }
        }
        if self.pos == start {
            return Err(VernisError::Parse(format!(
                "Expected identifier near '{}'",
                snippet(&self.src[self.pos..])
            )));
        }
        Ok(self.src[start..self.pos].to_string())
    }

    fn read_until_stmt_end(&mut self) -> String {
        let start = self.pos;
        let mut depth_paren = 0i32;
        let mut in_str = false;
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if in_str {
                if b == b'\\' && self.pos + 1 < self.bytes.len() {
                    self.pos += 2;
                    continue;
                }
                if b == b'"' {
                    in_str = false;
                }
                self.pos += 1;
                continue;
            }
            match b {
                b'"' => {
                    in_str = true;
                    self.pos += 1;
                }
                b'(' => {
                    depth_paren += 1;
                    self.pos += 1;
                }
                b')' => {
                    depth_paren -= 1;
                    self.pos += 1;
                }
                b';' if depth_paren <= 0 => {
                    let s = self.src[start..self.pos].trim().to_string();
                    self.pos += 1;
                    return s;
                }
                b'}' if depth_paren <= 0 => {
                    return self.src[start..self.pos].trim().to_string();
                }
                _ => self.pos += 1,
            }
        }
        self.src[start..self.pos].trim().to_string()
    }

    fn parse_document(&mut self) -> Result<Scene> {
        let mut scene: Option<Scene> = None;

        while let Some(b) = self.peek() {
            if b == b'$' {
                self.pos += 1;
                let name = self.consume_ident()?;
                self.skip_ws();
                if self.bytes.get(self.pos) != Some(&b'=') {
                    return Err(VernisError::Parse(format!(
                        "Expected '=' after variable '${name}'"
                    )));
                }
                self.pos += 1;
                let raw_val = self.read_until_stmt_end();
                let resolved = self.expand_vars(&raw_val);
                self.vars.insert(name, resolved);
            } else if self.starts_with("@tokens") {
                self.pos += "@tokens".len();
                let raw_path = self.read_until_stmt_end();
                let tok_rel = unquote(&self.expand_vars(&raw_path));
                let p = Path::new(&tok_rel);
                let full = if p.is_absolute() {
                    p.to_path_buf()
                } else {
                    self.base_dir.join(p)
                };
                let loaded = tokens::load_design_tokens_file(&full)?;
                for (k, v) in loaded {
                    self.vars.insert(k, v);
                }
            } else if self.starts_with("@palette") {
                self.pos += "@palette".len();
                let raw_args = self.read_until_stmt_end();
                let expanded = self.expand_vars(&raw_args);
                let pal = palette::parse_palette_directive(&expanded)?;
                for (k, v) in pal.to_vars() {
                    self.vars.insert(k, v);
                }
            } else if self.starts_with("@style") {
                self.pos += "@style".len();
                let name = self.consume_ident()?;
                self.skip_ws();
                if self.bytes.get(self.pos) != Some(&b'{') {
                    return Err(VernisError::Parse(format!(
                        "Expected '{{' after '@style {name}'"
                    )));
                }
                self.pos += 1;
                let mut props = Vec::new();
                while self.peek() != Some(b'}') {
                    let k = self.consume_ident()?;
                    self.skip_ws();
                    if self.bytes.get(self.pos) != Some(&b':') {
                        return Err(VernisError::Parse(format!(
                            "Expected ':' after property '{k}' in @style {name}"
                        )));
                    }
                    self.pos += 1;
                    let v = self.read_until_stmt_end();
                    props.push((k, v));
                }
                self.pos += 1; // '}'
                self.styles.insert(name, props);
            } else if self.starts_with("canvas") {
                self.pos += "canvas".len();
                scene = Some(self.parse_canvas_block()?);
            } else {
                return Err(VernisError::Parse(format!(
                    "Unexpected top-level token near '{}'",
                    snippet(&self.src[self.pos..])
                )));
            }
        }

        scene.ok_or_else(|| VernisError::Parse("Missing 'canvas WxH { ... }' declaration".into()))
    }

    fn parse_canvas_block(&mut self) -> Result<Scene> {
        self.skip_ws();
        // Parse WxH (e.g., 1200x630)
        let dim_start = self.pos;
        while self.pos < self.bytes.len()
            && !self.bytes[self.pos].is_ascii_whitespace()
            && self.bytes[self.pos] != b'{'
        {
            self.pos += 1;
        }
        let dim_tok = self.expand_vars(self.src[dim_start..self.pos].trim());
        let (ws, hs) = dim_tok
            .split_once('x')
            .or_else(|| dim_tok.split_once('X'))
            .ok_or_else(|| {
                VernisError::Parse(format!(
                    "Expected canvas dimensions like '1200x630', got '{dim_tok}'"
                ))
            })?;
        let width: u32 = ws
            .trim()
            .parse()
            .map_err(|_| VernisError::Parse(format!("Invalid canvas width '{ws}'")))?;
        let height: u32 = hs
            .trim()
            .parse()
            .map_err(|_| VernisError::Parse(format!("Invalid canvas height '{hs}'")))?;
        crate::scene::validate_canvas_dimensions(width, height)?;

        let mut scene = Scene::new(width, height);
        scene.base_dir = self.base_dir.clone();

        self.skip_ws();
        if self.bytes.get(self.pos) != Some(&b'{') {
            return Err(VernisError::Parse("Expected '{' to open canvas block".into()));
        }
        self.pos += 1;

        while let Some(b) = self.peek() {
            if b == b'}' {
                self.pos += 1;
                break;
            }
            if self.starts_with("|>") {
                self.pos += 2;
                self.parse_pipeline_stage(&mut scene.grade, &mut scene.root)?;
                continue;
            }
            if self.is_child_node_ahead() {
                let child = self.parse_layer_block()?;
                scene.root.children.push(child);
            } else {
                let k = self.consume_ident()?;
                self.skip_ws();
                if self.bytes.get(self.pos) != Some(&b':') {
                    return Err(VernisError::Parse(format!(
                        "Expected ':' after canvas property '{k}'"
                    )));
                }
                self.pos += 1;
                let raw_v = self.read_until_stmt_end();
                let val = self.expand_vars(&raw_v);
                match k.as_str() {
                    "bg" | "background" => {
                        scene.background = parse_paint(&val, &self.base_dir)?;
                    }
                    "title" | "author" | "description" => {
                        scene.metadata.insert(k, unquote(&val));
                    }
                    _ => apply_layer_prop(&mut scene.root, &k, &val, &self.base_dir)?,
                }
            }
        }
        Ok(scene)
    }

    fn parse_pipeline_stage(&mut self, grade: &mut ColorGrade, layer: &mut Layer) -> Result<()> {
        let stage = self.consume_ident()?;
        match stage.as_str() {
            "grade" => {
                self.skip_ws();
                if self.bytes.get(self.pos) != Some(&b'{') {
                    return Err(VernisError::Parse("Expected '{' after '|> grade'".into()));
                }
                self.pos += 1;
                while let Some(b) = self.peek() {
                    if b == b'}' {
                        self.pos += 1;
                        break;
                    }
                    let k = self.consume_ident()?;
                    self.skip_ws();
                    if self.bytes.get(self.pos) != Some(&b':') {
                        return Err(VernisError::Parse(format!(
                            "Expected ':' after grade property '{k}'"
                        )));
                    }
                    self.pos += 1;
                    let raw_v = self.read_until_stmt_end();
                    let val = self.expand_vars(&raw_v);
                    apply_grade_prop(grade, &k, &val, &self.base_dir)?;
                }
            }
            "blur" => {
                let raw = self.read_until_stmt_end();
                let val = self.expand_vars(&raw);
                layer.blur = parse_f32(&val)?;
            }
            "opacity" => {
                let raw = self.read_until_stmt_end();
                let val = self.expand_vars(&raw);
                layer.opacity = parse_f32(&val)?.clamp(0.0, 1.0);
            }
            "blend" => {
                let raw = self.read_until_stmt_end();
                let val = self.expand_vars(&raw);
                layer.blend_mode = BlendMode::parse(&unquote(&val))?;
            }
            _ => {
                return Err(VernisError::Parse(format!(
                    "Unknown pipeline stage '|> {stage}'"
                )));
            }
        }
        Ok(())
    }

    fn is_child_node_ahead(&mut self) -> bool {
        self.skip_ws();
        let rest = &self.src[self.pos..];
        let mut idx = 0usize;
        for b in rest.bytes() {
            if b.is_ascii_alphanumeric() || b == b'_' || b == b'-' {
                idx += 1;
            } else {
                break;
            }
        }
        if idx == 0 {
            return false;
        }
        let word = &rest[..idx];
        let is_node_kw = matches!(
            word,
            "frame"
                | "rect"
                | "box"
                | "circle"
                | "ellipse"
                | "star"
                | "path"
                | "text"
                | "image"
                | "img"
                | "qr"
                | "barcode"
                | "svg"
                | "sculpture"
                | "chart"
                | "markdown"
        );
        if !is_node_kw {
            return false;
        }
        // Check that it's NOT followed immediately by ':' (which would be a property name like `text: ...`)
        let after = rest[idx..].trim_start();
        !after.starts_with(':')
    }

    fn parse_layer_block(&mut self) -> Result<Layer> {
        let kind_kw = self.consume_ident()?;
        let mut layer = Layer {
            kind: match kind_kw.as_str() {
                "frame" | "rect" | "box" => LayerKind::Frame,
                "circle" => LayerKind::Circle,
                "ellipse" => LayerKind::Ellipse,
                "star" => LayerKind::Star {
                    points: 5,
                    inner_ratio: 0.45,
                },
                "path" => LayerKind::Path {
                    d: String::new(),
                    fill_rule: FillRule::NonZero,
                    view_box: None,
                },
                "text" => LayerKind::Text {
                    content: String::new(),
                    style: TextStyle::default(),
                },
                "image" | "img" => LayerKind::Image {
                    src: String::new(),
                    fit: ImageFit::Cover,
                    focal: [0.5, 0.5],
                },
                "qr" => LayerKind::Qr {
                    data: String::new(),
                    dot_radius: 0.25,
                    fg: Paint::Solid(Color::WHITE),
                },
                "barcode" => LayerKind::Barcode {
                    data: String::new(),
                    fg: Paint::Solid(Color::WHITE),
                },
                "svg" => LayerKind::Svg {
                    source: String::new(),
                },
                "sculpture" => LayerKind::Sculpture {
                    spec: SculptureSpec::default(),
                },
                "chart" => LayerKind::Chart {
                    spec: ChartSpec::default(),
                },
                "markdown" => LayerKind::Markdown {
                    content: String::new(),
                    style: MarkdownStyle::default(),
                },
                _ => {
                    return Err(VernisError::Parse(format!(
                        "Unknown layer type '{kind_kw}'"
                    )));
                }
            },
            ..Default::default()
        };

        // Optional `#id` right after keyword (no whitespace required, or after whitespace)
        if self.bytes.get(self.pos) == Some(&b'#') {
            self.pos += 1;
            layer.id = self.consume_ident()?;
        } else {
            layer.id = self.next_auto_id(&kind_kw);
        }

        // Optional inline string or $var shorthand: `text#hero "Hello" { ... }` or `text#hero $title { ... }`
        self.skip_ws();
        if self.bytes.get(self.pos) == Some(&b'"') {
            let s = self.consume_quoted_string()?;
            let expanded = self.expand_vars(&s);
            match &mut layer.kind {
                LayerKind::Text { content, .. }
                | LayerKind::Markdown { content, .. } => *content = expanded,
                LayerKind::Image { src, .. } => *src = expanded,
                LayerKind::Path { d, .. } => *d = expanded,
                LayerKind::Qr { data, .. } | LayerKind::Barcode { data, .. } => *data = expanded,
                LayerKind::Svg { source } => *source = expanded,
                LayerKind::Sculpture { spec } => {
                    spec.kind = SculptureKind::parse(&expanded)?;
                }
                LayerKind::Chart { spec } => {
                    spec.kind = ChartKind::parse(&expanded)?;
                }
                _ => {}
            }
        } else if self.bytes.get(self.pos) == Some(&b'$') {
            self.pos += 1;
            let vname = self.consume_ident()?;
            let resolved = self
                .vars
                .get(&vname)
                .map(|v| unquote(v))
                .unwrap_or_default();
            match &mut layer.kind {
                LayerKind::Text { content, .. }
                | LayerKind::Markdown { content, .. } => *content = resolved,
                LayerKind::Image { src, .. } => *src = resolved,
                LayerKind::Path { d, .. } => *d = resolved,
                LayerKind::Qr { data, .. } | LayerKind::Barcode { data, .. } => *data = resolved,
                LayerKind::Svg { source } => *source = resolved,
                LayerKind::Sculpture { spec } => {
                    spec.kind = SculptureKind::parse(&resolved)?;
                }
                LayerKind::Chart { spec } => {
                    spec.kind = ChartKind::parse(&resolved)?;
                }
                _ => {}
            }
        } else if matches!(layer.kind, LayerKind::Chart { .. })
            && !self.starts_with("use(")
            && self.bytes.get(self.pos).is_some_and(u8::is_ascii_alphabetic)
        {
            // Support unquoted shorthand: `chart#id bar { ... }` or `chart bar#id { ... }`
            let kind_tok = self.consume_ident()?;
            if let LayerKind::Chart { spec } = &mut layer.kind {
                spec.kind = ChartKind::parse(&kind_tok)?;
            }
            if self.bytes.get(self.pos) == Some(&b'#') {
                self.pos += 1;
                layer.id = self.consume_ident()?;
            }
        }

        // Optional `use(style1, style2)` mixin(s)
        while self.starts_with("use(") {
            self.pos += 4;
            let start = self.pos;
            while self.pos < self.bytes.len() && self.bytes[self.pos] != b')' {
                self.pos += 1;
            }
            let list = self.src[start..self.pos].to_string();
            if self.bytes.get(self.pos) == Some(&b')') {
                self.pos += 1;
            }
            for style_name in list.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                let props = self.styles.get(style_name).cloned().ok_or_else(|| {
                    VernisError::Parse(format!("Undefined @style '{style_name}'"))
                })?;
                for (k, raw_v) in props {
                    let val = self.expand_vars(&raw_v);
                    apply_layer_prop(&mut layer, &k, &val, &self.base_dir)?;
                }
            }
        }

        self.skip_ws();
        if self.bytes.get(self.pos) != Some(&b'{') {
            return Err(VernisError::Parse(format!(
                "Expected '{{' for layer '{kind_kw}#{}'",
                layer.id
            )));
        }
        self.pos += 1;

        while let Some(b) = self.peek() {
            if b == b'}' {
                self.pos += 1;
                break;
            }
            if self.starts_with("|>") {
                self.pos += 2;
                let mut g = std::mem::take(&mut layer.grade);
                self.parse_pipeline_stage(&mut g, &mut layer)?;
                layer.grade = g;
                continue;
            }
            if self.is_child_node_ahead() {
                let child = self.parse_layer_block()?;
                layer.children.push(child);
            } else {
                let k = self.consume_ident()?;
                self.skip_ws();
                if self.bytes.get(self.pos) != Some(&b':') {
                    return Err(VernisError::Parse(format!(
                        "Expected ':' after property '{k}' in '{}'",
                        layer.id
                    )));
                }
                self.pos += 1;
                let raw_v = self.read_until_stmt_end();
                let val = self.expand_vars(&raw_v);
                apply_layer_prop(&mut layer, &k, &val, &self.base_dir)?;
            }
        }
        Ok(layer)
    }

    fn consume_quoted_string(&mut self) -> Result<String> {
        if self.bytes.get(self.pos) != Some(&b'"') {
            return Err(VernisError::Parse("Expected '\"'".into()));
        }
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            self.pos += 1;
            if b == b'"' {
                return Ok(out);
            }
            if b == b'\\' && self.pos < self.bytes.len() {
                let esc = self.bytes[self.pos];
                self.pos += 1;
                match esc {
                    b'n' => out.push('\n'),
                    b't' => out.push('\t'),
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    other => out.push(other as char),
                }
            } else {
                let start = self.pos - 1;
                let ch = self.src[start..].chars().next().unwrap();
                out.push(ch);
                self.pos = start + ch.len_utf8();
            }
        }
        Err(VernisError::Parse("Unterminated string literal".into()))
    }

    /// Expands `$var` references and color functions `alpha(c, a)`, `lighten(c, f)`, `darken(c, f)`.
    fn expand_vars(&self, input: &str) -> String {
        let mut out = String::with_capacity(input.len());
        let bytes = input.as_bytes();
        let mut i = 0usize;
        let mut in_str = false;

        // If the entire trimmed expression is just `$var`, substitute verbatim (including quotes)
        let trimmed = input.trim();
        if let Some(var_name) = trimmed.strip_prefix('$')
            && var_name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b'.')
            && let Some(val) = self.vars.get(var_name)
        {
            return eval_color_helpers(val);
        }

        while i < bytes.len() {
            let b = bytes[i];
            if b == b'"' {
                in_str = !in_str;
                out.push('"');
                i += 1;
                continue;
            }
            if b == b'$' && !in_str {
                let start = i + 1;
                let mut end = start;
                while end < bytes.len()
                    && (bytes[end].is_ascii_alphanumeric()
                        || bytes[end] == b'_'
                        || bytes[end] == b'-'
                        || bytes[end] == b'.')
                {
                    end += 1;
                }
                while end > start && bytes[end - 1] == b'.' {
                    end -= 1;
                }
                if end > start {
                    let name = &input[start..end];
                    if let Some(val) = self.vars.get(name) {
                        out.push_str(val.trim_matches('"'));
                        i = end;
                        continue;
                    }
                }
            }
            let ch = input[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
        eval_color_helpers(&out)
    }
}

fn eval_color_helpers(s: &str) -> String {
    let mut cur = s.to_string();
    for func in ["alpha(", "lighten(", "darken("] {
        while let Some(pos) = cur.find(func) {
            let arg_start = pos + func.len();
            if let Some(close_rel) = find_matching_paren(&cur[arg_start..]) {
                let inner = &cur[arg_start..arg_start + close_rel];
                let args = split_top_level_commas(inner);
                if args.len() == 2
                    && let (Ok(c), Ok(v)) = (Color::parse(args[0].trim()), args[1].trim().parse::<f32>())
                {
                    let res = match func {
                        "alpha(" => c.with_alpha(v),
                        "lighten(" => c.lighten(v),
                        _ => c.darken(v),
                    };
                    let [r, g, b, _] = res.to_straight_rgba8();
                    let repl = format!("rgba({r},{g},{b},{:.4})", res.a);
                    cur.replace_range(pos..arg_start + close_rel + 1, &repl);
                    continue;
                }
            }
            break;
        }
    }
    cur
}

fn apply_layer_prop(layer: &mut Layer, key: &str, val: &str, base_dir: &Path) -> Result<()> {
    match key {
        "id" => layer.id = unquote(val),
        "role" => layer.role = Some(unquote(val)),
        "visible" => layer.visible = parse_bool(val)?,
        "z" | "z-index" => {
            layer.z_index = val
                .trim()
                .parse()
                .map_err(|_| VernisError::Parse(format!("Invalid z-index '{val}'")))?;
        }
        "display" => {
            layer.layout.display = match val.trim().to_ascii_lowercase().as_str() {
                "flex-row" | "row" | "hstack" => DisplayMode::FlexRow,
                "flex-col" | "col" | "column" | "vstack" => DisplayMode::FlexCol,
                "grid" => DisplayMode::Grid,
                "block" | "stack" => DisplayMode::Block,
                _ => return Err(VernisError::Parse(format!("Unknown display '{val}'"))),
            };
        }
        "pos" | "position" => {
            layer.layout.position = match val.trim().to_ascii_lowercase().as_str() {
                "absolute" | "abs" => PositionMode::Absolute,
                "relative" | "rel" | "flow" => PositionMode::Relative,
                _ => return Err(VernisError::Parse(format!("Unknown position '{val}'"))),
            };
        }
        "anchor" => {
            layer.layout.anchor = match val.trim().to_ascii_lowercase().as_str() {
                "top-left" | "tl" => Anchor::TopLeft,
                "top-center" | "top" | "tc" => Anchor::TopCenter,
                "top-right" | "tr" => Anchor::TopRight,
                "center-left" | "left" | "cl" => Anchor::CenterLeft,
                "center" | "c" => Anchor::Center,
                "center-right" | "right" | "cr" => Anchor::CenterRight,
                "bottom-left" | "bl" => Anchor::BottomLeft,
                "bottom-center" | "bottom" | "bc" => Anchor::BottomCenter,
                "bottom-right" | "br" => Anchor::BottomRight,
                _ => return Err(VernisError::Parse(format!("Unknown anchor '{val}'"))),
            };
        }
        "x" => layer.layout.x = parse_f32(val)?,
        "y" => layer.layout.y = parse_f32(val)?,
        "w" | "width" => layer.layout.width = parse_dim(val)?,
        "h" | "height" => layer.layout.height = parse_dim(val)?,
        "size" => {
            let parts: Vec<&str> = val.split_whitespace().collect();
            if parts.len() == 1 {
                let d = parse_dim(parts[0])?;
                layer.layout.width = d;
                layer.layout.height = d;
            } else if parts.len() >= 2 {
                layer.layout.width = parse_dim(parts[0])?;
                layer.layout.height = parse_dim(parts[1])?;
            }
        }
        "min-w" => layer.layout.min_w = Some(parse_f32(val)?),
        "max-w" => layer.layout.max_w = Some(parse_f32(val)?),
        "min-h" => layer.layout.min_h = Some(parse_f32(val)?),
        "max-h" => layer.layout.max_h = Some(parse_f32(val)?),
        "grow" | "flex-grow" => layer.layout.flex_grow = parse_f32(val)?,
        "shrink" | "flex-shrink" => layer.layout.flex_shrink = parse_f32(val)?,
        "wrap" | "flex-wrap" => layer.layout.flex_wrap = parse_bool(val)?,
        "justify" | "justify-content" => {
            layer.layout.justify = match val.trim().to_ascii_lowercase().as_str() {
                "start" | "flex-start" => Justify::Start,
                "center" => Justify::Center,
                "end" | "flex-end" => Justify::End,
                "space-between" | "between" => Justify::SpaceBetween,
                "space-around" | "around" => Justify::SpaceAround,
                "space-evenly" | "evenly" => Justify::SpaceEvenly,
                _ => return Err(VernisError::Parse(format!("Unknown justify '{val}'"))),
            };
        }
        "align" | "align-items" => {
            layer.layout.align_items = parse_align(val)?;
        }
        "align-self" => {
            layer.layout.align_self = Some(parse_align(val)?);
        }
        "gap" => {
            if let LayerKind::Chart { spec } = &mut layer.kind {
                spec.gap = parse_f32(val)?;
            } else if let LayerKind::Markdown { style, .. } = &mut layer.kind {
                style.item_gap = parse_f32(val)?;
            } else {
                let nums = parse_f32_list(val)?;
                if nums.len() == 1 {
                    layer.layout.gap = [nums[0], nums[0]];
                } else if nums.len() >= 2 {
                    layer.layout.gap = [nums[0], nums[1]];
                }
            }
        }
        "p" | "padding" => layer.layout.padding = parse_box_edges(val)?,
        "m" | "margin" => layer.layout.margin = parse_box_edges(val)?,
        "cols" | "grid-cols" => layer.layout.grid_cols = parse_tracks(val)?,
        "rows" | "grid-rows" => layer.layout.grid_rows = parse_tracks(val)?,
        "col-span" => {
            layer.layout.col_span = val
                .trim()
                .parse()
                .map_err(|_| VernisError::Parse(format!("Invalid col-span '{val}'")))?;
        }
        "row-span" => {
            layer.layout.row_span = val
                .trim()
                .parse()
                .map_err(|_| VernisError::Parse(format!("Invalid row-span '{val}'")))?;
        }
        "r" | "radius" | "corner-radius" => {
            let nums = parse_f32_list(val)?;
            if let LayerKind::Chart { spec } = &mut layer.kind
                && nums.len() == 1
            {
                spec.bar_radius = nums[0];
            }
            layer.corner_radii = match nums.len() {
                1 => [nums[0]; 4],
                2 => [nums[0], nums[1], nums[0], nums[1]],
                4 => [nums[0], nums[1], nums[2], nums[3]],
                _ => return Err(VernisError::Parse(format!("Invalid radius '{val}'"))),
            };
        }
        "smooth" | "smoothing" | "corner-smoothing" => {
            layer.corner_smoothing = parse_f32(val)?.clamp(0.0, 1.0);
        }
        "fill" | "bg" | "color" => {
            let paint = parse_paint(val, base_dir)?;
            match &mut layer.kind {
                LayerKind::Text { style, .. } => {
                    if key == "bg" {
                        layer.fills.push(paint);
                    } else {
                        style.fill = paint;
                    }
                }
                LayerKind::Qr { fg, .. } | LayerKind::Barcode { fg, .. } => {
                    if key == "bg" {
                        layer.fills.push(paint);
                    } else {
                        *fg = paint;
                    }
                }
                LayerKind::Chart { spec } => {
                    if key == "bg" {
                        layer.fills.push(paint);
                    } else {
                        spec.accent = paint;
                    }
                }
                LayerKind::Markdown { style, .. } => {
                    if key == "bg" {
                        layer.fills.push(paint);
                    } else if let Paint::Solid(c) = paint {
                        style.text_color = c;
                    }
                }
                _ => layer.fills.push(paint),
            }
        }
        "dot-radius" => {
            if let LayerKind::Qr { dot_radius, .. } = &mut layer.kind {
                *dot_radius = parse_f32(val)?.clamp(0.0, 0.48);
            }
        }
        "data" => {
            if let LayerKind::Qr { data, .. } | LayerKind::Barcode { data, .. } = &mut layer.kind {
                *data = unquote(val);
            }
        }
        "material" => {
            if let LayerKind::Sculpture { spec } = &mut layer.kind {
                spec.material = SculptureMaterial::parse(&unquote(val))?;
            }
        }
        "primary" => {
            if let LayerKind::Sculpture { spec } = &mut layer.kind {
                spec.primary = Color::parse(val)?;
            }
        }
        "secondary" => {
            if let LayerKind::Sculpture { spec } = &mut layer.kind {
                spec.secondary = Color::parse(val)?;
            }
        }
        "accent" => {
            match &mut layer.kind {
                LayerKind::Sculpture { spec } => {
                    spec.accent = Color::parse(val)?;
                }
                LayerKind::Markdown { style, .. } => {
                    style.accent_color = Color::parse(val)?;
                }
                _ => {}
            }
        }
        "yaw" => {
            if let LayerKind::Sculpture { spec } = &mut layer.kind {
                spec.yaw_deg = parse_f32(val)?;
            }
        }
        "pitch" => {
            if let LayerKind::Sculpture { spec } = &mut layer.kind {
                spec.pitch_deg = parse_f32(val)?;
            }
        }
        "zoom" => {
            if let LayerKind::Sculpture { spec } = &mut layer.kind {
                spec.zoom = parse_f32(val)?;
            }
        }
        "roughness" => {
            if let LayerKind::Sculpture { spec } = &mut layer.kind {
                spec.roughness = parse_f32(val)?;
            }
        }
        "stroke" => {
            layer.stroke = Some(parse_layer_stroke(val, base_dir)?);
        }
        "opacity" => layer.opacity = parse_f32(val)?.clamp(0.0, 1.0),
        "blend" | "blend-mode" => layer.blend_mode = BlendMode::parse(&unquote(val))?,
        "blur" => layer.blur = parse_f32(val)?.max(0.0),
        "backdrop-blur" | "glass" => {
            layer.backdrop_blur = Some(parse_backdrop_blur(val)?);
        }
        "shadow" | "shadows" => {
            let parsed = parse_shadows(val)?;
            if let LayerKind::Text { style, .. } = &mut layer.kind {
                style.shadows.extend(parsed);
            } else {
                layer.shadows.extend(parsed);
            }
        }
        "clip" | "clip-children" | "overflow" => {
            let l = val.trim().to_ascii_lowercase();
            layer.clip_children = l == "true" || l == "hidden" || l == "clip";
        }
        "mask" => {
            let l = val.trim().to_ascii_lowercase();
            layer.is_mask = l != "false" && l != "none";
            if l.contains("lum") {
                layer.mask_luminance = true;
            }
            if l.contains("inv") {
                layer.mask_invert = true;
            }
        }
        "rotate" | "rotate-z" => layer.transform.rotate_deg = parse_f32(val)?,
        "rotate-x" => layer.transform.rotate_x_deg = parse_f32(val)?,
        "rotate-y" => layer.transform.rotate_y_deg = parse_f32(val)?,
        "perspective" => layer.transform.perspective = parse_f32(val)?.max(50.0),
        "sheen" => layer.transform.sheen = parse_f32(val)?.clamp(0.0, 1.0),
        "scale" => {
            let nums = parse_f32_list(val)?;
            if nums.len() == 1 {
                layer.transform.scale_x = nums[0];
                layer.transform.scale_y = nums[0];
            } else if nums.len() >= 2 {
                layer.transform.scale_x = nums[0];
                layer.transform.scale_y = nums[1];
            }
        }
        "skew" => {
            let nums = parse_f32_list(val)?;
            if nums.len() == 1 {
                layer.transform.skew_x = nums[0];
            } else if nums.len() >= 2 {
                layer.transform.skew_x = nums[0];
                layer.transform.skew_y = nums[1];
            }
        }
        "translate" => {
            let nums = parse_f32_list(val)?;
            if nums.len() >= 2 {
                layer.transform.translate_x = nums[0];
                layer.transform.translate_y = nums[1];
            }
        }
        "pivot" => {
            let nums = parse_f32_list(val)?;
            if nums.len() >= 2 {
                layer.transform.pivot = [nums[0], nums[1]];
            }
        }
        // Text & Markdown properties
        "content" | "text" => {
            match &mut layer.kind {
                LayerKind::Text { content, .. } | LayerKind::Markdown { content, .. } => {
                    *content = unquote(val);
                }
                _ => {}
            }
        }
        "font" => {
            match &mut layer.kind {
                LayerKind::Text { style, .. } => {
                    apply_font_shorthand(style, val)?;
                }
                LayerKind::Markdown { style, .. } => {
                    let mut tmp = TextStyle {
                        font_family: style.font_family.clone(),
                        font_size: style.font_size,
                        weight: style.weight,
                        ..Default::default()
                    };
                    apply_font_shorthand(&mut tmp, val)?;
                    style.font_family = tmp.font_family;
                    style.font_size = tmp.font_size;
                    style.weight = tmp.weight;
                }
                _ => {}
            }
        }
        "font-family" | "family" => {
            match &mut layer.kind {
                LayerKind::Text { style, .. } => style.font_family = unquote(val),
                LayerKind::Markdown { style, .. } => style.font_family = unquote(val),
                _ => {}
            }
        }
        "cjk-font" | "cjk-family" => {
            if let LayerKind::Text { style, .. } = &mut layer.kind {
                style.cjk_family = Some(unquote(val));
            }
        }
        "font-size" | "fs" => {
            match &mut layer.kind {
                LayerKind::Text { style, .. } => style.font_size = parse_f32(val)?,
                LayerKind::Markdown { style, .. } => style.font_size = parse_f32(val)?,
                _ => {}
            }
        }
        "weight" | "font-weight" => {
            match &mut layer.kind {
                LayerKind::Text { style, .. } => style.weight = parse_weight(val)?,
                LayerKind::Markdown { style, .. } => style.weight = parse_weight(val)?,
                _ => {}
            }
        }
        "italic" => {
            if let LayerKind::Text { style, .. } = &mut layer.kind {
                style.italic = parse_bool(val)?;
            }
        }
        "leading" | "line-height" => {
            match &mut layer.kind {
                LayerKind::Text { style, .. } => style.line_height = parse_f32(val)?,
                LayerKind::Markdown { style, .. } => style.line_height = parse_f32(val)?,
                _ => {}
            }
        }
        "tracking" | "letter-spacing" => {
            if let LayerKind::Text { style, .. } = &mut layer.kind {
                style.letter_spacing = parse_f32(val)?;
            }
        }
        "text-align" => {
            if let LayerKind::Text { style, .. } = &mut layer.kind {
                style.align = match val.trim().to_ascii_lowercase().as_str() {
                    "left" | "start" => TextAlign::Left,
                    "center" => TextAlign::Center,
                    "right" | "end" => TextAlign::Right,
                    _ => return Err(VernisError::Parse(format!("Unknown text-align '{val}'"))),
                };
            }
        }
        "max-lines" => {
            if let LayerKind::Text { style, .. } = &mut layer.kind {
                style.max_lines = Some(
                    val.trim()
                        .parse()
                        .map_err(|_| VernisError::Parse(format!("Invalid max-lines '{val}'")))?,
                );
            }
        }
        "ellipsis" => {
            if let LayerKind::Text { style, .. } = &mut layer.kind {
                style.ellipsis = parse_bool(val)?;
            }
        }
        "uppercase" => {
            if let LayerKind::Text { style, .. } = &mut layer.kind {
                style.uppercase = parse_bool(val)?;
            }
        }
        "rich" => {
            if let LayerKind::Text { style, .. } = &mut layer.kind {
                style.rich = parse_bool(val)?;
            }
        }
        "arc-radius" => {
            if let LayerKind::Text { style, .. } = &mut layer.kind {
                style.arc_radius = Some(parse_f32(val)?);
            }
        }
        "arc-angle" => {
            if let LayerKind::Text { style, .. } = &mut layer.kind {
                style.arc_angle_deg = parse_f32(val)?;
            }
        }
        "arc-inside" => {
            if let LayerKind::Text { style, .. } = &mut layer.kind {
                style.arc_inside = parse_bool(val)?;
            }
        }
        "text-stroke" => {
            if let LayerKind::Text { style, .. } = &mut layer.kind {
                let st = parse_layer_stroke(val, base_dir)?;
                style.stroke = Some((st.paint, st.width));
            }
        }
        "text-shadow" => {
            if let LayerKind::Text { style, .. } = &mut layer.kind {
                style.shadows.extend(parse_shadows(val)?);
            }
        }
        // Image / Path / Star properties
        "src" => {
            if let LayerKind::Image { src, .. } = &mut layer.kind {
                *src = unquote(val);
            }
        }
        "fit" => {
            if let LayerKind::Image { fit, .. } = &mut layer.kind {
                *fit = match val.trim().to_ascii_lowercase().as_str() {
                    "cover" => ImageFit::Cover,
                    "contain" => ImageFit::Contain,
                    "fill" => ImageFit::Fill,
                    "tile" | "repeat" => ImageFit::Tile,
                    _ => return Err(VernisError::Parse(format!("Unknown image fit '{val}'"))),
                };
            }
        }
        "focal" => {
            if let LayerKind::Image { focal, .. } = &mut layer.kind {
                let nums = parse_f32_list(val)?;
                if nums.len() >= 2 {
                    *focal = [nums[0], nums[1]];
                }
            }
        }
        "d" => {
            if let LayerKind::Path { d, .. } = &mut layer.kind {
                *d = unquote(val);
            }
        }
        "viewbox" | "view-box" => {
            if let LayerKind::Path { view_box, .. } = &mut layer.kind {
                let nums = parse_f32_list(val)?;
                if nums.len() == 4 {
                    *view_box = Some([nums[0], nums[1], nums[2], nums[3]]);
                }
            }
        }
        "fill-rule" => {
            if let LayerKind::Path { fill_rule, .. } = &mut layer.kind {
                *fill_rule = match val.trim().to_ascii_lowercase().as_str() {
                    "evenodd" | "even-odd" => FillRule::EvenOdd,
                    _ => FillRule::NonZero,
                };
            }
        }
        "points" => {
            if let LayerKind::Star { points, .. } = &mut layer.kind {
                *points = val
                    .trim()
                    .parse()
                    .map_err(|_| VernisError::Parse(format!("Invalid star points '{val}'")))?;
            }
        }
        "inner-ratio" => {
            if let LayerKind::Star { inner_ratio, .. } = &mut layer.kind {
                *inner_ratio = parse_f32(val)?;
            }
        }
        // Native Vector Chart properties (`chart bar|donut|sparkline|ring`)
        "type" | "chart-type" => {
            if let LayerKind::Chart { spec } = &mut layer.kind {
                spec.kind = ChartKind::parse(&unquote(val))?;
            }
        }
        "values" | "series" => {
            if let LayerKind::Chart { spec } = &mut layer.kind {
                spec.values = parse_f32_list(&val.replace(',', " "))?;
            }
        }
        "labels" | "categories" => {
            if let LayerKind::Chart { spec } = &mut layer.kind {
                spec.labels = split_tokens_preserving_parens(&val.replace(',', " "))
                    .into_iter()
                    .map(|t| unquote(&t))
                    .collect();
            }
        }
        "colors" | "palette" => {
            if let LayerKind::Chart { spec } = &mut layer.kind {
                let toks = split_tokens_preserving_parens(&val.replace(',', " "));
                let mut cols = Vec::with_capacity(toks.len());
                for t in toks {
                    cols.push(Color::parse(&t)?);
                }
                spec.colors = cols;
            }
        }
        "track" | "track-color" => {
            if let LayerKind::Chart { spec } = &mut layer.kind {
                spec.track_color = Color::parse(val)?;
            }
        }
        "grid" | "grid-color" => {
            if let LayerKind::Chart { spec } = &mut layer.kind {
                let l = val.trim().to_ascii_lowercase();
                if l == "none" || l == "false" || l == "off" {
                    spec.show_grid = false;
                    spec.grid_color = None;
                } else {
                    spec.show_grid = true;
                    spec.grid_color = Some(Color::parse(val)?);
                }
            }
        }
        "label-color" => {
            if let LayerKind::Chart { spec } = &mut layer.kind {
                spec.label_color = Color::parse(val)?;
            }
        }
        "thickness" | "line-width" => {
            if let LayerKind::Chart { spec } = &mut layer.kind {
                spec.thickness = parse_f32(val)?;
            }
        }
        "bar-radius" => {
            if let LayerKind::Chart { spec } = &mut layer.kind {
                spec.bar_radius = parse_f32(val)?;
            }
        }
        "orientation" => {
            if let LayerKind::Chart { spec } = &mut layer.kind {
                let l = unquote(val).to_ascii_lowercase();
                spec.horizontal = l == "horizontal" || l == "h" || l == "row";
            }
        }
        "center-label" | "value-label" => {
            if let LayerKind::Chart { spec } = &mut layer.kind {
                spec.center_label = Some(unquote(val));
            }
        }
        "center-sub" | "sub-label" => {
            if let LayerKind::Chart { spec } = &mut layer.kind {
                spec.center_sub = Some(unquote(val));
            }
        }
        "max" | "max-value" => {
            if let LayerKind::Chart { spec } = &mut layer.kind {
                spec.max_value = Some(parse_f32(val)?);
            }
        }
        "area-opacity" => {
            if let LayerKind::Chart { spec } = &mut layer.kind {
                spec.area_opacity = parse_f32(val)?.clamp(0.0, 1.0);
            }
        }
        "show-peak" | "peak" => {
            if let LayerKind::Chart { spec } = &mut layer.kind {
                spec.show_peak = parse_bool(val)?;
            }
        }
        // Markdown styling properties
        "heading-color" => {
            if let LayerKind::Markdown { style, .. } = &mut layer.kind {
                style.heading_color = Color::parse(val)?;
            }
        }
        "bold-color" => {
            if let LayerKind::Markdown { style, .. } = &mut layer.kind {
                style.bold_color = Color::parse(val)?;
            }
        }
        "bullet-color" => {
            if let LayerKind::Markdown { style, .. } = &mut layer.kind {
                style.accent_color = Color::parse(val)?;
            }
        }
        "code-bg" => {
            if let LayerKind::Markdown { style, .. } = &mut layer.kind {
                style.code_bg = Color::parse(val)?;
            }
        }
        "code-color" => {
            if let LayerKind::Markdown { style, .. } = &mut layer.kind {
                style.code_color = Color::parse(val)?;
            }
        }
        "code-border" => {
            if let LayerKind::Markdown { style, .. } = &mut layer.kind {
                style.code_border = Color::parse(val)?;
            }
        }
        "item-gap" => {
            if let LayerKind::Markdown { style, .. } = &mut layer.kind {
                style.item_gap = parse_f32(val)?;
            }
        }
        _ => {
            return Err(VernisError::Parse(format!(
                "Unknown layer property '{key}: {val}'"
            )));
        }
    }
    Ok(())
}

fn apply_grade_prop(grade: &mut ColorGrade, key: &str, val: &str, base_dir: &Path) -> Result<()> {
    match key {
        "exposure" => grade.exposure = parse_f32(val)?,
        "brightness" => grade.brightness = parse_f32(val)?,
        "contrast" => grade.contrast = parse_f32(val)?,
        "saturation" | "saturate" => grade.saturation = Some(parse_f32(val)?),
        "vibrance" => grade.vibrance = parse_f32(val)?,
        "temperature" | "temp" => grade.temperature = parse_f32(val)?,
        "tint" => grade.tint = parse_f32(val)?,
        "hue" | "hue-rotate" => grade.hue_rotate_deg = parse_f32(val)?,
        "levels" => {
            let n = parse_f32_list(val)?;
            if n.len() >= 3 {
                grade.levels = Some(LevelsSpec {
                    in_black: n[0],
                    gamma: n[1],
                    in_white: n[2],
                    out_black: n.get(3).copied().unwrap_or(0.0),
                    out_white: n.get(4).copied().unwrap_or(1.0),
                });
            }
        }
        "duotone" => {
            let parts = split_top_level_commas(val);
            if parts.len() == 2 {
                grade.duotone = Some((Color::parse(parts[0])?, Color::parse(parts[1])?));
            }
        }
        "vignette" => {
            let tokens = split_tokens_preserving_parens(val);
            let mut v = VignetteSpec::default();
            if let Some(s) = tokens.first() {
                v.strength = parse_f32(s)?;
            }
            if let Some(r) = tokens.get(1) {
                v.radius = parse_f32(r)?;
            }
            if let Some(sf) = tokens.get(2) {
                v.softness = parse_f32(sf)?;
            }
            if let Some(col) = tokens.get(3) {
                v.color = Color::parse(col)?;
            }
            grade.vignette = Some(v);
        }
        "grain" => {
            let tokens: Vec<&str> = val.split_whitespace().collect();
            let mut g = FilmGrainSpec::default();
            if let Some(a) = tokens.first() {
                g.amount = parse_f32(a)?;
            }
            if let Some(sz) = tokens.get(1)
                && let Ok(v) = parse_f32(sz)
            {
                g.size = v;
            }
            for tok in &tokens {
                if tok.eq_ignore_ascii_case("color") {
                    g.monochrome = false;
                } else if tok.eq_ignore_ascii_case("mono") {
                    g.monochrome = true;
                }
            }
            grade.grain = Some(g);
        }
        "bloom" | "halation" => {
            let tokens = split_tokens_preserving_parens(val);
            let mut b = BloomSpec::default();
            if let Some(t) = tokens.first() {
                b.threshold = parse_f32(t)?;
            }
            if let Some(r) = tokens.get(1) {
                b.radius = parse_f32(r)?;
            }
            if let Some(i) = tokens.get(2) {
                b.intensity = parse_f32(i)?;
            }
            if let Some(c) = tokens.get(3) {
                b.tint = Color::parse(c)?;
            }
            grade.bloom = Some(b);
        }
        "chromatic" | "chromatic-aberration" => {
            grade.chromatic_aberration = parse_f32(val)?;
        }
        "sharpen" | "unsharp" => {
            let nums = parse_f32_list(val)?;
            grade.sharpen = Some(SharpenSpec {
                amount: nums.first().copied().unwrap_or(0.3),
                radius: nums.get(1).copied().unwrap_or(1.2),
            });
        }
        "shadows" => {
            let tokens = split_tokens_preserving_parens(val);
            if let Some(c) = tokens.first() {
                let col = Color::parse(c)?;
                let st = tokens.get(1).map(|s| parse_f32(s)).transpose()?.unwrap_or(0.35);
                grade.shadow_tint = Some((col, st));
            }
        }
        "highlights" => {
            let tokens = split_tokens_preserving_parens(val);
            if let Some(c) = tokens.first() {
                let col = Color::parse(c)?;
                let st = tokens.get(1).map(|s| parse_f32(s)).transpose()?.unwrap_or(0.35);
                grade.highlight_tint = Some((col, st));
            }
        }
        "lut" => {
            let tokens = split_tokens_preserving_parens(val);
            if tokens.is_empty() {
                return Err(VernisError::Parse("Empty lut value".into()));
            }
            let target = unquote(&tokens[0]);
            let intensity = tokens
                .get(1)
                .map(|s| parse_f32(s))
                .transpose()?
                .unwrap_or(1.0);
            let lut = if target.ends_with(".cube") {
                let p = Path::new(&target);
                let full = if p.is_absolute() {
                    p.to_path_buf()
                } else {
                    base_dir.join(p)
                };
                Lut3D::from_cube_file(&full)?
            } else {
                Lut3D::from_preset(&target)?
            };
            grade.lut = Some((Arc::new(lut), intensity));
        }
        _ => return Err(VernisError::Parse(format!("Unknown grade property '{key}'"))),
    }
    Ok(())
}

pub fn parse_paint(val: &str, _base_dir: &Path) -> Result<Paint> {
    let s = val.trim();
    if s.eq_ignore_ascii_case("none") {
        return Ok(Paint::None);
    }
    if let Some(inner) = strip_call(s, "linear")
        .or_else(|| strip_call(s, "linear-gradient"))
    {
        let args = split_top_level_commas(inner);
        if args.len() < 2 {
            return Err(VernisError::Parse(format!("Invalid linear gradient '{s}'")));
        }
        let (angle_deg, stop_slice) = if let Ok(ang) = parse_angle_opt(args[0]) {
            (ang, &args[1..])
        } else {
            (180.0, &args[..])
        };
        let stops = parse_gradient_stops(stop_slice)?;
        return Ok(Paint::LinearGradient { angle_deg, stops });
    }
    if let Some(inner) = strip_call(s, "radial")
        .or_else(|| strip_call(s, "radial-gradient"))
    {
        let args = split_top_level_commas(inner);
        if args.len() < 2 {
            return Err(VernisError::Parse(format!("Invalid radial gradient '{s}'")));
        }
        let first_nums = parse_f32_list(args[0]);
        let (cx, cy, rx, ry, stop_slice) = match first_nums {
            Ok(nums) if nums.len() == 4 => (nums[0], nums[1], nums[2], nums[3], &args[1..]),
            Ok(nums) if nums.len() == 3 => (nums[0], nums[1], nums[2], nums[2], &args[1..]),
            Ok(nums) if nums.len() == 2 => (nums[0], nums[1], 0.5, 0.5, &args[1..]),
            _ => (0.5, 0.5, 0.5, 0.5, &args[..]),
        };
        let stops = parse_gradient_stops(stop_slice)?;
        return Ok(Paint::RadialGradient {
            cx,
            cy,
            rx,
            ry,
            stops,
        });
    }
    if let Some(inner) = strip_call(s, "conic")
        .or_else(|| strip_call(s, "conic-gradient"))
    {
        let args = split_top_level_commas(inner);
        let (cx, cy, start_angle_deg, stop_slice) = match parse_f32_list(args[0]) {
            Ok(nums) if nums.len() == 3 => (nums[0], nums[1], nums[2], &args[1..]),
            Ok(nums) if nums.len() == 1 => (0.5, 0.5, nums[0], &args[1..]),
            _ => (0.5, 0.5, 0.0, &args[..]),
        };
        let stops = parse_gradient_stops(stop_slice)?;
        return Ok(Paint::ConicGradient {
            cx,
            cy,
            start_angle_deg,
            stops,
        });
    }
    if let Some(inner) = strip_call(s, "mesh") {
        let args = split_top_level_commas(inner);
        if args.is_empty() {
            return Err(VernisError::Parse("Empty mesh gradient".into()));
        }
        let base = Color::parse(args[0])?;
        let mut points = Vec::new();
        for pt_raw in &args[1..] {
            let t = pt_raw.trim();
            let trimmed = t
                .strip_prefix('(')
                .and_then(|s| s.strip_suffix(')'))
                .unwrap_or(t);
            let toks = split_tokens_preserving_parens(trimmed);
            if toks.len() < 4 {
                return Err(VernisError::Parse(format!(
                    "Mesh point expects '(x y radius color)', got '{pt_raw}'"
                )));
            }
            points.push(MeshPoint {
                x: parse_f32(&toks[0])?,
                y: parse_f32(&toks[1])?,
                radius: parse_f32(&toks[2])?,
                color: Color::parse(&toks[3])?,
            });
        }
        return Ok(Paint::MeshGradient { base, points });
    }
    if let Some(inner) = strip_call(s, "dot-grid") {
        let toks = split_tokens_preserving_parens(inner);
        if toks.len() < 3 {
            return Err(VernisError::Parse(format!(
                "dot-grid expects 'dot-grid(color spacing radius)', got '{s}'"
            )));
        }
        return Ok(Paint::DotGrid {
            color: Color::parse(&toks[0])?,
            spacing: parse_f32(&toks[1])?,
            radius: parse_f32(&toks[2])?,
        });
    }
    if let Some(inner) = strip_call(s, "line-grid") {
        let toks = split_tokens_preserving_parens(inner);
        if toks.len() < 3 {
            return Err(VernisError::Parse(format!(
                "line-grid expects 'line-grid(color spacing width)', got '{s}'"
            )));
        }
        return Ok(Paint::LineGrid {
            color: Color::parse(&toks[0])?,
            spacing: parse_f32(&toks[1])?,
            line_width: parse_f32(&toks[2])?,
        });
    }
    if let Some(inner) = strip_call(s, "brushed-metal") {
        let args = split_top_level_commas(inner);
        let toks: Vec<String> = if args.len() >= 2 {
            args.into_iter().map(|a| a.trim().to_string()).collect()
        } else {
            split_tokens_preserving_parens(inner)
        };
        if toks.len() < 2 {
            return Err(VernisError::Parse(format!(
                "brushed-metal expects 'brushed-metal(base, streak, [angle], [contrast])', got '{s}'"
            )));
        }
        let angle = toks
            .get(2)
            .map(|a| parse_angle_opt(a).or_else(|_| parse_f32(a)))
            .transpose()?
            .unwrap_or(0.0);
        let contrast = toks.get(3).map(|c| parse_f32(c)).transpose()?.unwrap_or(1.0);
        return Ok(Paint::BrushedMetal {
            base: Color::parse(&toks[0])?,
            streak: Color::parse(&toks[1])?,
            angle_deg: angle,
            contrast,
        });
    }
    if let Some(inner) = strip_call(s, "halftone") {
        let args = split_top_level_commas(inner);
        let toks: Vec<String> = if args.len() >= 2 {
            args.into_iter().map(|a| a.trim().to_string()).collect()
        } else {
            split_tokens_preserving_parens(inner)
        };
        if toks.len() < 3 {
            return Err(VernisError::Parse(format!(
                "halftone expects 'halftone(bg, dot, spacing, [angle], [ratio])', got '{s}'"
            )));
        }
        let angle = toks
            .get(3)
            .map(|a| parse_angle_opt(a).or_else(|_| parse_f32(a)))
            .transpose()?
            .unwrap_or(45.0);
        let ratio = toks.get(4).map(|r| parse_f32(r)).transpose()?.unwrap_or(0.45);
        return Ok(Paint::Halftone {
            bg: Color::parse(&toks[0])?,
            dot: Color::parse(&toks[1])?,
            spacing: parse_f32(&toks[2])?,
            angle_deg: angle,
            ratio,
        });
    }
    if let Some(inner) = strip_call(s, "paper-grain") {
        let args = split_top_level_commas(inner);
        let toks: Vec<String> = if args.len() >= 2 {
            args.into_iter().map(|a| a.trim().to_string()).collect()
        } else {
            split_tokens_preserving_parens(inner)
        };
        if toks.is_empty() {
            return Err(VernisError::Parse("Empty paper-grain".into()));
        }
        return Ok(Paint::PaperGrain {
            base: Color::parse(&toks[0])?,
            intensity: toks.get(1).map(|v| parse_f32(v)).transpose()?.unwrap_or(0.06),
        });
    }
    if let Some(inner) = strip_call(s, "scanlines") {
        let args = split_top_level_commas(inner);
        let toks: Vec<String> = if args.len() >= 2 {
            args.into_iter().map(|a| a.trim().to_string()).collect()
        } else {
            split_tokens_preserving_parens(inner)
        };
        if toks.len() < 2 {
            return Err(VernisError::Parse(format!(
                "scanlines expects 'scanlines(color, spacing, [thickness])', got '{s}'"
            )));
        }
        return Ok(Paint::Scanlines {
            color: Color::parse(&toks[0])?,
            spacing: parse_f32(&toks[1])?,
            thickness: toks.get(2).map(|v| parse_f32(v)).transpose()?.unwrap_or(1.0),
        });
    }
    if let Some(inner) = strip_call(s, "silk-waves") {
        let args = split_top_level_commas(inner);
        if args.len() < 4 {
            return Err(VernisError::Parse(format!(
                "silk-waves expects 'silk-waves(base, c1, c2, c3, [scale], [angle])', got '{s}'"
            )));
        }
        let scale = args.get(4).map(|v| parse_f32(v)).transpose()?.unwrap_or(1.2);
        let angle = args
            .get(5)
            .map(|a| parse_angle_opt(a).or_else(|_| parse_f32(a)))
            .transpose()?
            .unwrap_or(25.0);
        return Ok(Paint::SilkWaves {
            base: Color::parse(args[0])?,
            c1: Color::parse(args[1])?,
            c2: Color::parse(args[2])?,
            c3: Color::parse(args[3])?,
            scale,
            angle_deg: angle,
        });
    }
    if let Some(inner) = strip_call(s, "topography") {
        let args = split_top_level_commas(inner);
        if args.len() < 2 {
            return Err(VernisError::Parse(format!(
                "topography expects 'topography(bg, line_color, [scale], [levels], [width])', got '{s}'"
            )));
        }
        return Ok(Paint::Topography {
            bg: Color::parse(args[0])?,
            line_color: Color::parse(args[1])?,
            scale: args.get(2).map(|v| parse_f32(v)).transpose()?.unwrap_or(1.2),
            levels: args.get(3).map(|v| parse_f32(v)).transpose()?.unwrap_or(14.0),
            line_width: args.get(4).map(|v| parse_f32(v)).transpose()?.unwrap_or(1.1),
        });
    }
    if let Some(inner) = strip_call(s, "caustics") {
        let args = split_top_level_commas(inner);
        if args.len() < 2 {
            return Err(VernisError::Parse(format!(
                "caustics expects 'caustics(base, glow, [scale], [intensity])', got '{s}'"
            )));
        }
        return Ok(Paint::Caustics {
            base: Color::parse(args[0])?,
            glow: Color::parse(args[1])?,
            scale: args.get(2).map(|v| parse_f32(v)).transpose()?.unwrap_or(1.4),
            intensity: args.get(3).map(|v| parse_f32(v)).transpose()?.unwrap_or(0.85),
        });
    }
    if let Some(inner) = strip_call(s, "ray-burst") {
        let args = split_top_level_commas(inner);
        if args.len() < 3 {
            return Err(VernisError::Parse(format!(
                "ray-burst expects 'ray-burst(cx, cy, color, [rays], [twist], [softness])', got '{s}'"
            )));
        }
        return Ok(Paint::RayBurst {
            cx: parse_f32(args[0])?,
            cy: parse_f32(args[1])?,
            color: Color::parse(args[2])?,
            rays: args.get(3).map(|v| parse_f32(v)).transpose()?.unwrap_or(14.0),
            twist: args.get(4).map(|v| parse_f32(v)).transpose()?.unwrap_or(0.0),
            softness: args.get(5).map(|v| parse_f32(v)).transpose()?.unwrap_or(0.55),
        });
    }
    if let Some(inner) = strip_call(s, "bokeh") {
        let args = split_top_level_commas(inner);
        if args.len() < 2 {
            return Err(VernisError::Parse(format!(
                "bokeh expects 'bokeh(c1, c2, [count], [min_r], [max_r], [seed])', got '{s}'"
            )));
        }
        return Ok(Paint::Bokeh {
            c1: Color::parse(args[0])?,
            c2: Color::parse(args[1])?,
            count: (args.get(2).map(|v| parse_f32(v)).transpose()?.unwrap_or(28.0))
                .clamp(0.0, 2000.0) as usize,
            min_r: args.get(3).map(|v| parse_f32(v)).transpose()?.unwrap_or(18.0),
            max_r: args.get(4).map(|v| parse_f32(v)).transpose()?.unwrap_or(72.0),
            seed: args.get(5).map(|v| parse_f32(v)).transpose()?.unwrap_or(42.0).max(0.0) as u32,
        });
    }
    Ok(Paint::Solid(Color::parse(s)?))
}

fn parse_gradient_stops(items: &[&str]) -> Result<Vec<GradientStop>> {
    let n = items.len();
    let mut raw: Vec<(Color, Option<f32>)> = Vec::with_capacity(n);
    for item in items {
        let toks = split_tokens_preserving_parens(item.trim());
        if toks.is_empty() {
            continue;
        }
        let col = Color::parse(&toks[0])?;
        let off = if let Some(pos_tok) = toks.get(1) {
            if let Some(pct) = pos_tok.strip_suffix('%') {
                Some((parse_f32(pct)? / 100.0).clamp(0.0, 1.0))
            } else {
                Some(parse_f32(pos_tok)?.clamp(0.0, 1.0))
            }
        } else {
            None
        };
        raw.push((col, off));
    }
    let count = raw.len();
    let mut stops = Vec::with_capacity(count);
    for (i, (color, off)) in raw.into_iter().enumerate() {
        let offset = off.unwrap_or_else(|| {
            if count <= 1 {
                0.0
            } else {
                i as f32 / (count - 1) as f32
            }
        });
        stops.push(GradientStop { offset, color });
    }
    Ok(stops)
}

fn parse_layer_stroke(val: &str, base_dir: &Path) -> Result<LayerStroke> {
    let toks = split_tokens_preserving_parens(val);
    if toks.len() < 2 {
        return Err(VernisError::Parse(format!(
            "Stroke expects 'width [inside|center|outside] paint ...', got '{val}'"
        )));
    }
    let mut st = LayerStroke {
        width: parse_f32(&toks[0])?,
        ..Default::default()
    };
    let mut idx = 1usize;
    if let Some(t) = toks.get(idx) {
        match t.to_ascii_lowercase().as_str() {
            "inside" => {
                st.align = StrokeAlign::Inside;
                idx += 1;
            }
            "outside" => {
                st.align = StrokeAlign::Outside;
                idx += 1;
            }
            "center" => {
                st.align = StrokeAlign::Center;
                idx += 1;
            }
            _ => {}
        }
    }
    if let Some(paint_tok) = toks.get(idx) {
        st.paint = parse_paint(paint_tok, base_dir)?;
        idx += 1;
    }
    for tok in &toks[idx..] {
        if let Some(inner) = strip_call(tok, "dash") {
            st.dash_array = parse_f32_list(&inner.replace(',', " "))?;
        } else if let Some(inner) = strip_call(tok, "cap") {
            st.cap = match inner.trim().to_ascii_lowercase().as_str() {
                "round" => LineCap::Round,
                "square" => LineCap::Square,
                _ => LineCap::Butt,
            };
        } else if let Some(inner) = strip_call(tok, "join") {
            st.join = match inner.trim().to_ascii_lowercase().as_str() {
                "round" => LineJoin::Round,
                "bevel" => LineJoin::Bevel,
                _ => LineJoin::Miter,
            };
        }
    }
    Ok(st)
}

fn parse_backdrop_blur(val: &str) -> Result<BackdropBlurSpec> {
    let toks = split_tokens_preserving_parens(val);
    let mut spec = BackdropBlurSpec::default();
    for tok in toks {
        if let Some(inner) = strip_call(&tok, "saturate") {
            spec.saturate = parse_f32(inner)?;
        } else if let Some(inner) = strip_call(&tok, "brightness") {
            spec.brightness = parse_f32(inner)?;
        } else if let Some(inner) = strip_call(&tok, "noise") {
            spec.frost_noise = parse_f32(inner)?;
        } else if let Some(inner) = strip_call(&tok, "refract") {
            spec.refract = parse_f32(inner)?;
        } else if let Ok(r) = parse_f32(&tok) {
            spec.radius = r;
        }
    }
    Ok(spec)
}

fn parse_shadows(val: &str) -> Result<Vec<ShadowSpec>> {
    let mut out = Vec::new();
    for entry in split_top_level_commas(val) {
        let toks = split_tokens_preserving_parens(entry.trim());
        if toks.is_empty() {
            continue;
        }
        let mut inset = false;
        let mut nums = Vec::new();
        let mut color = Color::new(0.0, 0.0, 0.0, 0.45);
        for tok in toks {
            if tok.eq_ignore_ascii_case("inset") {
                inset = true;
            } else if let Ok(v) = parse_f32(&tok) {
                nums.push(v);
            } else {
                color = Color::parse(&tok)?;
            }
        }
        out.push(ShadowSpec {
            offset_x: nums.first().copied().unwrap_or(0.0),
            offset_y: nums.get(1).copied().unwrap_or(8.0),
            blur: nums.get(2).copied().unwrap_or(24.0),
            spread: nums.get(3).copied().unwrap_or(0.0),
            color,
            inset,
        });
    }
    Ok(out)
}

fn apply_font_shorthand(style: &mut TextStyle, val: &str) -> Result<()> {
    let toks = split_tokens_preserving_parens(val);
    if toks.is_empty() {
        return Ok(());
    }
    let mut idx = 0usize;
    if toks[0].starts_with('"') || parse_f32(&toks[0]).is_err() {
        style.font_family = unquote(&toks[0]);
        idx += 1;
    }
    if let Some(sz) = toks.get(idx)
        && let Ok(v) = parse_f32(sz)
    {
        style.font_size = v;
        idx += 1;
    }
    if let Some(w) = toks.get(idx)
        && let Ok(wt) = parse_weight(w)
    {
        style.weight = wt;
        idx += 1;
    }
    for tok in &toks[idx..] {
        if tok.eq_ignore_ascii_case("italic") {
            style.italic = true;
        }
    }
    Ok(())
}

fn parse_weight(s: &str) -> Result<u16> {
    match s.trim().to_ascii_lowercase().as_str() {
        "thin" => Ok(100),
        "extralight" | "ultralight" => Ok(200),
        "light" => Ok(300),
        "regular" | "normal" => Ok(400),
        "medium" => Ok(500),
        "semibold" | "demibold" => Ok(600),
        "bold" => Ok(700),
        "extrabold" | "heavy" => Ok(800),
        "black" => Ok(900),
        other => other
            .parse::<u16>()
            .map_err(|_| VernisError::Parse(format!("Invalid font weight '{other}'"))),
    }
}

fn parse_tracks(val: &str) -> Result<Vec<TrackSize>> {
    let mut tracks = Vec::new();
    for tok in split_tokens_preserving_parens(val) {
        if let Some(inner) = strip_call(&tok, "repeat") {
            let parts = split_top_level_commas(inner);
            if parts.len() == 2 {
                let count: usize = parts[0]
                    .trim()
                    .parse()
                    .map_err(|_| VernisError::Parse(format!("Invalid repeat count '{inner}'")))?;
                if count == 0 || count > 256 {
                    return Err(VernisError::Parse(format!(
                        "Grid repeat count {count} out of supported range 1..=256"
                    )));
                }
                let sub = parse_tracks(parts[1])?;
                for _ in 0..count {
                    tracks.extend_from_slice(&sub);
                }
            }
        } else if let Some(fr) = tok.strip_suffix("fr") {
            tracks.push(TrackSize::Fr(parse_f32(fr)?));
        } else if let Some(pct) = tok.strip_suffix('%') {
            tracks.push(TrackSize::Pct(parse_f32(pct)?));
        } else if tok.eq_ignore_ascii_case("auto") {
            tracks.push(TrackSize::Auto);
        } else {
            tracks.push(TrackSize::Px(parse_f32(&tok)?));
        }
    }
    Ok(tracks)
}

fn parse_dim(val: &str) -> Result<Dim> {
    let s = val.trim();
    if s.eq_ignore_ascii_case("auto") {
        Ok(Dim::Auto)
    } else if let Some(pct) = s.strip_suffix('%') {
        Ok(Dim::Pct(parse_f32(pct)?))
    } else {
        Ok(Dim::Px(parse_f32(s)?))
    }
}

fn parse_align(val: &str) -> Result<Align> {
    match val.trim().to_ascii_lowercase().as_str() {
        "start" | "flex-start" => Ok(Align::Start),
        "center" => Ok(Align::Center),
        "end" | "flex-end" => Ok(Align::End),
        "stretch" => Ok(Align::Stretch),
        _ => Err(VernisError::Parse(format!("Unknown align '{val}'"))),
    }
}

fn parse_box_edges(val: &str) -> Result<[f32; 4]> {
    let nums = parse_f32_list(val)?;
    match nums.len() {
        1 => Ok([nums[0]; 4]),
        2 => Ok([nums[0], nums[1], nums[0], nums[1]]),
        3 => Ok([nums[0], nums[1], nums[2], nums[1]]),
        4 => Ok([nums[0], nums[1], nums[2], nums[3]]),
        _ => Err(VernisError::Parse(format!("Invalid box edges '{val}'"))),
    }
}

fn parse_f32_list(val: &str) -> Result<Vec<f32>> {
    val.split_whitespace().map(parse_f32).collect()
}

fn parse_f32(s: &str) -> Result<f32> {
    let cleaned = s
        .trim()
        .trim_end_matches("px")
        .trim_end_matches("deg");
    let v = cleaned
        .parse::<f32>()
        .map_err(|_| VernisError::Parse(format!("Expected float, got '{s}'")))?;
    if !v.is_finite() {
        return Err(VernisError::Parse(format!("Non-finite float '{s}'")));
    }
    Ok(v)
}

fn parse_angle_opt(s: &str) -> Result<f32> {
    let t = s.trim();
    if let Some(v) = t.strip_suffix("deg") {
        return parse_f32(v);
    }
    if t.starts_with('#') || t.contains('(') || t.chars().any(|c| c.is_ascii_alphabetic()) {
        return Err(VernisError::Parse("Not an angle".into()));
    }
    parse_f32(t)
}

fn parse_bool(s: &str) -> Result<bool> {
    match s.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => Ok(true),
        "false" | "0" | "no" | "off" => Ok(false),
        _ => Err(VernisError::Parse(format!("Expected bool, got '{s}'"))),
    }
}

fn unquote(s: &str) -> String {
    let t = s.trim();
    if t.len() >= 2 && t.starts_with('"') && t.ends_with('"') {
        let mut out = String::new();
        let inner = &t[1..t.len() - 1];
        let mut chars = inner.chars();
        while let Some(c) = chars.next() {
            if c == '\\' {
                if let Some(n) = chars.next() {
                    match n {
                        'n' => out.push('\n'),
                        't' => out.push('\t'),
                        '"' => out.push('"'),
                        '\\' => out.push('\\'),
                        other => out.push(other),
                    }
                }
            } else {
                out.push(c);
            }
        }
        out
    } else {
        t.to_string()
    }
}

fn strip_call<'a>(s: &'a str, name: &str) -> Option<&'a str> {
    let t = s.trim();
    let rest = t.strip_prefix(name)?;
    let rest = rest.strip_prefix('(')?;
    rest.strip_suffix(')')
}

fn split_top_level_commas(s: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0i32;
    let mut in_str = false;
    let mut start = 0usize;
    let bytes = s.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if in_str {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == b'"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        match b {
            b'"' => in_str = true,
            b'(' => depth += 1,
            b')' => depth -= 1,
            b',' if depth == 0 => {
                parts.push(s[start..i].trim());
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    let tail = s[start..].trim();
    if !tail.is_empty() {
        parts.push(tail);
    }
    parts
}

fn split_tokens_preserving_parens(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut depth = 0i32;
    let mut in_str = false;
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0usize;

    while i < chars.len() {
        let ch = chars[i];
        if in_str {
            cur.push(ch);
            if ch == '\\' && i + 1 < chars.len() {
                cur.push(chars[i + 1]);
                i += 2;
                continue;
            }
            if ch == '"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        match ch {
            '"' => {
                in_str = true;
                cur.push(ch);
            }
            '(' => {
                depth += 1;
                cur.push(ch);
            }
            ')' => {
                depth -= 1;
                cur.push(ch);
            }
            c if c.is_ascii_whitespace() && depth == 0 => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            _ => cur.push(ch),
        }
        i += 1;
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn find_matching_paren(s: &str) -> Option<usize> {
    let mut depth = 1i32;
    for (i, ch) in s.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => {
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

fn snippet(s: &str) -> String {
    s.chars().take(36).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::font::FontRegistry;
    use crate::scene::render_scene;

    #[test]
    fn test_dsl_full_pipeline_parse_and_render() {
        let src = r##"
            $accent = {{accent | "#38BDF8"}};
            $title  = {{title | "Vernis Engine"}};

            @style glass {
                radius: 24;
                smooth: 0.6;
                fill: linear(145deg, rgba(255,255,255,0.16), rgba(255,255,255,0.05));
                stroke: 1.5 inside linear(145deg, rgba(255,255,255,0.45), rgba(255,255,255,0.08));
                backdrop-blur: 24 saturate(1.4);
                shadow: 0 20 50 rgba(0,0,0,0.45);
            }

            canvas 800x420 {
                bg: mesh(#060812, (0.2 0.3 0.6 alpha($accent, 0.45)));
                display: flex-col;
                padding: 40;
                justify: center;

                |> grade {
                    lut: "kodak-portra" 0.3;
                    vignette: 0.3 0.6 0.4 #000000;
                    grain: 0.02 1.0 mono;
                }

                frame#card use(glass) {
                    display: flex-col;
                    gap: 12;
                    padding: 32;

                    text#title $title {
                        font: "display" 48 800;
                        fill: linear(90deg, #FFFFFF, $accent);
                    }
                }
            }
        "##;
        let mut params = HashMap::new();
        params.insert("title".into(), "Vernis 2.0 引擎".into());
        let scene = parse_scene(src, &params, Path::new(".")).unwrap();
        assert_eq!(scene.width, 800);
        assert_eq!(scene.height, 420);
        let fonts = FontRegistry::new_system();
        let out = render_scene(&scene, &fonts).unwrap();
        assert_eq!(out.canvas.width, 800);
        assert!(out.nodes.iter().any(|n| n.id == "card"));
        assert!(out.nodes.iter().any(|n| n.id == "title"));
    }
}
