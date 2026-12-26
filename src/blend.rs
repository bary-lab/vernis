use crate::canvas::{num_threads, Canvas};
use crate::error::{Result, VernisError};
use crate::simd::{composite_row_plus_lighter, composite_row_screen, composite_row_source_over};
use crate::vector::AlphaMask;

/// 24 Porter-Duff, separable Photoshop, and non-separable HSL blend modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BlendMode {
    #[default]
    Normal,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
    ColorDodge,
    ColorBurn,
    HardLight,
    SoftLight,
    Difference,
    Exclusion,
    PlusLighter,
    Hue,
    Saturation,
    Color,
    Luminosity,
    // Porter-Duff compositing operators
    SourceIn,
    SourceOut,
    SourceAtop,
    DestinationOver,
    DestinationIn,
    DestinationOut,
    Xor,
}

impl BlendMode {
    pub fn parse(s: &str) -> Result<Self> {
        match s.trim().to_ascii_lowercase().replace(['_', ' '], "-").as_str() {
            "normal" | "source-over" | "src-over" => Ok(Self::Normal),
            "multiply" => Ok(Self::Multiply),
            "screen" => Ok(Self::Screen),
            "overlay" => Ok(Self::Overlay),
            "darken" => Ok(Self::Darken),
            "lighten" => Ok(Self::Lighten),
            "color-dodge" | "dodge" => Ok(Self::ColorDodge),
            "color-burn" | "burn" => Ok(Self::ColorBurn),
            "hard-light" => Ok(Self::HardLight),
            "soft-light" => Ok(Self::SoftLight),
            "difference" => Ok(Self::Difference),
            "exclusion" => Ok(Self::Exclusion),
            "add" | "plus-lighter" | "linear-dodge" | "lighter" => Ok(Self::PlusLighter),
            "hue" => Ok(Self::Hue),
            "saturation" => Ok(Self::Saturation),
            "color" => Ok(Self::Color),
            "luminosity" => Ok(Self::Luminosity),
            "source-in" | "src-in" => Ok(Self::SourceIn),
            "source-out" | "src-out" => Ok(Self::SourceOut),
            "source-atop" | "src-atop" => Ok(Self::SourceAtop),
            "destination-over" | "dst-over" => Ok(Self::DestinationOver),
            "destination-in" | "dst-in" => Ok(Self::DestinationIn),
            "destination-out" | "dst-out" => Ok(Self::DestinationOut),
            "xor" => Ok(Self::Xor),
            _ => Err(VernisError::Parse(format!("Unknown blend mode '{s}'"))),
        }
    }

    pub fn svg_name(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Multiply => "multiply",
            Self::Screen => "screen",
            Self::Overlay => "overlay",
            Self::Darken => "darken",
            Self::Lighten => "lighten",
            Self::ColorDodge => "color-dodge",
            Self::ColorBurn => "color-burn",
            Self::HardLight => "hard-light",
            Self::SoftLight => "soft-light",
            Self::Difference => "difference",
            Self::Exclusion => "exclusion",
            Self::PlusLighter => "plus-lighter",
            Self::Hue => "hue",
            Self::Saturation => "saturation",
            Self::Color => "color",
            Self::Luminosity => "luminosity",
            _ => "normal",
        }
    }
}

