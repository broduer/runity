//! 4x4 matrices stored in column-major order (Unity `Matrix4x4`).

use serde::{Deserialize, Serialize};
use std::ops::Mul;

use super::{Quat, Vec3, Vec4};

/// A 4x4 matrix stored in column-major order, matching Unity's `Matrix4x4`.
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mat4 {
    /// Columns of the matrix. `cols[c][r]` is row `r`, column `c`.
    pub cols: [Vec4; 4],
}

impl Default for Mat4 {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Mat4 {
    /// The identity matrix.
    pub const IDENTITY: Mat4 = Mat4 {
        cols: [
            Vec4::new(1.0, 0.0, 0.0, 0.0),
            Vec4::new(0.0, 1.0, 0.0, 0.0),
            Vec4::new(0.0, 0.0, 1.0, 0.0),
            Vec4::new(0.0, 0.0, 0.0, 1.0),
        ],
    };

    /// A matrix with every element set to zero.
    pub const ZERO: Mat4 = Mat4 {
        cols: [Vec4::ZERO; 4],
    };

    /// Returns the identity matrix.
    #[inline]
    pub fn identity() -> Self {
        Self::IDENTITY
    }

    /// Returns a matrix with every element set to zero.
    #[inline]
    pub fn zero() -> Self {
        Self::ZERO
    }

    /// Builds a matrix from four column vectors `c0`, `c1`, `c2` and `c3`.
    #[inline]
    pub fn from_cols(c0: Vec4, c1: Vec4, c2: Vec4, c3: Vec4) -> Self {
        Self {
            cols: [c0, c1, c2, c3],
        }
    }

    /// Builds a matrix from rows.
    pub fn from_rows(rows: [[f32; 4]; 4]) -> Self {
        Self::from_cols(
            Vec4::new(rows[0][0], rows[1][0], rows[2][0], rows[3][0]),
            Vec4::new(rows[0][1], rows[1][1], rows[2][1], rows[3][1]),
            Vec4::new(rows[0][2], rows[1][2], rows[2][2], rows[3][2]),
            Vec4::new(rows[0][3], rows[1][3], rows[2][3], rows[3][3]),
        )
    }

    /// Returns the element at `row` and `col` (both 0-based).
    ///
    /// Panics when `row` or `col` is out of bounds (4 or more).
    #[inline]
    pub fn get(&self, row: usize, col: usize) -> f32 {
        self.cols[col][row]
    }

    /// Sets the element at `row` and `col` (both 0-based).
    ///
    /// Panics when `row` or `col` is out of bounds (4 or more).
    #[inline]
    pub fn set(&mut self, row: usize, col: usize, value: f32) {
        self.cols[col][row] = value;
    }

    /// Returns row `row` as a vector. Panics when `row` is out of bounds (4 or more).
    #[inline]
    pub fn row(&self, row: usize) -> Vec4 {
        Vec4::new(
            self.cols[0][row],
            self.cols[1][row],
            self.cols[2][row],
            self.cols[3][row],
        )
    }

    /// Returns column `col` as a vector. Panics when `col` is out of bounds (4 or more).
    #[inline]
    pub fn col(&self, col: usize) -> Vec4 {
        self.cols[col]
    }

    /// Builds a translation matrix that moves points by `v`.
    pub fn translation(v: Vec3) -> Self {
        let mut m = Self::IDENTITY;
        m.cols[3] = Vec4::new(v.x, v.y, v.z, 1.0);
        m
    }

    /// Builds a matrix that scales the X, Y and Z axes by `v`.
    pub fn scale(v: Vec3) -> Self {
        Self::from_cols(
            Vec4::new(v.x, 0.0, 0.0, 0.0),
            Vec4::new(0.0, v.y, 0.0, 0.0),
            Vec4::new(0.0, 0.0, v.z, 0.0),
            Vec4::new(0.0, 0.0, 0.0, 1.0),
        )
    }

    /// Builds a rotation matrix from the unit quaternion `q`.
    pub fn rotation(q: Quat) -> Self {
        let r = q.rotation_matrix();
        Self::from_cols(
            Vec4::new(r[0][0], r[1][0], r[2][0], 0.0),
            Vec4::new(r[0][1], r[1][1], r[2][1], 0.0),
            Vec4::new(r[0][2], r[1][2], r[2][2], 0.0),
            Vec4::new(0.0, 0.0, 0.0, 1.0),
        )
    }

