use crate::color::{Color, PremulRgba8};

/// Premultiplied RGBA8 pixel buffer (4 bytes per pixel, row-major).
#[derive(Debug, Clone)]
pub struct Canvas {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

/// High-precision premultiplied RGBAf32 buffer for banding-free blur and color grading.
#[derive(Debug, Clone)]
pub struct CanvasF32 {
    pub width: u32,
    pub height: u32,
    pub data: Vec<f32>,
}

impl Canvas {
    pub fn new(width: u32, height: u32) -> Self {
        let len = (width as usize)
            .saturating_mul(height as usize)
            .saturating_mul(4);
        Self {
            width,
            height,
            data: vec![0u8; len],
        }
    }

    pub fn filled(width: u32, height: u32, color: Color) -> Self {
        let mut c = Self::new(width, height);
        c.fill(color);
        c
    }

    pub fn from_straight_rgba8(width: u32, height: u32, straight: &[u8]) -> Self {
        let mut out = Self::new(width, height);
        let pixels = (width as usize) * (height as usize);
        for i in 0..pixels {
            let idx = i * 4;
            let r = straight[idx] as u32;
            let g = straight[idx + 1] as u32;
            let b = straight[idx + 2] as u32;
            let a = straight[idx + 3] as u32;
            out.data[idx] = ((r * a + 127) / 255) as u8;
            out.data[idx + 1] = ((g * a + 127) / 255) as u8;
            out.data[idx + 2] = ((b * a + 127) / 255) as u8;
            out.data[idx + 3] = a as u8;
        }
        out
    }

    pub fn to_straight_rgba8(&self) -> Vec<u8> {
        let pixels = (self.width as usize) * (self.height as usize);
        let mut out = vec![0u8; pixels * 4];
        for i in 0..pixels {
            let idx = i * 4;
            let a = self.data[idx + 3];
            if a == 255 {
                out[idx..idx + 4].copy_from_slice(&self.data[idx..idx + 4]);
            } else if a > 0 {
                let af = a as f32;
                let inv = 255.0 / af;
                out[idx] = ((self.data[idx] as f32 * inv).min(255.0) + 0.5) as u8;
                out[idx + 1] = ((self.data[idx + 1] as f32 * inv).min(255.0) + 0.5) as u8;
                out[idx + 2] = ((self.data[idx + 2] as f32 * inv).min(255.0) + 0.5) as u8;
                out[idx + 3] = a;
            }
        }
        out
    }

    pub fn fill(&mut self, color: Color) {
        let p = color.to_premul_rgba8().to_bytes();
        for chunk in self.data.chunks_exact_mut(4) {
            chunk.copy_from_slice(&p);
        }
    }

    #[inline]
    pub fn get_pixel(&self, x: u32, y: u32) -> PremulRgba8 {
        if x >= self.width || y >= self.height {
            return PremulRgba8::TRANSPARENT;
        }
        let idx = ((y as usize) * (self.width as usize) + (x as usize)) * 4;
        PremulRgba8 {
            r: self.data[idx],
            g: self.data[idx + 1],
            b: self.data[idx + 2],
            a: self.data[idx + 3],
        }
    }

    #[inline]
    pub fn set_pixel(&mut self, x: u32, y: u32, p: PremulRgba8) {
        if x >= self.width || y >= self.height {
            return;
        }
        let idx = ((y as usize) * (self.width as usize) + (x as usize)) * 4;
        self.data[idx] = p.r;
        self.data[idx + 1] = p.g;
        self.data[idx + 2] = p.b;
        self.data[idx + 3] = p.a;
    }

    /// Porter-Duff SourceOver premultiplied blend at `(x, y)` with extra coverage `0..=255`.
    #[inline]
    pub fn blend_pixel_over(&mut self, x: u32, y: u32, src: PremulRgba8, cov: u8) {
        if cov == 0 || src.a == 0 || x >= self.width || y >= self.height {
            return;
        }
        let idx = ((y as usize) * (self.width as usize) + (x as usize)) * 4;
        let (sr, sg, sb, sa) = if cov == 255 {
            (src.r as u32, src.g as u32, src.b as u32, src.a as u32)
        } else {
            let c = cov as u32;
            (
                (src.r as u32 * c + 127) / 255,
                (src.g as u32 * c + 127) / 255,
                (src.b as u32 * c + 127) / 255,
                (src.a as u32 * c + 127) / 255,
            )
        };
        if sa == 255 {
            self.data[idx] = sr as u8;
            self.data[idx + 1] = sg as u8;
            self.data[idx + 2] = sb as u8;
            self.data[idx + 3] = 255;
            return;
        }
        let inv_a = 255 - sa;
        self.data[idx] = (sr + (self.data[idx] as u32 * inv_a + 127) / 255).min(255) as u8;
        self.data[idx + 1] =
            (sg + (self.data[idx + 1] as u32 * inv_a + 127) / 255).min(255) as u8;
        self.data[idx + 2] =
            (sb + (self.data[idx + 2] as u32 * inv_a + 127) / 255).min(255) as u8;
        self.data[idx + 3] =
            (sa + (self.data[idx + 3] as u32 * inv_a + 127) / 255).min(255) as u8;
    }

