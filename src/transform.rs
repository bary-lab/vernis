/// 2D affine transform matrix:
/// x' = a*x + c*y + tx
/// y' = b*x + d*y + ty
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transform2D {
    pub a: f32,
    pub b: f32,
    pub c: f32,
    pub d: f32,
    pub tx: f32,
    pub ty: f32,
}

impl Default for Transform2D {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Transform2D {
    pub const IDENTITY: Self = Self {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        tx: 0.0,
        ty: 0.0,
    };

    #[inline]
    pub fn is_identity(&self) -> bool {
        (self.a - 1.0).abs() < 1e-6
            && self.b.abs() < 1e-6
            && self.c.abs() < 1e-6
            && (self.d - 1.0).abs() < 1e-6
            && self.tx.abs() < 1e-6
            && self.ty.abs() < 1e-6
    }

    #[inline]
    pub fn translate(tx: f32, ty: f32) -> Self {
        Self {
            tx,
            ty,
            ..Self::IDENTITY
        }
    }

    #[inline]
    pub fn scale(sx: f32, sy: f32) -> Self {
        Self {
            a: sx,
            d: sy,
            ..Self::IDENTITY
        }
    }

    #[inline]
    pub fn rotate_deg(deg: f32) -> Self {
        let rad = deg.to_radians();
        let (sin, cos) = rad.sin_cos();
        Self {
            a: cos,
            b: sin,
            c: -sin,
            d: cos,
            tx: 0.0,
            ty: 0.0,
        }
    }

    #[inline]
    pub fn skew_deg(sx_deg: f32, sy_deg: f32) -> Self {
        Self {
            a: 1.0,
            b: sy_deg.to_radians().tan(),
            c: sx_deg.to_radians().tan(),
            d: 1.0,
            tx: 0.0,
            ty: 0.0,
        }
    }

    #[inline]
    pub fn rotate_around(deg: f32, cx: f32, cy: f32) -> Self {
        Self::translate(cx, cy)
            .concat(&Self::rotate_deg(deg))
            .concat(&Self::translate(-cx, -cy))
    }

    /// Matrix multiplication `self * rhs` (applies `rhs` first, then `self`).
    #[inline]
    pub fn concat(&self, rhs: &Self) -> Self {
        Self {
            a: self.a * rhs.a + self.c * rhs.b,
            b: self.b * rhs.a + self.d * rhs.b,
            c: self.a * rhs.c + self.c * rhs.d,
            d: self.b * rhs.c + self.d * rhs.d,
            tx: self.a * rhs.tx + self.c * rhs.ty + self.tx,
            ty: self.b * rhs.tx + self.d * rhs.ty + self.ty,
        }
    }

    #[inline]
    pub fn map_point(&self, x: f32, y: f32) -> (f32, f32) {
        (
            self.a * x + self.c * y + self.tx,
            self.b * x + self.d * y + self.ty,
        )
    }

    #[inline]
    pub fn invert(&self) -> Option<Self> {
        let det = self.a * self.d - self.b * self.c;
        if det.abs() < 1e-8 {
            return None;
        }
        let inv = 1.0 / det;
        Some(Self {
            a: self.d * inv,
            b: -self.b * inv,
            c: -self.c * inv,
            d: self.a * inv,
            tx: (self.c * self.ty - self.d * self.tx) * inv,
            ty: (self.b * self.tx - self.a * self.ty) * inv,
        })
    }

    /// Maps an axis-aligned rectangle `(x, y, w, h)` to its enclosing axis-aligned bounding box.
    pub fn map_bounds(&self, x: f32, y: f32, w: f32, h: f32) -> (f32, f32, f32, f32) {
        let pts = [
            self.map_point(x, y),
            self.map_point(x + w, y),
            self.map_point(x + w, y + h),
            self.map_point(x, y + h),
        ];
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for (px, py) in pts {
            min_x = min_x.min(px);
            min_y = min_y.min(py);
            max_x = max_x.max(px);
            max_y = max_y.max(py);
        }
        (min_x, min_y, (max_x - min_x).max(0.0), (max_y - min_y).max(0.0))
    }
}

/// 3×3 planar projective homography matrix for true 3D perspective transforms
/// (`rotate-x`, `rotate-y`, `rotate`, `perspective`).
/// Stored in row-major order: `[[m00, m01, m02], [m10, m11, m12], [m20, m21, m22]]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Homography3x3 {
    pub m: [[f32; 3]; 3],
}

impl Homography3x3 {
    pub const IDENTITY: Self = Self {
        m: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
    };