    /// Translation * Rotation * Scale.
    pub fn trs(position: Vec3, rotation: Quat, scale: Vec3) -> Self {
        let r = Mat4::rotation(rotation);
        Self::from_cols(
            Vec4::new(
                r.cols[0].x * scale.x,
                r.cols[0].y * scale.x,
                r.cols[0].z * scale.x,
                0.0,
            ),
            Vec4::new(
                r.cols[1].x * scale.y,
                r.cols[1].y * scale.y,
                r.cols[1].z * scale.y,
                0.0,
            ),
            Vec4::new(
                r.cols[2].x * scale.z,
                r.cols[2].y * scale.z,
                r.cols[2].z * scale.z,
                0.0,
            ),
            Vec4::new(position.x, position.y, position.z, 1.0),
        )
    }

    /// Left-handed perspective projection looking down +Z, depth mapped to `[0, 1]`.
    pub fn perspective_lh(fov_y_degrees: f32, aspect: f32, near: f32, far: f32) -> Self {
        let fov = fov_y_degrees.clamp(1.0, 179.0) * super::Mathf::DEG2RAD;
        let aspect = if aspect.is_finite() && aspect > 1e-4 {
            aspect
        } else {
            1.0
        };
        let near = near.max(1e-4);
        let far = far.max(near + 1e-4);
        let t = (fov * 0.5).tan().max(1e-5);
        let x = 1.0 / (aspect * t);
        let y = 1.0 / t;
        let z = far / (far - near);
        let w = -(near * far) / (far - near);
        Self::from_cols(
            Vec4::new(x, 0.0, 0.0, 0.0),
            Vec4::new(0.0, y, 0.0, 0.0),
            Vec4::new(0.0, 0.0, z, 1.0),
            Vec4::new(0.0, 0.0, w, 0.0),
        )
    }

    /// Left-handed orthographic projection looking down +Z, depth mapped to `[0, 1]`.
    pub fn orthographic_lh(
        left: f32,
        right: f32,
        bottom: f32,
        top: f32,
        near: f32,
        far: f32,
    ) -> Self {
        let rw = if (right - left).abs() < 1e-6 {
            1.0
        } else {
            1.0 / (right - left)
        };
        let rh = if (top - bottom).abs() < 1e-6 {
            1.0
        } else {
            1.0 / (top - bottom)
        };
        let depth = if (far - near).abs() < 1e-6 {
            1.0
        } else {
            1.0 / (far - near)
        };
        Self::from_cols(
            Vec4::new(2.0 * rw, 0.0, 0.0, 0.0),
            Vec4::new(0.0, 2.0 * rh, 0.0, 0.0),
            Vec4::new(0.0, 0.0, depth, 0.0),
            Vec4::new(
                -(right + left) * rw,
                -(top + bottom) * rh,
                -near * depth,
                1.0,
            ),
        )
    }

    /// Left-handed view matrix with +Z forward.
    pub fn look_at_lh(eye: Vec3, target: Vec3, up: Vec3) -> Self {
        let rot = Quat::look_rotation(target - eye, up);
        let t = Mat4::translation(-eye);
        Mat4::rotation(rot.inverse()) * t
    }

    /// Multiplies the matrix by a column vector and returns the result as a row vector.
    #[inline]
    pub fn mul_vec4(&self, v: Vec4) -> Vec4 {
        self.cols[0] * v.x + self.cols[1] * v.y + self.cols[2] * v.z + self.cols[3] * v.w
    }

    /// Transforms a point `(v, 1)` and drops W without perspective division.
    #[inline]
    pub fn mul_vec3(&self, v: Vec3) -> Vec3 {
        self.mul_vec4(Vec4::new(v.x, v.y, v.z, 1.0)).xyz()
    }

    /// Transforms a point, dividing by W when present.
    #[inline]
    pub fn transform_point(&self, v: Vec3) -> Vec3 {
        let r = self.mul_vec4(Vec4::new(v.x, v.y, v.z, 1.0));
        if r.w.abs() > 1e-12 && (r.w - 1.0).abs() > 1e-7 {
            Vec3::new(r.x / r.w, r.y / r.w, r.z / r.w)
        } else {
            r.xyz()
        }
    }

