//! SIMD-accelerated pixel row operations (Apple Silicon NEON + auto-vectorized scalar fallback).

/// SourceOver premultiplied RGBA8 row composite: `dst = src * opacity + dst * (1 - src_a * opacity)`.
/// Processes 4 pixels (16 bytes) per step on `aarch64` NEON for BOTH `opacity == 255` and arbitrary `opacity`.
pub fn composite_row_source_over(dst: &mut [u8], src: &[u8], opacity: u8) {
    debug_assert_eq!(dst.len(), src.len());
    if opacity == 0 {
        return;
    }

    #[cfg(target_arch = "aarch64")]
    {
        // SAFETY: NEON is always mandatory on aarch64 targets.
        unsafe {
            if opacity == 255 {
                composite_row_source_over_neon_full(dst, src);
            } else {
                composite_row_source_over_neon_opacity(dst, src, opacity);
            }
        }
        return;
    }

    #[allow(unreachable_code)]
    composite_row_source_over_scalar(dst, src, opacity);
}

/// Premultiplied Screen row blend: `out = s + d - (s * d) / 255` across all 4 channels (exact W3C Screen).
pub fn composite_row_screen(dst: &mut [u8], src: &[u8], opacity: u8) {
    debug_assert_eq!(dst.len(), src.len());
    if opacity == 0 {
        return;
    }

    #[cfg(target_arch = "aarch64")]
    {
        unsafe {
            composite_row_screen_neon(dst, src, opacity);
        }
        return;
    }

    #[allow(unreachable_code)]
    composite_row_screen_scalar(dst, src, opacity);
}

/// Premultiplied PlusLighter (Additive) row blend: `out = min(255, d + s * opacity)`.
pub fn composite_row_plus_lighter(dst: &mut [u8], src: &[u8], opacity: u8) {
    debug_assert_eq!(dst.len(), src.len());
    if opacity == 0 {
        return;
    }

    #[cfg(target_arch = "aarch64")]
    {
        unsafe {
            composite_row_plus_lighter_neon(dst, src, opacity);
        }
        return;
    }

    #[allow(unreachable_code)]
    composite_row_plus_lighter_scalar(dst, src, opacity);
}

/// Fused solid premultiplied RGBA8 fill modulated by an 8-bit coverage mask onto `dst`:
/// `s = col * mask / 255`, `dst = s + dst * (255 - s.a) / 255`.
/// Skips transparent 4-pixel blocks in O(1) and vectorizes active spans on `aarch64` NEON.
pub fn fill_solid_masked_row(dst: &mut [u8], premul_col: [u8; 4], mask: &[u8]) {
    debug_assert_eq!(dst.len(), mask.len() * 4);
    if premul_col[3] == 0 {
        return;
    }

    #[cfg(target_arch = "aarch64")]
    {
        unsafe {
            fill_solid_masked_row_neon(dst, premul_col, mask);
        }
        return;
    }

    #[allow(unreachable_code)]
    fill_solid_masked_row_scalar(dst, premul_col, mask);
}

/// Linearly blends `patch` over `dst` using per-pixel coverage `mask`:
/// `dst = (patch * cov + dst * (255 - cov) + 127) / 255`.
/// Used by True Backdrop Blur and clipped sub-canvas compositing.
pub fn lerp_masked_row(dst: &mut [u8], patch: &[u8], mask: &[u8]) {
    debug_assert_eq!(dst.len(), patch.len());
    debug_assert_eq!(dst.len(), mask.len() * 4);

    #[cfg(target_arch = "aarch64")]
    {
        unsafe {
            lerp_masked_row_neon(dst, patch, mask);
        }
        return;
    }

    #[allow(unreachable_code)]
    lerp_masked_row_scalar(dst, patch, mask);
}

