use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use vernis::animate::{run_animate, AnimFx, AnimateConfig};
use vernis::batch::{run_batch, BatchConfig};
use vernis::blend::{composite_canvas, BlendMode};
use vernis::canvas::Canvas;
use vernis::codec::pdf::{encode_pdf, PdfCompression, PdfOptions};
use vernis::codec::svg_export::export_svg;
use vernis::codec::{save_canvas, ImageFormat};
use vernis::color::Color;
use vernis::dsl::tokens::load_design_tokens_file;
use vernis::dsl::{parse_scene, parse_scene_with_tokens};
use vernis::error::{Result, VernisError};
use vernis::eval::{
    autofix_scene, evaluate_scene, evaluate_scene_print, render_debug_overlay, PrintAuditOptions,
};
use vernis::font::FontRegistry;
use vernis::gpu::{self, BackendMode};
use vernis::grading::Lut3D;
use vernis::import_html::{import_html_to_vrn, parse_size_arg, HtmlImportOptions};
use vernis::kit::{run_kit, KitConfig, KitPreset};
use vernis::scene::render_scene;
use vernis::studio::{run_studio_blocking, StudioConfig};
use vernis::templates::{get_template, list_templates};
use vernis::VERSION;

fn print_help() {
    println!(
        "vernis {VERSION} — AI-native headless layer & poster design compositing engine\n\n\
USAGE:\n\
  vernis <COMMAND> [OPTIONS]\n\n\
COMMANDS:\n\
  render      <scene.vrn> -o <out.png|jpg|webp|svg|pdf> [--scale 1|2|3] [--tokens <brand.json>]\n\
              [--bleed <px>] [--crop-marks] [--dpi 300] [--param k=v] [--quality 92] [--backend auto|cpu|gpu]\n\
  animate     <scene.vrn> -o <out.apng|out.gif> [--frames 16] [--fps 12] [--fx orbit|shimmer|pulse|aurora]\n\
              [--scale 1] [--sheet <preview.png>] [--tokens <brand.json>] [--param k=v]\n\
  init        [--list] [--template og|product|appstore|infographic|poster|kit] [-o poster.vrn]\n\
  import-html <file.html> -o <out.vrn> [--size 1200x630]\n\
  kit         <scene.vrn> --presets og,twitter,ig-story,xhs,youtube -o <DIR> [--tokens <brand.json>]\n\
              [--format png|jpg|webp|svg|pdf] [--scale 1] [--autofix] [--contact-sheet <sheet.png>]\n\
              [--pdf <campaign_book.pdf>] [--bleed <px>] [--crop-marks]\n\
  studio      <scene.vrn> [--port 4174] [--host 127.0.0.1]\n\
  batch       <tmpl.vrn> --data <file.json|csv|jsonl> --out-dir <DIR> [--format png|jpg|webp|svg|pdf]\n\
              [--tokens <brand.json>] [--pattern \"{{{{id}}}}\"] [--contact-sheet <sheet.png>] [--cols 5]\n\
              [--pdf <deck.pdf>] [--bleed <px>] [--crop-marks] [--quality 90]\n\
  eval        <scene.vrn> [--tokens <brand.json>] [--print [--dpi 300] [--bleed-mm 3]]\n\
              [--autofix] [--render <out.png>] [--debug-overlay <dbg.png>] [--before-after <cmp.png>] [--json]\n\
  inspect fonts [filter]            List discovered system/custom fonts\n\
  inspect lut <preset|file.cube>    Inspect a 3D LUT preset or .cube file\n\
  inspect scene <scene.vrn>         Dump layout bounding boxes for a scene\n\
  mcp                               Start slim 5-tool MCP server over stdio\n\
  bench [--8k]                      Run warm CPU vs GPU 4K/8K blur, LUT & mesh microbenchmark\n\
  --version | -V                    Print version and engine tier\n\
  --help    | -h                    Print help"
    );
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args[0] == "-h" || args[0] == "--help" {
        print_help();
        return ExitCode::SUCCESS;
    }
    if args[0] == "-V" || args[0] == "--version" {
        let tier = if cfg!(feature = "gpu") {
            "full-gpu"
        } else {
            "lite-cpu"
        };
        if let Some(gpu_name) = gpu::adapter_info() {
            println!("vernis {VERSION} ({tier} · {gpu_name})");
        } else {
            println!("vernis {VERSION} ({tier})");
        }
        return ExitCode::SUCCESS;
    }

    let res = match args[0].as_str() {
        "render" => cmd_render(&args[1..]),
        "animate" => cmd_animate(&args[1..]),
        "init" => cmd_init(&args[1..]),
        "import-html" => cmd_import_html(&args[1..]),
        "kit" => cmd_kit(&args[1..]),
        "studio" => cmd_studio(&args[1..]),
        "batch" => cmd_batch(&args[1..]),
        "eval" => cmd_eval(&args[1..]),
        "inspect" => cmd_inspect(&args[1..]),
        "mcp" => vernis::mcp::run_mcp_stdio(),
        "bench" => cmd_bench(&args[1..]),
        other => Err(VernisError::Cli(format!(
            "Unknown command '{other}'. Run `vernis --help`."
        ))),
    };

    match res {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn cmd_render(args: &[String]) -> Result<()> {
    let t0 = Instant::now();
    let mut input: Option<PathBuf> = None;
    let mut output: Option<PathBuf> = None;
    let mut quality: u8 = 92;
    let mut scale: f32 = 1.0;
    let mut bleed: f32 = 0.0;
    let mut crop_marks = false;
    let mut dpi: f32 = 300.0;
    let mut pdf_jpeg = false;
    let mut params: HashMap<String, String> = HashMap::new();
    let mut token_files: Vec<PathBuf> = Vec::new();
    let mut font_dirs: Vec<PathBuf> = Vec::new();
    let mut stats = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-o" | "--out" | "--output" => {
                i += 1;
                output = Some(PathBuf::from(args.get(i).ok_or_else(|| {
                    VernisError::Cli("Missing path after -o/--out".into())
                })?));
            }
            "-q" | "--quality" => {
                i += 1;
                quality = args
                    .get(i)
                    .ok_or_else(|| VernisError::Cli("Missing value after --quality".into()))?
                    .parse()
                    .map_err(|_| VernisError::Cli("Invalid --quality (1..=100)".into()))?;
            }
            "-s" | "--scale" => {
                i += 1;
                scale = args
                    .get(i)
                    .ok_or_else(|| VernisError::Cli("Missing value after --scale".into()))?
                    .parse()
                    .map_err(|_| VernisError::Cli("Invalid --scale (expected float, e.g. 2)".into()))?;
            }
            "--bleed" => {
                i += 1;
                bleed = args
                    .get(i)
                    .ok_or_else(|| VernisError::Cli("Missing value after --bleed".into()))?
                    .parse()
                    .map_err(|_| VernisError::Cli("Invalid --bleed (expected pixels)".into()))?;
            }
            "--dpi" => {
                i += 1;
                dpi = args
                    .get(i)
                    .ok_or_else(|| VernisError::Cli("Missing value after --dpi".into()))?
                    .parse()
                    .map_err(|_| VernisError::Cli("Invalid --dpi (expected float)".into()))?;
            }
            "--crop-marks" => crop_marks = true,
            "--pdf-jpeg" => pdf_jpeg = true,
            "--tokens" => {
                i += 1;
                token_files.push(PathBuf::from(args.get(i).ok_or_else(|| {
                    VernisError::Cli("Missing JSON path after --tokens".into())
                })?));
            }
            "-p" | "--param" => {
                i += 1;
                let kv = args
                    .get(i)
                    .ok_or_else(|| VernisError::Cli("Missing key=val after --param".into()))?;
                let (k, v) = kv.split_once('=').ok_or_else(|| {
                    VernisError::Cli(format!("--param expects key=value, got '{kv}'"))
                })?;
                params.insert(k.to_string(), v.to_string());
            }
            "--font-dir" => {
                i += 1;
                font_dirs.push(PathBuf::from(args.get(i).ok_or_else(|| {
                    VernisError::Cli("Missing directory after --font-dir".into())
                })?));
            }
            "--backend" => {
                i += 1;
                let b = args
                    .get(i)
                    .ok_or_else(|| VernisError::Cli("Missing value after --backend".into()))?
                    .to_ascii_lowercase();
                let mode = match b.as_str() {
                    "auto" => BackendMode::Auto,
                    "cpu" => BackendMode::Cpu,
                    "gpu" => BackendMode::Gpu,
                    _ => return Err(VernisError::Cli(format!("Unknown backend '{b}' (auto|cpu|gpu)"))),
                };
                gpu::set_backend_mode(mode);
            }
            "--stats" => stats = true,
            s if !s.starts_with('-') && input.is_none() => {
                input = Some(PathBuf::from(s));
            }
            other => {
                return Err(VernisError::Cli(format!("Unknown render option '{other}'")));
            }
        }
        i += 1;
    }

    let in_path =
        input.ok_or_else(|| VernisError::Cli("Usage: vernis render <scene.vrn> -o <out>".into()))?;
    let out_path = output.unwrap_or_else(|| in_path.with_extension("png"));

    let src = std::fs::read_to_string(&in_path)?;
    let base_dir = in_path.parent().unwrap_or_else(|| Path::new("."));
    let mut tokens = HashMap::new();
    for tf in &token_files {
        for (k, v) in load_design_tokens_file(tf)? {
            tokens.insert(k, v);
        }
    }
    let scene = parse_scene_with_tokens(&src, &params, &tokens, base_dir)?.scaled(scale)?;

    let mut fonts = FontRegistry::new_system();
    for dir in &font_dirs {
        fonts.register_dir(dir);
    }

    let fmt = ImageFormat::from_path(&out_path).unwrap_or(ImageFormat::Png);
    if fmt == ImageFormat::Svg {
        let svg = export_svg(&scene, &fonts);
        if let Some(p) = out_path.parent()
            && !p.as_os_str().is_empty()
        {
            std::fs::create_dir_all(p)?;
        }
        std::fs::write(&out_path, svg)?;
    } else if fmt == ImageFormat::Pdf {
        let rendered = render_scene(&scene, &fonts)?;
        let pdf = encode_pdf(
            &rendered.canvas,
            &PdfOptions {
                dpi,
                bleed_px: bleed * scale,
                crop_marks,
                compression: if pdf_jpeg {
                    PdfCompression::Jpeg(quality)
                } else {
                    PdfCompression::Flate
                },
                title: scene
                    .metadata
                    .get("title")
                    .cloned()
                    .or_else(|| {
                        in_path
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .map(String::from)
                    }),
            },
        )?;
        if let Some(p) = out_path.parent()
            && !p.as_os_str().is_empty()
        {
            std::fs::create_dir_all(p)?;
        }
        std::fs::write(&out_path, pdf)?;
    } else {
        let rendered = render_scene(&scene, &fonts)?;
        save_canvas(&rendered.canvas, &out_path, quality)?;
    }

    let ms = t0.elapsed().as_secs_f64() * 1000.0;
    if stats {
        println!(
            "Rendered {}x{} -> {} in {:.2} ms",
            scene.width,
            scene.height,
            out_path.display(),
            ms
        );
    } else {
        println!("OK {} ({}x{}, {:.1} ms)", out_path.display(), scene.width, scene.height, ms);
    }
    Ok(())
}

