use crate::canvas::{num_threads, Canvas};
use crate::color::Color;
use crate::vector::AlphaMask;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeMode {
    Clamp,
    Zero,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ShadowSpec {
    pub offset_x: f32,
    pub offset_y: f32,
    pub blur: f32,
    pub spread: f32,
    pub color: Color,
    pub inset: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BackdropBlurSpec {
    pub radius: f32,
    /// Apple/Figma vibrancy multiplier (default 1.0, frosted glass often uses 1.35..1.6).
    pub saturate: f32,
    /// Brightness multiplier (default 1.0).
    pub brightness: f32,
    /// Subtle frosted glass micro-grain (0.0..0.15).
    pub frost_noise: f32,
}

impl Default for BackdropBlurSpec {
    fn default() -> Self {
        Self {
            radius: 20.0,
            saturate: 1.35,
            brightness: 1.0,
            frost_noise: 0.0,
        }
    }
}

/// Computes 3 box widths whose iterated convolution approximates a Gaussian with std dev `sigma`
/// within <1% RMS error (Peter Kovesi optimal box-blur decomposition).
fn boxes_for_gauss(sigma: f32, n: usize) -> Vec<usize> {
    let w_ideal = ((12.0 * sigma * sigma / n as f32) + 1.0).sqrt();
    let mut wl = w_ideal.floor() as usize;
    if wl % 2 == 0 {
        wl = wl.saturating_sub(1);
    }
    wl = wl.max(1);
    let wu = wl + 2;
    let m_ideal = (12.0 * sigma * sigma
        - (n * wl * wl) as f32
        - (4 * n * wl) as f32
        - (3 * n) as f32)
        / (-4.0 * wl as f32 - 4.0);
    let m = m_ideal.round().clamp(0.0, n as f32) as usize;
    (0..n).map(|i| if i < m { wl } else { wu }).collect()
}

/// Multi-core O(1)-per-pixel Gaussian blur on a premultiplied RGBA8 `Canvas`.
pub fn gaussian_blur_canvas(canvas: &mut Canvas, sigma: f32, edge: EdgeMode) {
    if sigma <= 0.15 || canvas.width == 0 || canvas.height == 0 {
        return;
    }
    if crate::gpu::try_gaussian_blur(canvas, sigma, edge) {
        return;
    }
    let w = canvas.width as usize;
    let h = canvas.height as usize;

    // For tiny sigmas use exact 1D separable Gaussian kernel for ultra-crisp sub-pixel falloff
    if sigma <= 2.5 {
        let radius = (sigma * 3.0).ceil() as usize;
        let kernel = build_gaussian_kernel(sigma, radius);
        let mut tmp = vec![0u8; w * h * 4];
        convolve_h_rgba(&canvas.data, &mut tmp, w, h, &kernel, radius, edge);
        convolve_v_rgba(&tmp, &mut canvas.data, w, h, &kernel, radius, edge);
        return;
    }

    let boxes = boxes_for_gauss(sigma, 3);
    let mut tmp = vec![0u8; w * h * 4];
    for bw in boxes {
        let r = (bw - 1) / 2;
        if r == 0 {
            continue;
        }
        box_blur_h_rgba(&canvas.data, &mut tmp, w, h, r, edge);
        box_blur_v_rgba(&tmp, &mut canvas.data, w, h, r, edge);
    }
}

/// Multi-core O(1)-per-pixel Gaussian blur on a single-channel 8-bit alpha buffer.
pub fn gaussian_blur_alpha(data: &mut [u8], w: usize, h: usize, sigma: f32, edge: EdgeMode) {
    if sigma <= 0.15 || w == 0 || h == 0 {
        return;
    }
    if sigma <= 2.5 {
        let radius = (sigma * 3.0).ceil() as usize;
        let kernel = build_gaussian_kernel(sigma, radius);
        let mut tmp = vec![0u8; w * h];
        convolve_h_alpha(data, &mut tmp, w, h, &kernel, radius, edge);
        convolve_v_alpha(&tmp, data, w, h, &kernel, radius, edge);
        return;
    }

    let boxes = boxes_for_gauss(sigma, 3);
    let mut tmp = vec![0u8; w * h];
    for bw in boxes {
        let r = (bw - 1) / 2;
        if r == 0 {
            continue;
        }
        box_blur_h_alpha(data, &mut tmp, w, h, r, edge);
        box_blur_v_alpha(&tmp, data, w, h, r, edge);
    }
}

/// Applies true **Backdrop Blur (Frosted Glass)** to `dst` strictly inside `mask`.
/// Samples the already-rendered pixels beneath the region with padded edge clamping so
/// frosted glass edges never develop dark halos, optionally boosts saturation & brightness,
/// and composites back through the anti-aliased shape mask.
pub fn apply_backdrop_blur(dst: &mut Canvas, mask: &AlphaMask, spec: &BackdropBlurSpec) {
    if mask.width == 0 || mask.height == 0 || spec.radius <= 0.1 {
        return;
    }
    let sigma = spec.radius * 0.5; // CSS blur(R px) corresponds to sigma ≈ R/2 (or Figma layer blur = R/2)
    let pad = (sigma * 3.0).ceil() as i32;

    let sx0 = (mask.x - pad).max(0);
    let sy0 = (mask.y - pad).max(0);
    let sx1 = (mask.x + mask.width as i32 + pad).min(dst.width as i32);
    let sy1 = (mask.y + mask.height as i32 + pad).min(dst.height as i32);
    if sx1 <= sx0 || sy1 <= sy0 {
        return;
    }

    let cw = (sx1 - sx0) as u32;
    let ch = (sy1 - sy0) as u32;
    let mut patch = dst.crop(sx0, sy0, cw, ch);

    gaussian_blur_canvas(&mut patch, sigma, EdgeMode::Clamp);

    // Vibrancy boost (saturation + brightness + optional subtle frosted micro-grain)
    let do_sat = (spec.saturate - 1.0).abs() > 1e-3;
    let do_bri = (spec.brightness - 1.0).abs() > 1e-3;
    let do_noise = spec.frost_noise > 1e-4;
    if do_sat || do_bri || do_noise {
        let pw = patch.width as usize;
        for y in 0..patch.height as usize {
            for x in 0..pw {
                let off = (y * pw + x) * 4;
                let a = patch.data[off + 3];
                if a == 0 {
                    continue;
                }
                let af = a as f32 / 255.0;
                let inv_a = 1.0 / af;
                let mut r = (patch.data[off] as f32 / 255.0) * inv_a;
                let mut g = (patch.data[off + 1] as f32 / 255.0) * inv_a;
                let mut b = (patch.data[off + 2] as f32 / 255.0) * inv_a;

                if do_sat {
                    let l = 0.2126 * r + 0.7152 * g + 0.0722 * b;
                    r = l + (r - l) * spec.saturate;
                    g = l + (g - l) * spec.saturate;
                    b = l + (b - l) * spec.saturate;
                }
                if do_bri {
                    r *= spec.brightness;
                    g *= spec.brightness;
                    b *= spec.brightness;
                }
                if do_noise {
                    let gx = sx0 + x as i32;
                    let gy = sy0 + y as i32;
                    let n = hash_noise_signed(gx, gy) * spec.frost_noise;
                    r += n;
                    g += n;
                    b += n;
                }
                patch.data[off] = (r.clamp(0.0, 1.0) * af * 255.0 + 0.5) as u8;
                patch.data[off + 1] = (g.clamp(0.0, 1.0) * af * 255.0 + 0.5) as u8;
                patch.data[off + 2] = (b.clamp(0.0, 1.0) * af * 255.0 + 0.5) as u8;
            }
        }
    }

    // Write blurred patch back into dst using mask coverage as linear blend factor
    // (replaces underlying backdrop cleanly rather than double-blending!).
    let dw = dst.width as usize;
    let pw = patch.width as usize;
    for ly in 0..mask.height {
        let gy = mask.y + ly as i32;
        if gy < sy0 || gy >= sy1 {
            continue;
        }
        let py = (gy - sy0) as usize;
        let m_row = (ly as usize) * (mask.width as usize);
        for lx in 0..mask.width {
            let cov = mask.data[m_row + lx as usize];
            if cov == 0 {
                continue;
            }
            let gx = mask.x + lx as i32;
            if gx < sx0 || gx >= sx1 {
                continue;
            }
            let px = (gx - sx0) as usize;
            let p_off = (py * pw + px) * 4;
            let d_off = (gy as usize * dw + gx as usize) * 4;
            if cov == 255 {
                dst.data[d_off..d_off + 4].copy_from_slice(&patch.data[p_off..p_off + 4]);
            } else {
                let c = cov as u32;
                let inv = 255 - c;
                for ch in 0..4 {
                    dst.data[d_off + ch] = ((patch.data[p_off + ch] as u32 * c
                        + dst.data[d_off + ch] as u32 * inv
                        + 127)
                        / 255) as u8;
                }
            }
        }
    }
}

/// Renders an outer drop shadow from a shape's `AlphaMask` directly onto `dst`.
pub fn render_drop_shadow(dst: &mut Canvas, mask: &AlphaMask, shadow: &ShadowSpec) {
    if mask.width == 0 || mask.height == 0 || shadow.color.a <= 1e-4 {
        return;
    }
    let sigma = (shadow.blur * 0.5).max(0.0);
    let spread_px = shadow.spread.round() as i32;
    let pad = (sigma * 3.0).ceil() as i32 + spread_px.abs() + 2;

    let bw = (mask.width as i32 + pad * 2) as usize;
    let bh = (mask.height as i32 + pad * 2) as usize;
    let mut alpha = vec![0u8; bw * bh];

    // Copy source mask centered in padded buffer
    for y in 0..mask.height as usize {
        let dst_row = (y + pad as usize) * bw + pad as usize;
        let src_row = y * mask.width as usize;
        alpha[dst_row..dst_row + mask.width as usize]
            .copy_from_slice(&mask.data[src_row..src_row + mask.width as usize]);
    }

    if spread_px != 0 {
        morph_alpha(&mut alpha, bw, bh, spread_px);
    }
    if sigma > 0.1 {
        gaussian_blur_alpha(&mut alpha, bw, bh, sigma, EdgeMode::Zero);
    }

    let ox = mask.x - pad + shadow.offset_x.round() as i32;
    let oy = mask.y - pad + shadow.offset_y.round() as i32;
    let col = shadow.color.to_premul_rgba8();

    for y in 0..bh {
        let gy = oy + y as i32;
        if gy < 0 || gy >= dst.height as i32 {
            continue;
        }
        let row_off = y * bw;
        for x in 0..bw {
            let a = alpha[row_off + x];
            if a == 0 {
                continue;
            }
            let gx = ox + x as i32;
            if gx < 0 || gx >= dst.width as i32 {
                continue;
            }
            dst.blend_pixel_over(gx as u32, gy as u32, col, a);
        }
    }
}

/// Renders an inset / inner shadow clipped strictly inside `mask` onto `dst`.
pub fn render_inner_shadow(dst: &mut Canvas, mask: &AlphaMask, shadow: &ShadowSpec) {
    if mask.width == 0 || mask.height == 0 || shadow.color.a <= 1e-4 {
        return;
    }
    let sigma = (shadow.blur * 0.5).max(0.0);
    let spread_px = shadow.spread.round() as i32;
    let pad = (sigma * 3.0).ceil() as i32
        + spread_px.abs()
        + shadow.offset_x.abs().ceil() as i32
        + shadow.offset_y.abs().ceil() as i32
        + 2;

    let bw = (mask.width as i32 + pad * 2) as usize;
    let bh = (mask.height as i32 + pad * 2) as usize;
    // Start with inverted alpha: 255 outside the shape, (255 - mask) inside!
    let mut inv_alpha = vec![255u8; bw * bh];
    for y in 0..mask.height as usize {
        let dst_row = (y + pad as usize) * bw + pad as usize;
        let src_row = y * mask.width as usize;
        for x in 0..mask.width as usize {
            inv_alpha[dst_row + x] = 255 - mask.data[src_row + x];
        }
    }

    if spread_px != 0 {
        morph_alpha(&mut inv_alpha, bw, bh, spread_px);
    }
    if sigma > 0.1 {
        gaussian_blur_alpha(&mut inv_alpha, bw, bh, sigma, EdgeMode::Clamp);
    }

    let ox = shadow.offset_x.round() as i32;
    let oy = shadow.offset_y.round() as i32;
    let col = shadow.color.to_premul_rgba8();

    for ly in 0..mask.height as usize {
        let gy = mask.y + ly as i32;
        if gy < 0 || gy >= dst.height as i32 {
            continue;
        }
        let m_row = ly * mask.width as usize;
        let sy = (ly as i32 + pad - oy).clamp(0, bh as i32 - 1) as usize;
        for lx in 0..mask.width as usize {
            let mcov = mask.data[m_row + lx];
            if mcov == 0 {
                continue;
            }
            let gx = mask.x + lx as i32;
            if gx < 0 || gx >= dst.width as i32 {
                continue;
            }
            let sx = (lx as i32 + pad - ox).clamp(0, bw as i32 - 1) as usize;
            let s_val = inv_alpha[sy * bw + sx];
            if s_val == 0 {
                continue;
            }
            let eff = ((mcov as u32 * s_val as u32 + 127) / 255) as u8;
            dst.blend_pixel_over(gx as u32, gy as u32, col, eff);
        }
    }
}

/// Separable morphological dilation (`radius > 0`) or erosion (`radius < 0`) for shadow spread.
fn morph_alpha(data: &mut [u8], w: usize, h: usize, radius: i32) {
    let r = radius.unsigned_abs() as usize;
    if r == 0 {
        return;
    }
    let dilate = radius > 0;
    let mut tmp = vec![0u8; w * h];
    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            let x0 = x.saturating_sub(r);
            let x1 = (x + r).min(w - 1);
            let mut acc = if dilate { 0u8 } else { 255u8 };
            for sx in x0..=x1 {
                let v = data[row + sx];
                acc = if dilate { acc.max(v) } else { acc.min(v) };
            }
            tmp[row + x] = acc;
        }
    }
    for y in 0..h {
        let y0 = y.saturating_sub(r);
        let y1 = (y + r).min(h - 1);
        for x in 0..w {
            let mut acc = if dilate { 0u8 } else { 255u8 };
            for sy in y0..=y1 {
                let v = tmp[sy * w + x];
                acc = if dilate { acc.max(v) } else { acc.min(v) };
            }
            data[y * w + x] = acc;
        }
    }
}