    pub fn crop(&self, x: i32, y: i32, w: u32, h: u32) -> Canvas {
        let mut out = Canvas::new(w, h);
        for dy in 0..h {
            let sy = y + dy as i32;
            if sy < 0 || sy >= self.height as i32 {
                continue;
            }
            for dx in 0..w {
                let sx = x + dx as i32;
                if sx < 0 || sx >= self.width as i32 {
                    continue;
                }
                let si = ((sy as usize) * (self.width as usize) + (sx as usize)) * 4;
                let di = ((dy as usize) * (w as usize) + (dx as usize)) * 4;
                out.data[di..di + 4].copy_from_slice(&self.data[si..si + 4]);
            }
        }
        out
    }

    /// Bilinear premultiplied sampling in pixel coordinates.
    #[inline]
    pub fn sample_bilinear(&self, x: f32, y: f32) -> [f32; 4] {
        if self.width == 0 || self.height == 0 {
            return [0.0; 4];
        }
        let max_x = (self.width - 1) as f32;
        let max_y = (self.height - 1) as f32;
        let cx = x.clamp(0.0, max_x);
        let cy = y.clamp(0.0, max_y);
        let x0 = cx.floor() as u32;
        let y0 = cy.floor() as u32;
        let x1 = (x0 + 1).min(self.width - 1);
        let y1 = (y0 + 1).min(self.height - 1);
        let fx = cx - x0 as f32;
        let fy = cy - y0 as f32;

        let p00 = self.get_pixel(x0, y0).to_bytes();
        let p10 = self.get_pixel(x1, y0).to_bytes();
        let p01 = self.get_pixel(x0, y1).to_bytes();
        let p11 = self.get_pixel(x1, y1).to_bytes();

        let w00 = (1.0 - fx) * (1.0 - fy);
        let w10 = fx * (1.0 - fy);
        let w01 = (1.0 - fx) * fy;
        let w11 = fx * fy;

        let inv = 1.0 / 255.0;
        [
            (p00[0] as f32 * w00 + p10[0] as f32 * w10 + p01[0] as f32 * w01 + p11[0] as f32 * w11)
                * inv,
            (p00[1] as f32 * w00 + p10[1] as f32 * w10 + p01[1] as f32 * w01 + p11[1] as f32 * w11)
                * inv,
            (p00[2] as f32 * w00 + p10[2] as f32 * w10 + p01[2] as f32 * w01 + p11[2] as f32 * w11)
                * inv,
            (p00[3] as f32 * w00 + p10[3] as f32 * w10 + p01[3] as f32 * w01 + p11[3] as f32 * w11)
                * inv,
        ]
    }

    /// High-quality Catmull-Rom / Bicubic resize using separable horizontal + vertical passes.
    pub fn resize(&self, new_w: u32, new_h: u32) -> Canvas {
        if new_w == 0 || new_h == 0 || self.width == 0 || self.height == 0 {
            return Canvas::new(new_w, new_h);
        }
        if new_w == self.width && new_h == self.height {
            return self.clone();
        }
        // Horizontal pass into intermediate f32 buffer
        let mut tmp = vec![0.0f32; (new_w as usize) * (self.height as usize) * 4];
        let scale_x = self.width as f32 / new_w as f32;
        let filter_radius_x = (scale_x.max(1.0) * 2.0).ceil() as i32;
        let inv_scale_x = 1.0 / scale_x.max(1.0);

        for y in 0..self.height {
            let src_row = (y as usize) * (self.width as usize) * 4;
            let dst_row = (y as usize) * (new_w as usize) * 4;
            for dx in 0..new_w {
                let center = (dx as f32 + 0.5) * scale_x - 0.5;
                let left = (center.floor() as i32 - filter_radius_x).max(0);
                let right = (center.ceil() as i32 + filter_radius_x).min(self.width as i32 - 1);
                let mut acc = [0.0f32; 4];
                let mut wsum = 0.0f32;
                for sx in left..=right {
                    let w = mitchell_netravali((sx as f32 - center) * inv_scale_x);
                    if w != 0.0 {
                        let si = src_row + (sx as usize) * 4;
                        acc[0] += self.data[si] as f32 * w;
                        acc[1] += self.data[si + 1] as f32 * w;
                        acc[2] += self.data[si + 2] as f32 * w;
                        acc[3] += self.data[si + 3] as f32 * w;
                        wsum += w;
                    }
                }
                let di = dst_row + (dx as usize) * 4;
                if wsum.abs() > 1e-6 {
                    let inv = 1.0 / wsum;
                    tmp[di] = acc[0] * inv;
                    tmp[di + 1] = acc[1] * inv;
                    tmp[di + 2] = acc[2] * inv;
                    tmp[di + 3] = acc[3] * inv;
                }
            }
        }

        // Vertical pass into final Canvas
        let mut out = Canvas::new(new_w, new_h);
        let scale_y = self.height as f32 / new_h as f32;
        let filter_radius_y = (scale_y.max(1.0) * 2.0).ceil() as i32;
        let inv_scale_y = 1.0 / scale_y.max(1.0);
        let row_floats = (new_w as usize) * 4;

        for dy in 0..new_h {
            let center = (dy as f32 + 0.5) * scale_y - 0.5;
            let top = (center.floor() as i32 - filter_radius_y).max(0);
            let bottom = (center.ceil() as i32 + filter_radius_y).min(self.height as i32 - 1);
            let dst_row = (dy as usize) * row_floats;

            for dx in 0..new_w {
                let col = (dx as usize) * 4;
                let mut acc = [0.0f32; 4];
                let mut wsum = 0.0f32;
                for sy in top..=bottom {
                    let w = mitchell_netravali((sy as f32 - center) * inv_scale_y);
                    if w != 0.0 {
                        let si = (sy as usize) * row_floats + col;
                        acc[0] += tmp[si] * w;
                        acc[1] += tmp[si + 1] * w;
                        acc[2] += tmp[si + 2] * w;
                        acc[3] += tmp[si + 3] * w;
                        wsum += w;
                    }
                }
                let di = dst_row + col;
                if wsum.abs() > 1e-6 {
                    let inv = 1.0 / wsum;
                    let a = (acc[3] * inv).clamp(0.0, 255.0);
                    out.data[di] = (acc[0] * inv).clamp(0.0, a).round() as u8;
                    out.data[di + 1] = (acc[1] * inv).clamp(0.0, a).round() as u8;
                    out.data[di + 2] = (acc[2] * inv).clamp(0.0, a).round() as u8;
                    out.data[di + 3] = a.round() as u8;
                }
            }
        }
        out
    }

