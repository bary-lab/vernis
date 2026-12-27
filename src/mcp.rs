use std::collections::{BTreeMap, HashMap};
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};

use crate::batch::{run_batch, BatchConfig};
use crate::codec::svg_export::export_svg;
use crate::codec::{save_canvas, ImageFormat};
use crate::dsl::json::{parse_json, JsonValue};
use crate::dsl::parse_scene;
use crate::error::{Result, VernisError};
use crate::eval::{autofix_scene, evaluate_scene, render_debug_overlay};
use crate::font::FontRegistry;
use crate::grading::Lut3D;
use crate::scene::render_scene;
use crate::VERSION;

/// Runs the Slim 5-Tool Vernis MCP Server over stdio (JSON-RPC 2.0, newline-delimited JSON).
pub fn run_mcp_stdio() -> Result<()> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = BufReader::new(stdin.lock());
    let mut writer = stdout.lock();
    let fonts = FontRegistry::new_system();
    let mut line = String::new();

    loop {
        line.clear();
        let n = reader.read_line(&mut line)?;
        if n == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        // Gracefully skip Content-Length framing headers if a client sends LSP-style frames
        if trimmed.starts_with("Content-Length:") || trimmed.starts_with("Content-Type:") {
            continue;
        }
        if let Some(resp) = handle_jsonrpc_message(trimmed, &fonts) {
            writeln!(writer, "{}", resp.to_compact_string())?;
            writer.flush()?;
        }
    }
    Ok(())
}

/// Processes a single JSON-RPC 2.0 request string and returns `Some(response)` (or `None` for notifications).
pub fn handle_jsonrpc_message(raw: &str, fonts: &FontRegistry) -> Option<JsonValue> {
    let req = match parse_json(raw) {
        Ok(v) => v,
        Err(e) => return Some(jsonrpc_error(JsonValue::Null, -32700, &format!("Parse error: {e}"))),
    };

    let id = req.get("id").cloned();
    let method = match req.get("method").and_then(JsonValue::as_str) {
        Some(m) => m,
        None => {
            return id.map(|req_id| jsonrpc_error(req_id, -32600, "Missing JSON-RPC method"));
        }
    };

    // Notifications (no id) require no response
    if id.is_none() || method.starts_with("notifications/") {
        return None;
    }
    let req_id = id.unwrap();
    let params = req.get("params");

    let result = match method {
        "initialize" => Ok(build_initialize_result()),
        "ping" => Ok(JsonValue::Object(BTreeMap::new())),
        "tools/list" => Ok(build_tools_list()),
        "tools/call" => handle_tool_call(params, fonts),
        other => {
            return Some(jsonrpc_error(
                req_id,
                -32601,
                &format!("Method not found: '{other}'"),
            ));
        }
    };

    match result {
        Ok(res) => Some(jsonrpc_ok(req_id, res)),
        Err(e) => Some(jsonrpc_ok(req_id, tool_error_payload(&e.to_string()))),
    }
}

fn build_initialize_result() -> JsonValue {
    let mut caps = BTreeMap::new();
    caps.insert("tools".into(), JsonValue::Object(BTreeMap::new()));

    let mut info = BTreeMap::new();
    info.insert("name".into(), JsonValue::String("vernis".into()));
    info.insert("version".into(), JsonValue::String(VERSION.into()));

    let mut out = BTreeMap::new();
    out.insert(
        "protocolVersion".into(),
        JsonValue::String("2024-11-05".into()),
    );
    out.insert("capabilities".into(), JsonValue::Object(caps));
    out.insert("serverInfo".into(), JsonValue::Object(info));
    JsonValue::Object(out)
}