fn build_gaussian_kernel(sigma: f32, radius: usize) -> Vec<f32> {
    let mut k = Vec::with_capacity(radius * 2 + 1);
    let denom = 2.0 * sigma * sigma;
    let mut sum = 0.0f32;
    for i in -(radius as isize)..=(radius as isize) {
        let v = (-((i * i) as f32) / denom).exp();
        k.push(v);
        sum += v;
    }
    let inv = 1.0 / sum.max(1e-6);
    for v in &mut k {
        *v *= inv;
    }
    k
}

fn convolve_h_rgba(
    src: &[u8],
    dst: &mut [u8],
    w: usize,
    h: usize,
    k: &[f32],
    r: usize,
    edge: EdgeMode,
) {
    let row_bytes = w * 4;
    let threads = num_threads();
    let rows_per_chunk = h.div_ceil(threads).max(16);
    std::thread::scope(|s| {
        for (chunk_idx, band) in dst.chunks_mut(rows_per_chunk * row_bytes).enumerate() {
            let y0 = chunk_idx * rows_per_chunk;
            let band_rows = band.len() / row_bytes;
            s.spawn(move || {
                for dy in 0..band_rows {
                    let src_row = (y0 + dy) * row_bytes;
                    let dst_row = dy * row_bytes;
                    for x in 0..w {
                        let mut acc = [0.0f32; 4];
                        for (ki, &kw) in k.iter().enumerate() {
                            let sx_i = x as isize + ki as isize - r as isize;
                            let sample = if sx_i < 0 || sx_i >= w as isize {
                                match edge {
                                    EdgeMode::Zero => None,
                                    EdgeMode::Clamp => Some(sx_i.clamp(0, w as isize - 1) as usize),
                                }
                            } else {
                                Some(sx_i as usize)
                            };
                            if let Some(sx) = sample {
                                let off = src_row + sx * 4;
                                acc[0] += src[off] as f32 * kw;
                                acc[1] += src[off + 1] as f32 * kw;
                                acc[2] += src[off + 2] as f32 * kw;
                                acc[3] += src[off + 3] as f32 * kw;
                            }
                        }
                        let off = dst_row + x * 4;
                        band[off] = (acc[0] + 0.5).clamp(0.0, 255.0) as u8;
                        band[off + 1] = (acc[1] + 0.5).clamp(0.0, 255.0) as u8;
                        band[off + 2] = (acc[2] + 0.5).clamp(0.0, 255.0) as u8;
                        band[off + 3] = (acc[3] + 0.5).clamp(0.0, 255.0) as u8;
                    }
                }
            });
        }
    });
}