fn cmd_batch(args: &[String]) -> Result<()> {
    let mut tmpl: Option<PathBuf> = None;
    let mut data: Option<PathBuf> = None;
    let mut out_dir: Option<PathBuf> = None;
    let mut format = ImageFormat::Png;
    let mut quality: u8 = 90;
    let mut pattern = "{{id | {{index}}}}".to_string();
    let mut contact_sheet: Option<PathBuf> = None;
    let mut cols: u32 = 5;
    let mut pdf_deck: Option<PathBuf> = None;
    let mut bleed_px: f32 = 0.0;
    let mut crop_marks = false;
    let mut token_files: Vec<PathBuf> = Vec::new();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--data" | "-d" => {
                i += 1;
                data = Some(PathBuf::from(args.get(i).ok_or_else(|| {
                    VernisError::Cli("Missing path after --data".into())
                })?));
            }
            "--out-dir" | "-o" => {
                i += 1;
                out_dir = Some(PathBuf::from(args.get(i).ok_or_else(|| {
                    VernisError::Cli("Missing dir after --out-dir".into())
                })?));
            }
            "--format" | "-f" => {
                i += 1;
                let f = args
                    .get(i)
                    .ok_or_else(|| VernisError::Cli("Missing value after --format".into()))?
                    .to_ascii_lowercase();
                format = match f.as_str() {
                    "png" => ImageFormat::Png,
                    "jpg" | "jpeg" => ImageFormat::Jpeg,
                    "webp" => ImageFormat::Webp,
                    "svg" => ImageFormat::Svg,
                    "pdf" => ImageFormat::Pdf,
                    _ => return Err(VernisError::Cli(format!("Unsupported format '{f}'"))),
                };
            }
            "--quality" | "-q" => {
                i += 1;
                quality = args
                    .get(i)
                    .ok_or_else(|| VernisError::Cli("Missing value after --quality".into()))?
                    .parse()
                    .map_err(|_| VernisError::Cli("Invalid quality".into()))?;
            }
            "--pattern" => {
                i += 1;
                pattern = args
                    .get(i)
                    .ok_or_else(|| VernisError::Cli("Missing pattern".into()))?
                    .clone();
            }
            "--contact-sheet" => {
                i += 1;
                contact_sheet = Some(PathBuf::from(args.get(i).ok_or_else(|| {
                    VernisError::Cli("Missing path after --contact-sheet".into())
                })?));
            }
            "--cols" => {
                i += 1;
                cols = args
                    .get(i)
                    .ok_or_else(|| VernisError::Cli("Missing value after --cols".into()))?
                    .parse()
                    .map_err(|_| VernisError::Cli("Invalid --cols".into()))?;
            }
            "--pdf" => {
                i += 1;
                pdf_deck = Some(PathBuf::from(args.get(i).ok_or_else(|| {
                    VernisError::Cli("Missing path after --pdf".into())
                })?));
            }
            "--bleed" => {
                i += 1;
                bleed_px = args
                    .get(i)
                    .ok_or_else(|| VernisError::Cli("Missing value after --bleed".into()))?
                    .parse()
                    .map_err(|_| VernisError::Cli("Invalid --bleed".into()))?;
            }
            "--crop-marks" => crop_marks = true,
            "--tokens" => {
                i += 1;
                token_files.push(PathBuf::from(args.get(i).ok_or_else(|| {
                    VernisError::Cli("Missing JSON path after --tokens".into())
                })?));
            }
            "--backend" => {
                i += 1;
                let b = args
                    .get(i)
                    .ok_or_else(|| VernisError::Cli("Missing value after --backend".into()))?
                    .to_ascii_lowercase();
                let mode = match b.as_str() {
                    "auto" => BackendMode::Auto,
                    "cpu" => BackendMode::Cpu,
                    "gpu" => BackendMode::Gpu,
                    _ => return Err(VernisError::Cli(format!("Unknown backend '{b}' (auto|cpu|gpu)"))),
                };
                gpu::set_backend_mode(mode);
            }
            s if !s.starts_with('-') && tmpl.is_none() => tmpl = Some(PathBuf::from(s)),
            other => return Err(VernisError::Cli(format!("Unknown batch option '{other}'"))),
        }
        i += 1;
    }

    let mut tokens = HashMap::new();
    for tf in &token_files {
        for (k, v) in load_design_tokens_file(tf)? {
            tokens.insert(k, v);
        }
    }
    let cfg = BatchConfig {
        template_path: tmpl
            .ok_or_else(|| VernisError::Cli("Missing template .vrn path".into()))?,
        data_path: data.ok_or_else(|| VernisError::Cli("Missing --data path".into()))?,
        out_dir: out_dir.unwrap_or_else(|| PathBuf::from("batch_out")),
        format,
        quality,
        filename_pattern: pattern,
        contact_sheet,
        contact_cols: cols,
        pdf_deck,
        pdf_options: PdfOptions {
            bleed_px,
            crop_marks,
            ..Default::default()
        },
        tokens,
    };

    let fonts = FontRegistry::new_system();
    let summary = run_batch(&cfg, &fonts)?;
    println!(
        "Batch complete: {}/{} rendered in {:.1} ms ({:.1} img/s)",
        summary.rendered, summary.total, summary.elapsed_ms, summary.throughput_per_sec
    );
    if let Some(sheet) = summary.contact_sheet {
        println!("Contact sheet: {}", sheet.display());
    }
    if let Some(pdf) = summary.pdf_deck {
        println!("Multi-page PDF deck: {}", pdf.display());
    }
    Ok(())
}

