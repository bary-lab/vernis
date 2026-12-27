//! Multi-size responsive social & print campaign kit generator (`vernis kit`).
//! Reflows a single declarative `.vrn` template across standard platform aspect ratios
//! (`og`, `twitter`, `ig-square`, `ig-story`, `xhs`, `youtube`, `linkedin`, `a4-print`, or `WxH`)
//! using Vernis's Flexbox/Grid responsive layout, adaptive typography, optional `--scale` Retina
//! output, optional `--autofix` visual audit healing, and a studio multi-aspect contact sheet.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::blend::{composite_canvas, BlendMode};
use crate::canvas::Canvas;
use crate::codec::pdf::{encode_multipage_pdf, encode_pdf, PdfOptions, PdfPage};
use crate::codec::svg_export::export_svg;
use crate::codec::{encode_canvas, save_canvas, ImageFormat};
use crate::color::Color;
use crate::dsl::parse_scene_with_tokens;
use crate::error::{Result, VernisError};
use crate::eval::{autofix_scene, evaluate_scene};
use crate::filter::{render_drop_shadow, ShadowSpec};
use crate::font::FontRegistry;
use crate::layout::{Dim, PositionMode};
use crate::paint::{Paint, PaintSampler};
use crate::scene::{render_scene, validate_canvas_dimensions, Layer, LayerKind, Scene};
use crate::text::{layout_text, render_text_layout, TextAlign, TextStyle};
use crate::transform::Transform2D;
use crate::vector::{FillRule, Path as VPath, StrokeStyle};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KitPreset {
    pub id: String,
    pub label: String,
    pub width: u32,
    pub height: u32,
}

impl KitPreset {
    pub fn parse(spec: &str) -> Result<Self> {
        let key = spec.trim().to_ascii_lowercase();
        let (id, label, width, height) = match key.as_str() {
            "og" | "opengraph" => ("og", "Open Graph", 1200, 630),
            "twitter" | "x" | "x-header" | "twitter-header" => ("twitter", "Twitter / X", 1500, 500),
            "ig-square" | "ig" | "square" => ("ig-square", "IG Square", 1080, 1080),
            "ig-story" | "story" | "reel" | "reels" | "tiktok" => ("ig-story", "IG Story", 1080, 1920),
            "xhs" | "rednote" | "xiaohongshu" => ("xhs", "Xiaohongshu", 1242, 1660),
            "youtube" | "yt" | "hd" => ("youtube", "YouTube 16:9", 1280, 720),
            "linkedin" => ("linkedin", "LinkedIn", 1200, 627),
            "a4" | "a4-print" => ("a4-print", "A4 Print 300DPI", 2480, 3508),
            _ => {
                if let Some((ws, hs)) = key.split_once('x')
                    && let (Ok(w), Ok(h)) = (ws.trim().parse::<u32>(), hs.trim().parse::<u32>())
                {
                    validate_canvas_dimensions(w, h)?;
                    return Ok(Self {
                        id: format!("{w}x{h}"),
                        label: format!("Custom {w}x{h}"),
                        width: w,
                        height: h,
                    });
                }
                return Err(VernisError::Cli(format!(
                    "Unknown kit preset '{spec}' (expected og, twitter, ig-square, ig-story, xhs, youtube, linkedin, a4-print, or WxH)"
                )));
            }
        };
        Ok(Self {
            id: id.to_string(),
            label: label.to_string(),
            width,
            height,
        })
    }