fn convolve_v_rgba(
    src: &[u8],
    dst: &mut [u8],
    w: usize,
    h: usize,
    k: &[f32],
    r: usize,
    edge: EdgeMode,
) {
    let row_bytes = w * 4;
    let threads = num_threads();
    let rows_per_chunk = h.div_ceil(threads).max(16);
    std::thread::scope(|s| {
        for (chunk_idx, band) in dst.chunks_mut(rows_per_chunk * row_bytes).enumerate() {
            let y0 = chunk_idx * rows_per_chunk;
            let band_rows = band.len() / row_bytes;
            s.spawn(move || {
                for dy in 0..band_rows {
                    let y = y0 + dy;
                    let dst_row = dy * row_bytes;
                    for x in 0..w {
                        let mut acc = [0.0f32; 4];
                        for (ki, &kw) in k.iter().enumerate() {
                            let sy_i = y as isize + ki as isize - r as isize;
                            let sample = if sy_i < 0 || sy_i >= h as isize {
                                match edge {
                                    EdgeMode::Zero => None,
                                    EdgeMode::Clamp => Some(sy_i.clamp(0, h as isize - 1) as usize),
                                }
                            } else {
                                Some(sy_i as usize)
                            };
                            if let Some(sy) = sample {
                                let off = sy * row_bytes + x * 4;
                                acc[0] += src[off] as f32 * kw;
                                acc[1] += src[off + 1] as f32 * kw;
                                acc[2] += src[off + 2] as f32 * kw;
                                acc[3] += src[off + 3] as f32 * kw;
                            }
                        }
                        let off = dst_row + x * 4;
                        band[off] = (acc[0] + 0.5).clamp(0.0, 255.0) as u8;
                        band[off + 1] = (acc[1] + 0.5).clamp(0.0, 255.0) as u8;
                        band[off + 2] = (acc[2] + 0.5).clamp(0.0, 255.0) as u8;
                        band[off + 3] = (acc[3] + 0.5).clamp(0.0, 255.0) as u8;
                    }
                }
            });
        }
    });
}