fn cmd_eval(args: &[String]) -> Result<()> {
    let mut input: Option<PathBuf> = None;
    let mut autofix = false;
    let mut json_out = false;
    let mut print_mode = false;
    let mut print_dpi: f32 = 300.0;
    let mut print_bleed_mm: f32 = 3.0;
    let mut render_out: Option<PathBuf> = None;
    let mut debug_out: Option<PathBuf> = None;
    let mut cmp_out: Option<PathBuf> = None;
    let mut token_files: Vec<PathBuf> = Vec::new();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--autofix" => autofix = true,
            "--json" => json_out = true,
            "--print" => print_mode = true,
            "--dpi" => {
                i += 1;
                print_dpi = args
                    .get(i)
                    .ok_or_else(|| VernisError::Cli("Missing value after --dpi".into()))?
                    .parse()
                    .map_err(|_| VernisError::Cli("Invalid --dpi (expected number, e.g. 300)".into()))?;
            }
            "--bleed-mm" => {
                i += 1;
                print_bleed_mm = args
                    .get(i)
                    .ok_or_else(|| VernisError::Cli("Missing value after --bleed-mm".into()))?
                    .parse()
                    .map_err(|_| VernisError::Cli("Invalid --bleed-mm (expected number, e.g. 3)".into()))?;
            }
            "--tokens" => {
                i += 1;
                token_files.push(PathBuf::from(args.get(i).ok_or_else(|| {
                    VernisError::Cli("Missing JSON path after --tokens".into())
                })?));
            }
            "--render" | "-o" | "--out" => {
                i += 1;
                render_out = Some(PathBuf::from(args.get(i).ok_or_else(|| {
                    VernisError::Cli("Missing path after --render".into())
                })?));
            }
            "--debug-overlay" => {
                i += 1;
                debug_out = Some(PathBuf::from(args.get(i).ok_or_else(|| {
                    VernisError::Cli("Missing path after --debug-overlay".into())
                })?));
            }
            "--before-after" => {
                i += 1;
                cmp_out = Some(PathBuf::from(args.get(i).ok_or_else(|| {
                    VernisError::Cli("Missing path after --before-after".into())
                })?));
            }
            s if !s.starts_with('-') && input.is_none() => input = Some(PathBuf::from(s)),
            other => return Err(VernisError::Cli(format!("Unknown eval option '{other}'"))),
        }
        i += 1;
    }

    let in_path = input.ok_or_else(|| {
        VernisError::Cli("Usage: vernis eval <scene.vrn> [--print] [--autofix]".into())
    })?;
    let src = std::fs::read_to_string(&in_path)?;
    let base_dir = in_path.parent().unwrap_or_else(|| Path::new("."));
    let mut tokens = HashMap::new();
    for tf in &token_files {
        for (k, v) in load_design_tokens_file(tf)? {
            tokens.insert(k, v);
        }
    }
    let scene = parse_scene_with_tokens(&src, &HashMap::new(), &tokens, base_dir)?;
    let fonts = FontRegistry::new_system();

    if autofix {
        let (before_rep, before_render) = evaluate_scene(&scene, &fonts)?;
        let res = autofix_scene(&scene, &fonts)?;
        if let Some(p) = &render_out {
            save_canvas(&res.rendered.canvas, p, 92)?;
        }
        if let Some(p) = &debug_out {
            let dbg = render_debug_overlay(&res.rendered.canvas, &res.after);
            save_canvas(&dbg, p, 92)?;
        }
        if let Some(p) = &cmp_out {
            let before_dbg = render_debug_overlay(&before_render.canvas, &before_rep);
            let gap = 24u32;
            let pad = 24u32;
            let w = scene.width * 2 + gap + pad * 2;
            let h = scene.height + pad * 2;
            let mut side = Canvas::filled(w, h, Color::from_rgb8(12, 14, 22));
            composite_canvas(
                &mut side,
                &before_dbg,
                pad as i32,
                pad as i32,
                1.0,
                BlendMode::Normal,
                None,
            );
            composite_canvas(
                &mut side,
                &res.rendered.canvas,
                (pad + scene.width + gap) as i32,
                pad as i32,
                1.0,
                BlendMode::Normal,
                None,
            );
            save_canvas(&side, p, 92)?;
        }
        if json_out {
            let mut m = std::collections::BTreeMap::new();
            m.insert("before".into(), res.before.to_json());
            m.insert("after".into(), res.after.to_json());
            m.insert(
                "actions_applied".into(),
                vernis::dsl::json::JsonValue::Number(res.actions.len() as f64),
            );
            println!(
                "{}",
                vernis::dsl::json::JsonValue::Object(m).to_pretty_string()
            );
        } else {
            println!(
                "Autofix: score {} -> {} | passed: {} -> {} ({} actions)",
                res.before.score,
                res.after.score,
                res.before.passed,
                res.after.passed,
                res.actions.len()
            );
            for a in &res.actions {
                println!("  [pass {}] #{}: {}", a.pass, a.node_id, a.action);
            }
            for iss in &res.after.issues {
                println!("  [remaining {:?}] {}", iss.severity, iss.message);
            }
        }
    } else {
        let (report, rendered) = if print_mode {
            evaluate_scene_print(
                &scene,
                &fonts,
                PrintAuditOptions {
                    dpi: print_dpi,
                    bleed_mm: print_bleed_mm,
                    ..Default::default()
                },
            )?
        } else {
            evaluate_scene(&scene, &fonts)?
        };
        if let Some(p) = &debug_out {
            let dbg = render_debug_overlay(&rendered.canvas, &report);
            save_canvas(&dbg, p, 92)?;
        }
        if let Some(p) = &render_out {
            save_canvas(&rendered.canvas, p, 92)?;
        }
        if json_out {
            println!("{}", report.to_json().to_pretty_string());
        } else {
            println!(
                "Audit score: {}/100 | passed: {} | issues: {}",
                report.score,
                report.passed,
                report.issues.len()
            );
            if let Some(pm) = &report.print_metrics {
                println!(
                    "  [PREPRESS] {:.1}x{:.1} mm @ {:.0} DPI | safe-zone {:.1} mm ({:.0}px) | CMYK TAC max={:.1}% p99={:.0}% (>300%: {:.1}%) | min-type={}",
                    pm.physical_width_mm,
                    pm.physical_height_mm,
                    pm.dpi,
                    pm.safe_margin_mm,
                    pm.safe_margin_px,
                    pm.max_tac_percent,
                    pm.p99_tac_percent,
                    pm.over_limit_pixel_pct,
                    pm.min_font_pt_found
                        .map(|pt| format!("{pt:.1}pt"))
                        .unwrap_or_else(|| "n/a".into())
                );
            }
            for c in &report.contrast_checks {
                println!(
                    "  [WCAG {}] #{:<16} ratio={:.2}:1 (worst {:.2}:1, req {:.1}:1)",
                    if c.passes_aa { "PASS" } else { "FAIL" },
                    c.node_id,
                    c.contrast_ratio,
                    c.worst_contrast_ratio,
                    c.required_aa
                );
            }
            for iss in &report.issues {
                println!("  [{:<7}] {}", iss.severity.as_str(), iss.message);
            }
        }
    }
    Ok(())
}