/// Exactly 5 slim, high-leverage MCP tools to keep agent context minimal.
fn build_tools_list() -> JsonValue {
    let tools = vec![
        tool_def(
            "vernis_render",
            "Render a .vrn Pipeline DSL scene (inline code or file path) to PNG, JPEG, WebP, or SVG.",
            &[
                ("dsl", "string", "Inline .vrn DSL scene source (mutually exclusive with scene_path)"),
                ("scene_path", "string", "Path to a .vrn scene file"),
                ("output_path", "string", "Output image path (.png, .jpg, .webp, .svg)"),
                ("quality", "number", "JPEG quality 1..100 (default 92)"),
                ("backend", "string", "Optional compute backend: 'auto', 'cpu', or 'gpu'"),
                ("params", "object", "Optional key-value map for {{param}} template injection"),
            ],
            &["output_path"],
        ),
        tool_def(
            "vernis_eval",
            "Run pixel-accurate visual audit (WCAG 2.1 contrast, text truncation, OOB/overlap, face/subject occlusion) with optional multi-pass autofix.",
            &[
                ("dsl", "string", "Inline .vrn DSL scene source"),
                ("scene_path", "string", "Path to a .vrn scene file"),
                ("autofix", "boolean", "Automatically inject frosted scrims, resize overflowing text, fix OOB & occlusion"),
                ("render_path", "string", "Optional path to save the (auto-fixed) rendered PNG"),
                ("debug_overlay_path", "string", "Optional path to save annotated audit overlay PNG"),
            ],
            &[],
        ),
        tool_def(
            "vernis_batch",
            "Parallel multi-core batch rendering of a .vrn template across a JSON, JSONL, or CSV dataset with optional contact sheet.",
            &[
                ("template_path", "string", "Path to parameterized .vrn template"),
                ("data_path", "string", "Path to .json, .jsonl, or .csv dataset"),
                ("out_dir", "string", "Directory for rendered outputs"),
                ("format", "string", "Output format: png, jpg, webp, svg (default png)"),
                ("pattern", "string", "Filename pattern, e.g. '{{id}}' (default '{{id | {{index}}}}')"),
                ("contact_sheet_path", "string", "Optional output path for tiled contact sheet PNG"),
            ],
            &["template_path", "data_path", "out_dir"],
        ),
        tool_def(
            "vernis_inspect",
            "Inspect available system/CJK/variable fonts, 3D LUT presets/.cube files, or layout bounding boxes of a scene.",
            &[
                ("target", "string", "Inspection target: 'fonts', 'lut', or 'scene'"),
                ("query", "string", "Filter string (fonts), preset/file path (lut), or .vrn path (scene)"),
            ],
            &["target"],
        ),
        tool_def(
            "vernis_dsl_guide",
            "Return the concise Vernis .vrn Pipeline DSL grammar, blend modes, LUT presets, and starter poster templates.",
            &[
                ("template", "string", "Optional starter: 'og', 'product', 'podcast', 'mockup', or 'grammar'"),
            ],
            &[],
        ),
    ];

    let mut out = BTreeMap::new();
    out.insert("tools".into(), JsonValue::Array(tools));
    JsonValue::Object(out)
}

fn handle_tool_call(params: Option<&JsonValue>, fonts: &FontRegistry) -> Result<JsonValue> {
    let p = params.ok_or_else(|| VernisError::Parse("Missing tools/call params".into()))?;
    let name = p
        .get("name")
        .and_then(JsonValue::as_str)
        .ok_or_else(|| VernisError::Parse("Missing tool name".into()))?;
    let args = p.get("arguments");

    let text = match name {
        "vernis_render" => call_render(args, fonts)?,
        "vernis_eval" => call_eval(args, fonts)?,
        "vernis_batch" => call_batch(args, fonts)?,
        "vernis_inspect" => call_inspect(args, fonts)?,
        "vernis_dsl_guide" => call_dsl_guide(args),
        other => return Err(VernisError::Cli(format!("Unknown MCP tool '{other}'"))),
    };

    Ok(tool_text_payload(&text))
}