fn convolve_h_alpha(
    src: &[u8],
    dst: &mut [u8],
    w: usize,
    h: usize,
    k: &[f32],
    r: usize,
    edge: EdgeMode,
) {
    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            let mut acc = 0.0f32;
            for (ki, &kw) in k.iter().enumerate() {
                let sx_i = x as isize + ki as isize - r as isize;
                let sample = if sx_i < 0 || sx_i >= w as isize {
                    match edge {
                        EdgeMode::Zero => None,
                        EdgeMode::Clamp => Some(sx_i.clamp(0, w as isize - 1) as usize),
                    }
                } else {
                    Some(sx_i as usize)
                };
                if let Some(sx) = sample {
                    acc += src[row + sx] as f32 * kw;
                }
            }
            dst[row + x] = (acc + 0.5).clamp(0.0, 255.0) as u8;
        }
    }
}

fn convolve_v_alpha(
    src: &[u8],
    dst: &mut [u8],
    w: usize,
    h: usize,
    k: &[f32],
    r: usize,
    edge: EdgeMode,
) {
    for y in 0..h {
        for x in 0..w {
            let mut acc = 0.0f32;
            for (ki, &kw) in k.iter().enumerate() {
                let sy_i = y as isize + ki as isize - r as isize;
                let sample = if sy_i < 0 || sy_i >= h as isize {
                    match edge {
                        EdgeMode::Zero => None,
                        EdgeMode::Clamp => Some(sy_i.clamp(0, h as isize - 1) as usize),
                    }
                } else {
                    Some(sy_i as usize)
                };
                if let Some(sy) = sample {
                    acc += src[sy * w + x] as f32 * kw;
                }
            }
            dst[y * w + x] = (acc + 0.5).clamp(0.0, 255.0) as u8;
        }
    }
}