    /// Transforms a direction (ignores translation).
    #[inline]
    pub fn transform_vector(&self, v: Vec3) -> Vec3 {
        self.mul_vec4(Vec4::new(v.x, v.y, v.z, 0.0)).xyz()
    }

    /// Transforms a direction (ignoring translation) and normalizes the result.
    #[inline]
    pub fn transform_direction(&self, v: Vec3) -> Vec3 {
        self.transform_vector(v).normalized()
    }

    /// Returns the transpose of this matrix.
    pub fn transpose(&self) -> Self {
        Self::from_cols(self.row(0), self.row(1), self.row(2), self.row(3))
    }

    /// Returns the translation part stored in the fourth column.
    pub fn translation_part(&self) -> Vec3 {
        self.cols[3].xyz()
    }

    /// Returns the length of each basis column (X, Y, Z); skew is ignored.
    pub fn lossy_scale(&self) -> Vec3 {
        Vec3::new(
            self.cols[0].xyz().magnitude(),
            self.cols[1].xyz().magnitude(),
            self.cols[2].xyz().magnitude(),
        )
    }

    /// Returns the determinant of this matrix.
    pub fn determinant(&self) -> f32 {
        let m = [
            [
                self.get(0, 0),
                self.get(0, 1),
                self.get(0, 2),
                self.get(0, 3),
            ],
            [
                self.get(1, 0),
                self.get(1, 1),
                self.get(1, 2),
                self.get(1, 3),
            ],
            [
                self.get(2, 0),
                self.get(2, 1),
                self.get(2, 2),
                self.get(2, 3),
            ],
            [
                self.get(3, 0),
                self.get(3, 1),
                self.get(3, 2),
                self.get(3, 3),
            ],
        ];
        let mut det = 0.0;
        for c in 0..4 {
            let s = if c % 2 == 0 { 1.0 } else { -1.0 };
            det += s * m[0][c] * minor3(&m, 0, c).determinant3();
        }
        det
    }

    /// Returns the inverse, or `None` when the matrix is singular.
    pub fn inverse(&self) -> Option<Mat4> {
        // Gauss-Jordan elimination with partial pivoting on rows.
        let mut a = [[0.0_f64; 8]; 4];
        for r in 0..4 {
            for c in 0..4 {
                a[r][c] = self.get(r, c) as f64;
            }
            a[r][4 + r] = 1.0;
        }
        for col in 0..4 {
            let mut pivot = col;
            let mut best = a[col][col].abs();
            for r in (col + 1)..4 {
                let v = a[r][col].abs();
                if v > best {
                    best = v;
                    pivot = r;
                }
            }
            if best < 1e-12 {
                return None;
            }
            if pivot != col {
                a.swap(col, pivot);
            }
            let p = a[col][col];
            for c in 0..8 {
                a[col][c] /= p;
            }
            for r in 0..4 {
                if r == col {
                    continue;
                }
                let factor = a[r][col];
                if factor != 0.0 {
                    for c in 0..8 {
                        a[r][c] -= factor * a[col][c];
                    }
                }
            }
        }
        let mut out = Mat4::ZERO;
        for r in 0..4 {
            for c in 0..4 {
                out.set(r, c, a[r][4 + c] as f32);
            }
        }
        Some(out)
    }