fn load_dsl_from_args(args: Option<&JsonValue>) -> Result<(String, PathBuf)> {
    let a = args.ok_or_else(|| VernisError::Cli("Missing tool arguments".into()))?;
    if let Some(dsl) = a.get("dsl").and_then(JsonValue::as_str) {
        return Ok((dsl.to_string(), PathBuf::from(".")));
    }
    if let Some(sp) = a.get("scene_path").and_then(JsonValue::as_str) {
        let p = Path::new(sp);
        let src = std::fs::read_to_string(p)?;
        let dir = p.parent().unwrap_or_else(|| Path::new(".")).to_path_buf();
        return Ok((src, dir));
    }
    Err(VernisError::Cli(
        "Provide either 'dsl' or 'scene_path'".into(),
    ))
}

fn call_render(args: Option<&JsonValue>, fonts: &FontRegistry) -> Result<String> {
    let a = args.ok_or_else(|| VernisError::Cli("Missing arguments for vernis_render".into()))?;
    let out_str = a
        .get("output_path")
        .and_then(JsonValue::as_str)
        .ok_or_else(|| VernisError::Cli("Missing 'output_path'".into()))?;
    let quality = a
        .get("quality")
        .and_then(JsonValue::as_f64)
        .map_or(92, |v| v.clamp(1.0, 100.0) as u8);

    if let Some(b) = a.get("backend").and_then(JsonValue::as_str) {
        let mode = match b.to_ascii_lowercase().as_str() {
            "cpu" => crate::gpu::BackendMode::Cpu,
            "gpu" => crate::gpu::BackendMode::Gpu,
            _ => crate::gpu::BackendMode::Auto,
        };
        crate::gpu::set_backend_mode(mode);
    }

    let mut params = HashMap::new();
    if let Some(obj) = a.get("params").and_then(JsonValue::as_object) {
        for (k, v) in obj {
            params.insert(k.clone(), v.to_string_value());
        }
    }

    let (src, base_dir) = load_dsl_from_args(args)?;
    let scene = parse_scene(&src, &params, &base_dir)?;
    let out_path = Path::new(out_str);
    let fmt = ImageFormat::from_path(out_path).unwrap_or(ImageFormat::Png);

    let node_count = if fmt == ImageFormat::Svg {
        let svg = export_svg(&scene, fonts);
        if let Some(parent) = out_path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(out_path, svg)?;
        0
    } else {
        let rendered = render_scene(&scene, fonts)?;
        save_canvas(&rendered.canvas, out_path, quality)?;
        rendered.nodes.len()
    };

    let mut res = BTreeMap::new();
    res.insert("status".into(), JsonValue::String("ok".into()));
    res.insert("output_path".into(), JsonValue::String(out_str.into()));
    res.insert("width".into(), JsonValue::Number(scene.width as f64));
    res.insert("height".into(), JsonValue::Number(scene.height as f64));
    res.insert("nodes".into(), JsonValue::Number(node_count as f64));
    Ok(JsonValue::Object(res).to_pretty_string())
}

fn call_eval(args: Option<&JsonValue>, fonts: &FontRegistry) -> Result<String> {
    let a = args.ok_or_else(|| VernisError::Cli("Missing arguments for vernis_eval".into()))?;
    let (src, base_dir) = load_dsl_from_args(args)?;
    let scene = parse_scene(&src, &HashMap::new(), &base_dir)?;
    let do_autofix = a
        .get("autofix")
        .and_then(JsonValue::as_bool)
        .unwrap_or(false);
    let render_path = a.get("render_path").and_then(JsonValue::as_str);
    let debug_path = a.get("debug_overlay_path").and_then(JsonValue::as_str);

    if do_autofix {
        let res = autofix_scene(&scene, fonts)?;
        if let Some(rp) = render_path {
            save_canvas(&res.rendered.canvas, Path::new(rp), 92)?;
        }
        if let Some(dp) = debug_path {
            let dbg = render_debug_overlay(&res.rendered.canvas, &res.after);
            save_canvas(&dbg, Path::new(dp), 92)?;
        }
        let mut m = BTreeMap::new();
        m.insert("before".into(), res.before.to_json());
        m.insert("after".into(), res.after.to_json());
        let acts: Vec<JsonValue> = res
            .actions
            .iter()
            .map(|act| JsonValue::String(format!("[p{}] #{}: {}", act.pass, act.node_id, act.action)))
            .collect();
        m.insert("actions".into(), JsonValue::Array(acts));
        Ok(JsonValue::Object(m).to_pretty_string())
    } else {
        let (report, rendered) = evaluate_scene(&scene, fonts)?;
        if let Some(rp) = render_path {
            save_canvas(&rendered.canvas, Path::new(rp), 92)?;
        }
        if let Some(dp) = debug_path {
            let dbg = render_debug_overlay(&rendered.canvas, &report);
            save_canvas(&dbg, Path::new(dp), 92)?;
        }
        Ok(report.to_json().to_pretty_string())
    }
}