/// O(1)-per-pixel horizontal sliding-window box blur across all cores.
fn box_blur_h_rgba(src: &[u8], dst: &mut [u8], w: usize, h: usize, r: usize, edge: EdgeMode) {
    let row_bytes = w * 4;
    let inv = 1.0 / (2 * r + 1) as f32;
    let threads = num_threads();
    let rows_per_chunk = h.div_ceil(threads).max(16);

    std::thread::scope(|s| {
        for (chunk_idx, band) in dst.chunks_mut(rows_per_chunk * row_bytes).enumerate() {
            let y0 = chunk_idx * rows_per_chunk;
            let band_rows = band.len() / row_bytes;
            s.spawn(move || {
                for dy in 0..band_rows {
                    let srow = &src[(y0 + dy) * row_bytes..(y0 + dy + 1) * row_bytes];
                    let drow = &mut band[dy * row_bytes..(dy + 1) * row_bytes];
                    let first = match edge {
                        EdgeMode::Clamp => [srow[0] as u32, srow[1] as u32, srow[2] as u32, srow[3] as u32],
                        EdgeMode::Zero => [0; 4],
                    };
                    let last = match edge {
                        EdgeMode::Clamp => [
                            srow[(w - 1) * 4] as u32,
                            srow[(w - 1) * 4 + 1] as u32,
                            srow[(w - 1) * 4 + 2] as u32,
                            srow[(w - 1) * 4 + 3] as u32,
                        ],
                        EdgeMode::Zero => [0; 4],
                    };
                    let mut sum = [0u32; 4];
                    // Initial window [-r ..= r] centered at x = 0
                    for c in 0..4 {
                        sum[c] += first[c] * (r as u32);
                    }
                    for ix in 0..=r {
                        let px = if ix < w {
                            [
                                srow[ix * 4] as u32,
                                srow[ix * 4 + 1] as u32,
                                srow[ix * 4 + 2] as u32,
                                srow[ix * 4 + 3] as u32,
                            ]
                        } else {
                            last
                        };
                        for c in 0..4 {
                            sum[c] += px[c];
                        }
                    }

                    for x in 0..w {
                        let off = x * 4;
                        drow[off] = (sum[0] as f32 * inv + 0.5).min(255.0) as u8;
                        drow[off + 1] = (sum[1] as f32 * inv + 0.5).min(255.0) as u8;
                        drow[off + 2] = (sum[2] as f32 * inv + 0.5).min(255.0) as u8;
                        drow[off + 3] = (sum[3] as f32 * inv + 0.5).min(255.0) as u8;

                        let add_x = x + r + 1;
                        let add_px = if add_x < w {
                            let o = add_x * 4;
                            [srow[o] as u32, srow[o + 1] as u32, srow[o + 2] as u32, srow[o + 3] as u32]
                        } else {
                            last
                        };
                        let rem_px = if x >= r {
                            let o = (x - r) * 4;
                            [srow[o] as u32, srow[o + 1] as u32, srow[o + 2] as u32, srow[o + 3] as u32]
                        } else {
                            first
                        };
                        for c in 0..4 {
                            sum[c] = sum[c] + add_px[c] - rem_px[c];
                        }
                    }
                }
            });
        }
    });
}