    pub fn parse_list(csv: &str) -> Result<Vec<Self>> {
        let mut out = Vec::new();
        for tok in csv.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            out.push(Self::parse(tok)?);
        }
        if out.is_empty() {
            return Err(VernisError::Cli("Preset list cannot be empty".into()));
        }
        Ok(out)
    }

    pub fn aspect_ratio_tag(&self) -> String {
        let g = gcd(self.width, self.height);
        let rw = self.width / g;
        let rh = self.height / g;
        if rw <= 24 && rh <= 24 {
            format!("{rw}:{rh}")
        } else {
            let ratio = self.width as f32 / self.height.max(1) as f32;
            if (ratio - 1.905).abs() < 0.04 {
                "1.91:1".into()
            } else if (ratio - 0.748).abs() < 0.03 {
                "3:4".into()
            } else if (ratio - 0.5625).abs() < 0.02 {
                "9:16".into()
            } else if (ratio - 1.777).abs() < 0.02 {
                "16:9".into()
            } else {
                format!("{ratio:.2}:1")
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct KitConfig {
    pub template_path: PathBuf,
    pub presets: Vec<KitPreset>,
    pub out_dir: PathBuf,
    pub format: ImageFormat,
    pub quality: u8,
    pub scale: f32,
    pub autofix: bool,
    pub params: HashMap<String, String>,
    pub tokens: HashMap<String, String>,
    pub contact_sheet: Option<PathBuf>,
    pub pdf_book: Option<PathBuf>,
    pub pdf_options: PdfOptions,
}

#[derive(Debug, Clone)]
pub struct KitItemResult {
    pub preset: KitPreset,
    pub output_path: PathBuf,
    pub rendered_width: u32,
    pub rendered_height: u32,
    pub eval_score: Option<u8>,
    pub elapsed_ms: f64,
}

#[derive(Debug, Clone)]
pub struct KitSummary {
    pub items: Vec<KitItemResult>,
    pub contact_sheet: Option<PathBuf>,
    pub pdf_book: Option<PathBuf>,
    pub total_elapsed_ms: f64,
}

/// Retargets a parsed `Scene` to new `(target_w, target_h)` canvas dimensions.
/// Preserves native Flexbox/Grid/Anchor responsiveness while adapting explicit pixel
/// coordinates/bounds smoothly when aspect ratio changes.
pub fn retarget_scene_dimensions(scene: &Scene, target_w: u32, target_h: u32) -> Result<Scene> {
    validate_canvas_dimensions(target_w, target_h)?;
    if scene.width == target_w && scene.height == target_h {
        return Ok(scene.clone());
    }
    let sx = target_w as f32 / scene.width.max(1) as f32;
    let sy = target_h as f32 / scene.height.max(1) as f32;
    let smin = sx.min(sy).clamp(0.55, 1.55);

    let mut out = scene.clone();
    out.width = target_w;
    out.height = target_h;
    out.root.layout.width = Dim::Px(target_w as f32);
    out.root.layout.height = Dim::Px(target_h as f32);

    // Adapt top-level children proportionally when they use explicit absolute coordinates or fixed px sizes
    for child in &mut out.root.children {
        retarget_layer(child, sx, sy, smin, true);
    }
    Ok(out)
}

fn retarget_layer(layer: &mut Layer, sx: f32, sy: f32, smin: f32, top_level: bool) {
    if layer.layout.position == PositionMode::Absolute {
        layer.layout.x *= sx;
        layer.layout.y *= sy;
    }
    if top_level || layer.layout.position == PositionMode::Absolute {
        if let Dim::Px(w) = &mut layer.layout.width {
            *w = (*w * sx).max(1.0);
        }
        if let Dim::Px(h) = &mut layer.layout.height {
            *h = (*h * sy).max(1.0);
        }
    }
    if let LayerKind::Text { style, .. } = &mut layer.kind {
        style.font_size = (style.font_size * smin).clamp(11.0, 320.0);
    }
    for ch in &mut layer.children {
        retarget_layer(ch, sx, sy, smin, false);
    }
}

/// Generates a full multi-platform responsive campaign kit from a single `.vrn` template.
pub fn run_kit(cfg: &KitConfig, fonts: &FontRegistry) -> Result<KitSummary> {
    let t_all = Instant::now();
    let template_src = std::fs::read_to_string(&cfg.template_path)?;
    let base_dir = cfg
        .template_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf();
    let stem = cfg
        .template_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("design");

    std::fs::create_dir_all(&cfg.out_dir)?;

    let ext = match cfg.format {
        ImageFormat::Png => "png",
        ImageFormat::Jpeg => "jpg",
        ImageFormat::Webp => "webp",
        ImageFormat::Svg => "svg",
        ImageFormat::Pdf => "pdf",
    };

    let mut items = Vec::with_capacity(cfg.presets.len());
    let mut sheet_entries: Vec<(KitPreset, Canvas, Option<u8>)> = Vec::new();
    let need_canvas = cfg.contact_sheet.is_some() || cfg.pdf_book.is_some();

    for preset in &cfg.presets {
        let t0 = Instant::now();
        let params = build_responsive_params(preset, &cfg.params);
        let parsed = parse_scene_with_tokens(&template_src, &params, &cfg.tokens, &base_dir)?;

        // If the template dynamically bound canvas WxH via `{{width}}x{{height}}`, keep its exact responsive
        // layout intact; otherwise retarget its dimensions automatically!
        let mut scene = if parsed.width == preset.width && parsed.height == preset.height {
            parsed
        } else {
            retarget_scene_dimensions(&parsed, preset.width, preset.height)?
        };

        let mut eval_score = None;
        if cfg.autofix {
            let fixed = autofix_scene(&scene, fonts)?;
            eval_score = Some(fixed.after.score);
            scene = fixed.fixed_scene;
        } else if cfg.contact_sheet.is_some() {
            let (rep, _) = evaluate_scene(&scene, fonts)?;
            eval_score = Some(rep.score);
        }

        let scaled_scene = scene.scaled(cfg.scale)?;
        let out_path = cfg.out_dir.join(format!("{stem}_{}.{}", preset.id, ext));

        let final_canvas = if cfg.format == ImageFormat::Svg {
            let svg = export_svg(&scaled_scene, fonts);
            std::fs::write(&out_path, svg)?;
            if need_canvas {
                Some(render_scene(&scaled_scene, fonts)?.canvas)
            } else {
                None
            }
        } else {
            let rendered = render_scene(&scaled_scene, fonts)?;
            let bytes = match cfg.format {
                ImageFormat::Pdf => {
                    let mut opts = cfg.pdf_options.clone();
                    if opts.title.is_none() {
                        opts.title = Some(format!("{stem} — {}", preset.label));
                    }
                    encode_pdf(&rendered.canvas, &opts)?
                }
                fmt => encode_canvas(&rendered.canvas, fmt, cfg.quality)?,
            };
            std::fs::write(&out_path, bytes)?;
            if need_canvas {
                Some(rendered.canvas)
            } else {
                None
            }
        };

        if let Some(canvas) = final_canvas {
            sheet_entries.push((preset.clone(), canvas, eval_score));
        }

        items.push(KitItemResult {
            preset: preset.clone(),
            output_path: out_path,
            rendered_width: scaled_scene.width,
            rendered_height: scaled_scene.height,
            eval_score,
            elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0,
        });
    }

    let mut contact_sheet_out = None;
    if let Some(sheet_path) = &cfg.contact_sheet
        && !sheet_entries.is_empty()
    {
        let board = build_kit_contact_sheet(&sheet_entries, fonts);
        save_canvas(&board, sheet_path, 92)?;
        contact_sheet_out = Some(sheet_path.clone());
    }

    let mut pdf_book_out = None;
    if let Some(pdf_path) = &cfg.pdf_book
        && !sheet_entries.is_empty()
    {
        let pages: Vec<PdfPage<'_>> = sheet_entries
            .iter()
            .map(|(_, c, _)| PdfPage {
                canvas: c,
                options: cfg.pdf_options.clone(),
            })
            .collect();
        let pdf_bytes = encode_multipage_pdf(&pages, Some(&format!("{stem} Campaign Book")))?;
        if let Some(parent) = pdf_path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(pdf_path, pdf_bytes)?;
        pdf_book_out = Some(pdf_path.clone());
    }

    Ok(KitSummary {
        items,
        contact_sheet: contact_sheet_out,
        pdf_book: pdf_book_out,
        total_elapsed_ms: t_all.elapsed().as_secs_f64() * 1000.0,
    })
}

fn build_responsive_params(
    preset: &KitPreset,
    user_params: &HashMap<String, String>,
) -> HashMap<String, String> {
    let w = preset.width;
    let h = preset.height;
    let ratio = w as f32 / h.max(1) as f32;
    let orientation = if ratio >= 1.25 {
        "landscape"
    } else if ratio <= 0.85 {
        "portrait"
    } else {
        "square"
    };
    let layout_dir = if ratio >= 1.25 { "flex-row" } else { "flex-col" };
    let min_dim = w.min(h) as f32;
    let pad = (min_dim * 0.068).round().clamp(32.0, 84.0) as u32;
    let gap = (min_dim * 0.036).round().clamp(16.0, 44.0) as u32;
    let title_size = if ratio >= 2.4 {
        48
    } else if ratio >= 1.25 {
        58
    } else if ratio <= 0.65 {
        78
    } else {
        72
    };
    let sub_size = if ratio >= 2.4 {
        20
    } else if ratio >= 1.25 {
        22
    } else {
        28
    };
    let body_size = if ratio >= 2.4 {
        15
    } else if ratio >= 1.25 {
        17
    } else {
        21
    };
    let sculpture_size = if ratio >= 2.4 {
        250
    } else if ratio >= 1.25 {
        340
    } else if ratio <= 0.65 {
        620
    } else {
        560
    };
    let kpi_cols = if ratio <= 0.65 {
        "1fr"
    } else {
        "1fr 1fr 1fr"
    };

    let mut params = HashMap::new();
    params.insert("preset".into(), preset.id.clone());
    params.insert("preset_label".into(), preset.label.clone());
    params.insert("aspect".into(), preset.aspect_ratio_tag());
    params.insert("width".into(), w.to_string());
    params.insert("height".into(), h.to_string());
    params.insert("orientation".into(), orientation.into());
    params.insert("layout_dir".into(), layout_dir.into());
    params.insert("pad".into(), pad.to_string());
    params.insert("gap".into(), gap.to_string());
    params.insert("title_size".into(), title_size.to_string());
    params.insert("sub_size".into(), sub_size.to_string());
    params.insert("body_size".into(), body_size.to_string());
    params.insert("sculpture_size".into(), sculpture_size.to_string());
    params.insert("kpi_cols".into(), kpi_cols.into());

    // User-supplied params always take precedence
    for (k, v) in user_params {
        params.insert(k.clone(), v.clone());
    }
    params
}

/// Composes a museum-grade multi-aspect studio contact sheet showing every exported ratio
/// at its true aspect ratio with crisp frames, drop shadows, dimension pills, and eval badges.
fn build_kit_contact_sheet(
    entries: &[(KitPreset, Canvas, Option<u8>)],
    fonts: &FontRegistry,
) -> Canvas {
    let board_w = 2400u32;
    let pad = 64u32;
    let header_h = 152u32;
    let row_gap = 52u32;
    let col_gap = 40u32;
    let caption_h = 68u32;

    // Partition into landscape (ratio >= 1.15) and portrait/square rows for clean editorial rhythm
    let mut wide: Vec<usize> = Vec::new();
    let mut tall: Vec<usize> = Vec::new();
    for (i, (p, _, _)) in entries.iter().enumerate() {
        if (p.width as f32 / p.height.max(1) as f32) >= 1.15 {
            wide.push(i);
        } else {
            tall.push(i);
        }
    }

    let mut rows: Vec<(Vec<usize>, u32)> = Vec::new();
    if !wide.is_empty() && !tall.is_empty() {
        rows.push((wide, 410));
        rows.push((tall, 680));
    } else if !wide.is_empty() {
        for chunk in wide.chunks(3) {
            rows.push((chunk.to_vec(), 420));
        }
    } else {
        for chunk in tall.chunks(3) {
            rows.push((chunk.to_vec(), 680));
        }
    }

    let usable_w = (board_w - pad * 2) as f32;
    type SheetRow = (u32, Vec<(usize, u32, u32)>);
    let mut row_layouts: Vec<SheetRow> = Vec::new();
    let mut total_h = pad + header_h;

    for (idxs, target_h) in rows {
        let sum_aspect: f32 = idxs
            .iter()
            .map(|&i| entries[i].0.width as f32 / entries[i].0.height.max(1) as f32)
            .sum();
        let gaps_w = col_gap as f32 * idxs.len().saturating_sub(1) as f32;
        let max_row_h = ((usable_w - gaps_w) / sum_aspect.max(0.1)).min(target_h as f32);
        let row_h = max_row_h.round().max(120.0) as u32;

        let mut cards = Vec::with_capacity(idxs.len());
        for i in idxs {
            let p = &entries[i].0;
            let cw = ((p.width as f32 / p.height.max(1) as f32) * row_h as f32)
                .round()
                .max(100.0) as u32;
            cards.push((i, cw, row_h));
        }
        total_h += row_h + caption_h + row_gap;
        row_layouts.push((row_h, cards));
    }
    total_h = total_h.saturating_sub(row_gap) + pad;

    // Paint studio dark obsidian backdrop with subtle coordinate dot-grid
    let mut board = Canvas::new(board_w, total_h);
    let bg_paint = Paint::MeshGradient {
        base: Color::from_rgb8(6, 9, 18),
        points: vec![
            crate::paint::MeshPoint {
                x: 0.16,
                y: 0.14,
                radius: 0.52,
                color: Color::from_rgba8(56, 189, 248, 42),
            },
            crate::paint::MeshPoint {
                x: 0.85,
                y: 0.28,
                radius: 0.50,
                color: Color::from_rgba8(139, 92, 246, 38),
            },
            crate::paint::MeshPoint {
                x: 0.50,
                y: 0.88,
                radius: 0.55,
                color: Color::from_rgba8(16, 185, 129, 26),
            },
        ],
    };
    let bg_sampler = PaintSampler::new(&bg_paint, 0.0, 0.0, board_w as f32, total_h as f32, 1.0);
    let dot_paint = Paint::DotGrid {
        color: Color::from_rgba8(255, 255, 255, 14),
        spacing: 28.0,
        radius: 1.0,
    };
    let dot_sampler = PaintSampler::new(&dot_paint, 0.0, 0.0, board_w as f32, total_h as f32, 1.0);
    board.parallel_rows_mut(|y, row| {
        for x in 0..board_w {
            let b = bg_sampler.sample(x, y);
            let d = dot_sampler.sample(x, y);
            let off = (x as usize) * 4;
            if d.a == 0 {
                row[off..off + 4].copy_from_slice(&b.to_bytes());
            } else {
                let inv = 255 - d.a as u32;
                row[off] = (d.r as u32 + (b.r as u32 * inv + 127) / 255).min(255) as u8;
                row[off + 1] = (d.g as u32 + (b.g as u32 * inv + 127) / 255).min(255) as u8;
                row[off + 2] = (d.b as u32 + (b.b as u32 * inv + 127) / 255).min(255) as u8;
                row[off + 3] = 255;
            }
        }
    });

    // Top studio header
    let title_style = TextStyle {
        font_family: "display".into(),
        font_size: 46.0,
        weight: 800,
        letter_spacing: -1.0,
        fill: Paint::Solid(Color::WHITE),
        ..Default::default()
    };
    let title_tl = layout_text(
        fonts,
        "VERNIS 4.1  ·  MULTI-PLATFORM RESPONSIVE CAMPAIGN KIT",
        &title_style,
        Some(usable_w),
        None,
    );
    render_text_layout(
        &mut board,
        fonts,
        &title_tl,
        &title_style,
        [pad as f32, pad as f32, usable_w, 60.0],
    );

    let sub_text = format!(
        "1 Declarative .vrn Template  →  {} Platform Aspect Ratios Automatically Reflowed via Flexbox & Grid  ·  Zero Manual Resizing",
        entries.len()
    );
    let sub_style = TextStyle {
        font_family: "sans".into(),
        font_size: 21.0,
        weight: 500,
        fill: Paint::Solid(Color::from_rgb8(148, 163, 184)),
        ..Default::default()
    };
    let sub_tl = layout_text(fonts, &sub_text, &sub_style, Some(usable_w), None);
    render_text_layout(
        &mut board,
        fonts,
        &sub_tl,
        &sub_style,
        [pad as f32, (pad + 64) as f32, usable_w, 36.0],
    );

    // Subtle hairline divider below header
    let rule = VPath::rect(pad as f32, (pad + 118) as f32, usable_w, 1.5);
    let rule_col = Color::from_rgba8(255, 255, 255, 36).to_premul_rgba8();
    rule.fill_onto(&mut board, FillRule::NonZero, &Transform2D::IDENTITY, |_, _| rule_col);

    // Place each row centered horizontally
    let mut cur_y = pad + header_h;
    for (row_h, cards) in row_layouts {
        let total_row_w: u32 = cards.iter().map(|(_, cw, _)| *cw).sum::<u32>()
            + col_gap * cards.len().saturating_sub(1) as u32;
        let mut cur_x = ((board_w.saturating_sub(total_row_w)) / 2).max(pad);

        for (idx, cw, ch) in cards {
            let (preset, src_canvas, score) = &entries[idx];
            let thumb = src_canvas.resize(cw, ch);

            // Soft studio drop shadow behind each artwork card
            let card_path = VPath::rounded_rect(
                cur_x as f32,
                cur_y as f32,
                cw as f32,
                ch as f32,
                [16.0; 4],
                0.6,
            );
            let card_mask = card_path.rasterize_mask(
                board_w,
                total_h,
                FillRule::NonZero,
                &Transform2D::IDENTITY,
            );
            render_drop_shadow(
                &mut board,
                &card_mask,
                &ShadowSpec {
                    offset_x: 0.0,
                    offset_y: 20.0,
                    blur: 42.0,
                    spread: 0.0,
                    color: Color::from_rgba8(0, 0, 0, 175),
                    inset: false,
                },
            );

            // Clip thumbnail cleanly to rounded card mask
            let mut clipped = thumb;
            let local_path = VPath::rounded_rect(0.0, 0.0, cw as f32, ch as f32, [16.0; 4], 0.6);
            let local_mask =
                local_path.rasterize_mask(cw, ch, FillRule::NonZero, &Transform2D::IDENTITY);
            crate::blend::apply_alpha_mask(&mut clipped, &local_mask);
            composite_canvas(
                &mut board,
                &clipped,
                cur_x as i32,
                cur_y as i32,
                1.0,
                BlendMode::Normal,
                None,
            );

            // Crisp specular 1.5px rim border around each card
            let border = card_path.stroke_to_fill(&StrokeStyle {
                width: 1.5,
                ..Default::default()
            });
            let rim = Color::from_rgba8(255, 255, 255, 68).to_premul_rgba8();
            border.fill_onto(&mut board, FillRule::NonZero, &Transform2D::IDENTITY, |_, _| rim);

            // 2-line editorial card caption below artwork (never overlaps even on narrow 9:16 portrait cards!)
            let cap_y = (cur_y + ch + 14) as f32;
            let cap_title = preset.label.to_uppercase();
            let cap_style = TextStyle {
                font_family: "mono".into(),
                font_size: 16.0,
                weight: 700,
                letter_spacing: 0.9,
                fill: Paint::Solid(Color::from_rgb8(241, 245, 249)),
                ..Default::default()
            };
            let cap_tl = layout_text(fonts, &cap_title, &cap_style, Some(cw as f32), None);
            render_text_layout(
                &mut board,
                fonts,
                &cap_tl,
                &cap_style,
                [cur_x as f32, cap_y, cw as f32, 24.0],
            );

            if let Some(sc) = score {
                let badge = format!("{sc}/100 PASS");
                let badge_col = if *sc >= 95 {
                    Color::from_rgb8(52, 211, 153)
                } else {
                    Color::from_rgb8(251, 191, 36)
                };
                let b_style = TextStyle {
                    font_family: "mono".into(),
                    font_size: 14.5,
                    weight: 700,
                    align: TextAlign::Right,
                    fill: Paint::Solid(badge_col),
                    ..Default::default()
                };
                let b_tl = layout_text(fonts, &badge, &b_style, Some(cw as f32), None);
                render_text_layout(
                    &mut board,
                    fonts,
                    &b_tl,
                    &b_style,
                    [cur_x as f32, cap_y + 1.0, cw as f32, 24.0],
                );
            }

            let meta_text = format!(
                "{} × {} px  ·  {}",
                preset.width,
                preset.height,
                preset.aspect_ratio_tag()
            );
            let meta_style = TextStyle {
                font_family: "mono".into(),
                font_size: 13.5,
                weight: 500,
                letter_spacing: 0.6,
                fill: Paint::Solid(Color::from_rgb8(148, 163, 184)),
                ..Default::default()
            };
            let meta_tl = layout_text(fonts, &meta_text, &meta_style, Some(cw as f32), None);
            render_text_layout(
                &mut board,
                fonts,
                &meta_tl,
                &meta_style,
                [cur_x as f32, cap_y + 24.0, cw as f32, 22.0],
            );

            cur_x += cw + col_gap;
        }
        cur_y += row_h + caption_h + row_gap;
    }

    board
}

fn gcd(mut a: u32, mut b: u32) -> u32 {
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a.max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_kit_preset_parsing() {
        let list = KitPreset::parse_list("og,twitter,ig-story,xhs,youtube,1600x900").unwrap();
        assert_eq!(list.len(), 6);
        assert_eq!((list[0].width, list[0].height), (1200, 630));
        assert_eq!((list[1].width, list[1].height), (1500, 500));
        assert_eq!((list[2].width, list[2].height), (1080, 1920));
        assert_eq!((list[3].width, list[3].height), (1242, 1660));
        assert_eq!((list[4].width, list[4].height), (1280, 720));
        assert_eq!((list[5].width, list[5].height), (1600, 900));
        assert!(KitPreset::parse("unknown-preset").is_err());
    }
}