fn call_batch(args: Option<&JsonValue>, fonts: &FontRegistry) -> Result<String> {
    let a = args.ok_or_else(|| VernisError::Cli("Missing arguments for vernis_batch".into()))?;
    let tmpl = a
        .get("template_path")
        .and_then(JsonValue::as_str)
        .ok_or_else(|| VernisError::Cli("Missing 'template_path'".into()))?;
    let data = a
        .get("data_path")
        .and_then(JsonValue::as_str)
        .ok_or_else(|| VernisError::Cli("Missing 'data_path'".into()))?;
    let out_dir = a
        .get("out_dir")
        .and_then(JsonValue::as_str)
        .ok_or_else(|| VernisError::Cli("Missing 'out_dir'".into()))?;
    let fmt_s = a
        .get("format")
        .and_then(JsonValue::as_str)
        .unwrap_or("png")
        .to_ascii_lowercase();
    let format = match fmt_s.as_str() {
        "jpg" | "jpeg" => ImageFormat::Jpeg,
        "webp" => ImageFormat::Webp,
        "svg" => ImageFormat::Svg,
        _ => ImageFormat::Png,
    };
    let pattern = a
        .get("pattern")
        .and_then(JsonValue::as_str)
        .unwrap_or("{{id | {{index}}}}")
        .to_string();
    let sheet = a
        .get("contact_sheet_path")
        .and_then(JsonValue::as_str)
        .map(PathBuf::from);

    let pdf_deck = a
        .get("pdf_path")
        .and_then(JsonValue::as_str)
        .map(PathBuf::from);

    let cfg = BatchConfig {
        template_path: PathBuf::from(tmpl),
        data_path: PathBuf::from(data),
        out_dir: PathBuf::from(out_dir),
        format,
        quality: 90,
        filename_pattern: pattern,
        contact_sheet: sheet,
        contact_cols: 5,
        pdf_deck,
        pdf_options: crate::codec::pdf::PdfOptions::default(),
        tokens: HashMap::new(),
    };
    let sum = run_batch(&cfg, fonts)?;
    let mut m = BTreeMap::new();
    m.insert("rendered".into(), JsonValue::Number(sum.rendered as f64));
    m.insert("total".into(), JsonValue::Number(sum.total as f64));
    m.insert(
        "elapsed_ms".into(),
        JsonValue::Number((sum.elapsed_ms * 10.0).round() / 10.0),
    );
    m.insert(
        "throughput_per_sec".into(),
        JsonValue::Number((sum.throughput_per_sec * 10.0).round() / 10.0),
    );
    Ok(JsonValue::Object(m).to_pretty_string())
}