fn cmd_inspect(args: &[String]) -> Result<()> {
    let sub = args
        .first()
        .ok_or_else(|| VernisError::Cli("Usage: vernis inspect <fonts|lut|scene> [arg]".into()))?;
    match sub.as_str() {
        "fonts" => {
            let filter = args.get(1).map(|s| s.to_ascii_lowercase());
            let fonts = FontRegistry::new_system_all();
            let mut count = 0usize;
            for f in fonts.faces() {
                if let Some(flt) = &filter
                    && !f.family.to_ascii_lowercase().contains(flt)
                    && !f.subfamily.to_ascii_lowercase().contains(flt)
                {
                    continue;
                }
                println!(
                    "[{:3}] {:<26} {:<16} w={} var={} cjk={} ({})",
                    f.id,
                    f.family,
                    f.subfamily,
                    f.weight,
                    if f.is_variable_weight { "Y" } else { "N" },
                    if f.supports_cjk { "Y" } else { "N" },
                    f.path.file_name().and_then(|s| s.to_str()).unwrap_or("")
                );
                count += 1;
            }
            println!("Total matching font faces: {count}");
            Ok(())
        }
        "lut" => {
            let arg = args
                .get(1)
                .ok_or_else(|| VernisError::Cli("Usage: vernis inspect lut <preset|file.cube>".into()))?;
            let lut = if arg.ends_with(".cube") {
                Lut3D::from_cube_file(Path::new(arg))?
            } else {
                Lut3D::from_preset(arg)?
            };
            println!(
                "LUT '{}' | size: {}^3 ({} entries) | midgray(0.5) -> {:?}",
                lut.title,
                lut.size,
                lut.table.len(),
                lut.sample_tetrahedral([0.5, 0.5, 0.5])
            );
            Ok(())
        }
        "scene" => {
            let path = args
                .get(1)
                .ok_or_else(|| VernisError::Cli("Usage: vernis inspect scene <scene.vrn>".into()))?;
            let p = Path::new(path);
            let src = std::fs::read_to_string(p)?;
            let scene = parse_scene(&src, &HashMap::new(), p.parent().unwrap_or(Path::new(".")))?;
            let fonts = FontRegistry::new_system();
            let out = render_scene(&scene, &fonts)?;
            println!("Scene {}x{} ({} nodes):", scene.width, scene.height, out.nodes.len());
            for n in &out.nodes {
                println!(
                    "  #{:<18} {:<8} rect=[{:.0}, {:.0}, {:.0}, {:.0}] trunc={}",
                    n.id, n.kind_tag, n.rect[0], n.rect[1], n.rect[2], n.rect[3], n.truncated
                );
            }
            Ok(())
        }
        other => Err(VernisError::Cli(format!("Unknown inspect target '{other}'"))),
    }
}