/// O(1)-per-pixel vertical sliding-window box blur across column strips in parallel.
fn box_blur_v_rgba(src: &[u8], dst: &mut [u8], w: usize, h: usize, r: usize, edge: EdgeMode) {
    let row_bytes = w * 4;
    let inv = 1.0 / (2 * r + 1) as f32;
    let threads = num_threads();

    // Process row-wise by maintaining a running sum slice of width `w * 4`!
    // Wait: splitting columns into independent vertical strips gives perfect cache locality + multi-core scaling.
    if threads <= 1 || w < 64 {
        box_blur_v_rgba_strip(src, dst, w, h, 0, w, r, inv, edge, row_bytes);
        return;
    }

    // Parallelize by computing disjoint output column buffers and copying or splitting transpose-free:
    // Actually vertical pass with a full-row running sum is super cache-friendly (sequential memory reads!)
    // AND we can split into bands of columns using disjoint `Vec` strips or transpose!
    // Wait: let's benchmark the cache-friendly row-streaming version — sequential reads across rows are
    // often 4x faster than strided column access AND zero unsafe! Let's parallelize vertical blur across
    // `threads` column tiles writing into temporary narrow buffers or transpose-blur-transpose!
    // Even cleaner: transpose is tiny & cache-blocked, OR let's use row-streaming for single pass and
    // parallel column tiles into `dst` via disjoint chunks? Rust slices are row-major, so transpose-blur-transpose
    // with `box_blur_h_rgba` runs 100% cache-sequential AND 100% multi-core!
    let mut trans_src = vec![0u8; w * h * 4];
    transpose_rgba_parallel(src, &mut trans_src, w, h);
    let mut trans_dst = vec![0u8; w * h * 4];
    box_blur_h_rgba(&trans_src, &mut trans_dst, h, w, r, edge);
    transpose_rgba_parallel(&trans_dst, dst, h, w);
}

