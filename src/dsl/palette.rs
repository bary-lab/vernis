//! Smart WCAG 2.1 AA perceptual auto-harmony color palette generator (`@palette #HEX [mode=dark|light]`).
//! Derives `$bg`, `$surface`, `$surface_alt`, `$border`, `$text`, `$muted`, `$accent`, `$accent_soft`,
//! and `$on_accent` from a single brand seed color using OKLCH perceptual space and WCAG 2.1 contrast math.

use std::collections::HashMap;

use crate::color::Color;
use crate::error::{Result, VernisError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaletteMode {
    Dark,
    Light,
}

#[derive(Debug, Clone)]
pub struct HarmonyPalette {
    pub bg: Color,
    pub surface: Color,
    pub surface_alt: Color,
    pub border: Color,
    pub text: Color,
    pub muted: Color,
    pub accent: Color,
    pub accent_soft: Color,
    pub on_accent: Color,
}

impl HarmonyPalette {
    /// Converts the palette into `.vrn` `$var` hex bindings (`bg`, `surface`, `surface_alt`,
    /// `border`, `text`, `muted`, `accent`, `accent_soft`, `on_accent`).
    pub fn to_vars(&self) -> HashMap<String, String> {
        let mut m = HashMap::with_capacity(9);
        m.insert("bg".into(), self.bg.to_hex());
        m.insert("surface".into(), self.surface.to_hex());
        m.insert("surface_alt".into(), self.surface_alt.to_hex());
        m.insert("border".into(), self.border.to_hex());
        m.insert("text".into(), self.text.to_hex());
        m.insert("muted".into(), self.muted.to_hex());
        m.insert("accent".into(), self.accent.to_hex());
        m.insert("accent_soft".into(), self.accent_soft.to_hex());
        m.insert("on_accent".into(), self.on_accent.to_hex());
        m
    }
}

/// Parses `@palette` directive arguments: e.g. `#6366F1 mode=dark`, `#10B981 mode=light`, `#F59E0B`.
pub fn parse_palette_directive(args: &str) -> Result<HarmonyPalette> {
    let toks: Vec<&str> = args.split_whitespace().collect();
    let seed_tok = toks
        .first()
        .ok_or_else(|| VernisError::Parse("Expected seed color after '@palette' (e.g. @palette #6366F1 mode=dark;)".into()))?;
    let seed = Color::parse(seed_tok)?;

    let mut mode = PaletteMode::Dark;
    for tok in &toks[1..] {
        let lc = tok.trim().to_ascii_lowercase();
        let val = lc.strip_prefix("mode=").unwrap_or(lc.as_str());
        match val {
            "dark" => mode = PaletteMode::Dark,
            "light" => mode = PaletteMode::Light,
            other => {
                return Err(VernisError::Parse(format!(
                    "Unknown @palette option '{other}' (expected mode=dark or mode=light)"
                )));
            }
        }
    }
    Ok(generate_wcag_palette(seed, mode))
}

/// Generates a harmonious, perceptually balanced WCAG 2.1 AA contrast-verified palette from any seed color.
/// Guarantees:
/// - `text` vs `bg`/`surface`/`surface_alt` >= 7.0:1 (AAA)
/// - `muted` vs `bg`/`surface`/`surface_alt` >= 4.5:1 (AA)
/// - `accent` vs `bg`/`surface` >= 4.5:1 (AA)
/// - `accent_soft` vs `bg`/`surface` >= 4.5:1 in dark mode (and `accent` vs `accent_soft` >= 4.5:1 in light mode)
/// - `on_accent` vs `accent` >= 4.5:1 (AA)
pub fn generate_wcag_palette(seed: Color, mode: PaletteMode) -> HarmonyPalette {
    let (seed_l, seed_c, h) = seed.to_oklch();
    // Preserve hue; gently clamp chroma for neutral seeds so grayscale seeds stay elegant
    let eff_c = if seed_c < 0.025 {
        0.012
    } else {
        seed_c.clamp(0.06, 0.22)
    };

    match mode {
        PaletteMode::Dark => {
            let bg = Color::from_oklch(0.135, (eff_c * 0.16).min(0.032), h, 1.0);
            let surface = Color::from_oklch(0.195, (eff_c * 0.21).min(0.044), h, 1.0);
            let surface_alt = Color::from_oklch(0.248, (eff_c * 0.24).min(0.052), h, 1.0);
            let border = Color::from_oklch(0.39, (eff_c * 0.28).min(0.068), h, 1.0);

            let text = ensure_contrast(
                Color::from_oklch(0.975, (eff_c * 0.05).min(0.010), h, 1.0),
                &[bg, surface, surface_alt],
                10.0,
                true,
                h,
                0.01,
            );
            let muted = ensure_contrast(
                Color::from_oklch(0.79, (eff_c * 0.12).min(0.028), h, 1.0),
                &[bg, surface, surface_alt],
                5.2,
                true,
                h,
                (eff_c * 0.12).min(0.025),
            );

            // Find an accent lightness in dark mode that simultaneously guarantees:
            //   1) contrast(accent, surface_alt) >= 4.5:1
            //   2) contrast(on_accent, accent) >= 4.5:1
            let dark_ink = Color::from_rgb8(6, 9, 18);
            let accent = find_dual_contrast_accent(
                seed_l.clamp(0.68, 0.84),
                eff_c.min(0.18),
                h,
                &[bg, surface, surface_alt],
                dark_ink,
                true,
            );
            let on_accent = pick_best_on_color(accent, dark_ink, Color::WHITE);

            let accent_soft = ensure_contrast(
                Color::from_oklch(0.87, (eff_c * 0.42).min(0.085), h, 1.0),
                &[bg, surface, surface_alt],
                7.0,
                true,
                h,
                (eff_c * 0.35).min(0.07),
            );

            HarmonyPalette {
                bg,
                surface,
                surface_alt,
                border,
                text,
                muted,
                accent,
                accent_soft,
                on_accent,
            }
        }
        PaletteMode::Light => {
            let bg = Color::from_oklch(0.978, (eff_c * 0.05).min(0.012), h, 1.0);
            let surface = Color::from_oklch(0.996, (eff_c * 0.025).min(0.006), h, 1.0);
            let surface_alt = Color::from_oklch(0.942, (eff_c * 0.09).min(0.022), h, 1.0);
            let border = Color::from_oklch(0.845, (eff_c * 0.14).min(0.032), h, 1.0);

            let text = ensure_contrast(
                Color::from_oklch(0.18, (eff_c * 0.12).min(0.026), h, 1.0),
                &[bg, surface, surface_alt],
                10.0,
                false,
                h,
                0.02,
            );
            let muted = ensure_contrast(
                Color::from_oklch(0.42, (eff_c * 0.12).min(0.028), h, 1.0),
                &[bg, surface, surface_alt],
                5.2,
                false,
                h,
                (eff_c * 0.10).min(0.022),
            );

            let accent_soft = Color::from_oklch(0.935, (eff_c * 0.22).min(0.048), h, 1.0);
            let accent = find_dual_contrast_accent(
                seed_l.clamp(0.36, 0.50),
                eff_c.min(0.18),
                h,
                &[bg, surface, surface_alt, accent_soft],
                Color::WHITE,
                false,
            );
            let on_accent = pick_best_on_color(accent, Color::from_rgb8(10, 14, 24), Color::WHITE);

            HarmonyPalette {
                bg,
                surface,
                surface_alt,
                border,
                text,
                muted,
                accent,
                accent_soft,
                on_accent,
            }
        }
    }
}

fn min_contrast_against(fg: Color, bgs: &[Color]) -> f32 {
    bgs.iter()
        .map(|&bg| fg.contrast_ratio(bg))
        .fold(f32::INFINITY, f32::min)
}

fn ensure_contrast(
    initial: Color,
    bgs: &[Color],
    min_ratio: f32,
    go_lighter: bool,
    h: f32,
    chroma: f32,
) -> Color {
    if min_contrast_against(initial, bgs) >= min_ratio {
        return initial;
    }
    let (mut l, _, _) = initial.to_oklch();
    for _ in 0..48 {
        l = if go_lighter {
            (l + 0.02).min(0.995)
        } else {
            (l - 0.02).max(0.04)
        };
        let cand = Color::from_oklch(l, chroma, h, 1.0);
        if min_contrast_against(cand, bgs) >= min_ratio {
            return cand;
        }
    }
    if go_lighter {
        Color::WHITE
    } else {
        Color::from_rgb8(10, 12, 18)
    }
}

fn find_dual_contrast_accent(
    start_l: f32,
    chroma: f32,
    h: f32,
    surfaces: &[Color],
    on_fg: Color,
    go_lighter: bool,
) -> Color {
    let mut l = start_l;
    let mut c = chroma;
    let target = if go_lighter { 6.2 } else { 5.2 };
    for step in 0..64 {
        let cand = Color::from_oklch(l, c, h, 1.0);
        let vs_surfaces = min_contrast_against(cand, surfaces);
        let vs_on = cand.contrast_ratio(on_fg);
        if vs_surfaces >= target && vs_on >= target {
            return cand;
        }
        if go_lighter {
            l = (l + 0.015).min(0.94);
        } else {
            l = (l - 0.015).max(0.18);
        }
        if step > 24 {
            c *= 0.94;
        }
    }
    if go_lighter {
        Color::from_oklch(0.84, 0.08, h, 1.0)
    } else {
        Color::from_oklch(0.32, 0.08, h, 1.0)
    }
}

fn pick_best_on_color(bg: Color, dark: Color, light: Color) -> Color {
    if bg.contrast_ratio(dark) >= bg.contrast_ratio(light) {
        dark
    } else {
        light
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_palette_guarantees_wcag_aa_across_ten_arbitrary_seeds_dark_and_light() {
        let seeds = [
            "#6366F1", // Indigo
            "#38BDF8", // Sky Cyan
            "#10B981", // Emerald
            "#F59E0B", // Amber
            "#EF4444", // Red
            "#EC4899", // Pink
            "#FFFF00", // Extreme pure yellow
            "#00FF88", // Neon mint
            "#000000", // Pure black
            "#FFFFFF", // Pure white
        ];

        for hex in seeds {
            let seed = Color::parse(hex).unwrap();
            for mode in [PaletteMode::Dark, PaletteMode::Light] {
                let p = generate_wcag_palette(seed, mode);
                let mode_name = match mode {
                    PaletteMode::Dark => "dark",
                    PaletteMode::Light => "light",
                };
                assert!(
                    p.text.contrast_ratio(p.bg) >= 7.0,
                    "{hex} ({mode_name}): text/bg contrast {:.2}",
                    p.text.contrast_ratio(p.bg)
                );
                assert!(
                    p.text.contrast_ratio(p.surface) >= 7.0,
                    "{hex} ({mode_name}): text/surface contrast {:.2}",
                    p.text.contrast_ratio(p.surface)
                );
                assert!(
                    p.muted.contrast_ratio(p.bg) >= 4.5,
                    "{hex} ({mode_name}): muted/bg contrast {:.2}",
                    p.muted.contrast_ratio(p.bg)
                );
                assert!(
                    p.muted.contrast_ratio(p.surface) >= 4.5,
                    "{hex} ({mode_name}): muted/surface contrast {:.2}",
                    p.muted.contrast_ratio(p.surface)
                );
                assert!(
                    p.accent.contrast_ratio(p.bg) >= 4.5,
                    "{hex} ({mode_name}): accent/bg contrast {:.2}",
                    p.accent.contrast_ratio(p.bg)
                );
                assert!(
                    p.accent.contrast_ratio(p.surface) >= 4.5,
                    "{hex} ({mode_name}): accent/surface contrast {:.2}",
                    p.accent.contrast_ratio(p.surface)
                );
                assert!(
                    p.on_accent.contrast_ratio(p.accent) >= 4.5,
                    "{hex} ({mode_name}): on_accent/accent contrast {:.2}",
                    p.on_accent.contrast_ratio(p.accent)
                );
                if mode == PaletteMode::Dark {
                    assert!(
                        p.accent_soft.contrast_ratio(p.surface) >= 4.5,
                        "{hex} (dark): accent_soft/surface contrast {:.2}",
                        p.accent_soft.contrast_ratio(p.surface)
                    );
                } else {
                    assert!(
                        p.accent.contrast_ratio(p.accent_soft) >= 4.5,
                        "{hex} (light): accent/accent_soft contrast {:.2}",
                        p.accent.contrast_ratio(p.accent_soft)
                    );
                }
                let vars = p.to_vars();
                assert_eq!(vars.len(), 9);
            }
        }
    }
}