fn call_inspect(args: Option<&JsonValue>, fonts: &FontRegistry) -> Result<String> {
    let a = args.ok_or_else(|| VernisError::Cli("Missing arguments for vernis_inspect".into()))?;
    let target = a
        .get("target")
        .and_then(JsonValue::as_str)
        .ok_or_else(|| VernisError::Cli("Missing 'target'".into()))?;
    let query = a.get("query").and_then(JsonValue::as_str).unwrap_or("");

    match target {
        "fonts" => {
            let flt = query.to_ascii_lowercase();
            let mut items = Vec::new();
            for f in fonts.faces() {
                if !flt.is_empty() && !f.family.to_ascii_lowercase().contains(&flt) {
                    continue;
                }
                let mut m = BTreeMap::new();
                m.insert("family".into(), JsonValue::String(f.family.clone()));
                m.insert("subfamily".into(), JsonValue::String(f.subfamily.clone()));
                m.insert("weight".into(), JsonValue::Number(f.weight as f64));
                m.insert("variable".into(), JsonValue::Bool(f.is_variable_weight));
                m.insert("cjk".into(), JsonValue::Bool(f.supports_cjk));
                items.push(JsonValue::Object(m));
                if items.len() >= 40 {
                    break;
                }
            }
            Ok(JsonValue::Array(items).to_pretty_string())
        }
        "lut" => {
            let name = if query.is_empty() { "kodak-portra" } else { query };
            let lut = if name.ends_with(".cube") {
                Lut3D::from_cube_file(Path::new(name))?
            } else {
                Lut3D::from_preset(name)?
            };
            let mut m = BTreeMap::new();
            m.insert("title".into(), JsonValue::String(lut.title));
            m.insert("size".into(), JsonValue::Number(lut.size as f64));
            m.insert(
                "presets".into(),
                JsonValue::Array(
                    [
                        "kodak-portra",
                        "cinestill-800t",
                        "teal-orange",
                        "fuji-velvia",
                        "editorial-matte",
                        "noir-silver",
                    ]
                    .iter()
                    .map(|&s| JsonValue::String(s.into()))
                    .collect(),
                ),
            );
            Ok(JsonValue::Object(m).to_pretty_string())
        }
        "scene" => {
            let p = Path::new(query);
            let src = std::fs::read_to_string(p)?;
            let scene = parse_scene(&src, &HashMap::new(), p.parent().unwrap_or(Path::new(".")))?;
            let out = render_scene(&scene, fonts)?;
            let arr: Vec<JsonValue> = out
                .nodes
                .iter()
                .map(|n| {
                    let mut m = BTreeMap::new();
                    m.insert("id".into(), JsonValue::String(n.id.clone()));
                    m.insert("kind".into(), JsonValue::String(n.kind_tag.into()));
                    m.insert(
                        "rect".into(),
                        JsonValue::Array(n.rect.iter().map(|&v| JsonValue::Number(v as f64)).collect()),
                    );
                    m.insert("truncated".into(), JsonValue::Bool(n.truncated));
                    JsonValue::Object(m)
                })
                .collect();
            Ok(JsonValue::Array(arr).to_pretty_string())
        }
        other => Err(VernisError::Cli(format!("Unknown inspect target '{other}'"))),
    }
}