/// Premultiplied RGBA8 row multiply with a scalar per-pixel alpha mask `mask[x]`.
pub fn apply_mask_row(row: &mut [u8], mask: &[u8]) {
    debug_assert_eq!(row.len(), mask.len() * 4);

    #[cfg(target_arch = "aarch64")]
    {
        unsafe {
            apply_mask_row_neon(row, mask);
        }
        return;
    }

    #[allow(unreachable_code)]
    apply_mask_row_scalar(row, mask);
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

#[inline]
fn composite_row_screen_scalar(dst: &mut [u8], src: &[u8], opacity: u8) {
    let op = opacity as u32;
    for (d, s) in dst.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
        if s[3] == 0 {
            continue;
        }
        for c in 0..4 {
            let sc = if op == 255 {
                s[c] as u32
            } else {
                (s[c] as u32 * op + 127) / 255
            };
            let dc = d[c] as u32;
            let prod = (sc * dc + 127) / 255;
            d[c] = (sc + dc - prod).min(255) as u8;
        }
    }
}

#[inline]
fn composite_row_plus_lighter_scalar(dst: &mut [u8], src: &[u8], opacity: u8) {
    let op = opacity as u32;
    for (d, s) in dst.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
        if s[3] == 0 {
            continue;
        }
        for c in 0..4 {
            let sc = if op == 255 {
                s[c] as u32
            } else {
                (s[c] as u32 * op + 127) / 255
            };
            d[c] = (d[c] as u32 + sc).min(255) as u8;
        }
    }
}

#[inline]
fn fill_solid_masked_row_scalar(dst: &mut [u8], col: [u8; 4], mask: &[u8]) {
    let cr = col[0] as u32;
    let cg = col[1] as u32;
    let cb = col[2] as u32;
    let ca = col[3] as u32;
    for (d, &m) in dst.chunks_exact_mut(4).zip(mask.iter()) {
        if m == 0 {
            continue;
        }
        let m32 = m as u32;
        let sa = if m == 255 { ca } else { (ca * m32 + 127) / 255 };
        if sa == 0 {
            continue;
        }
        let sr = if m == 255 { cr } else { (cr * m32 + 127) / 255 };
        let sg = if m == 255 { cg } else { (cg * m32 + 127) / 255 };
        let sb = if m == 255 { cb } else { (cb * m32 + 127) / 255 };
        if sa == 255 {
            d[0] = sr as u8;
            d[1] = sg as u8;
            d[2] = sb as u8;
            d[3] = 255;
        } else {
            let inv = 255 - sa;
            d[0] = (sr + (d[0] as u32 * inv + 127) / 255).min(255) as u8;
            d[1] = (sg + (d[1] as u32 * inv + 127) / 255).min(255) as u8;
            d[2] = (sb + (d[2] as u32 * inv + 127) / 255).min(255) as u8;
            d[3] = (sa + (d[3] as u32 * inv + 127) / 255).min(255) as u8;
        }
    }
}

#[inline]
fn lerp_masked_row_scalar(dst: &mut [u8], patch: &[u8], mask: &[u8]) {
    for ((d, p), &m) in dst
        .chunks_exact_mut(4)
        .zip(patch.chunks_exact(4))
        .zip(mask.iter())
    {
        if m == 0 {
            continue;
        }
        if m == 255 {
            d.copy_from_slice(p);
            continue;
        }
        let c = m as u32;
        let inv = 255 - c;
        for ch in 0..4 {
            d[ch] = ((p[ch] as u32 * c + d[ch] as u32 * inv + 127) / 255) as u8;
        }
    }
}