fn cmd_bench(args: &[String]) -> Result<()> {
    use std::sync::Arc;
    use vernis::filter::{gaussian_blur_canvas, EdgeMode};
    use vernis::grading::{apply_color_grade, ColorGrade, FilmGrainSpec, VignetteSpec};
    use vernis::paint::MeshPoint;

    let run_8k = args.iter().any(|a| a == "--8k");
    let (w, h, label) = if run_8k {
        (7680u32, 4320u32, "8K UHD (7680x4320, 33.2M px)")
    } else {
        (3840u32, 2160u32, "4K UHD (3840x2160, 8.3M px)")
    };
    println!("=== Vernis Warm Kernel Microbenchmark: {label} ===");

    let lut = Arc::new(Lut3D::from_preset("kodak-portra")?);
    let grade = ColorGrade {
        contrast: 0.08,
        saturation: Some(1.12),
        vignette: Some(VignetteSpec::default()),
        grain: Some(FilmGrainSpec::default()),
        lut: Some((lut, 0.5)),
        ..Default::default()
    };
    let mesh_pts = vec![
        MeshPoint { x: 0.2, y: 0.25, radius: 0.55, color: Color::from_rgba8(56, 189, 248, 120) },
        MeshPoint { x: 0.8, y: 0.72, radius: 0.55, color: Color::from_rgba8(139, 92, 246, 120) },
    ];

    // Warm GPU context if available
    let has_gpu = gpu::adapter_info().is_some();
    if let Some(name) = gpu::adapter_info() {
        println!("GPU Adapter: {name}");
    }

    let run_pass = |mode: BackendMode, name: &str| {
        gpu::set_backend_mode(mode);
        let mut c = Canvas::filled(w, h, Color::from_rgb8(24, 32, 54));

        // 1. Aurora Mesh
        let t0 = Instant::now();
        if !gpu::try_render_mesh_bg(&mut c, Color::from_rgb8(6, 8, 18), &mesh_pts) {
            let paint = vernis::paint::Paint::MeshGradient {
                base: Color::from_rgb8(6, 8, 18),
                points: mesh_pts.clone(),
            };
            let sampler = vernis::paint::PaintSampler::new(&paint, 0.0, 0.0, w as f32, h as f32, 1.0);
            c.parallel_rows_mut(|y, row| {
                for x in 0..w {
                    let p = sampler.sample(x, y).to_bytes();
                    let o = (x as usize) * 4;
                    row[o..o + 4].copy_from_slice(&p);
                }
            });
        }
        let mesh_ms = t0.elapsed().as_secs_f64() * 1000.0;

        // 2. Giant Gaussian Blur (sigma = 60 -> 120px blur)
        let t1 = Instant::now();
        gaussian_blur_canvas(&mut c, 60.0, EdgeMode::Clamp);
        let blur_ms = t1.elapsed().as_secs_f64() * 1000.0;

        // 3. Full-canvas 3D LUT + Vignette + Film Grain
        let t2 = Instant::now();
        apply_color_grade(&mut c, &grade);
        let grade_ms = t2.elapsed().as_secs_f64() * 1000.0;

        println!(
            "  [{name:<4}] mesh={mesh_ms:6.1} ms | blur(120px)={blur_ms:6.1} ms | 3D-LUT+grain={grade_ms:6.1} ms | total={:6.1} ms",
            mesh_ms + blur_ms + grade_ms
        );
    };

    run_pass(BackendMode::Cpu, "CPU");
    if has_gpu {
        run_pass(BackendMode::Gpu, "GPU");
    }
    gpu::set_backend_mode(BackendMode::Auto);
    Ok(())
}