    /// Returns `true` when every element is finite (not NaN or infinite).
    pub fn is_finite(&self) -> bool {
        self.cols.iter().all(|c| c.is_finite())
    }
}

fn minor3(m: &[[f32; 4]; 4], skip_row: usize, skip_col: usize) -> Mat3 {
    let mut out = Mat3 { m: [[0.0; 3]; 3] };
    let mut rr = 0;
    for r in 0..4 {
        if r == skip_row {
            continue;
        }
        let mut cc = 0;
        for c in 0..4 {
            if c == skip_col {
                continue;
            }
            out.m[rr][cc] = m[r][c];
            cc += 1;
        }
        rr += 1;
    }
    out
}

struct Mat3 {
    m: [[f32; 3]; 3],
}

impl Mat3 {
    fn determinant3(&self) -> f32 {
        let m = &self.m;
        m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
            - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
            + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
    }
}

impl Mul<Mat4> for Mat4 {
    type Output = Mat4;
    fn mul(self, rhs: Mat4) -> Mat4 {
        let c0 = self.mul_vec4(rhs.cols[0]);
        let c1 = self.mul_vec4(rhs.cols[1]);
        let c2 = self.mul_vec4(rhs.cols[2]);
        let c3 = self.mul_vec4(rhs.cols[3]);
        Mat4::from_cols(c0, c1, c2, c3)
    }
}

impl Mul<Vec4> for Mat4 {
    type Output = Vec4;
    fn mul(self, v: Vec4) -> Vec4 {
        self.mul_vec4(v)
    }
}

impl Mul<Vec3> for Mat4 {
    type Output = Vec3;
    fn mul(self, v: Vec3) -> Vec3 {
        self.mul_vec3(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Quat;

    fn assert_mat_close(a: Mat4, b: Mat4) {
        for r in 0..4 {
            for c in 0..4 {
                assert!(
                    (a.get(r, c) - b.get(r, c)).abs() < 1e-4,
                    "r{r} c{c}: {} vs {}",
                    a.get(r, c),
                    b.get(r, c)
                );
            }
        }
    }

    #[test]
    fn trs_transforms_points() {
        let m = Mat4::trs(
            Vec3::new(10.0, 0.0, 0.0),
            Quat::from_euler(Vec3::new(0.0, 90.0, 0.0)),
            Vec3::new(2.0, 2.0, 2.0),
        );
        let p = m.transform_point(Vec3::new(1.0, 0.0, 0.0));
        // Local +X scaled by 2 -> (2,0,0), yaw 90 -> (0,0,-2), + translation.
        assert!((p - Vec3::new(10.0, 0.0, -2.0)).magnitude() < 1e-4, "{p:?}");
        assert!((m.lossy_scale() - Vec3::splat(2.0)).magnitude() < 1e-4);
    }

    #[test]
    fn inverse_roundtrip() {
        let m = Mat4::trs(
            Vec3::new(3.0, -2.0, 5.0),
            Quat::from_euler(Vec3::new(20.0, 35.0, -10.0)),
            Vec3::new(1.5, 0.7, 2.0),
        );
        let inv = m.inverse().expect("invertible");
        assert_mat_close(m * inv, Mat4::IDENTITY);
        assert_mat_close(inv * m, Mat4::IDENTITY);
        let singular = Mat4::scale(Vec3::new(1.0, 0.0, 1.0));
        assert!(singular.inverse().is_none());
    }

    #[test]
    fn perspective_maps_depth() {
        let p = Mat4::perspective_lh(60.0, 16.0 / 9.0, 0.3, 100.0);
        let near = p.mul_vec4(Vec4::new(0.0, 0.0, 0.3, 1.0));
        let far = p.mul_vec4(Vec4::new(0.0, 0.0, 100.0, 1.0));
        assert!((near.z / near.w).abs() < 1e-4);
        assert!((far.z / far.w - 1.0).abs() < 1e-4);
    }

    #[test]
    fn look_at_lh_places_eye_at_origin() {
        let eye = Vec3::new(3.0, 4.0, -5.0);
        let view = Mat4::look_at_lh(eye, Vec3::ZERO, Vec3::UP);
        let origin = view.transform_point(eye);
        assert!(origin.magnitude() < 1e-4, "{origin:?}");
        let expected = (Vec3::ZERO - eye).normalized();
        let in_view = view.transform_direction(expected);
        assert!((in_view - Vec3::FORWARD).magnitude() < 1e-4, "{in_view:?}");
        let up_in_view = view.transform_direction(Vec3::UP);
        assert!(up_in_view.y > 0.0, "{up_in_view:?}");
    }

    #[test]
    fn orthographic_maps_corners() {
        let o = Mat4::orthographic_lh(-5.0, 5.0, -5.0, 5.0, 0.1, 100.0);
        let left = o.mul_vec4(Vec4::new(-5.0, 5.0, 0.1, 1.0));
        assert!((left.x + 1.0).abs() < 1e-4 && (left.y - 1.0).abs() < 1e-4 && left.z.abs() < 1e-4);
        let far = o.mul_vec4(Vec4::new(0.0, 0.0, 100.0, 1.0));
        assert!((far.z - 1.0).abs() < 1e-4);
    }
}
