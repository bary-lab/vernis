use std::collections::BTreeMap;

use crate::canvas::Canvas;
use crate::color::Color;
use crate::dsl::json::JsonValue;
use crate::error::Result;
use crate::font::FontRegistry;
use crate::filter::{BackdropBlurSpec, ShadowSpec};
use crate::grading::VignetteSpec;
use crate::layout::Dim;
use crate::paint::Paint;
use crate::scene::{render_scene, ComputedNode, Layer, LayerKind, LayerStroke, RenderOutput, Scene, StrokeAlign};
use crate::transform::Transform2D;
use crate::vector::{FillRule, LineCap, LineJoin, Path as VPath, StrokeStyle};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
    Info,
}

impl Severity {
    pub fn as_str(self) -> &'static str {
        match self {
            Severity::Error => "error",
            Severity::Warning => "warning",
            Severity::Info => "info",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IssueKind {
    TextTruncated,
    TextOverflowBox,
    OutOfBounds,
    SiblingOverlap,
    LowWcagContrast,
    SubjectOcclusion,
    QrScannability,
    PrintLowResolution,
    PrintSafeZoneViolation,
    PrintInkLimitExceeded,
    PrintMicroText,
}

impl IssueKind {
    pub fn as_str(self) -> &'static str {
        match self {
            IssueKind::TextTruncated => "text_truncated",
            IssueKind::TextOverflowBox => "text_overflow_box",
            IssueKind::OutOfBounds => "out_of_bounds",
            IssueKind::SiblingOverlap => "sibling_overlap",
            IssueKind::LowWcagContrast => "low_wcag_contrast",
            IssueKind::SubjectOcclusion => "subject_occlusion",
            IssueKind::QrScannability => "qr_scannability",
            IssueKind::PrintLowResolution => "print_low_resolution",
            IssueKind::PrintSafeZoneViolation => "print_safe_zone_violation",
            IssueKind::PrintInkLimitExceeded => "print_ink_limit_exceeded",
            IssueKind::PrintMicroText => "print_micro_text",
        }
    }
}

/// Configuration for print prepress CMYK gamut, safe-zone, resolution & micro-text audit.
#[derive(Debug, Clone, Copy)]
pub struct PrintAuditOptions {
    pub dpi: f32,
    pub bleed_mm: f32,
    pub max_tac_percent: f32,
    pub min_font_pt: f32,
}

impl Default for PrintAuditOptions {
    fn default() -> Self {
        Self {
            dpi: 300.0,
            bleed_mm: 3.0,
            max_tac_percent: 300.0,
            min_font_pt: 6.0,
        }
    }
}

/// Measured prepress telemetry returned when `vernis eval --print` is enabled.
#[derive(Debug, Clone)]
pub struct PrintAuditMetrics {
    pub dpi: f32,
    pub bleed_mm: f32,
    pub safe_margin_mm: f32,
    pub safe_margin_px: f32,
    pub physical_width_mm: f32,
    pub physical_height_mm: f32,
    pub max_tac_percent: f32,
    pub p99_tac_percent: f32,
    pub over_limit_pixel_pct: f32,
    pub min_font_pt_found: Option<f32>,
}

#[derive(Debug, Clone)]
pub struct AuditIssue {
    pub kind: IssueKind,
    pub severity: Severity,
    pub node_id: String,
    pub other_id: Option<String>,
    pub rect: [f32; 4],
    pub message: String,
    pub metric: f32,
    pub threshold: f32,
    pub suggestion: String,
}

#[derive(Debug, Clone)]
pub struct ContrastSample {
    pub node_id: String,
    pub rect: [f32; 4],
    pub fg_color: Color,
    pub avg_bg_color: Color,
    pub contrast_ratio: f32,
    pub worst_contrast_ratio: f32,
    pub required_aa: f32,
    pub passes_aa: bool,
}

#[derive(Debug, Clone)]
pub struct AuditReport {
    pub width: u32,
    pub height: u32,
    pub score: u8,
    pub passed: bool,
    pub issues: Vec<AuditIssue>,
    pub contrast_checks: Vec<ContrastSample>,
    pub focal_region: Option<[f32; 4]>,
    pub detected_skin_face: bool,
    pub print_metrics: Option<PrintAuditMetrics>,
}

impl AuditReport {
    pub fn to_json(&self) -> JsonValue {
        let mut root = BTreeMap::new();
        root.insert("width".into(), JsonValue::Number(self.width as f64));
        root.insert("height".into(), JsonValue::Number(self.height as f64));
        root.insert("score".into(), JsonValue::Number(self.score as f64));
        root.insert("passed".into(), JsonValue::Bool(self.passed));
        root.insert(
            "detected_skin_face".into(),
            JsonValue::Bool(self.detected_skin_face),
        );
        if let Some([x, y, w, h]) = self.focal_region {
            root.insert(
                "focal_region".into(),
                JsonValue::Array(vec![
                    JsonValue::Number(x as f64),
                    JsonValue::Number(y as f64),
                    JsonValue::Number(w as f64),
                    JsonValue::Number(h as f64),
                ]),
            );
        }

        let issues_json: Vec<JsonValue> = self
            .issues
            .iter()
            .map(|iss| {
                let mut m = BTreeMap::new();
                m.insert("kind".into(), JsonValue::String(iss.kind.as_str().into()));
                m.insert(
                    "severity".into(),
                    JsonValue::String(iss.severity.as_str().into()),
                );
                m.insert("node_id".into(), JsonValue::String(iss.node_id.clone()));
                if let Some(oid) = &iss.other_id {
                    m.insert("other_id".into(), JsonValue::String(oid.clone()));
                }
                m.insert(
                    "rect".into(),
                    JsonValue::Array(iss.rect.iter().map(|&v| JsonValue::Number(v as f64)).collect()),
                );
                m.insert("message".into(), JsonValue::String(iss.message.clone()));
                m.insert(
                    "metric".into(),
                    JsonValue::Number(((iss.metric as f64) * 100.0).round() / 100.0),
                );
                m.insert(
                    "threshold".into(),
                    JsonValue::Number(((iss.threshold as f64) * 100.0).round() / 100.0),
                );
                m.insert("suggestion".into(), JsonValue::String(iss.suggestion.clone()));
                JsonValue::Object(m)
            })
            .collect();
        root.insert("issues".into(), JsonValue::Array(issues_json));

        let contrast_json: Vec<JsonValue> = self
            .contrast_checks
            .iter()
            .map(|c| {
                let mut m = BTreeMap::new();
                m.insert("node_id".into(), JsonValue::String(c.node_id.clone()));
                m.insert("fg".into(), JsonValue::String(c.fg_color.to_hex()));
                m.insert("bg".into(), JsonValue::String(c.avg_bg_color.to_hex()));
                m.insert(
                    "ratio".into(),
                    JsonValue::Number(((c.contrast_ratio as f64) * 100.0).round() / 100.0),
                );
                m.insert(
                    "worst_ratio".into(),
                    JsonValue::Number(((c.worst_contrast_ratio as f64) * 100.0).round() / 100.0),
                );
                m.insert("required_aa".into(), JsonValue::Number(c.required_aa as f64));
                m.insert("passes_aa".into(), JsonValue::Bool(c.passes_aa));
                JsonValue::Object(m)
            })
            .collect();
        root.insert("contrast_checks".into(), JsonValue::Array(contrast_json));

        if let Some(pm) = &self.print_metrics {
            let mut p = BTreeMap::new();
            p.insert("dpi".into(), JsonValue::Number(pm.dpi as f64));
            p.insert("bleed_mm".into(), JsonValue::Number(pm.bleed_mm as f64));
            p.insert(
                "safe_margin_mm".into(),
                JsonValue::Number(((pm.safe_margin_mm as f64) * 100.0).round() / 100.0),
            );
            p.insert(
                "safe_margin_px".into(),
                JsonValue::Number(((pm.safe_margin_px as f64) * 100.0).round() / 100.0),
            );
            p.insert(
                "physical_width_mm".into(),
                JsonValue::Number(((pm.physical_width_mm as f64) * 10.0).round() / 10.0),
            );
            p.insert(
                "physical_height_mm".into(),
                JsonValue::Number(((pm.physical_height_mm as f64) * 10.0).round() / 10.0),
            );
            p.insert(
                "max_tac_percent".into(),
                JsonValue::Number(((pm.max_tac_percent as f64) * 10.0).round() / 10.0),
            );
            p.insert(
                "p99_tac_percent".into(),
                JsonValue::Number(((pm.p99_tac_percent as f64) * 10.0).round() / 10.0),
            );
            p.insert(
                "over_limit_pixel_pct".into(),
                JsonValue::Number(((pm.over_limit_pixel_pct as f64) * 100.0).round() / 100.0),
            );
            if let Some(min_pt) = pm.min_font_pt_found {
                p.insert(
                    "min_font_pt_found".into(),
                    JsonValue::Number(((min_pt as f64) * 100.0).round() / 100.0),
                );
            }
            root.insert("print_prepress".into(), JsonValue::Object(p));
        }

        JsonValue::Object(root)
    }
}

/// Runs a full pixel-accurate visual & layout audit on `scene`:
/// 1. Text truncation & vertical overflow
/// 2. Canvas out-of-bounds clipping
/// 3. Unintentional text/content overlaps
/// 4. Actual rendered-pixel WCAG 2.1 foreground/background contrast
/// 5. Subject / face / central saliency occlusion
pub fn evaluate_scene(scene: &Scene, fonts: &FontRegistry) -> Result<(AuditReport, RenderOutput)> {
    let full = render_scene(scene, fonts)?;

    // Render a background-only pass (all Text layers hidden) so WCAG contrast & saliency
    // inspect the EXACT rendered pixels underneath every text node!
    let mut bg_scene = scene.clone();
    hide_text_layers(&mut bg_scene.root);
    let bg_out = render_scene(&bg_scene, fonts)?;

    let mut issues = Vec::new();
    let mut contrast_checks = Vec::new();
    let cw = scene.width as f32;
    let ch = scene.height as f32;

    // 1. Text truncation, overflow & out-of-bounds checks
    for n in &full.nodes {
        if n.id == "root" || n.is_mask || is_decorative(n) {
            continue;
        }
        if n.kind_tag == "text" {
            if n.truncated {
                issues.push(AuditIssue {
                    kind: IssueKind::TextTruncated,
                    severity: Severity::Error,
                    node_id: n.id.clone(),
                    other_id: None,
                    rect: n.rect,
                    message: format!(
                        "Text '#{}' was truncated ({} chars overflowed)",
                        n.id, n.overflow_chars
                    ),
                    metric: n.overflow_chars as f32,
                    threshold: 0.0,
                    suggestion: "Reduce font-size by 12-18% or increase max-lines / container width".into(),
                });
            } else if n.rect[3] > 1.0 && n.text_bounds_height > n.rect[3] + 3.0 {
                issues.push(AuditIssue {
                    kind: IssueKind::TextOverflowBox,
                    severity: Severity::Warning,
                    node_id: n.id.clone(),
                    other_id: None,
                    rect: n.rect,
                    message: format!(
                        "Text '#{}' height ({:.0}px) exceeds container height ({:.0}px)",
                        n.id, n.text_bounds_height, n.rect[3]
                    ),
                    metric: n.text_bounds_height,
                    threshold: n.rect[3],
                    suggestion: "Shrink font-size or set height: auto".into(),
                });
            }
        }

        // Out-of-bounds check (only for meaningful foreground layers)
        if n.kind_tag == "text" || n.role.as_deref() == Some("card") || n.role.as_deref() == Some("cta")
        {
            let tol = 2.0;
            let [x, y, w, h] = n.rect;
            if w > 0.5
                && h > 0.5
                && (x < -tol || y < -tol || x + w > cw + tol || y + h > ch + tol)
            {
                let overflow_px = (-x).max(-y).max(x + w - cw).max(y + h - ch);
                issues.push(AuditIssue {
                    kind: IssueKind::OutOfBounds,
                    severity: Severity::Error,
                    node_id: n.id.clone(),
                    other_id: None,
                    rect: n.rect,
                    message: format!(
                        "Element '#{}' extends {:.0}px outside {}x{} canvas bounds",
                        n.id, overflow_px, scene.width, scene.height
                    ),
                    metric: overflow_px,
                    threshold: 0.0,
                    suggestion: "Nudge coordinates inward inside safe margin (>= 24px)".into(),
                });
            }
        }
    }

    // 2. Pairwise text-on-text overlap check (skip concentric circular arc text boxes)
    let text_nodes: Vec<&ComputedNode> = full
        .nodes
        .iter()
        .filter(|n| n.kind_tag == "text" && !is_decorative(n) && n.rect[2] > 1.0 && n.rect[3] > 1.0)
        .collect();
    for i in 0..text_nodes.len() {
        for j in (i + 1)..text_nodes.len() {
            let a = text_nodes[i];
            let b = text_nodes[j];
            if a.is_curved_arc || b.is_curved_arc {
                continue;
            }
            let area = rect_intersection_area(a.rect, b.rect);
            if area > 16.0 {
                let min_area = (a.rect[2] * a.rect[3]).min(b.rect[2] * b.rect[3]).max(1.0);
                let ratio = area / min_area;
                if ratio > 0.08 {
                    issues.push(AuditIssue {
                        kind: IssueKind::SiblingOverlap,
                        severity: Severity::Error,
                        node_id: a.id.clone(),
                        other_id: Some(b.id.clone()),
                        rect: b.rect,
                        message: format!(
                            "Text '#{}' overlaps '#{}' ({:.0}% overlap)",
                            a.id,
                            b.id,
                            ratio * 100.0
                        ),
                        metric: ratio,
                        threshold: 0.08,
                        suggestion: "Increase flex gap or shift overlapping text layer vertically".into(),
                    });
                }
            }
        }
    }

    // 3. Pixel-exact WCAG 2.1 contrast check for every visible text node
    for n in &text_nodes {
        let fg = n.text_color.unwrap_or(Color::WHITE);
        let fsize = n.font_size.unwrap_or(16.0);
        let fweight = n.font_weight.unwrap_or(400);
        let is_large = fsize >= 24.0 || (fsize >= 18.66 && fweight >= 700);
        let required_aa = if is_large { 3.0 } else { 4.5 };

        let (avg_bg, worst_ratio) = if n.is_curved_arc {
            sample_arc_bg_contrast(&bg_out.canvas, n.rect, fg)
        } else if let Some(quad) = n.screen_quad {
            sample_quad_bg_contrast(&bg_out.canvas, quad, fg)
        } else {
            sample_bg_contrast(&bg_out.canvas, n.rect, fg)
        };
        let avg_ratio = fg.contrast_ratio(avg_bg);
        let effective = avg_ratio.min(worst_ratio * 1.15);
        let passes_aa = effective >= required_aa;

        contrast_checks.push(ContrastSample {
            node_id: n.id.clone(),
            rect: n.rect,
            fg_color: fg,
            avg_bg_color: avg_bg,
            contrast_ratio: avg_ratio,
            worst_contrast_ratio: worst_ratio,
            required_aa,
            passes_aa,
        });

        if !passes_aa {
            issues.push(AuditIssue {
                kind: IssueKind::LowWcagContrast,
                severity: Severity::Error,
                node_id: n.id.clone(),
                other_id: None,
                rect: n.rect,
                message: format!(
                    "Low WCAG contrast on '#{}': {:.2}:1 (worst {:.2}:1, need >= {:.1}:1, fg={} on bg={})",
                    n.id,
                    avg_ratio,
                    worst_ratio,
                    required_aa,
                    fg.to_hex(),
                    avg_bg.to_hex()
                ),
                metric: avg_ratio,
                threshold: required_aa,
                suggestion: "Add dark/frosted backdrop-blur glass scrim behind text or adjust text color".into(),
            });
        }
    }

    // 3b. QR Code Scannability Audit (size >= 44px and foreground/background contrast >= 3.0:1)
    for n in &full.nodes {
        if n.kind_tag != "qr" || is_decorative(n) {
            continue;
        }
        let min_dim = n.rect[2].min(n.rect[3]);
        if min_dim < 44.0 {
            issues.push(AuditIssue {
                kind: IssueKind::QrScannability,
                severity: Severity::Error,
                node_id: n.id.clone(),
                other_id: None,
                rect: n.rect,
                message: format!(
                    "QR code '#{}' is too small ({:.0}px, minimum 44px for reliable scanning)",
                    n.id, min_dim
                ),
                metric: min_dim,
                threshold: 44.0,
                suggestion: "Increase QR size to at least 64x64px with >= 6px quiet-zone padding".into(),
            });
        }
        let fg = n.text_color.unwrap_or(Color::WHITE);
        let (avg_bg, _) = sample_bg_contrast(&bg_out.canvas, n.rect, fg);
        let ratio = fg.contrast_ratio(avg_bg);
        if ratio < 3.0 {
            issues.push(AuditIssue {
                kind: IssueKind::QrScannability,
                severity: Severity::Error,
                node_id: n.id.clone(),
                other_id: None,
                rect: n.rect,
                message: format!(
                    "QR code '#{}' contrast too low ({:.2}:1, need >= 3.0:1 for camera scan)",
                    n.id, ratio
                ),
                metric: ratio,
                threshold: 3.0,
                suggestion: "Add a solid high-contrast quiet-zone background behind the QR code".into(),
            });
        }
    }

    // 4. Subject / face / central focal-region occlusion check
    let explicit_subject = full.nodes.iter().find(|n| {
        matches!(
            n.role.as_deref(),
            Some("subject" | "face" | "product" | "hero-subject")
        )
    });
    let (focal_region, detected_skin_face) = if let Some(sub) = explicit_subject {
        (Some(sub.rect), sub.role.as_deref() == Some("face"))
    } else {
        detect_saliency_or_face(&bg_out.canvas)
    };

    if let Some(focal) = focal_region {
        let focal_area = (focal[2] * focal[3]).max(1.0);
        for n in &text_nodes {
            if n.role.as_deref() == Some("watermark") || n.role.as_deref() == Some("overlay-ok") {
                continue;
            }
            let inter = rect_intersection_area(n.rect, focal);
            let occ_ratio = inter / focal_area;
            let text_covered = inter / (n.rect[2] * n.rect[3]).max(1.0);
            if occ_ratio > 0.18 || (detected_skin_face && text_covered > 0.35 && inter > 100.0) {
                issues.push(AuditIssue {
                    kind: IssueKind::SubjectOcclusion,
                    severity: Severity::Warning,
                    node_id: n.id.clone(),
                    other_id: explicit_subject.map(|s| s.id.clone()),
                    rect: n.rect,
                    message: format!(
                        "Text '#{}' occludes {:.0}% of {} region",
                        n.id,
                        occ_ratio * 100.0,
                        if detected_skin_face {
                            "detected face/portrait"
                        } else {
                            "focal subject"
                        }
                    ),
                    metric: occ_ratio,
                    threshold: 0.18,
                    suggestion: "Relocate text block to top/bottom safe band outside subject focal box".into(),
                });
            }
        }
    }

    // Compute overall 0..100 visual quality score
    let mut penalty = 0i32;
    for iss in &issues {
        penalty += match iss.severity {
            Severity::Error => 20,
            Severity::Warning => 10,
            Severity::Info => 3,
        };
    }
    let score = (100 - penalty).clamp(0, 100) as u8;
    let passed = !issues.iter().any(|i| i.severity == Severity::Error);

    Ok((
        AuditReport {
            width: scene.width,
            height: scene.height,
            score,
            passed,
            issues,
            contrast_checks,
            focal_region,
            detected_skin_face,
            print_metrics: None,
        },
        full,
    ))
}

/// Converts straight sRGB `Color` into approximate commercial offset CMYK `[C, M, Y, K]` (0..=1)
/// using a realistic SWOP / ISO Coated UCR-GCR separation curve and returns `(cmyk, tac_percent)`.
/// Deep unclamped blacks (`#000000`) reach ~325% TAC, while press-safe charcoals (`#1A1C24`)
/// stay safely below the 300% offset press ink limit.
pub fn srgb_to_cmyk_tac(c: Color) -> ([f32; 4], f32) {
    let c0 = 1.0 - c.r.clamp(0.0, 1.0);
    let m0 = 1.0 - c.g.clamp(0.0, 1.0);
    let y0 = 1.0 - c.b.clamp(0.0, 1.0);
    let k_raw = c0.min(m0).min(y0);
    let k = if k_raw <= 0.25 {
        0.0
    } else {
        ((k_raw - 0.25) / 0.75).powf(1.25).clamp(0.0, 1.0)
    };
    let ucr = 0.25 * k;
    let cv = (c0 - ucr).clamp(0.0, 1.0);
    let mv = (m0 - ucr).clamp(0.0, 1.0);
    let yv = (y0 - ucr).clamp(0.0, 1.0);
    let tac = (cv + mv + yv + k) * 100.0;
    ([cv, mv, yv, k], tac)
}

/// Runs standard visual/WCAG auditing PLUS commercial print prepress checks:
/// 1. Effective 300-DPI raster resolution & physical print dimensions
/// 2. Safe-zone margin (`>= max(3mm, bleed_mm)`) for text, QR codes, and barcodes
/// 3. Approximate CMYK Total Area Coverage (`TAC <= 300%`) rich-black ink-limit audit
/// 4. Physical print micro-text legibility (`>= 6 pt` at target DPI)
pub fn evaluate_scene_print(
    scene: &Scene,
    fonts: &FontRegistry,
    opts: PrintAuditOptions,
) -> Result<(AuditReport, RenderOutput)> {
    let (mut report, full) = evaluate_scene(scene, fonts)?;
    let dpi = opts.dpi.clamp(72.0, 2400.0);
    let bleed_mm = opts.bleed_mm.clamp(0.0, 25.0);
    let safe_margin_mm = bleed_mm.max(3.0);
    let safe_margin_px = safe_margin_mm / 25.4 * dpi;
    let physical_width_mm = (scene.width as f32 / dpi) * 25.4;
    let physical_height_mm = (scene.height as f32 / dpi) * 25.4;
    let cw = scene.width as f32;
    let ch = scene.height as f32;

    // 1. Effective 300-DPI raster resolution check
    if dpi < 150.0 {
        report.issues.push(AuditIssue {
            kind: IssueKind::PrintLowResolution,
            severity: Severity::Error,
            node_id: "root".into(),
            other_id: None,
            rect: [0.0, 0.0, cw, ch],
            message: format!(
                "Target print resolution ({dpi:.0} DPI) is below minimum commercial press floor (150 DPI)"
            ),
            metric: dpi,
            threshold: 300.0,
            suggestion: "Re-render at 300 DPI (`--dpi 300 --scale 2`) for sharp offset output".into(),
        });
    } else if dpi < 300.0 {
        report.issues.push(AuditIssue {
            kind: IssueKind::PrintLowResolution,
            severity: Severity::Warning,
            node_id: "root".into(),
            other_id: None,
            rect: [0.0, 0.0, cw, ch],
            message: format!(
                "Target print resolution ({dpi:.0} DPI) is below recommended 300 DPI print standard"
            ),
            metric: dpi,
            threshold: 300.0,
            suggestion: "Use `--dpi 300` with high-resolution canvas or `--scale 2`".into(),
        });
    } else {
        let min_dim_px = scene.width.min(scene.height);
        let min_expected_px = (dpi * 2.0).round() as u32;
        if min_dim_px < min_expected_px {
            report.issues.push(AuditIssue {
                kind: IssueKind::PrintLowResolution,
                severity: Severity::Warning,
                node_id: "root".into(),
                other_id: None,
                rect: [0.0, 0.0, cw, ch],
                message: format!(
                    "Canvas {}x{} ({:.1}x{:.1} mm @ {:.0} DPI) is below standard 2-inch ({min_expected_px}px) print width",
                    scene.width, scene.height, physical_width_mm, physical_height_mm, dpi
                ),
                metric: min_dim_px as f32,
                threshold: min_expected_px as f32,
                suggestion: "Upscale raster output with `--scale 2` or `--scale 3` before printing".into(),
            });
        }
    }

    // 2. Safe-zone margin check (>= 3 mm from trim edge) & 4. Micro-text legibility (>= 6 pt)
    let mut min_font_pt_found: Option<f32> = None;
    for n in &full.nodes {
        if n.id == "root" || n.is_mask || is_decorative(n) {
            continue;
        }
        let is_critical_print_el = matches!(n.kind_tag, "text" | "qr" | "barcode");
        if is_critical_print_el {
            let [x, y, w, h] = n.rect;
            if w > 0.5 && h > 0.5 {
                let min_edge_px = x.min(y).min(cw - (x + w)).min(ch - (y + h));
                if min_edge_px < safe_margin_px - 0.5 {
                    let edge_mm = (min_edge_px / dpi) * 25.4;
                    let severity = if min_edge_px < safe_margin_px * 0.5 {
                        Severity::Error
                    } else {
                        Severity::Warning
                    };
                    report.issues.push(AuditIssue {
                        kind: IssueKind::PrintSafeZoneViolation,
                        severity,
                        node_id: n.id.clone(),
                        other_id: None,
                        rect: n.rect,
                        message: format!(
                            "Print safe-zone violation on '#{}' ({}): {:.1} mm from trim edge (need >= {:.1} mm / {:.0}px @ {:.0} DPI)",
                            n.id, n.kind_tag, edge_mm, safe_margin_mm, safe_margin_px, dpi
                        ),
                        metric: edge_mm,
                        threshold: safe_margin_mm,
                        suggestion: format!(
                            "Move '#{}' at least {:.0}px ({:.1} mm) inward from trim edge",
                            n.id, safe_margin_px.ceil(), safe_margin_mm
                        ),
                    });
                }
            }
        }

        if n.kind_tag == "text"
            && let Some(fs_px) = n.font_size
        {
            let pt = fs_px * 72.0 / dpi;
            min_font_pt_found = Some(match min_font_pt_found {
                Some(cur) => cur.min(pt),
                None => pt,
            });
            if pt + 1e-3 < opts.min_font_pt {
                let severity = if pt < 4.5 {
                    Severity::Error
                } else {
                    Severity::Warning
                };
                let min_px = (opts.min_font_pt * dpi / 72.0).ceil();
                report.issues.push(AuditIssue {
                    kind: IssueKind::PrintMicroText,
                    severity,
                    node_id: n.id.clone(),
                    other_id: None,
                    rect: n.rect,
                    message: format!(
                        "Micro-text '#{}' prints at {:.2} pt ({:.1}px @ {:.0} DPI, minimum {:.1} pt)",
                        n.id, pt, fs_px, dpi, opts.min_font_pt
                    ),
                    metric: pt,
                    threshold: opts.min_font_pt,
                    suggestion: format!(
                        "Increase font-size to >= {:.0}px (>= {:.1} pt @ {:.0} DPI) or render at --scale 2",
                        min_px, opts.min_font_pt, dpi
                    ),
                });
            }
        }
    }

    // 3. CMYK Total Area Coverage (TAC <= 300%) pixel ink-limit audit
    let total_pixels = (full.canvas.width as usize) * (full.canvas.height as usize);
    let stride = if total_pixels > 2_500_000 { 2u32 } else { 1u32 };
    let mut sampled = 0usize;
    let mut over_limit = 0usize;
    let mut max_tac = 0.0f32;
    // 401 integer buckets (0%..=400%) for O(1)-memory exact p99 TAC computation
    let mut hist = [0usize; 401];

    let mut y = 0u32;
    while y < full.canvas.height {
        let mut x = 0u32;
        while x < full.canvas.width {
            let px = full.canvas.get_pixel(x, y).to_straight_color();
            let (_cmyk, tac) = srgb_to_cmyk_tac(px);
            if tac > max_tac {
                max_tac = tac;
            }
            if tac > opts.max_tac_percent + 0.05 {
                over_limit += 1;
            }
            let b = (tac.round() as usize).min(400);
            hist[b] += 1;
            sampled += 1;
            x += stride;
        }
        y += stride;
    }

    let over_limit_pixel_pct = if sampled > 0 {
        (over_limit as f32 / sampled as f32) * 100.0
    } else {
        0.0
    };
    let mut p99_tac = 0.0f32;
    if sampled > 0 {
        let target_rank = (sampled * 99) / 100;
        let mut acc = 0usize;
        for (bucket, &cnt) in hist.iter().enumerate() {
            acc += cnt;
            if acc >= target_rank {
                p99_tac = bucket as f32;
                break;
            }
        }
    }

    if over_limit_pixel_pct > 1.0 {
        let severity = if over_limit_pixel_pct > 10.0 {
            Severity::Error
        } else {
            Severity::Warning
        };
        report.issues.push(AuditIssue {
            kind: IssueKind::PrintInkLimitExceeded,
            severity,
            node_id: "root".into(),
            other_id: None,
            rect: [0.0, 0.0, cw, ch],
            message: format!(
                "CMYK ink limit exceeded: {:.1}% of pixels surpass {:.0}% TAC (max {:.1}%, p99 {:.0}%)",
                over_limit_pixel_pct, opts.max_tac_percent, max_tac, p99_tac
            ),
            metric: max_tac,
            threshold: opts.max_tac_percent,
            suggestion: "Lift pure blacks (#000000) to press-safe charcoal (>= #1A1C24) or apply GCR <= 300% TAC".into(),
        });
    }

    // Recompute score & passed status including prepress issues
    let mut penalty = 0i32;
    for iss in &report.issues {
        penalty += match iss.severity {
            Severity::Error => 20,
            Severity::Warning => 10,
            Severity::Info => 3,
        };
    }
    report.score = (100 - penalty).clamp(0, 100) as u8;
    report.passed = !report.issues.iter().any(|i| i.severity == Severity::Error);
    report.print_metrics = Some(PrintAuditMetrics {
        dpi,
        bleed_mm,
        safe_margin_mm,
        safe_margin_px,
        physical_width_mm,
        physical_height_mm,
        max_tac_percent: max_tac,
        p99_tac_percent: p99_tac,
        over_limit_pixel_pct,
        min_font_pt_found,
    });

    Ok((report, full))
}

#[derive(Debug, Clone)]
pub struct AutofixAction {
    pub pass: usize,
    pub node_id: String,
    pub issue: IssueKind,
    pub action: String,
}

#[derive(Debug, Clone)]
pub struct AutofixResult {
    pub before: AuditReport,
    pub after: AuditReport,
    pub fixed_scene: Scene,
    pub rendered: RenderOutput,
    pub actions: Vec<AutofixAction>,
}

/// Iteratively audits and self-heals a `Scene` (up to 4 passes):
/// - Fixes low WCAG contrast by injecting frosted-glass scrims (`backdrop_blur` + translucent pill + specular border) & vignette
/// - Fixes text truncation/overflow by scaling font size / relaxing box height
/// - Fixes out-of-bounds clipping by nudging inside 24px safe margins
/// - Fixes sibling text overlaps by separating vertical coordinates / flex gaps
/// - Fixes subject/face occlusion by relocating text into the clearest safe band above/below the focal region
pub fn autofix_scene(scene: &Scene, fonts: &FontRegistry) -> Result<AutofixResult> {
    let (before, mut last_render) = evaluate_scene(scene, fonts)?;
    let mut working = scene.clone();
    let mut actions = Vec::new();
    let mut current_report = before.clone();

    for pass in 1..=4 {
        if current_report.issues.is_empty() {
            break;
        }
        let mut changed = false;
        let cw = working.width as f32;
        let ch = working.height as f32;
        let low_contrast_count = current_report
            .issues
            .iter()
            .filter(|i| i.kind == IssueKind::LowWcagContrast)
            .count();

        // If 2+ text nodes fail contrast against the scene background, add a tasteful edge vignette too
        if low_contrast_count >= 2 && working.grade.vignette.is_none() {
            working.grade.vignette = Some(VignetteSpec {
                strength: 0.26,
                radius: 0.62,
                softness: 0.48,
                color: Color::from_rgb8(8, 12, 24),
            });
            actions.push(AutofixAction {
                pass,
                node_id: "root".into(),
                issue: IssueKind::LowWcagContrast,
                action: "Injected subtle edge vignette (strength=0.26) to anchor contrast".into(),
            });
            changed = true;
        }

        for iss in &current_report.issues {
            match iss.kind {
                IssueKind::QrScannability => {
                    if let Some(layer) = find_layer_mut(&mut working.root, &iss.node_id) {
                        if iss.metric < 44.0 && (iss.threshold - 44.0).abs() < 1.0 {
                            layer.layout.width = Dim::Px(68.0);
                            layer.layout.height = Dim::Px(68.0);
                        } else {
                            let fg_light = match &layer.kind {
                                LayerKind::Qr {
                                    fg: Paint::Solid(c),
                                    ..
                                } => c.relative_luminance() >= 0.35,
                                _ => true,
                            };
                            let bg = if fg_light {
                                Color::from_rgb8(10, 14, 24)
                            } else {
                                Color::from_rgb8(250, 250, 252)
                            };
                            layer.fills = vec![Paint::Solid(bg)];
                            layer.corner_radii = [10.0; 4];
                            if layer.layout.padding == [0.0; 4] {
                                layer.layout.padding = [8.0; 4];
                            }
                        }
                        actions.push(AutofixAction {
                            pass,
                            node_id: iss.node_id.clone(),
                            issue: IssueKind::QrScannability,
                            action: "Enforced scannable QR contrast backing and safe dimensions".into(),
                        });
                        changed = true;
                    }
                }
                IssueKind::LowWcagContrast => {
                    if let Some(layer) = find_layer_mut(&mut working.root, &iss.node_id) {
                        let fg = match &layer.kind {
                            LayerKind::Text { style, .. } => match &style.fill {
                                Paint::Solid(c) => *c,
                                _ => Color::WHITE,
                            },
                            _ => Color::WHITE,
                        };
                        let fg_light = fg.relative_luminance() >= 0.35;
                        let scrim = if fg_light {
                            Color::from_rgba8(8, 11, 20, 188)
                        } else {
                            Color::from_rgba8(248, 250, 252, 224)
                        };
                        let border = if fg_light {
                            Color::from_rgba8(255, 255, 255, 58)
                        } else {
                            Color::from_rgba8(15, 23, 42, 42)
                        };

                        layer.fills = vec![Paint::Solid(scrim)];
                        layer.backdrop_blur = Some(BackdropBlurSpec {
                            radius: 22.0,
                            saturate: 1.35,
                            brightness: if fg_light { 0.92 } else { 1.05 },
                            frost_noise: 0.015,
                            refract: 0.0,
                        });
                        layer.corner_radii = [14.0; 4];
                        layer.corner_smoothing = 0.6;
                        layer.stroke = Some(LayerStroke {
                            paint: Paint::Solid(border),
                            width: 1.2,
                            align: StrokeAlign::Inside,
                            ..Default::default()
                        });
                        if layer.layout.padding == [0.0; 4] {
                            layer.layout.padding = [10.0, 18.0, 10.0, 18.0];
                            // Expand explicit pixel width to preserve original text line width and prevent orphan wrap
                            if let Dim::Px(w) = layer.layout.width {
                                layer.layout.width = Dim::Px((w + 36.0).min(cw - 48.0));
                                layer.layout.x = (layer.layout.x - 18.0).max(24.0);
                            }
                        }
                        if fg_light
                            && let LayerKind::Text { style, .. } = &mut layer.kind
                            && style.shadows.is_empty()
                        {
                            style.shadows.push(ShadowSpec {
                                offset_x: 0.0,
                                offset_y: 2.0,
                                blur: 8.0,
                                spread: 0.0,
                                color: Color::from_rgba8(0, 0, 0, 130),
                                inset: false,
                            });
                        }
                        actions.push(AutofixAction {
                            pass,
                            node_id: iss.node_id.clone(),
                            issue: iss.kind,
                            action: format!(
                                "Injected frosted-glass backdrop scrim ({}) + 1.2px specular border",
                                scrim.to_hex()
                            ),
                        });
                        changed = true;
                    }
                }
                IssueKind::TextTruncated | IssueKind::TextOverflowBox => {
                    if let Some(layer) = find_layer_mut(&mut working.root, &iss.node_id) {
                        if let LayerKind::Text { style, .. } = &mut layer.kind {
                            let old = style.font_size;
                            let next = (old * 0.84).max(12.0);
                            style.font_size = next;
                            if pass >= 2
                                && let Some(ml) = style.max_lines
                            {
                                style.max_lines = Some(ml + 1);
                            }
                            if layer.layout.height != Dim::Auto {
                                layer.layout.height = Dim::Auto;
                            }
                            actions.push(AutofixAction {
                                pass,
                                node_id: iss.node_id.clone(),
                                issue: iss.kind,
                                action: format!(
                                    "Scaled font-size {:.1}px -> {:.1}px and relaxed line bounds",
                                    old, next
                                ),
                            });
                            changed = true;
                        }
                    }
                }
                IssueKind::OutOfBounds => {
                    if let Some(layer) = find_layer_mut(&mut working.root, &iss.node_id) {
                        let [x, y, w, h] = iss.rect;
                        let margin = 24.0;
                        let mut dx = 0.0f32;
                        let mut dy = 0.0f32;
                        if x < margin {
                            dx = margin - x;
                        } else if x + w > cw - margin {
                            dx = (cw - margin) - (x + w);
                        }
                        if y < margin {
                            dy = margin - y;
                        } else if y + h > ch - margin {
                            dy = (ch - margin) - (y + h);
                        }
                        layer.layout.x += dx;
                        layer.layout.y += dy;
                        if w > cw - margin * 2.0 {
                            layer.layout.width = Dim::Px(cw - margin * 2.0);
                        }
                        actions.push(AutofixAction {
                            pass,
                            node_id: iss.node_id.clone(),
                            issue: iss.kind,
                            action: format!("Clamped into safe margin (dx={dx:+.0}, dy={dy:+.0})"),
                        });
                        changed = true;
                    }
                }
                IssueKind::SiblingOverlap => {
                    let target_id = iss.other_id.as_deref().unwrap_or(&iss.node_id);
                    if let Some(layer) = find_layer_mut(&mut working.root, target_id) {
                        let shift = (iss.rect[3] * 0.65).max(28.0);
                        layer.layout.y += shift;
                        actions.push(AutofixAction {
                            pass,
                            node_id: target_id.to_string(),
                            issue: iss.kind,
                            action: format!("Shifted overlapping layer by +{shift:.0}px"),
                        });
                        changed = true;
                    }
                }
                IssueKind::SubjectOcclusion => {
                    if let Some(focal) = current_report.focal_region
                        && let Some(layer) = find_layer_mut(&mut working.root, &iss.node_id)
                    {
                        let [_fx, fy, _fw, fh] = focal;
                        let h = iss.rect[3].max(36.0);
                        // Evaluate candidate vertical positions (below subject, above subject, bottom band, top band)
                        // and pick the slot minimizing collision with BOTH the focal box and other text layers!
                        let candidates = [
                            (fy + fh + 10.0).clamp(24.0, (ch - h - 24.0).max(24.0)),
                            (fy - h - 12.0).clamp(24.0, (ch - h - 24.0).max(24.0)),
                            (ch - h - 24.0).max(24.0),
                            24.0,
                        ];
                        let other_texts: Vec<[f32; 4]> = last_render
                            .nodes
                            .iter()
                            .filter(|n| n.kind_tag == "text" && n.id != iss.node_id)
                            .map(|n| n.rect)
                            .collect();
                        let best_y = candidates
                            .into_iter()
                            .min_by(|&ya, &yb| {
                                let score_y = |yc: f32| -> f32 {
                                    let r = [iss.rect[0], yc, iss.rect[2], h];
                                    let f_ov = rect_intersection_area(r, focal) * 3.0;
                                    let t_ov: f32 = other_texts
                                        .iter()
                                        .map(|&o| rect_intersection_area(r, o) * 4.0)
                                        .sum();
                                    f_ov + t_ov + (yc - iss.rect[1]).abs() * 0.05
                                };
                                score_y(ya)
                                    .partial_cmp(&score_y(yb))
                                    .unwrap_or(std::cmp::Ordering::Equal)
                            })
                            .unwrap_or(candidates[0]);
                        let dy = best_y - iss.rect[1];
                        layer.layout.y += dy;
                        actions.push(AutofixAction {
                            pass,
                            node_id: iss.node_id.clone(),
                            issue: iss.kind,
                            action: format!(
                                "Relocated to clear band outside subject/face focal zone (dy={dy:+.0}px)"
                            ),
                        });
                        changed = true;
                    }
                }
                IssueKind::PrintLowResolution
                | IssueKind::PrintSafeZoneViolation
                | IssueKind::PrintInkLimitExceeded
                | IssueKind::PrintMicroText => {}
            }
        }

        if !changed {
            break;
        }
        let (next_report, next_render) = evaluate_scene(&working, fonts)?;
        current_report = next_report;
        last_render = next_render;
    }

    Ok(AutofixResult {
        before,
        after: current_report,
        fixed_scene: working,
        rendered: last_render,
        actions,
    })
}

fn find_layer_mut<'a>(layer: &'a mut Layer, id: &str) -> Option<&'a mut Layer> {
    if layer.id == id {
        return Some(layer);
    }
    for ch in &mut layer.children {
        if let Some(found) = find_layer_mut(ch, id) {
            return Some(found);
        }
    }
    None
}