fn cmd_kit(args: &[String]) -> Result<()> {
    let mut input: Option<PathBuf> = None;
    let mut presets_str = String::from("og,twitter,ig-story,xhs,youtube");
    let mut out_dir = PathBuf::from("kit_out");
    let mut format = ImageFormat::Png;
    let mut quality: u8 = 92;
    let mut scale: f32 = 1.0;
    let mut autofix = false;
    let mut params: HashMap<String, String> = HashMap::new();
    let mut token_files: Vec<PathBuf> = Vec::new();
    let mut contact_sheet: Option<PathBuf> = None;
    let mut pdf_book: Option<PathBuf> = None;
    let mut bleed_px: f32 = 0.0;
    let mut crop_marks = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--presets" => {
                i += 1;
                presets_str = args
                    .get(i)
                    .ok_or_else(|| VernisError::Cli("Missing list after --presets".into()))?
                    .clone();
            }
            "-o" | "--out-dir" | "--out" => {
                i += 1;
                out_dir = PathBuf::from(args.get(i).ok_or_else(|| {
                    VernisError::Cli("Missing directory after -o/--out-dir".into())
                })?);
            }
            "-f" | "--format" => {
                i += 1;
                let f = args
                    .get(i)
                    .ok_or_else(|| VernisError::Cli("Missing value after --format".into()))?
                    .to_ascii_lowercase();
                format = match f.as_str() {
                    "png" => ImageFormat::Png,
                    "jpg" | "jpeg" => ImageFormat::Jpeg,
                    "webp" => ImageFormat::Webp,
                    "svg" => ImageFormat::Svg,
                    "pdf" => ImageFormat::Pdf,
                    _ => return Err(VernisError::Cli(format!("Unsupported format '{f}'"))),
                };
            }
            "-q" | "--quality" => {
                i += 1;
                quality = args
                    .get(i)
                    .ok_or_else(|| VernisError::Cli("Missing value after --quality".into()))?
                    .parse()
                    .map_err(|_| VernisError::Cli("Invalid --quality (1..=100)".into()))?;
            }
            "-s" | "--scale" => {
                i += 1;
                scale = args
                    .get(i)
                    .ok_or_else(|| VernisError::Cli("Missing value after --scale".into()))?
                    .parse()
                    .map_err(|_| VernisError::Cli("Invalid --scale".into()))?;
            }
            "--autofix" => autofix = true,
            "--contact-sheet" => {
                i += 1;
                contact_sheet = Some(PathBuf::from(args.get(i).ok_or_else(|| {
                    VernisError::Cli("Missing path after --contact-sheet".into())
                })?));
            }
            "--pdf" => {
                i += 1;
                pdf_book = Some(PathBuf::from(args.get(i).ok_or_else(|| {
                    VernisError::Cli("Missing path after --pdf".into())
                })?));
            }
            "--tokens" => {
                i += 1;
                token_files.push(PathBuf::from(args.get(i).ok_or_else(|| {
                    VernisError::Cli("Missing JSON path after --tokens".into())
                })?));
            }
            "--bleed" => {
                i += 1;
                bleed_px = args
                    .get(i)
                    .ok_or_else(|| VernisError::Cli("Missing value after --bleed".into()))?
                    .parse()
                    .map_err(|_| VernisError::Cli("Invalid --bleed".into()))?;
            }
            "--crop-marks" => crop_marks = true,
            "-p" | "--param" => {
                i += 1;
                let kv = args
                    .get(i)
                    .ok_or_else(|| VernisError::Cli("Missing key=val after --param".into()))?;
                let (k, v) = kv.split_once('=').ok_or_else(|| {
                    VernisError::Cli(format!("--param expects key=value, got '{kv}'"))
                })?;
                params.insert(k.to_string(), v.to_string());
            }
            s if !s.starts_with('-') && input.is_none() => input = Some(PathBuf::from(s)),
            other => return Err(VernisError::Cli(format!("Unknown kit option '{other}'"))),
        }
        i += 1;
    }

    let template_path = input.ok_or_else(|| {
        VernisError::Cli(
            "Usage: vernis kit <file.vrn> --presets og,twitter,ig-story,xhs,youtube -o <dir>"
                .into(),
        )
    })?;
    let presets = KitPreset::parse_list(&presets_str)?;
    let fonts = FontRegistry::new_system();
    let mut tokens = HashMap::new();
    for tf in &token_files {
        for (k, v) in load_design_tokens_file(tf)? {
            tokens.insert(k, v);
        }
    }
    let cfg = KitConfig {
        template_path,
        presets,
        out_dir,
        format,
        quality,
        scale,
        autofix,
        params,
        tokens,
        contact_sheet,
        pdf_book,
        pdf_options: PdfOptions {
            bleed_px,
            crop_marks,
            ..Default::default()
        },
    };
    let summary = run_kit(&cfg, &fonts)?;
    for item in &summary.items {
        let score_s = item
            .eval_score
            .map(|s| format!(" | eval {s}/100"))
            .unwrap_or_default();
        println!(
            "  [{:<10}] {}x{} -> {} ({:.1} ms{score_s})",
            item.preset.id,
            item.rendered_width,
            item.rendered_height,
            item.output_path.display(),
            item.elapsed_ms
        );
    }
    if let Some(sheet) = &summary.contact_sheet {
        println!("Contact sheet: {}", sheet.display());
    }
    if let Some(pdf) = &summary.pdf_book {
        println!("Multi-page PDF book: {}", pdf.display());
    }
    println!(
        "Kit complete: {} sizes exported in {:.1} ms",
        summary.items.len(),
        summary.total_elapsed_ms
    );
    Ok(())
}

