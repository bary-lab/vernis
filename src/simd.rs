//! SIMD-accelerated pixel row operations (Apple Silicon NEON + auto-vectorized scalar fallback).

/// SourceOver premultiplied RGBA8 row composite: `dst = src * opacity + dst * (1 - src_a * opacity)`.
/// Processes 4 pixels (16 bytes) per step on `aarch64` NEON when `opacity == 255`.
pub fn composite_row_source_over(dst: &mut [u8], src: &[u8], opacity: u8) {
    debug_assert_eq!(dst.len(), src.len());
    if opacity == 0 {
        return;
    }

    #[cfg(target_arch = "aarch64")]
    {
        if opacity == 255 {
            // SAFETY: NEON is always mandatory on aarch64 targets.
            unsafe {
                composite_row_source_over_neon_full(dst, src);
            }
            return;
        }
    }

    composite_row_source_over_scalar(dst, src, opacity);
}

#[inline]
fn composite_row_source_over_scalar(dst: &mut [u8], src: &[u8], opacity: u8) {
    let op = opacity as u32;
    for (d, s) in dst.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
        let sa0 = s[3] as u32;
        if sa0 == 0 {
            continue;
        }
        let (sr, sg, sb, sa) = if op == 255 {
            (s[0] as u32, s[1] as u32, s[2] as u32, sa0)
        } else {
            (
                (s[0] as u32 * op + 127) / 255,
                (s[1] as u32 * op + 127) / 255,
                (s[2] as u32 * op + 127) / 255,
                (sa0 * op + 127) / 255,
            )
        };
        if sa == 255 {
            d[0] = sr as u8;
            d[1] = sg as u8;
            d[2] = sb as u8;
            d[3] = 255;
            continue;
        }
        let inv = 255 - sa;
        d[0] = (sr + (d[0] as u32 * inv + 127) / 255).min(255) as u8;
        d[1] = (sg + (d[1] as u32 * inv + 127) / 255).min(255) as u8;
        d[2] = (sb + (d[2] as u32 * inv + 127) / 255).min(255) as u8;
        d[3] = (sa + (d[3] as u32 * inv + 127) / 255).min(255) as u8;
    }
}

#[cfg(target_arch = "aarch64")]
#[target_feature(enable = "neon")]
unsafe fn composite_row_source_over_neon_full(dst: &mut [u8], src: &[u8]) {
    use std::arch::aarch64::*;

    let len = dst.len();
    let mut i = 0usize;
    let v255 = vdupq_n_u8(255);
    let v128 = vdupq_n_u16(128);
    // Shuffle indices to broadcast each pixel's alpha channel (3, 7, 11, 15) across all 4 lanes.
    let alpha_idx_arr: [u8; 16] = [3, 3, 3, 3, 7, 7, 7, 7, 11, 11, 11, 11, 15, 15, 15, 15];
    let alpha_idx = unsafe { vld1q_u8(alpha_idx_arr.as_ptr()) };

    while i + 16 <= len {
        unsafe {
            let s = vld1q_u8(src.as_ptr().add(i));
            let d = vld1q_u8(dst.as_ptr().add(i));

            // Broadcast per-pixel alpha and compute inv_a = 255 - src_a
            let sa = vqtbl1q_u8(s, alpha_idx);
            let inv_a = vsubq_u8(v255, sa);

            // Multiply dst * inv_a in 16-bit, divide by 255 using exact (x + 1 + (x >> 8)) >> 8
            let d_lo = vget_low_u8(d);
            let d_hi = vget_high_u8(d);
            let inv_lo = vget_low_u8(inv_a);
            let inv_hi = vget_high_u8(inv_a);

            let prod_lo = vmull_u8(d_lo, inv_lo);
            let prod_hi = vmull_u8(d_hi, inv_hi);

            let t_lo = vaddq_u16(prod_lo, v128);
            let t_hi = vaddq_u16(prod_hi, v128);
            let div_lo = vshrn_n_u16(vaddq_u16(t_lo, vshrq_n_u16(t_lo, 8)), 8);
            let div_hi = vshrn_n_u16(vaddq_u16(t_hi, vshrq_n_u16(t_hi, 8)), 8);

            let scaled_d = vcombine_u8(div_lo, div_hi);
            let res = vqaddq_u8(s, scaled_d);
            vst1q_u8(dst.as_mut_ptr().add(i), res);
        }
        i += 16;
    }

    if i < len {
        composite_row_source_over_scalar(&mut dst[i..], &src[i..], 255);
    }
}

/// Premultiplied RGBA8 row multiply with a scalar per-pixel alpha mask `mask[x]`.
pub fn apply_mask_row(row: &mut [u8], mask: &[u8]) {
    debug_assert_eq!(row.len(), mask.len() * 4);
    for (px, &m) in row.chunks_exact_mut(4).zip(mask.iter()) {
        if m == 255 {
            continue;
        }
        if m == 0 {
            px.copy_from_slice(&[0, 0, 0, 0]);
            continue;
        }
        let m32 = m as u32;
        px[0] = ((px[0] as u32 * m32 + 127) / 255) as u8;
        px[1] = ((px[1] as u32 * m32 + 127) / 255) as u8;
        px[2] = ((px[2] as u32 * m32 + 127) / 255) as u8;
        px[3] = ((px[3] as u32 * m32 + 127) / 255) as u8;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_simd_matches_scalar_source_over() {
        let mut dst_simd = vec![0u8; 64];
        let mut dst_scalar = vec![0u8; 64];
        let mut src = vec![0u8; 64];
        for i in 0..16 {
            let off = i * 4;
            dst_simd[off] = (i * 15) as u8;
            dst_simd[off + 1] = (200 - i * 8) as u8;
            dst_simd[off + 2] = 100;
            dst_simd[off + 3] = 255;

            let a = (i * 17) as u8;
            src[off] = ((220u32 * a as u32) / 255) as u8;
            src[off + 1] = ((90u32 * a as u32) / 255) as u8;
            src[off + 2] = ((180u32 * a as u32) / 255) as u8;
            src[off + 3] = a;
        }
        dst_scalar.copy_from_slice(&dst_simd);

        composite_row_source_over(&mut dst_simd, &src, 255);
        composite_row_source_over_scalar(&mut dst_scalar, &src, 255);

        for (a, b) in dst_simd.iter().zip(dst_scalar.iter()) {
            assert!((*a as i32 - *b as i32).abs() <= 1, "mismatch {a} vs {b}");
        }
    }
}