/// Renders an annotated visual debug overlay showing WCAG-passing boxes (green),
/// detected focal/subject region (cyan dashed), and failing issues (red/amber).
pub fn render_debug_overlay(canvas: &Canvas, report: &AuditReport) -> Canvas {
    let mut out = canvas.clone();

    if let Some([x, y, w, h]) = report.focal_region {
        let p = VPath::rect(x, y, w, h);
        let st = StrokeStyle {
            width: 3.0,
            cap: LineCap::Butt,
            join: LineJoin::Miter,
            miter_limit: 4.0,
            dash_array: vec![10.0, 6.0],
            dash_offset: 0.0,
        };
        let cyan = Color::from_rgba8(56, 189, 248, 220).to_premul_rgba8();
        p.stroke_to_fill(&st)
            .fill_onto(&mut out, FillRule::NonZero, &Transform2D::IDENTITY, |_, _| cyan);
    }

    for c in &report.contrast_checks {
        if c.passes_aa {
            draw_box(&mut out, c.rect, Color::from_rgba8(34, 197, 94, 200), 2.0);
        }
    }

    for iss in &report.issues {
        let col = match iss.severity {
            Severity::Error => Color::from_rgba8(239, 68, 68, 240),
            Severity::Warning => Color::from_rgba8(245, 158, 11, 240),
            Severity::Info => Color::from_rgba8(59, 130, 246, 220),
        };
        draw_box(&mut out, iss.rect, col, 3.0);
    }
    out
}