#[allow(clippy::too_many_arguments)]
fn box_blur_v_rgba_strip(
    src: &[u8],
    dst: &mut [u8],
    _w: usize,
    h: usize,
    x0: usize,
    x1: usize,
    r: usize,
    inv: f32,
    edge: EdgeMode,
    row_bytes: usize,
) {
    let span = (x1 - x0) * 4;
    let mut sums = vec![0u32; span];
    let byte_x0 = x0 * 4;

    // Seed initial window [-r..=r]
    for i in 0..span {
        let first = match edge {
            EdgeMode::Clamp => src[byte_x0 + i] as u32,
            EdgeMode::Zero => 0,
        };
        sums[i] = first * (r as u32);
    }
    let last_row_off = (h - 1) * row_bytes + byte_x0;
    for iy in 0..=r {
        let off = if iy < h {
            iy * row_bytes + byte_x0
        } else {
            last_row_off
        };
        if iy < h || edge == EdgeMode::Clamp {
            for i in 0..span {
                sums[i] += src[off + i] as u32;
            }
        }
    }

    for y in 0..h {
        let doff = y * row_bytes + byte_x0;
        for i in 0..span {
            dst[doff + i] = (sums[i] as f32 * inv + 0.5).min(255.0) as u8;
        }
        let add_y = y + r + 1;
        let has_add = add_y < h || edge == EdgeMode::Clamp;
        let add_off = if add_y < h {
            add_y * row_bytes + byte_x0
        } else {
            last_row_off
        };
        let has_rem = y >= r || edge == EdgeMode::Clamp;
        let rem_off = if y >= r {
            (y - r) * row_bytes + byte_x0
        } else {
            byte_x0
        };
        for i in 0..span {
            let a = if has_add { src[add_off + i] as u32 } else { 0 };
            let b = if has_rem { src[rem_off + i] as u32 } else { 0 };
            sums[i] = sums[i] + a - b;
        }
    }
}

/// Cache-blocked multi-core RGBA transpose `(w x h) -> (h x w)` so vertical blur runs at full L1 cache speed.
fn transpose_rgba_parallel(src: &[u8], dst: &mut [u8], w: usize, h: usize) {
    let threads = num_threads();
    let dst_row_bytes = h * 4;
    let dst_rows_per_chunk = w.div_ceil(threads).max(16);

    std::thread::scope(|s| {
        for (chunk_idx, band) in dst
            .chunks_mut(dst_rows_per_chunk * dst_row_bytes)
            .enumerate()
        {
            let x0 = chunk_idx * dst_rows_per_chunk;
            let band_w = band.len() / dst_row_bytes;
            s.spawn(move || {
                const TILE: usize = 32;
                let mut ty = 0;
                while ty < h {
                    let ty_end = (ty + TILE).min(h);
                    let mut lx = 0;
                    while lx < band_w {
                        let lx_end = (lx + TILE).min(band_w);
                        for y in ty..ty_end {
                            let s_row = y * w * 4;
                            for dx in lx..lx_end {
                                let gx = x0 + dx;
                                let si = s_row + gx * 4;
                                let di = dx * dst_row_bytes + y * 4;
                                band[di..di + 4].copy_from_slice(&src[si..si + 4]);
                            }
                        }
                        lx = lx_end;
                    }
                    ty = ty_end;
                }
            });
        }
    });
}

fn box_blur_h_alpha(src: &[u8], dst: &mut [u8], w: usize, h: usize, r: usize, edge: EdgeMode) {
    let inv = 1.0 / (2 * r + 1) as f32;
    let threads = num_threads();
    let rows_per_chunk = h.div_ceil(threads).max(16);
    std::thread::scope(|s| {
        for (chunk_idx, band) in dst.chunks_mut(rows_per_chunk * w).enumerate() {
            let y0 = chunk_idx * rows_per_chunk;
            let band_rows = band.len() / w;
            s.spawn(move || {
                for dy in 0..band_rows {
                    let srow = &src[(y0 + dy) * w..(y0 + dy + 1) * w];
                    let drow = &mut band[dy * w..(dy + 1) * w];
                    let first = if edge == EdgeMode::Clamp { srow[0] as u32 } else { 0 };
                    let last = if edge == EdgeMode::Clamp {
                        srow[w - 1] as u32
                    } else {
                        0
                    };
                    let mut sum = first * (r as u32);
                    for ix in 0..=r {
                        let v = srow.get(ix).copied().map_or(last, u32::from);
                        sum += v;
                    }
                    for x in 0..w {
                        drow[x] = (sum as f32 * inv + 0.5).min(255.0) as u8;
                        let add_x = x + r + 1;
                        let a = if add_x < w { srow[add_x] as u32 } else { last };
                        let b = if x >= r { srow[x - r] as u32 } else { first };
                        sum = sum + a - b;
                    }
                }
            });
        }
    });
}