    /// Builds a CSS-compatible 3D perspective planar homography around pivot `(cx, cy)`:
    /// `translate(cx+tx, cy+ty) * perspective(d) * rotateX(rx) * rotateY(ry) * rotateZ(rz) * scale(sx, sy) * translate(-cx, -cy)`.
    #[allow(clippy::too_many_arguments)]
    pub fn from_perspective_3d(
        cx: f32,
        cy: f32,
        rot_x_deg: f32,
        rot_y_deg: f32,
        rot_z_deg: f32,
        perspective_d: f32,
        sx: f32,
        sy: f32,
        tx: f32,
        ty: f32,
    ) -> Self {
        let (sin_x, cos_x) = rot_x_deg.to_radians().sin_cos();
        let (sin_y, cos_y) = rot_y_deg.to_radians().sin_cos();
        let (sin_z, cos_z) = rot_z_deg.to_radians().sin_cos();

        // R = Rx * Ry * Rz (only columns 0 and 1 are needed since source plane has z = 0)
        // Ry * Rz columns 0 and 1:
        // col0: (cy*cz, sz, -sy*cz)
        // col1: (-cy*sz, cz, sy*sz)
        let ryz00 = cos_y * cos_z;
        let ryz10 = sin_z;
        let ryz20 = -sin_y * cos_z;

        let ryz01 = -cos_y * sin_z;
        let ryz11 = cos_z;
        let ryz21 = sin_y * sin_z;

        // Apply Rx:
        let r00 = ryz00 * sx;
        let r10 = (cos_x * ryz10 - sin_x * ryz20) * sx;
        let r20 = (sin_x * ryz10 + cos_x * ryz20) * sx;

        let r01 = ryz01 * sy;
        let r11 = (cos_x * ryz11 - sin_x * ryz21) * sy;
        let r21 = (sin_x * ryz11 + cos_x * ryz21) * sy;

        let inv_d = if perspective_d.abs() > 1.0 {
            -1.0 / perspective_d
        } else {
            -1.0 / 1200.0
        };

        // For u = x - cx, v = y - cy:
        // X = r00*u + r01*v
        // Y = r10*u + r11*v
        // W = 1 + inv_d * (r20*u + r21*v)
        // x' = ox + X / W = (ox*W + X) / W
        // y' = oy + Y / W = (oy*W + Y) / W
        let ox = cx + tx;
        let oy = cy + ty;

        let w0 = inv_d * r20;
        let w1 = inv_d * r21;
        let w2 = 1.0 - w0 * cx - w1 * cy;

        let a0 = ox * w0 + r00;
        let a1 = ox * w1 + r01;
        let a2 = ox * w2 - r00 * cx - r01 * cy;

        let b0 = oy * w0 + r10;
        let b1 = oy * w1 + r11;
        let b2 = oy * w2 - r10 * cx - r11 * cy;

        Self {
            m: [[a0, a1, a2], [b0, b1, b2], [w0, w1, w2]],
        }
    }

    #[inline]
    pub fn map_point(&self, x: f32, y: f32) -> Option<(f32, f32)> {
        let w = self.m[2][0] * x + self.m[2][1] * y + self.m[2][2];
        if w.abs() < 1e-5 {
            return None;
        }
        let inv = 1.0 / w;
        Some((
            (self.m[0][0] * x + self.m[0][1] * y + self.m[0][2]) * inv,
            (self.m[1][0] * x + self.m[1][1] * y + self.m[1][2]) * inv,
        ))
    }

    /// Exact 3×3 matrix inversion via cofactors.
    pub fn invert(&self) -> Option<Self> {
        let m = self.m;
        let c00 = m[1][1] * m[2][2] - m[1][2] * m[2][1];
        let c01 = -(m[1][0] * m[2][2] - m[1][2] * m[2][0]);
        let c02 = m[1][0] * m[2][1] - m[1][1] * m[2][0];

        let det = m[0][0] * c00 + m[0][1] * c01 + m[0][2] * c02;
        if det.abs() < 1e-10 {
            return None;
        }
        let inv = 1.0 / det;

        let c10 = -(m[0][1] * m[2][2] - m[0][2] * m[2][1]);
        let c11 = m[0][0] * m[2][2] - m[0][2] * m[2][0];
        let c12 = -(m[0][0] * m[2][1] - m[0][1] * m[2][0]);

        let c20 = m[0][1] * m[1][2] - m[0][2] * m[1][1];
        let c21 = -(m[0][0] * m[1][2] - m[0][2] * m[1][0]);
        let c22 = m[0][0] * m[1][1] - m[0][1] * m[1][0];

        // Adjugate (transpose of cofactors) * inv_det
        Some(Self {
            m: [
                [c00 * inv, c10 * inv, c20 * inv],
                [c01 * inv, c11 * inv, c21 * inv],
                [c02 * inv, c12 * inv, c22 * inv],
            ],
        })
    }

    pub fn map_bounds(&self, x: f32, y: f32, w: f32, h: f32) -> (f32, f32, f32, f32) {
        let corners = [(x, y), (x + w, y), (x + w, y + h), (x, y + h)];
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for (cx, cy) in corners {
            if let Some((px, py)) = self.map_point(cx, cy) {
                min_x = min_x.min(px);
                min_y = min_y.min(py);
                max_x = max_x.max(px);
                max_y = max_y.max(py);
            }
        }
        if !min_x.is_finite() {
            return (x, y, w, h);
        }
        (min_x, min_y, (max_x - min_x).max(0.0), (max_y - min_y).max(0.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_transform_roundtrip() {
        let t = Transform2D::translate(100.0, 50.0)
            .concat(&Transform2D::rotate_deg(30.0))
            .concat(&Transform2D::scale(2.0, 0.5));
        let inv = t.invert().unwrap();
        let (px, py) = t.map_point(12.0, 34.0);
        let (rx, ry) = inv.map_point(px, py);
        assert!((rx - 12.0).abs() < 1e-4);
        assert!((ry - 34.0).abs() < 1e-4);

        let h = Homography3x3::from_perspective_3d(
            300.0, 200.0, 12.0, -18.0, 5.0, 1000.0, 1.0, 1.0, 0.0, 0.0,
        );
        let h_inv = h.invert().unwrap();
        let (hx, hy) = h.map_point(420.0, 140.0).unwrap();
        let (bx, by) = h_inv.map_point(hx, hy).unwrap();
        assert!((bx - 420.0).abs() < 1e-3);
        assert!((by - 140.0).abs() < 1e-3);
    }
}