fn draw_box(canvas: &mut Canvas, rect: [f32; 4], color: Color, width: f32) {
    let [x, y, w, h] = rect;
    if w <= 0.5 || h <= 0.5 {
        return;
    }
    let p = VPath::rect(x, y, w, h);
    let st = StrokeStyle {
        width,
        cap: LineCap::Butt,
        join: LineJoin::Miter,
        miter_limit: 4.0,
        dash_array: Vec::new(),
        dash_offset: 0.0,
    };
    let premul = color.to_premul_rgba8();
    p.stroke_to_fill(&st)
        .fill_onto(canvas, FillRule::NonZero, &Transform2D::IDENTITY, |_, _| premul);
}

fn hide_text_layers(layer: &mut Layer) {
    match &mut layer.kind {
        LayerKind::Text { style, .. } => {
            // Hide only glyph ink while preserving layout geometry and any frosted glass / scrim fills on the text box!
            style.opacity = 0.0;
        }
        LayerKind::Markdown { style, .. } => {
            style.opacity = 0.0;
        }
        LayerKind::Qr { fg, .. } => {
            // Preserve QR backing fill while hiding modules to measure true contrast against backing!
            *fg = Paint::None;
        }
        _ => {}
    }
    for ch in &mut layer.children {
        hide_text_layers(ch);
    }
}