/// Blends a single premultiplied `[r, g, b, a]` source pixel onto premultiplied `dst`.
#[inline]
pub fn blend_pixel(dst: [u8; 4], src: [u8; 4], opacity: f32, mode: BlendMode) -> [u8; 4] {
    let op = opacity.clamp(0.0, 1.0);
    let sr = (src[0] as f32 / 255.0) * op;
    let sg = (src[1] as f32 / 255.0) * op;
    let sb = (src[2] as f32 / 255.0) * op;
    let sa = (src[3] as f32 / 255.0) * op;

    let dr = dst[0] as f32 / 255.0;
    let dg = dst[1] as f32 / 255.0;
    let db = dst[2] as f32 / 255.0;
    let da = dst[3] as f32 / 255.0;

    let (or, og, ob, oa) = match mode {
        BlendMode::Normal => {
            let inv = 1.0 - sa;
            (sr + dr * inv, sg + dg * inv, sb + db * inv, sa + da * inv)
        }
        BlendMode::PlusLighter => (
            (sr + dr).min(1.0),
            (sg + dg).min(1.0),
            (sb + db).min(1.0),
            (sa + da).min(1.0),
        ),
        BlendMode::SourceIn => (sr * da, sg * da, sb * da, sa * da),
        BlendMode::SourceOut => {
            let inv = 1.0 - da;
            (sr * inv, sg * inv, sb * inv, sa * inv)
        }
        BlendMode::SourceAtop => {
            let inv_s = 1.0 - sa;
            (
                sr * da + dr * inv_s,
                sg * da + dg * inv_s,
                sb * da + db * inv_s,
                da,
            )
        }
        BlendMode::DestinationOver => {
            let inv_d = 1.0 - da;
            (dr + sr * inv_d, dg + sg * inv_d, db + sb * inv_d, da + sa * inv_d)
        }
        BlendMode::DestinationIn => (dr * sa, dg * sa, db * sa, da * sa),
        BlendMode::DestinationOut => {
            let inv_s = 1.0 - sa;
            (dr * inv_s, dg * inv_s, db * inv_s, da * inv_s)
        }
        BlendMode::Xor => {
            let inv_s = 1.0 - sa;
            let inv_d = 1.0 - da;
            (
                sr * inv_d + dr * inv_s,
                sg * inv_d + dg * inv_s,
                sb * inv_d + db * inv_s,
                sa * inv_d + da * inv_s,
            )
        }
        _ => {
            if sa <= 1e-6 {
                return dst;
            }
            let sc = [
                (sr / sa).clamp(0.0, 1.0),
                (sg / sa).clamp(0.0, 1.0),
                (sb / sa).clamp(0.0, 1.0),
            ];
            let dc = if da > 1e-6 {
                [
                    (dr / da).clamp(0.0, 1.0),
                    (dg / da).clamp(0.0, 1.0),
                    (db / da).clamp(0.0, 1.0),
                ]
            } else {
                [0.0, 0.0, 0.0]
            };

            let bc = match mode {
                BlendMode::Multiply => [dc[0] * sc[0], dc[1] * sc[1], dc[2] * sc[2]],
                BlendMode::Screen => [
                    dc[0] + sc[0] - dc[0] * sc[0],
                    dc[1] + sc[1] - dc[1] * sc[1],
                    dc[2] + sc[2] - dc[2] * sc[2],
                ],
                BlendMode::Overlay => [
                    blend_hard_light(sc[0], dc[0]),
                    blend_hard_light(sc[1], dc[1]),
                    blend_hard_light(sc[2], dc[2]),
                ],
                BlendMode::Darken => [dc[0].min(sc[0]), dc[1].min(sc[1]), dc[2].min(sc[2])],
                BlendMode::Lighten => [dc[0].max(sc[0]), dc[1].max(sc[1]), dc[2].max(sc[2])],
                BlendMode::ColorDodge => [
                    blend_color_dodge(dc[0], sc[0]),
                    blend_color_dodge(dc[1], sc[1]),
                    blend_color_dodge(dc[2], sc[2]),
                ],
                BlendMode::ColorBurn => [
                    blend_color_burn(dc[0], sc[0]),
                    blend_color_burn(dc[1], sc[1]),
                    blend_color_burn(dc[2], sc[2]),
                ],
                BlendMode::HardLight => [
                    blend_hard_light(dc[0], sc[0]),
                    blend_hard_light(dc[1], sc[1]),
                    blend_hard_light(dc[2], sc[2]),
                ],
                BlendMode::SoftLight => [
                    blend_soft_light(dc[0], sc[0]),
                    blend_soft_light(dc[1], sc[1]),
                    blend_soft_light(dc[2], sc[2]),
                ],
                BlendMode::Difference => [
                    (dc[0] - sc[0]).abs(),
                    (dc[1] - sc[1]).abs(),
                    (dc[2] - sc[2]).abs(),
                ],
                BlendMode::Exclusion => [
                    dc[0] + sc[0] - 2.0 * dc[0] * sc[0],
                    dc[1] + sc[1] - 2.0 * dc[1] * sc[1],
                    dc[2] + sc[2] - 2.0 * dc[2] * sc[2],
                ],
                BlendMode::Hue => set_lum(set_sat(sc, sat(dc)), lum(dc)),
                BlendMode::Saturation => set_lum(set_sat(dc, sat(sc)), lum(dc)),
                BlendMode::Color => set_lum(sc, lum(dc)),
                BlendMode::Luminosity => set_lum(dc, lum(sc)),
                _ => sc,
            };

            // W3C premultiplied alpha compositing equation:
            // C_out = (1 - sa)*C_d + (1 - da)*C_s + sa*da*B(c_d, c_s)
            let inv_s = 1.0 - sa;
            let inv_d = 1.0 - da;
            let sda = sa * da;
            (
                inv_s * dr + inv_d * sr + sda * bc[0],
                inv_s * dg + inv_d * sg + sda * bc[1],
                inv_s * db + inv_d * sb + sda * bc[2],
                sa + da * inv_s,
            )
        }
    };

    [
        (or.clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
        (og.clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
        (ob.clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
        (oa.clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
    ]
}

/// Multi-core SIMD composite of `src` onto `dst` at `(offset_x, offset_y)` with opacity,
/// blend mode, and optional clipping `AlphaMask`.
pub fn composite_canvas(
    dst: &mut Canvas,
    src: &Canvas,
    offset_x: i32,
    offset_y: i32,
    opacity: f32,
    mode: BlendMode,
    clip: Option<&AlphaMask>,
) {
    let op = opacity.clamp(0.0, 1.0);
    if op <= 1e-5 && matches!(mode, BlendMode::Normal | BlendMode::PlusLighter) {
        return;
    }
    let dw = dst.width as i32;
    let dh = dst.height as i32;
    let sw = src.width as i32;
    let sh = src.height as i32;

    let x0 = offset_x.max(0);
    let y0 = offset_y.max(0);
    let x1 = (offset_x + sw).min(dw);
    let y1 = (offset_y + sh).min(dh);
    if x1 <= x0 || y1 <= y0 {
        return;
    }

    let op8 = (op * 255.0 + 0.5) as u8;
    let dst_w = dst.width as usize;
    let src_w = src.width as usize;
    let rows = (y1 - y0) as usize;
    let cols = (x1 - x0) as usize;
    let fast_row_mode = if clip.is_none() {
        match mode {
            BlendMode::Normal | BlendMode::Screen | BlendMode::PlusLighter => Some(mode),
            _ => None,
        }
    } else {
        None
    };

    let threads = num_threads();
    if threads <= 1 || rows < 48 {
        composite_band(
            &mut dst.data,
            dst_w,
            &src.data,
            src_w,
            x0,
            y0,
            y1,
            cols,
            offset_x,
            offset_y,
            op,
            op8,
            mode,
            fast_row_mode,
            clip,
        );
        return;
    }

    let dst_start_row = y0 as usize;
    let slice_start = dst_start_row * dst_w * 4;
    let slice_end = (y1 as usize) * dst_w * 4;
    let dst_slice = &mut dst.data[slice_start..slice_end];
    let rows_per_chunk = rows.div_ceil(threads);
    let chunk_bytes = rows_per_chunk * dst_w * 4;

    std::thread::scope(|s| {
        for (chunk_idx, band) in dst_slice.chunks_mut(chunk_bytes).enumerate() {
            let local_y0 = y0 + (chunk_idx * rows_per_chunk) as i32;
            let local_rows = (band.len() / (dst_w * 4)) as i32;
            let local_y1 = local_y0 + local_rows;
            let src_data = &src.data;
            s.spawn(move || {
                for gy in local_y0..local_y1 {
                    let sy = (gy - offset_y) as usize;
                    let sx0 = (x0 - offset_x) as usize;
                    let d_row_off = ((gy - local_y0) as usize) * dst_w * 4 + (x0 as usize) * 4;
                    let s_row_off = sy * src_w * 4 + sx0 * 4;
                    let byte_len = cols * 4;
                    let d_span = &mut band[d_row_off..d_row_off + byte_len];
                    let s_span = &src_data[s_row_off..s_row_off + byte_len];
                    match fast_row_mode {
                        Some(BlendMode::Normal) => composite_row_source_over(d_span, s_span, op8),
                        Some(BlendMode::Screen) => composite_row_screen(d_span, s_span, op8),
                        Some(BlendMode::PlusLighter) => {
                            composite_row_plus_lighter(d_span, s_span, op8)
                        }
                        _ => composite_row_general(d_span, s_span, x0, gy, op, mode, clip),
                    }
                }
            });
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn composite_band(
    dst_data: &mut [u8],
    dst_w: usize,
    src_data: &[u8],
    src_w: usize,
    x0: i32,
    y0: i32,
    y1: i32,
    cols: usize,
    offset_x: i32,
    offset_y: i32,
    op: f32,
    op8: u8,
    mode: BlendMode,
    fast_row_mode: Option<BlendMode>,
    clip: Option<&AlphaMask>,
) {
    let byte_len = cols * 4;
    for gy in y0..y1 {
        let sy = (gy - offset_y) as usize;
        let sx0 = (x0 - offset_x) as usize;
        let d_off = (gy as usize) * dst_w * 4 + (x0 as usize) * 4;
        let s_off = sy * src_w * 4 + sx0 * 4;
        let d_span = &mut dst_data[d_off..d_off + byte_len];
        let s_span = &src_data[s_off..s_off + byte_len];
        match fast_row_mode {
            Some(BlendMode::Normal) => composite_row_source_over(d_span, s_span, op8),
            Some(BlendMode::Screen) => composite_row_screen(d_span, s_span, op8),
            Some(BlendMode::PlusLighter) => composite_row_plus_lighter(d_span, s_span, op8),
            _ => composite_row_general(d_span, s_span, x0, gy, op, mode, clip),
        }
    }
}

fn composite_row_general(
    d_span: &mut [u8],
    s_span: &[u8],
    x0: i32,
    gy: i32,
    op: f32,
    mode: BlendMode,
    clip: Option<&AlphaMask>,
) {
    for (i, (dp, sp)) in d_span
        .chunks_exact_mut(4)
        .zip(s_span.chunks_exact(4))
        .enumerate()
    {
        let cov = match clip {
            Some(m) => {
                let c = m.sample(x0 + i as i32, gy);
                if c == 0 {
                    continue;
                }
                c as f32 / 255.0
            }
            None => 1.0,
        };
        let eff_op = op * cov;
        let res = blend_pixel(
            [dp[0], dp[1], dp[2], dp[3]],
            [sp[0], sp[1], sp[2], sp[3]],
            eff_op,
            mode,
        );
        dp.copy_from_slice(&res);
    }
}

/// Applies an external `AlphaMask` (clipping mask) or a canvas's alpha/luminance channel as a mask.
pub fn apply_alpha_mask(canvas: &mut Canvas, mask: &AlphaMask) {
    let w = canvas.width as i32;
    let h = canvas.height as i32;
    for y in 0..h {
        let row_off = (y as usize) * (w as usize) * 4;
        for x in 0..w {
            let m = mask.sample(x, y);
            if m == 255 {
                continue;
            }
            let off = row_off + (x as usize) * 4;
            if m == 0 {
                canvas.data[off..off + 4].copy_from_slice(&[0, 0, 0, 0]);
            } else {
                let m32 = m as u32;
                canvas.data[off] = ((canvas.data[off] as u32 * m32 + 127) / 255) as u8;
                canvas.data[off + 1] = ((canvas.data[off + 1] as u32 * m32 + 127) / 255) as u8;
                canvas.data[off + 2] = ((canvas.data[off + 2] as u32 * m32 + 127) / 255) as u8;
                canvas.data[off + 3] = ((canvas.data[off + 3] as u32 * m32 + 127) / 255) as u8;
            }
        }
    }
}

/// Applies another `Canvas` as a mask (`luminance = true` uses perceptual Rec.709 luma, otherwise alpha).
pub fn apply_canvas_mask(canvas: &mut Canvas, mask: &Canvas, luminance: bool, invert: bool) {
    let w = canvas.width.min(mask.width) as usize;
    let h = canvas.height.min(mask.height) as usize;
    let cw = canvas.width as usize;
    let mw = mask.width as usize;
    for y in 0..h {
        for x in 0..w {
            let mo = (y * mw + x) * 4;
            let mut m = if luminance {
                let a = mask.data[mo + 3];
                if a == 0 {
                    0u8
                } else {
                    let l = 0.2126 * mask.data[mo] as f32
                        + 0.7152 * mask.data[mo + 1] as f32
                        + 0.0722 * mask.data[mo + 2] as f32;
                    l.clamp(0.0, 255.0) as u8
                }
            } else {
                mask.data[mo + 3]
            };
            if invert {
                m = 255 - m;
            }
            let co = (y * cw + x) * 4;
            if m == 0 {
                canvas.data[co..co + 4].copy_from_slice(&[0, 0, 0, 0]);
            } else if m < 255 {
                let m32 = m as u32;
                canvas.data[co] = ((canvas.data[co] as u32 * m32 + 127) / 255) as u8;
                canvas.data[co + 1] = ((canvas.data[co + 1] as u32 * m32 + 127) / 255) as u8;
                canvas.data[co + 2] = ((canvas.data[co + 2] as u32 * m32 + 127) / 255) as u8;
                canvas.data[co + 3] = ((canvas.data[co + 3] as u32 * m32 + 127) / 255) as u8;
            }
        }
    }
}

#[inline]
fn blend_color_dodge(b: f32, s: f32) -> f32 {
    if b <= 1e-6 {
        0.0
    } else if s >= 1.0 - 1e-6 {
        1.0
    } else {
        (b / (1.0 - s)).min(1.0)
    }
}

#[inline]
fn blend_color_burn(b: f32, s: f32) -> f32 {
    if b >= 1.0 - 1e-6 {
        1.0
    } else if s <= 1e-6 {
        0.0
    } else {
        1.0 - ((1.0 - b) / s).min(1.0)
    }
}

#[inline]
fn blend_hard_light(b: f32, s: f32) -> f32 {
    if s <= 0.5 {
        b * (2.0 * s)
    } else {
        let s2 = 2.0 * s - 1.0;
        b + s2 - b * s2
    }
}

#[inline]
fn blend_soft_light(b: f32, s: f32) -> f32 {
    if s <= 0.5 {
        b - (1.0 - 2.0 * s) * b * (1.0 - b)
    } else {
        let d = if b <= 0.25 {
            ((16.0 * b - 12.0) * b + 4.0) * b
        } else {
            b.sqrt()
        };
        b + (2.0 * s - 1.0) * (d - b)
    }
}

#[inline]
fn lum(c: [f32; 3]) -> f32 {
    0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]
}

#[inline]
fn sat(c: [f32; 3]) -> f32 {
    c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2])
}

#[inline]
fn clip_color(mut c: [f32; 3]) -> [f32; 3] {
    let l = lum(c);
    let n = c[0].min(c[1]).min(c[2]);
    let x = c[0].max(c[1]).max(c[2]);
    if n < 0.0 {
        let den = (l - n).max(1e-6);
        for v in &mut c {
            *v = l + ((*v - l) * l) / den;
        }
    }
    if x > 1.0 {
        let den = (x - l).max(1e-6);
        for v in &mut c {
            *v = l + ((*v - l) * (1.0 - l)) / den;
        }
    }
    [c[0].clamp(0.0, 1.0), c[1].clamp(0.0, 1.0), c[2].clamp(0.0, 1.0)]
}

#[inline]
fn set_lum(c: [f32; 3], l: f32) -> [f32; 3] {
    let d = l - lum(c);
    clip_color([c[0] + d, c[1] + d, c[2] + d])
}

#[inline]
fn set_sat(c: [f32; 3], s: f32) -> [f32; 3] {
    let mut idx = [0usize, 1, 2];
    if c[idx[0]] > c[idx[1]] {
        idx.swap(0, 1);
    }
    if c[idx[1]] > c[idx[2]] {
        idx.swap(1, 2);
    }
    if c[idx[0]] > c[idx[1]] {
        idx.swap(0, 1);
    }
    let mut out = [0.0f32; 3];
    let min_v = c[idx[0]];
    let mid_v = c[idx[1]];
    let max_v = c[idx[2]];
    if max_v > min_v {
        out[idx[1]] = ((mid_v - min_v) * s) / (max_v - min_v);
        out[idx[2]] = s;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::Color;

    #[test]
    fn test_blend_modes_math() {
        let a = Color::from_rgb8(200, 100, 50).to_premul_rgba8().to_bytes();
        let b = Color::from_rgb8(128, 255, 128).to_premul_rgba8().to_bytes();

        let mul = blend_pixel(a, b, 1.0, BlendMode::Multiply);
        assert!((mul[0] as i32 - 100).abs() <= 2);
        assert!((mul[1] as i32 - 100).abs() <= 2);

        let scr = blend_pixel(a, b, 1.0, BlendMode::Screen);
        assert!(scr[0] > 200 && scr[1] == 255);

        let diff = blend_pixel(a, a, 1.0, BlendMode::Difference);
        assert_eq!(diff, [0, 0, 0, 255]);

        let add = blend_pixel(a, b, 1.0, BlendMode::PlusLighter);
        assert_eq!(add[0], 255);
        assert_eq!(add[1], 255);
    }

    #[test]
    fn test_multicore_canvas_composite() {
        let mut dst = Canvas::filled(128, 128, Color::from_rgb8(40, 40, 40));
        let src = Canvas::filled(64, 64, Color::from_rgba8(255, 0, 128, 128));
        composite_canvas(&mut dst, &src, 32, 32, 1.0, BlendMode::Screen, None);
        assert!(dst.get_pixel(64, 64).r > 120);
        assert_eq!(dst.get_pixel(5, 5).r, 40);
    }
}