    /// Zero-dependency multi-core parallel row-band mutation using `std::thread::scope`.
    pub fn parallel_rows_mut<F>(&mut self, f: F)
    where
        F: Fn(u32, &mut [u8]) + Sync,
    {
        let width = self.width as usize;
        let height = self.height as usize;
        if width == 0 || height == 0 {
            return;
        }
        let row_bytes = width * 4;
        let threads = num_threads();
        if threads <= 1 || height < 32 {
            for (y, row) in self.data.chunks_exact_mut(row_bytes).enumerate() {
                f(y as u32, row);
            }
            return;
        }
        let rows_per_chunk = height.div_ceil(threads);
        let chunk_bytes = rows_per_chunk * row_bytes;
        let f_ref = &f;
        std::thread::scope(|s| {
            for (chunk_idx, band) in self.data.chunks_mut(chunk_bytes).enumerate() {
                let start_y = (chunk_idx * rows_per_chunk) as u32;
                s.spawn(move || {
                    for (dy, row) in band.chunks_exact_mut(row_bytes).enumerate() {
                        f_ref(start_y + dy as u32, row);
                    }
                });
            }
        });
    }
}

impl CanvasF32 {
    pub fn from_canvas(canvas: &Canvas) -> Self {
        let mut data = vec![0.0f32; canvas.data.len()];
        let inv = 1.0 / 255.0;
        for (dst, &src) in data.iter_mut().zip(canvas.data.iter()) {
            *dst = src as f32 * inv;
        }
        Self {
            width: canvas.width,
            height: canvas.height,
            data,
        }
    }

    pub fn to_canvas(&self) -> Canvas {
        let mut out = Canvas::new(self.width, self.height);
        for (dst, &src) in out.data.iter_mut().zip(self.data.iter()) {
            *dst = (src.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        }
        out
    }
}

#[inline]
fn mitchell_netravali(x: f32) -> f32 {
    let x = x.abs();
    if x >= 2.0 {
        return 0.0;
    }
    const B: f32 = 1.0 / 3.0;
    const C: f32 = 1.0 / 3.0;
    if x < 1.0 {
        ((12.0 - 9.0 * B - 6.0 * C) * x * x * x
            + (-18.0 + 12.0 * B + 6.0 * C) * x * x
            + (6.0 - 2.0 * B))
            / 6.0
    } else {
        ((-B - 6.0 * C) * x * x * x
            + (6.0 * B + 30.0 * C) * x * x
            + (-12.0 * B - 48.0 * C) * x
            + (8.0 * B + 24.0 * C))
            / 6.0
    }
}

pub fn num_threads() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_canvas_premul_roundtrip() {
        let c = Canvas::filled(8, 8, Color::from_rgba8(100, 150, 200, 128));
        let straight = c.to_straight_rgba8();
        assert!((straight[0] as i32 - 100).abs() <= 2);
        assert!((straight[1] as i32 - 150).abs() <= 2);
        assert!((straight[2] as i32 - 200).abs() <= 2);
        assert_eq!(straight[3], 128);
    }

    #[test]
    fn test_parallel_rows_and_resize() {
        let mut c = Canvas::new(64, 64);
        c.parallel_rows_mut(|y, row| {
            let v = (y * 4).min(255) as u8;
            for px in row.chunks_exact_mut(4) {
                px[0] = v;
                px[3] = 255;
            }
        });
        assert_eq!(c.get_pixel(10, 32).r, 128);
        let r = c.resize(32, 32);
        assert_eq!(r.width, 32);
        assert_eq!(r.height, 32);
    }
}