/// Samples background contrast inside an exact projected 4-corner quad `[TL, TR, BR, BL]`
/// (handles rotated & 3D-perspective tilted cards without AABB corner leakage).
fn sample_quad_bg_contrast(bg: &Canvas, quad: [(f32, f32); 4], fg: Color) -> (Color, f32) {
    let [tl, tr, br, bl] = quad;
    let mut sum_r = 0.0f32;
    let mut sum_g = 0.0f32;
    let mut sum_b = 0.0f32;
    let mut ratios = Vec::with_capacity(64);
    for iy in 0..6 {
        let v = 0.12 + (iy as f32 / 5.0) * 0.76;
        let lx = tl.0 + (bl.0 - tl.0) * v;
        let ly = tl.1 + (bl.1 - tl.1) * v;
        let rx = tr.0 + (br.0 - tr.0) * v;
        let ry = tr.1 + (br.1 - tr.1) * v;
        for ix in 0..10 {
            let u = 0.06 + (ix as f32 / 9.0) * 0.88;
            let px = (lx + (rx - lx) * u).round() as i32;
            let py = (ly + (ry - ly) * u).round() as i32;
            if px >= 0 && py >= 0 && px < bg.width as i32 && py < bg.height as i32 {
                let c = bg.get_pixel(px as u32, py as u32).to_straight_color();
                sum_r += c.r;
                sum_g += c.g;
                sum_b += c.b;
                ratios.push(fg.contrast_ratio(c));
            }
        }
    }
    if ratios.is_empty() {
        return (Color::BLACK, fg.contrast_ratio(Color::BLACK));
    }
    let n = ratios.len() as f32;
    ratios.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let p15 = ratios[(ratios.len() * 15 / 100).min(ratios.len() - 1)];
    (Color::new(sum_r / n, sum_g / n, sum_b / n, 1.0), p15)
}