fn cmd_studio(args: &[String]) -> Result<()> {
    let mut file: Option<PathBuf> = None;
    let mut port: u16 = 4174;
    let mut host = String::from("127.0.0.1");

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--port" | "-p" => {
                i += 1;
                port = args
                    .get(i)
                    .ok_or_else(|| VernisError::Cli("Missing port number after --port".into()))?
                    .parse()
                    .map_err(|_| VernisError::Cli("Invalid --port (0..=65535)".into()))?;
            }
            "--host" => {
                i += 1;
                host = args
                    .get(i)
                    .ok_or_else(|| VernisError::Cli("Missing host after --host".into()))?
                    .clone();
            }
            s if !s.starts_with('-') && file.is_none() => file = Some(PathBuf::from(s)),
            other => return Err(VernisError::Cli(format!("Unknown studio option '{other}'"))),
        }
        i += 1;
    }

    let file_path = file.ok_or_else(|| {
        VernisError::Cli("Usage: vernis studio <file.vrn> [--port 4174]".into())
    })?;
    run_studio_blocking(&StudioConfig {
        file: file_path,
        host,
        port,
    })
}

fn cmd_init(args: &[String]) -> Result<()> {
    let mut template_name = String::from("og");
    let mut output: Option<PathBuf> = None;
    let mut list_only = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--list" | "-l" => list_only = true,
            "--template" | "-t" => {
                i += 1;
                template_name = args
                    .get(i)
                    .ok_or_else(|| VernisError::Cli("Missing template name after --template".into()))?
                    .clone();
            }
            "-o" | "--out" | "--output" => {
                i += 1;
                output = Some(PathBuf::from(args.get(i).ok_or_else(|| {
                    VernisError::Cli("Missing output path after -o/--out".into())
                })?));
            }
            s if !s.starts_with('-') => {
                // Allow positional template name: `vernis init poster -o out.vrn`
                template_name = s.to_string();
            }
            other => return Err(VernisError::Cli(format!("Unknown init option '{other}'"))),
        }
        i += 1;
    }

    if list_only {
        println!("Available Vernis {VERSION} starter templates:");
        for t in list_templates() {
            println!(
                "  {:<12} {:<22} {} — {}",
                t.id, t.dimensions, t.title, t.description
            );
        }
        return Ok(());
    }

    let tmpl = get_template(&template_name).ok_or_else(|| {
        let names: Vec<&str> = list_templates().iter().map(|t| t.id).collect();
        VernisError::Cli(format!(
            "Unknown template '{template_name}'. Available templates: {}",
            names.join(", ")
        ))
    })?;

    let out_path = output.unwrap_or_else(|| PathBuf::from(format!("{}.vrn", tmpl.id)));
    if let Some(parent) = out_path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&out_path, tmpl.source)?;
    println!(
        "Initialized '{}' ({}) -> {}",
        tmpl.id,
        tmpl.dimensions,
        out_path.display()
    );
    Ok(())
}