#[inline]
fn apply_mask_row_scalar(row: &mut [u8], mask: &[u8]) {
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

#[cfg(target_arch = "aarch64")]
#[target_feature(enable = "neon")]
#[inline]
unsafe fn neon_mul_div255(
    a: std::arch::aarch64::uint8x16_t,
    b: std::arch::aarch64::uint8x16_t,
) -> std::arch::aarch64::uint8x16_t {
    use std::arch::aarch64::*;
    let v128 = vdupq_n_u16(128);
    let p_lo = vmull_u8(vget_low_u8(a), vget_low_u8(b));
    let p_hi = vmull_u8(vget_high_u8(a), vget_high_u8(b));
    let t_lo = vaddq_u16(p_lo, v128);
    let t_hi = vaddq_u16(p_hi, v128);
    let d_lo = vshrn_n_u16(vaddq_u16(t_lo, vshrq_n_u16(t_lo, 8)), 8);
    let d_hi = vshrn_n_u16(vaddq_u16(t_hi, vshrq_n_u16(t_hi, 8)), 8);
    vcombine_u8(d_lo, d_hi)
}

#[cfg(target_arch = "aarch64")]
#[target_feature(enable = "neon")]
unsafe fn composite_row_source_over_neon_full(dst: &mut [u8], src: &[u8]) {
    use std::arch::aarch64::*;

    let len = dst.len();
    let mut i = 0usize;
    let v255 = vdupq_n_u8(255);
    let alpha_idx_arr: [u8; 16] = [3, 3, 3, 3, 7, 7, 7, 7, 11, 11, 11, 11, 15, 15, 15, 15];
    let alpha_idx = unsafe { vld1q_u8(alpha_idx_arr.as_ptr()) };

    while i + 16 <= len {
        unsafe {
            let s = vld1q_u8(src.as_ptr().add(i));
            let d = vld1q_u8(dst.as_ptr().add(i));
            let sa = vqtbl1q_u8(s, alpha_idx);
            let inv_a = vsubq_u8(v255, sa);
            let scaled_d = neon_mul_div255(d, inv_a);
            let res = vqaddq_u8(s, scaled_d);
            vst1q_u8(dst.as_mut_ptr().add(i), res);
        }
        i += 16;
    }

    if i < len {
        composite_row_source_over_scalar(&mut dst[i..], &src[i..], 255);
    }
}

#[cfg(target_arch = "aarch64")]
#[target_feature(enable = "neon")]
unsafe fn composite_row_source_over_neon_opacity(dst: &mut [u8], src: &[u8], opacity: u8) {
    use std::arch::aarch64::*;

    let len = dst.len();
    let mut i = 0usize;
    let v255 = vdupq_n_u8(255);
    let vop = vdupq_n_u8(opacity);
    let alpha_idx_arr: [u8; 16] = [3, 3, 3, 3, 7, 7, 7, 7, 11, 11, 11, 11, 15, 15, 15, 15];
    let alpha_idx = unsafe { vld1q_u8(alpha_idx_arr.as_ptr()) };

    while i + 16 <= len {
        unsafe {
            let s_raw = vld1q_u8(src.as_ptr().add(i));
            let s = neon_mul_div255(s_raw, vop);
            let d = vld1q_u8(dst.as_ptr().add(i));
            let sa = vqtbl1q_u8(s, alpha_idx);
            let inv_a = vsubq_u8(v255, sa);
            let scaled_d = neon_mul_div255(d, inv_a);
            let res = vqaddq_u8(s, scaled_d);
            vst1q_u8(dst.as_mut_ptr().add(i), res);
        }
        i += 16;
    }

    if i < len {
        composite_row_source_over_scalar(&mut dst[i..], &src[i..], opacity);
    }
}

#[cfg(target_arch = "aarch64")]
#[target_feature(enable = "neon")]
unsafe fn composite_row_screen_neon(dst: &mut [u8], src: &[u8], opacity: u8) {
    use std::arch::aarch64::*;

    let len = dst.len();
    let mut i = 0usize;
    let vop = vdupq_n_u8(opacity);

    while i + 16 <= len {
        unsafe {
            let s_raw = vld1q_u8(src.as_ptr().add(i));
            let s = if opacity == 255 {
                s_raw
            } else {
                neon_mul_div255(s_raw, vop)
            };
            let d = vld1q_u8(dst.as_ptr().add(i));
            // Exact Screen in u16 to avoid premature saturation: out = s + d - mul_div255(s, d)
            let prod = neon_mul_div255(s, d);
            let sum_lo = vaddl_u8(vget_low_u8(s), vget_low_u8(d));
            let sum_hi = vaddl_u8(vget_high_u8(s), vget_high_u8(d));
            let res_lo = vqmovn_u16(vsubw_u8(sum_lo, vget_low_u8(prod)));
            let res_hi = vqmovn_u16(vsubw_u8(sum_hi, vget_high_u8(prod)));
            vst1q_u8(dst.as_mut_ptr().add(i), vcombine_u8(res_lo, res_hi));
        }
        i += 16;
    }

    if i < len {
        composite_row_screen_scalar(&mut dst[i..], &src[i..], opacity);
    }
}

#[cfg(target_arch = "aarch64")]
#[target_feature(enable = "neon")]
unsafe fn composite_row_plus_lighter_neon(dst: &mut [u8], src: &[u8], opacity: u8) {
    use std::arch::aarch64::*;

    let len = dst.len();
    let mut i = 0usize;
    let vop = vdupq_n_u8(opacity);

    while i + 16 <= len {
        unsafe {
            let s_raw = vld1q_u8(src.as_ptr().add(i));
            let s = if opacity == 255 {
                s_raw
            } else {
                neon_mul_div255(s_raw, vop)
            };
            let d = vld1q_u8(dst.as_ptr().add(i));
            vst1q_u8(dst.as_mut_ptr().add(i), vqaddq_u8(d, s));
        }
        i += 16;
    }

    if i < len {
        composite_row_plus_lighter_scalar(&mut dst[i..], &src[i..], opacity);
    }
}

#[cfg(target_arch = "aarch64")]
#[target_feature(enable = "neon")]
unsafe fn fill_solid_masked_row_neon(dst: &mut [u8], col: [u8; 4], mask: &[u8]) {
    use std::arch::aarch64::*;

    let n = mask.len();
    let mut px = 0usize;
    let col_arr: [u8; 16] = [
        col[0], col[1], col[2], col[3], col[0], col[1], col[2], col[3], col[0], col[1], col[2],
        col[3], col[0], col[1], col[2], col[3],
    ];
    let vcol = unsafe { vld1q_u8(col_arr.as_ptr()) };
    let v255 = vdupq_n_u8(255);
    let alpha_idx_arr: [u8; 16] = [3, 3, 3, 3, 7, 7, 7, 7, 11, 11, 11, 11, 15, 15, 15, 15];
    let alpha_idx = unsafe { vld1q_u8(alpha_idx_arr.as_ptr()) };

    while px + 4 <= n {
        let m0 = mask[px];
        let m1 = mask[px + 1];
        let m2 = mask[px + 2];
        let m3 = mask[px + 3];
        let packed = u32::from_ne_bytes([m0, m1, m2, m3]);
        if packed == 0 {
            px += 4;
            continue;
        }
        let off = px * 4;
        unsafe {
            if packed == u32::MAX && col[3] == 255 {
                // Opaque solid interior fast store!
                vst1q_u8(dst.as_mut_ptr().add(off), vcol);
            } else {
                let s = if packed == u32::MAX {
                    vcol
                } else {
                    let m_arr: [u8; 16] = [
                        m0, m0, m0, m0, m1, m1, m1, m1, m2, m2, m2, m2, m3, m3, m3, m3,
                    ];
                    let vm = vld1q_u8(m_arr.as_ptr());
                    neon_mul_div255(vcol, vm)
                };
                let d = vld1q_u8(dst.as_ptr().add(off));
                let sa = vqtbl1q_u8(s, alpha_idx);
                let inv_a = vsubq_u8(v255, sa);
                let scaled_d = neon_mul_div255(d, inv_a);
                vst1q_u8(dst.as_mut_ptr().add(off), vqaddq_u8(s, scaled_d));
            }
        }
        px += 4;
    }

    if px < n {
        fill_solid_masked_row_scalar(&mut dst[px * 4..], col, &mask[px..]);
    }
}

#[cfg(target_arch = "aarch64")]
#[target_feature(enable = "neon")]
unsafe fn lerp_masked_row_neon(dst: &mut [u8], patch: &[u8], mask: &[u8]) {
    use std::arch::aarch64::*;

    let n = mask.len();
    let mut px = 0usize;
    let v255 = vdupq_n_u8(255);

    while px + 4 <= n {
        let m0 = mask[px];
        let m1 = mask[px + 1];
        let m2 = mask[px + 2];
        let m3 = mask[px + 3];
        let packed = u32::from_ne_bytes([m0, m1, m2, m3]);
        if packed == 0 {
            px += 4;
            continue;
        }
        let off = px * 4;
        unsafe {
            let p = vld1q_u8(patch.as_ptr().add(off));
            if packed == u32::MAX {
                vst1q_u8(dst.as_mut_ptr().add(off), p);
            } else {
                let d = vld1q_u8(dst.as_ptr().add(off));
                let m_arr: [u8; 16] = [
                    m0, m0, m0, m0, m1, m1, m1, m1, m2, m2, m2, m2, m3, m3, m3, m3,
                ];
                let vm = vld1q_u8(m_arr.as_ptr());
                let vinv = vsubq_u8(v255, vm);
                let p_lo = vmull_u8(vget_low_u8(p), vget_low_u8(vm));
                let p_hi = vmull_u8(vget_high_u8(p), vget_high_u8(vm));
                let d_lo = vmlal_u8(p_lo, vget_low_u8(d), vget_low_u8(vinv));
                let d_hi = vmlal_u8(p_hi, vget_high_u8(d), vget_high_u8(vinv));
                let v128 = vdupq_n_u16(128);
                let t_lo = vaddq_u16(d_lo, v128);
                let t_hi = vaddq_u16(d_hi, v128);
                let r_lo = vshrn_n_u16(vaddq_u16(t_lo, vshrq_n_u16(t_lo, 8)), 8);
                let r_hi = vshrn_n_u16(vaddq_u16(t_hi, vshrq_n_u16(t_hi, 8)), 8);
                vst1q_u8(dst.as_mut_ptr().add(off), vcombine_u8(r_lo, r_hi));
            }
        }
        px += 4;
    }

    if px < n {
        lerp_masked_row_scalar(&mut dst[px * 4..], &patch[px * 4..], &mask[px..]);
    }
}

#[cfg(target_arch = "aarch64")]
#[target_feature(enable = "neon")]
unsafe fn apply_mask_row_neon(row: &mut [u8], mask: &[u8]) {
    use std::arch::aarch64::*;

    let n = mask.len();
    let mut px = 0usize;
    let vzero = vdupq_n_u8(0);

    while px + 4 <= n {
        let m0 = mask[px];
        let m1 = mask[px + 1];
        let m2 = mask[px + 2];
        let m3 = mask[px + 3];
        let packed = u32::from_ne_bytes([m0, m1, m2, m3]);
        if packed == u32::MAX {
            px += 4;
            continue;
        }
        let off = px * 4;
        unsafe {
            if packed == 0 {
                vst1q_u8(row.as_mut_ptr().add(off), vzero);
            } else {
                let d = vld1q_u8(row.as_ptr().add(off));
                let m_arr: [u8; 16] = [
                    m0, m0, m0, m0, m1, m1, m1, m1, m2, m2, m2, m2, m3, m3, m3, m3,
                ];
                let vm = vld1q_u8(m_arr.as_ptr());
                vst1q_u8(row.as_mut_ptr().add(off), neon_mul_div255(d, vm));
            }
        }
        px += 4;
    }

    if px < n {
        apply_mask_row_scalar(&mut row[px * 4..], &mask[px..]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_simd_matches_scalar_source_over() {
        let mut dst_simd = vec![0u8; 72];
        let mut dst_scalar = vec![0u8; 72];
        let mut src = vec![0u8; 72];
        for i in 0..18 {
            let off = i * 4;
            dst_simd[off] = (i * 13) as u8;
            dst_simd[off + 1] = (210 - i * 8) as u8;
            dst_simd[off + 2] = 100;
            dst_simd[off + 3] = 255;

            let a = (i * 14) as u8;
            src[off] = ((220u32 * a as u32) / 255) as u8;
            src[off + 1] = ((90u32 * a as u32) / 255) as u8;
            src[off + 2] = ((180u32 * a as u32) / 255) as u8;
            src[off + 3] = a;
        }
        dst_scalar.copy_from_slice(&dst_simd);

        composite_row_source_over(&mut dst_simd, &src, 255);
        composite_row_source_over_scalar(&mut dst_scalar, &src, 255);
        for (a, b) in dst_simd.iter().zip(dst_scalar.iter()) {
            assert!((*a as i32 - *b as i32).abs() <= 1, "over255 mismatch {a} vs {b}");
        }

        // Opacity < 255
        let mut d2_simd = dst_simd.clone();
        let mut d2_sc = dst_simd.clone();
        composite_row_source_over(&mut d2_simd, &src, 140);
        composite_row_source_over_scalar(&mut d2_sc, &src, 140);
        for (a, b) in d2_simd.iter().zip(d2_sc.iter()) {
            assert!((*a as i32 - *b as i32).abs() <= 1, "over140 mismatch {a} vs {b}");
        }

        // Screen & PlusLighter
        let mut scr_simd = dst_simd.clone();
        let mut scr_sc = dst_simd.clone();
        composite_row_screen(&mut scr_simd, &src, 200);
        composite_row_screen_scalar(&mut scr_sc, &src, 200);
        for (a, b) in scr_simd.iter().zip(scr_sc.iter()) {
            assert!((*a as i32 - *b as i32).abs() <= 1, "screen mismatch {a} vs {b}");
        }

        let mut add_simd = dst_simd.clone();
        let mut add_sc = dst_simd.clone();
        composite_row_plus_lighter(&mut add_simd, &src, 210);
        composite_row_plus_lighter_scalar(&mut add_sc, &src, 210);
        for (a, b) in add_simd.iter().zip(add_sc.iter()) {
            assert!((*a as i32 - *b as i32).abs() <= 1, "add mismatch {a} vs {b}");
        }

        // Solid masked fill, lerp masked, apply mask
        let mask: Vec<u8> = (0..18).map(|i| if i < 4 { 0 } else if i < 8 { 255 } else { (i * 15) as u8 }).collect();
        let mut fm_simd = dst_simd.clone();
        let mut fm_sc = dst_simd.clone();
        fill_solid_masked_row(&mut fm_simd, [140, 60, 200, 210], &mask);
        fill_solid_masked_row_scalar(&mut fm_sc, [140, 60, 200, 210], &mask);
        for (a, b) in fm_simd.iter().zip(fm_sc.iter()) {
            assert!((*a as i32 - *b as i32).abs() <= 1, "fill_solid mismatch {a} vs {b}");
        }

        let mut lm_simd = dst_simd.clone();
        let mut lm_sc = dst_simd.clone();
        lerp_masked_row(&mut lm_simd, &src, &mask);
        lerp_masked_row_scalar(&mut lm_sc, &src, &mask);
        for (a, b) in lm_simd.iter().zip(lm_sc.iter()) {
            assert!((*a as i32 - *b as i32).abs() <= 1, "lerp mismatch {a} vs {b}");
        }

        let mut am_simd = dst_simd.clone();
        let mut am_sc = dst_simd.clone();
        apply_mask_row(&mut am_simd, &mask);
        apply_mask_row_scalar(&mut am_sc, &mask);
        for (a, b) in am_simd.iter().zip(am_sc.iter()) {
            assert!((*a as i32 - *b as i32).abs() <= 1, "apply_mask mismatch {a} vs {b}");
        }
    }
}