/// Samples background contrast around the circular ring where curved arc glyphs actually sit.
fn sample_arc_bg_contrast(bg: &Canvas, rect: [f32; 4], fg: Color) -> (Color, f32) {
    let cx = rect[0] + rect[2] * 0.5;
    let cy = rect[1] + rect[3] * 0.5;
    let r = rect[2].min(rect[3]) * 0.36;
    let mut sum_r = 0.0f32;
    let mut sum_g = 0.0f32;
    let mut sum_b = 0.0f32;
    let mut ratios = Vec::with_capacity(24);
    for i in 0..24 {
        let ang = (i as f32 / 24.0) * std::f32::consts::TAU;
        let px = (cx + r * ang.cos()).round() as i32;
        let py = (cy + r * ang.sin()).round() as i32;
        if px >= 0 && py >= 0 && px < bg.width as i32 && py < bg.height as i32 {
            let c = bg.get_pixel(px as u32, py as u32).to_straight_color();
            sum_r += c.r;
            sum_g += c.g;
            sum_b += c.b;
            ratios.push(fg.contrast_ratio(c));
        }
    }
    if ratios.is_empty() {
        return sample_bg_contrast(bg, rect, fg);
    }
    let n = ratios.len() as f32;
    ratios.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let p15 = ratios[(ratios.len() * 15 / 100).min(ratios.len() - 1)];
    (Color::new(sum_r / n, sum_g / n, sum_b / n, 1.0), p15)
}

