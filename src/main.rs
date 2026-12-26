use std::path::PathBuf;
use std::process::ExitCode;

use vernis::canvas::Canvas;
use vernis::codec::save_canvas;
use vernis::color::Color;
use vernis::VERSION;

fn print_help() {
    println!(
        "vernis {VERSION} — AI-native headless layer & poster design compositing engine\n\n\
USAGE:\n\
  vernis <COMMAND> [OPTIONS]\n\n\
COMMANDS:\n\
  render <scene.vrn> -o <out.png|jpg|webp|svg>   Render a scene to raster or SVG\n\
  batch  <tmpl.vrn> --data <file> --out-dir <d>  Batch-render parameterized variants\n\
  eval   <scene.vrn> [--autofix]                 Audit typography, WCAG contrast & occlusion\n\
  inspect <fonts|lut|scene> [arg]                Inspect system fonts, LUTs, or scene tree\n\
  mcp                                            Start slim 5-tool MCP server over stdio\n\
  smoke  -o <out.png>                            Emit a quick diagnostic gradient PNG\n\
  --version | -V                                 Print version info\n\
  --help    | -h                                 Print help"
    );
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args[0] == "-h" || args[0] == "--help" {
        print_help();
        return ExitCode::SUCCESS;
    }
    if args[0] == "-V" || args[0] == "--version" {
        let tier = if cfg!(feature = "gpu") { "full-gpu" } else { "lite-cpu" };
        println!("vernis {VERSION} ({tier})");
        return ExitCode::SUCCESS;
    }

    match args[0].as_str() {
        "smoke" => {
            let mut out = PathBuf::from("smoke.png");
            let mut i = 1;
            while i < args.len() {
                if (args[i] == "-o" || args[i] == "--out") && i + 1 < args.len() {
                    out = PathBuf::from(&args[i + 1]);
                    i += 2;
                } else {
                    i += 1;
                }
            }
            let mut canvas = Canvas::new(640, 360);
            canvas.parallel_rows_mut(|y, row| {
                let fy = y as f32 / 360.0;
                for x in 0..640u32 {
                    let fx = x as f32 / 640.0;
                    let c = Color::new(0.05 + 0.45 * fx, 0.08 + 0.55 * fy, 0.25 + 0.7 * (1.0 - fx), 1.0);
                    let p = c.to_premul_rgba8().to_bytes();
                    let off = (x as usize) * 4;
                    row[off..off + 4].copy_from_slice(&p);
                }
            });
            match save_canvas(&canvas, &out, 92) {
                Ok(()) => {
                    println!("Rendered smoke gradient to {}", out.display());
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("Error: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        other => {
            eprintln!("Unknown or unimplemented command: '{other}'");
            ExitCode::FAILURE
        }
    }
}