fn cmd_import_html(args: &[String]) -> Result<()> {
    let mut input: Option<PathBuf> = None;
    let mut output: Option<PathBuf> = None;
    let mut size: Option<(u32, u32)> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-o" | "--out" | "--output" => {
                i += 1;
                output = Some(PathBuf::from(args.get(i).ok_or_else(|| {
                    VernisError::Cli("Missing output path after -o/--out".into())
                })?));
            }
            "--size" | "-s" => {
                i += 1;
                let raw = args
                    .get(i)
                    .ok_or_else(|| VernisError::Cli("Missing WxH after --size".into()))?;
                size = Some(parse_size_arg(raw)?);
            }
            s if !s.starts_with('-') && input.is_none() => input = Some(PathBuf::from(s)),
            other => {
                return Err(VernisError::Cli(format!(
                    "Unknown import-html option '{other}'"
                )));
            }
        }
        i += 1;
    }

    let in_path = input.ok_or_else(|| {
        VernisError::Cli("Usage: vernis import-html <file.html> -o <out.vrn> [--size 1200x630]".into())
    })?;
    let out_path = output.unwrap_or_else(|| in_path.with_extension("vrn"));
    let html = std::fs::read_to_string(&in_path)?;
    let vrn = import_html_to_vrn(&html, &HtmlImportOptions { size })?;
    if let Some(parent) = out_path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&out_path, &vrn)?;
    println!(
        "Imported HTML '{}' -> {} ({} bytes)",
        in_path.display(),
        out_path.display(),
        vrn.len()
    );
    Ok(())
}

fn cmd_animate(args: &[String]) -> Result<()> {
    let mut input: Option<PathBuf> = None;
    let mut output: Option<PathBuf> = None;
    let mut frames: usize = 16;
    let mut fps: u16 = 12;
    let mut fx = AnimFx::Orbit;
    let mut scale: f32 = 1.0;
    let mut sheet_path: Option<PathBuf> = None;
    let mut params: HashMap<String, String> = HashMap::new();
    let mut token_files: Vec<PathBuf> = Vec::new();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-o" | "--out" | "--output" => {
                i += 1;
                output = Some(PathBuf::from(args.get(i).ok_or_else(|| {
                    VernisError::Cli("Missing output path after -o/--out".into())
                })?));
            }
            "--frames" | "-n" => {
                i += 1;
                frames = args
                    .get(i)
                    .ok_or_else(|| VernisError::Cli("Missing count after --frames".into()))?
                    .parse()
                    .map_err(|_| VernisError::Cli("Invalid --frames (expected 2..=120)".into()))?;
            }
            "--fps" => {
                i += 1;
                fps = args
                    .get(i)
                    .ok_or_else(|| VernisError::Cli("Missing rate after --fps".into()))?
                    .parse()
                    .map_err(|_| VernisError::Cli("Invalid --fps (expected 1..=60)".into()))?;
            }
            "--fx" => {
                i += 1;
                let v = args
                    .get(i)
                    .ok_or_else(|| VernisError::Cli("Missing effect after --fx".into()))?;
                fx = AnimFx::parse(v)?;
            }
            "--scale" | "-s" => {
                i += 1;
                scale = args
                    .get(i)
                    .ok_or_else(|| VernisError::Cli("Missing value after --scale".into()))?
                    .parse()
                    .map_err(|_| VernisError::Cli("Invalid --scale".into()))?;
            }
            "--sheet" => {
                i += 1;
                sheet_path = Some(PathBuf::from(args.get(i).ok_or_else(|| {
                    VernisError::Cli("Missing path after --sheet".into())
                })?));
            }
            "--tokens" => {
                i += 1;
                token_files.push(PathBuf::from(args.get(i).ok_or_else(|| {
                    VernisError::Cli("Missing JSON path after --tokens".into())
                })?));
            }
            "-p" | "--param" => {
                i += 1;
                let kv = args
                    .get(i)
                    .ok_or_else(|| VernisError::Cli("Missing key=val after --param".into()))?;
                let (k, v) = kv.split_once('=').ok_or_else(|| {
                    VernisError::Cli(format!("--param expects key=value, got '{kv}'"))
                })?;
                params.insert(k.to_string(), v.to_string());
            }
            s if !s.starts_with('-') && input.is_none() => input = Some(PathBuf::from(s)),
            other => return Err(VernisError::Cli(format!("Unknown animate option '{other}'"))),
        }
        i += 1;
    }

    let scene_path = input.ok_or_else(|| {
        VernisError::Cli(
            "Usage: vernis animate <file.vrn> -o <out.apng|out.gif> [--frames 16] [--fps 12] [--fx orbit|shimmer|pulse|aurora] [--sheet preview.png]"
                .into(),
        )
    })?;
    let output_path = output.unwrap_or_else(|| scene_path.with_extension("apng"));

    let mut tokens = HashMap::new();
    for tf in &token_files {
        for (k, v) in load_design_tokens_file(tf)? {
            tokens.insert(k, v);
        }
    }

    let fonts = FontRegistry::new_system();
    let sum = run_animate(
        &AnimateConfig {
            scene_path,
            output_path,
            frames,
            fps,
            fx,
            scale,
            sheet_path,
            params,
            tokens,
        },
        &fonts,
    )?;

    println!(
        "Animated {} ({}x{}, {} frames @ {} fps, fx={}, {:.1} KiB) in {:.1} ms",
        sum.output_path.display(),
        sum.width,
        sum.height,
        sum.frames,
        sum.fps,
        sum.fx.as_str(),
        sum.output_bytes as f64 / 1024.0,
        sum.elapsed_ms
    );
    if let Some(sheet) = sum.sheet_path {
        println!("Storyboard sheet: {}", sheet.display());
    }
    Ok(())
}