fn call_dsl_guide(args: Option<&JsonValue>) -> String {
    let tmpl = args
        .and_then(|a| a.get("template"))
        .and_then(JsonValue::as_str)
        .unwrap_or("grammar");
    match tmpl {
        "og" => r##"// Vernis 1200x630 Tech Launch OG Starter
$accent = {{accent | "#38BDF8"}};
canvas 1200x630 {
  bg: mesh(#060812, (0.18 0.28 0.55 alpha($accent, 0.42)), (0.85 0.72 0.58 rgba(139,92,246,0.38)));
  display: flex-col; padding: 56; justify: space-between;
  |> grade { vignette: 0.35 0.62 0.45 #03050C; grain: 0.025 1.0 mono; }
  frame#glass {
    radius: 28; smooth: 0.6; padding: 40; display: flex-col; gap: 16;
    fill: linear(145deg, rgba(255,255,255,0.13), rgba(255,255,255,0.03));
    stroke: 1.5 inside linear(145deg, rgba(255,255,255,0.45), rgba(255,255,255,0.06));
    backdrop-blur: 28 saturate(1.45);
    shadow: 0 28 64 rgba(0,0,0,0.48);
    text#title {{title | "Vernis Engine"}} { font: "display" 64 800; fill: linear(95deg, #FFFFFF, $accent); }
  }
}"##
        .to_string(),
        "exhibition" => r##"// Vernis Studio Exhibition Poster (3D Perspective + Curved Seal + Rich Spans + QR + Optical FX)
canvas 1080x1440 {
  bg: paper-grain(#F4EFE6, 0.045);
  display: flex-col; padding: 64; justify: space-between;
  |> grade { lut: "editorial-matte" 0.3; bloom: 0.78 20 0.25 #FFF4E0; grain: 0.02 1.0 mono; }
  text#head "FORM & [#E11D48 bold LIGHT] 2026" { rich: true; font: "display" 84 800; tracking: -2.2; fill: #111318; }
  frame#card {
    w: 520; h: 320; radius: 28; smooth: 0.6; padding: 36;
    rotate-x: 8; rotate-y: -14; perspective: 1100; sheen: 0.45;
    fill: linear(135deg, #111827, #1E293B);
    shadow: 0 36 72 rgba(0,0,0,0.32);
    text#in "3D Perspective Glass Surface" { font: "display" 30 700; fill: #F8FAFC; }
  }
  qr#ticket "https://vernis.dev/exhibition" { size: 92 92; fill: #111318; bg: #FFFFFF; padding: 8; radius: 12; dot-radius: 0.3; }
}"##
        .to_string(),
        _ => "Vernis .vrn Pipeline DSL Summary (v4.4 Studio):\n\
- Auto-Harmony Palette & Design Tokens: @palette #HEX [mode=dark|light]; (auto-derives WCAG AA $bg, $surface, $surface_alt, $border, $text, $muted, $accent, $accent_soft, $on_accent) | @tokens \"brand.json\"; | $name = value; | {{param | default}} | alpha/lighten/darken\n\
- Reusable styles: @style name { ... } -> frame#id use(name) { ... }\n\
- Nodes: canvas WxH, frame, rect, circle, ellipse, star, path, text, markdown (headings #/##/###, **bold**, *italic*, `code` pills, - bullets), image, qr, barcode, svg, sculpture, chart (bar|donut|sparkline|ring with values, labels, colors, fill, track, grid, thickness, gap, bar-radius, orientation, center-label, center-sub, area-opacity, show-peak)\n\
- Layout: display (flex-row|flex-col|grid|block), position (relative|absolute), anchor (9-point), w/h (px|%|auto), gap, padding, margin, justify, align, grow, cols (fr/px/%/repeat)\n\
- 3D & 2D Transforms: rotate, rotate-x, rotate-y, perspective (default 1200), sheen (optical glass specular), scale (supports 1 -1 glossy mirror flips on sculptures!), skew, translate, pivot\n\
- Visuals: fill (solid, linear, radial, conic, mesh, dot-grid, line-grid, brushed-metal, halftone, paper-grain, scanlines, silk-waves, topography, caustics, ray-burst, bokeh), stroke (width inside|center|outside paint dash(...) cap(...) join(...)), radius, smooth (0.6 = squircle), backdrop-blur (R saturate(1.5) brightness(1.05) refract(14) noise(0.02)), blur, shadow, clip: true, mask: true|luminance|invert\n\
- 24 Blend modes: normal, multiply, screen, overlay, darken, lighten, color-dodge, color-burn, hard-light, soft-light, difference, exclusion, add, hue, saturation, color, luminosity, source-in/out/atop, destination-over/in/out, xor\n\
- Pipeline grading & Optical FX: |> grade { exposure, contrast, levels, saturation, vibrance, temperature, shadows, highlights, duotone, lut: \"kodak-portra\" 0.5, bloom: 0.72 22 0.35 #FFF, chromatic: 1.5, sharpen: 0.25 1.2, vignette, grain }\n\
- LUT Presets: kodak-portra, cinestill-800t, teal-orange, fuji-velvia, editorial-matte, noir-silver (or any .cube path)\n\
- Typography: font: \"display|sans|serif|didot|condensed|mono|pingfang|songti\" size weight [italic]; rich: true (**bold**, [#HEX bold 1.2x text]); arc-radius / arc-angle / arc-inside (curved circular text); tracking; leading; max-lines; text-stroke; text-shadow; gradient fills."
            .to_string(),
    }
}

fn tool_def(
    name: &str,
    description: &str,
    props: &[(&str, &str, &str)],
    required: &[&str],
) -> JsonValue {
    let mut prop_map = BTreeMap::new();
    for &(pname, ptype, pdesc) in props {
        let mut pm = BTreeMap::new();
        pm.insert("type".into(), JsonValue::String(ptype.into()));
        pm.insert("description".into(), JsonValue::String(pdesc.into()));
        prop_map.insert(pname.into(), JsonValue::Object(pm));
    }
    let mut schema = BTreeMap::new();
    schema.insert("type".into(), JsonValue::String("object".into()));
    schema.insert("properties".into(), JsonValue::Object(prop_map));
    if !required.is_empty() {
        schema.insert(
            "required".into(),
            JsonValue::Array(required.iter().map(|&s| JsonValue::String(s.into())).collect()),
        );
    }

    let mut t = BTreeMap::new();
    t.insert("name".into(), JsonValue::String(name.into()));
    t.insert("description".into(), JsonValue::String(description.into()));
    t.insert("inputSchema".into(), JsonValue::Object(schema));
    JsonValue::Object(t)
}

fn tool_text_payload(text: &str) -> JsonValue {
    let mut item = BTreeMap::new();
    item.insert("type".into(), JsonValue::String("text".into()));
    item.insert("text".into(), JsonValue::String(text.into()));
    let mut out = BTreeMap::new();
    out.insert("content".into(), JsonValue::Array(vec![JsonValue::Object(item)]));
    out.insert("isError".into(), JsonValue::Bool(false));
    JsonValue::Object(out)
}

fn tool_error_payload(err: &str) -> JsonValue {
    let mut item = BTreeMap::new();
    item.insert("type".into(), JsonValue::String("text".into()));
    item.insert("text".into(), JsonValue::String(err.into()));
    let mut out = BTreeMap::new();
    out.insert("content".into(), JsonValue::Array(vec![JsonValue::Object(item)]));
    out.insert("isError".into(), JsonValue::Bool(true));
    JsonValue::Object(out)
}

fn jsonrpc_ok(id: JsonValue, result: JsonValue) -> JsonValue {
    let mut m = BTreeMap::new();
    m.insert("jsonrpc".into(), JsonValue::String("2.0".into()));
    m.insert("id".into(), id);
    m.insert("result".into(), result);
    JsonValue::Object(m)
}

fn jsonrpc_error(id: JsonValue, code: i64, msg: &str) -> JsonValue {
    let mut err = BTreeMap::new();
    err.insert("code".into(), JsonValue::Number(code as f64));
    err.insert("message".into(), JsonValue::String(msg.into()));
    let mut m = BTreeMap::new();
    m.insert("jsonrpc".into(), JsonValue::String("2.0".into()));
    m.insert("id".into(), id);
    m.insert("error".into(), JsonValue::Object(err));
    JsonValue::Object(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_mcp_slim_5_tools_protocol() {
        let fonts = FontRegistry::new_system();

        let init = handle_jsonrpc_message(
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
            &fonts,
        )
        .unwrap();
        assert_eq!(
            init.get("result")
                .and_then(|r| r.get("serverInfo"))
                .and_then(|s| s.get("name"))
                .and_then(JsonValue::as_str),
            Some("vernis")
        );

        let list = handle_jsonrpc_message(
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
            &fonts,
        )
        .unwrap();
        let tools = list
            .get("result")
            .and_then(|r| r.get("tools"))
            .and_then(JsonValue::as_array)
            .unwrap();
        assert_eq!(tools.len(), 5, "Slim MCP server must expose exactly 5 tools");

        let guide = handle_jsonrpc_message(
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"vernis_dsl_guide","arguments":{"template":"og"}}}"#,
            &fonts,
        )
        .unwrap();
        let txt = guide
            .get("result")
            .and_then(|r| r.get("content"))
            .and_then(JsonValue::as_array)
            .unwrap()[0]
            .get("text")
            .and_then(JsonValue::as_str)
            .unwrap();
        assert!(txt.contains("canvas 1200x630"));
    }
}