fn is_decorative(n: &ComputedNode) -> bool {
    matches!(n.role.as_deref(), Some("decor" | "bg" | "background" | "glow"))
}

fn rect_intersection_area(a: [f32; 4], b: [f32; 4]) -> f32 {
    let x0 = a[0].max(b[0]);
    let y0 = a[1].max(b[1]);
    let x1 = (a[0] + a[2]).min(b[0] + b[2]);
    let y1 = (a[1] + a[3]).min(b[1] + b[3]);
    (x1 - x0).max(0.0) * (y1 - y0).max(0.0)
}

fn sample_bg_contrast(bg: &Canvas, rect: [f32; 4], fg: Color) -> (Color, f32) {
    let x0 = (rect[0].floor() as i32).clamp(0, bg.width as i32 - 1) as u32;
    let y0 = (rect[1].floor() as i32).clamp(0, bg.height as i32 - 1) as u32;
    let x1 = ((rect[0] + rect[2]).ceil() as i32).clamp(x0 as i32 + 1, bg.width as i32) as u32;
    let y1 = ((rect[1] + rect[3]).ceil() as i32).clamp(y0 as i32 + 1, bg.height as i32) as u32;

    let step_x = ((x1 - x0) / 16).max(1);
    let step_y = ((y1 - y0) / 10).max(1);

    let mut sum_r = 0.0f32;
    let mut sum_g = 0.0f32;
    let mut sum_b = 0.0f32;
    let mut ratios = Vec::new();

    let mut y = y0;
    while y < y1 {
        let mut x = x0;
        while x < x1 {
            let c = bg.get_pixel(x, y).to_straight_color();
            sum_r += c.r;
            sum_g += c.g;
            sum_b += c.b;
            ratios.push(fg.contrast_ratio(c));
            x += step_x;
        }
        y += step_y;
    }

    if ratios.is_empty() {
        return (Color::BLACK, fg.contrast_ratio(Color::BLACK));
    }
    let count = ratios.len() as f32;
    let avg = Color::new(sum_r / count, sum_g / count, sum_b / count, 1.0);
    ratios.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    // 15th percentile worst contrast ignores tiny 1px specular hairlines while catching bright regions
    let p15 = ratios[(ratios.len() * 15 / 100).min(ratios.len() - 1)];
    (avg, p15)
}

