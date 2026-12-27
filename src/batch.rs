use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Instant;

use crate::blend::{composite_canvas, BlendMode};
use crate::canvas::{num_threads, Canvas};
use crate::codec::{encode_canvas, save_canvas, svg_export::export_svg, ImageFormat};
use crate::color::Color;
use crate::dsl::{csv::load_dataset, interpolate_templates, parse_scene};
use crate::error::Result;
use crate::font::FontRegistry;
use crate::scene::render_scene;

#[derive(Debug, Clone)]
pub struct BatchConfig {
    pub template_path: PathBuf,
    pub data_path: PathBuf,
    pub out_dir: PathBuf,
    pub format: ImageFormat,
    pub quality: u8,
    pub filename_pattern: String,
    pub contact_sheet: Option<PathBuf>,
    pub contact_cols: u32,
}

#[derive(Debug, Clone)]
pub struct BatchSummary {
    pub total: usize,
    pub rendered: usize,
    pub elapsed_ms: f64,
    pub throughput_per_sec: f64,
    pub outputs: Vec<PathBuf>,
    pub contact_sheet: Option<PathBuf>,
}

/// Renders an entire parameterized dataset in parallel across all CPU cores, sharing a single
/// warmed `FontRegistry` and glyph cache for maximum throughput.
pub fn run_batch(cfg: &BatchConfig, fonts: &FontRegistry) -> Result<BatchSummary> {
    let start = Instant::now();
    let template_src = std::fs::read_to_string(&cfg.template_path)?;
    let base_dir = cfg
        .template_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf();
    let records = load_dataset(&cfg.data_path)?;
    std::fs::create_dir_all(&cfg.out_dir)?;

    let total = records.len();
    let next_idx = AtomicUsize::new(0);
    let results: Mutex<Vec<(usize, PathBuf, Option<Canvas>)>> = Mutex::new(Vec::with_capacity(total));
    let first_err: Mutex<Option<crate::error::VernisError>> = Mutex::new(None);
    let need_sheet = cfg.contact_sheet.is_some();

    let threads = num_threads().min(total.max(1));
    std::thread::scope(|s| {
        for _ in 0..threads {
            let tmpl = &template_src;
            let recs = &records;
            let bdir = &base_dir;
            let next_ref = &next_idx;
            let res_ref = &results;
            let err_ref = &first_err;

            s.spawn(move || loop {
                if err_ref.lock().is_ok_and(|g| g.is_some()) {
                    break;
                }
                let idx = next_ref.fetch_add(1, Ordering::Relaxed);
                if idx >= recs.len() {
                    break;
                }
                let mut params: HashMap<String, String> = recs[idx].clone();
                params
                    .entry("index".to_string())
                    .or_insert_with(|| format!("{:03}", idx + 1));

                let ext = match cfg.format {
                    ImageFormat::Png => "png",
                    ImageFormat::Jpeg => "jpg",
                    ImageFormat::Webp => "webp",
                    ImageFormat::Svg => "svg",
                    ImageFormat::Pdf => "pdf",
                };
                let stem = sanitize_filename(&interpolate_templates(&cfg.filename_pattern, &params));
                let out_path = cfg.out_dir.join(format!("{stem}.{ext}"));

                let job_res: Result<Option<Canvas>> = (|| {
                    let scene = parse_scene(tmpl, &params, bdir)?;
                    if cfg.format == ImageFormat::Svg {
                        let svg = export_svg(&scene, fonts);
                        std::fs::write(&out_path, svg)?;
                        Ok(None)
                    } else {
                        let out = render_scene(&scene, fonts)?;
                        let bytes = encode_canvas(&out.canvas, cfg.format, cfg.quality)?;
                        std::fs::write(&out_path, bytes)?;
                        if need_sheet {
                            // Downscale immediately to thumbnail to keep peak memory tiny
                            let thumb_w = 320u32;
                            let thumb_h = ((out.canvas.height as f32 * thumb_w as f32)
                                / out.canvas.width.max(1) as f32)
                                .round()
                                .max(1.0) as u32;
                            Ok(Some(out.canvas.resize(thumb_w, thumb_h)))
                        } else {
                            Ok(None)
                        }
                    }
                })();

                match job_res {
                    Ok(thumb) => {
                        if let Ok(mut guard) = res_ref.lock() {
                            guard.push((idx, out_path, thumb));
                        }
                    }
                    Err(e) => {
                        if let Ok(mut guard) = err_ref.lock()
                            && guard.is_none()
                        {
                            *guard = Some(e);
                        }
                        break;
                    }
                }
            });
        }
    });

    if let Some(e) = first_err.into_inner().ok().flatten() {
        return Err(e);
    }

    let mut collected = results.into_inner().unwrap_or_default();
    collected.sort_by_key(|(idx, _, _)| *idx);

    let mut sheet_out = None;
    if let Some(sheet_path) = &cfg.contact_sheet {
        let thumbs: Vec<&Canvas> = collected.iter().filter_map(|(_, _, c)| c.as_ref()).collect();
        if !thumbs.is_empty() {
            let cols = cfg.contact_cols.max(1);
            let rows = (thumbs.len() as u32).div_ceil(cols);
            let tw = thumbs[0].width;
            let th = thumbs[0].height;
            let gap = 16u32;
            let pad = 28u32;
            let sw = pad * 2 + cols * tw + (cols - 1) * gap;
            let sh = pad * 2 + rows * th + (rows - 1) * gap;
            let mut sheet = Canvas::filled(sw, sh, Color::from_rgb8(10, 12, 18));
            for (i, thumb) in thumbs.iter().enumerate() {
                let c = (i as u32) % cols;
                let r = (i as u32) / cols;
                let ox = (pad + c * (tw + gap)) as i32;
                let oy = (pad + r * (th + gap)) as i32;
                composite_canvas(&mut sheet, thumb, ox, oy, 1.0, BlendMode::Normal, None);
            }
            save_canvas(&sheet, sheet_path, 92)?;
            sheet_out = Some(sheet_path.clone());
        }
    }

    let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
    let rendered = collected.len();
    let throughput_per_sec = if elapsed_ms > 0.0 {
        (rendered as f64) / (elapsed_ms / 1000.0)
    } else {
        0.0
    };

    Ok(BatchSummary {
        total,
        rendered,
        elapsed_ms,
        throughput_per_sec,
        outputs: collected.into_iter().map(|(_, p, _)| p).collect(),
        contact_sheet: sheet_out,
    })
}

fn sanitize_filename(raw: &str) -> String {
    let cleaned: String = raw
        .trim()
        .trim_matches('"')
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() {
        "item".to_string()
    } else {
        cleaned
    }
}