fn box_blur_v_alpha(src: &[u8], dst: &mut [u8], w: usize, h: usize, r: usize, edge: EdgeMode) {
    let inv = 1.0 / (2 * r + 1) as f32;
    let mut sums = vec![0u32; w];
    for x in 0..w {
        let first = if edge == EdgeMode::Clamp { src[x] as u32 } else { 0 };
        sums[x] = first * (r as u32);
    }
    let last_row = (h - 1) * w;
    for iy in 0..=r {
        if iy < h {
            let off = iy * w;
            for x in 0..w {
                sums[x] += src[off + x] as u32;
            }
        } else if edge == EdgeMode::Clamp {
            for x in 0..w {
                sums[x] += src[last_row + x] as u32;
            }
        }
    }
    for y in 0..h {
        let doff = y * w;
        for x in 0..w {
            dst[doff + x] = (sums[x] as f32 * inv + 0.5).min(255.0) as u8;
        }
        let add_y = y + r + 1;
        let has_add = add_y < h || edge == EdgeMode::Clamp;
        let add_off = if add_y < h { add_y * w } else { last_row };
        let has_rem = y >= r || edge == EdgeMode::Clamp;
        let rem_off = if y >= r { (y - r) * w } else { 0 };
        for x in 0..w {
            let a = if has_add { src[add_off + x] as u32 } else { 0 };
            let b = if has_rem { src[rem_off + x] as u32 } else { 0 };
            sums[x] = sums[x] + a - b;
        }
    }
}

#[inline]
fn hash_noise_signed(x: i32, y: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(374_761_393) ^ (y as u32).wrapping_mul(668_265_263);
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    h ^= h >> 16;
    (h as f32 / u32::MAX as f32) * 2.0 - 1.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transform::Transform2D;
    use crate::vector::{FillRule, Path};

    #[test]
    fn test_gaussian_blur_and_backdrop() {
        let mut c = Canvas::filled(128, 128, Color::BLACK);
        let white = Color::WHITE.to_premul_rgba8();
        for y in 48..80 {
            for x in 48..80 {
                c.set_pixel(x, y, white);
            }
        }
        let mask = Path::rounded_rect(32.0, 32.0, 64.0, 64.0, [16.0; 4], 0.6)
            .rasterize_mask(128, 128, FillRule::NonZero, &Transform2D::IDENTITY);
        apply_backdrop_blur(&mut c, &mask, &BackdropBlurSpec::default());
        // Edge inside glass card should have smoothed glow, outside stays untouched black
        assert!(c.get_pixel(44, 64).r > 5);
        assert_eq!(c.get_pixel(4, 4).r, 0);
    }

    #[test]
    fn test_drop_and_inner_shadow() {
        let mut c = Canvas::filled(128, 128, Color::WHITE);
        let mask = Path::circle(64.0, 64.0, 24.0)
            .rasterize_mask(128, 128, FillRule::NonZero, &Transform2D::IDENTITY);
        let shadow = ShadowSpec {
            offset_x: 0.0,
            offset_y: 12.0,
            blur: 16.0,
            spread: 0.0,
            color: Color::new(0.0, 0.0, 0.0, 0.5),
            inset: false,
        };
        render_drop_shadow(&mut c, &mask, &shadow);
        // Below the circle should be darkened by shadow
        assert!(c.get_pixel(64, 92).r < 245);
        assert_eq!(c.get_pixel(5, 5).r, 255);

        let inset = ShadowSpec {
            offset_x: 0.0,
            offset_y: 4.0,
            blur: 8.0,
            spread: 0.0,
            color: Color::new(0.0, 0.0, 0.0, 0.6),
            inset: true,
        };
        render_inner_shadow(&mut c, &mask, &inset);
        assert!(c.get_pixel(64, 42).r < 240);
    }
}