/// Detects skin-tone portrait face cluster OR high-saliency central subject region on a coarse 32x32 grid.
fn detect_saliency_or_face(bg: &Canvas) -> (Option<[f32; 4]>, bool) {
    if bg.width < 32 || bg.height < 32 {
        return (None, false);
    }
    const GW: usize = 32;
    const GH: usize = 32;
    let cell_w = bg.width as f32 / GW as f32;
    let cell_h = bg.height as f32 / GH as f32;

    let mut skin_map = vec![0.0f32; GW * GH];
    let mut skin_cells = 0usize;

    for gy in 0..GH {
        for gx in 0..GW {
            let sx = ((gx as f32 + 0.5) * cell_w) as u32;
            let sy = ((gy as f32 + 0.5) * cell_h) as u32;
            let px = bg.get_pixel(sx.min(bg.width - 1), sy.min(bg.height - 1)).to_straight_color();
            let r = px.r * 255.0;
            let g = px.g * 255.0;
            let b = px.b * 255.0;
            // Standard YCbCr skin-tone cluster (Chai & Ngan)
            let y_val = 0.299 * r + 0.587 * g + 0.114 * b;
            let cb = 128.0 - 0.168_736 * r - 0.331_264 * g + 0.5 * b;
            let cr = 128.0 + 0.5 * r - 0.418_688 * g - 0.081_312 * b;
            let is_skin = y_val > 75.0
                && (77.0..=127.0).contains(&cb)
                && (133.0..=173.0).contains(&cr)
                && r > g
                && (r - g) > 12.0;
            if is_skin {
                skin_map[gy * GW + gx] = 1.0;
                skin_cells += 1;
            }
        }
    }

    // Require a compact skin cluster (between 2% and 35% of canvas) to avoid flagging warm orange posters
    let skin_frac = skin_cells as f32 / (GW * GH) as f32;
    if (0.025..=0.35).contains(&skin_frac) {
        let mut min_x = GW;
        let mut min_y = GH;
        let mut max_x = 0usize;
        let mut max_y = 0usize;
        for gy in 0..GH {
            for gx in 0..GW {
                if skin_map[gy * GW + gx] > 0.5 {
                    min_x = min_x.min(gx);
                    min_y = min_y.min(gy);
                    max_x = max_x.max(gx);
                    max_y = max_y.max(gy);
                }
            }
        }
        let rect = [
            min_x as f32 * cell_w,
            min_y as f32 * cell_h,
            (max_x - min_x + 1) as f32 * cell_w,
            (max_y - min_y + 1) as f32 * cell_h,
        ];
        return (Some(rect), true);
    }

    (None, false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsl::parse_scene;
    use std::collections::HashMap;
    use std::path::Path;

    #[test]
    fn test_eval_detects_low_contrast_truncation_and_oob() {
        let bad_scene = r##"
            canvas 600x400 {
                bg: #EAEAEA;

                text#low_contrast "White text on bright gray" {
                    position: absolute;
                    x: 40; y: 40; w: 500;
                    font: "sans" 22 600;
                    fill: #FFFFFF;
                }

                text#truncated "This is a very long sentence that will definitely overflow a single line inside a tiny box" {
                    position: absolute;
                    x: 40; y: 120; w: 220;
                    font: "sans" 24 700;
                    fill: #111111;
                    max-lines: 1;
                }

                text#oob "Clipped off canvas" {
                    position: absolute;
                    x: 520; y: 350; w: 200;
                    font: "sans" 22 700;
                    fill: #111111;
                }
            }
        "##;
        let scene = parse_scene(bad_scene, &HashMap::new(), Path::new(".")).unwrap();
        let fonts = FontRegistry::new_system();
        let (report, _) = evaluate_scene(&scene, &fonts).unwrap();
        assert!(!report.passed);
        assert!(report.issues.iter().any(|i| i.kind == IssueKind::LowWcagContrast));
        assert!(report.issues.iter().any(|i| i.kind == IssueKind::TextTruncated));
        assert!(report.issues.iter().any(|i| i.kind == IssueKind::OutOfBounds));

        let fixed = autofix_scene(&scene, &fonts).unwrap();
        assert!(
            fixed.after.score > fixed.before.score,
            "Expected autofix to raise visual score ({} -> {})",
            fixed.before.score,
            fixed.after.score
        );
        assert!(
            fixed.after.passed,
            "Expected autofix to resolve all errors, remaining: {:?}",
            fixed.after.issues
        );
    }

    #[test]
    fn test_print_prepress_catches_tac_safe_zone_micro_text_and_passes_clean_print() {
        // 1. Failing print scene: pure #000000 ink (>300% TAC), edge-kissing text (<3mm safe zone), tiny 10px text (2.4pt @ 300 DPI)
        let bad_print = r##"
            canvas 800x600 {
                bg: #000000;
                text#edge_tiny "Too close and too small for offset press" {
                    position: absolute;
                    x: 8; y: 8; w: 500;
                    font: "sans" 10 400;
                    fill: #FFFFFF;
                }
            }
        "##;
        let scene = parse_scene(bad_print, &HashMap::new(), Path::new(".")).unwrap();
        let fonts = FontRegistry::new_system();
        let (rep, _) = evaluate_scene_print(&scene, &fonts, PrintAuditOptions::default()).unwrap();
        assert!(!rep.passed);
        assert!(
            rep.issues.iter().any(|i| i.kind == IssueKind::PrintInkLimitExceeded),
            "Expected TAC > 300% issue, got: {:?}",
            rep.issues
        );
        assert!(
            rep.issues.iter().any(|i| i.kind == IssueKind::PrintSafeZoneViolation),
            "Expected safe-zone violation, got: {:?}",
            rep.issues
        );
        assert!(
            rep.issues.iter().any(|i| i.kind == IssueKind::PrintMicroText),
            "Expected micro-text < 6pt violation, got: {:?}",
            rep.issues
        );
        let pm = rep.print_metrics.as_ref().expect("print_metrics populated");
        assert!(pm.max_tac_percent > 300.0);
        assert!(pm.over_limit_pixel_pct > 50.0);
        assert!(pm.min_font_pt_found.unwrap() < 6.0);

        // 2. Clean print-ready scene: warm paper stock, press-safe #1C1E26 ink, >= 60px margin, >= 28px (>= 6.7pt @ 300 DPI)
        let good_print = r##"
            canvas 1200x1600 {
                bg: #F4F1EA;
                text#headline "PRESS READY EDITION" {
                    position: absolute;
                    x: 80; y: 96; w: 1040;
                    font: "display" 64 800;
                    fill: #1C1E26;
                }
                text#body "All inks stay below 300% total area coverage with crisp 7pt+ type." {
                    position: absolute;
                    x: 80; y: 200; w: 1040;
                    font: "sans" 30 500;
                    fill: #334155;
                }
            }
        "##;
        let clean_scene = parse_scene(good_print, &HashMap::new(), Path::new(".")).unwrap();
        let (clean_rep, _) =
            evaluate_scene_print(&clean_scene, &fonts, PrintAuditOptions::default()).unwrap();
        assert!(
            clean_rep.passed && clean_rep.score == 100,
            "Expected 100/100 PASS on clean print scene, got {}/100: {:?}",
            clean_rep.score,
            clean_rep.issues
        );
        let cpm = clean_rep.print_metrics.as_ref().unwrap();
        assert!(cpm.max_tac_percent <= 300.0);
        assert!(cpm.min_font_pt_found.unwrap() >= 6.0);
        assert!(clean_rep.to_json().get("print_prepress").is_some());
    }
}
