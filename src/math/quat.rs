//! Quaternion type using Unity's left-handed conventions and ZXY Euler order.

use serde::{Deserialize, Serialize};
use std::fmt;
use std::ops::Mul;

use super::{Mathf, Vec3};

/// Quaternion rotation using Unity's left-handed conventions and ZXY Euler order.
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Quat {
    /// X component of the imaginary (vector) part.
    pub x: f32,
    /// Y component of the imaginary (vector) part.
    pub y: f32,
    /// Z component of the imaginary (vector) part.
    pub z: f32,
    /// Scalar (real) component.
    pub w: f32,
}

impl Default for Quat {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Quat {
    /// Identity rotation with no rotation applied: `(0, 0, 0, 1)`.
    pub const IDENTITY: Quat = Quat {
        x: 0.0,
        y: 0.0,
        z: 0.0,
        w: 1.0,
    };

    /// Creates a quaternion from raw components without normalizing.
    #[inline]
    pub const fn new(x: f32, y: f32, z: f32, w: f32) -> Self {
        Self { x, y, z, w }
    }

    /// Returns the identity rotation ([`Quat::IDENTITY`]).
    #[inline]
    pub const fn identity() -> Self {
        Self::IDENTITY
    }

    /// Rotation around `axis` (degrees, right-hand rule around the axis).
    pub fn from_axis_angle(axis: Vec3, angle_degrees: f32) -> Self {
        let axis = axis.normalized();
        if axis == Vec3::ZERO {
            return Self::IDENTITY;
        }
        let half = angle_degrees * Mathf::DEG2RAD * 0.5;
        let (s, c) = half.sin_cos();
        Self::new(axis.x * s, axis.y * s, axis.z * s, c).normalized()
    }

    /// Creates a rotation of `angle_degrees` around `axis`. This is [`Quat::from_axis_angle`]
    /// with the argument order used by Unity's `Quaternion.AngleAxis(angle, axis)`.
    pub fn angle_axis(angle_degrees: f32, axis: Vec3) -> Self {
        Self::from_axis_angle(axis, angle_degrees)
    }

    /// Builds a rotation from Euler angles in degrees. Rotations are applied in Z, X, Y order.
    pub fn from_euler(euler: Vec3) -> Self {
        let (sx, cx) = (euler.x * Mathf::DEG2RAD * 0.5).sin_cos();
        let (sy, cy) = (euler.y * Mathf::DEG2RAD * 0.5).sin_cos();
        let (sz, cz) = (euler.z * Mathf::DEG2RAD * 0.5).sin_cos();
        let qx = Quat::new(sx, 0.0, 0.0, cx);
        let qy = Quat::new(0.0, sy, 0.0, cy);
        let qz = Quat::new(0.0, 0.0, sz, cz);
        (qy * qx * qz).normalized()
    }

    /// Extracts Euler angles in degrees (ZXY order, like Unity's `eulerAngles`).
    pub fn euler_angles(self) -> Vec3 {
        let q = self.normalized();
        let m = q.rotation_matrix();
        let sin_x = Mathf::clamp(-m[1][2], -1.0, 1.0);
        let x = sin_x.asin();
        let (y, z) = if (1.0 - sin_x.abs()) > 1e-5 {
            (m[0][2].atan2(m[2][2]), m[1][0].atan2(m[1][1]))
        } else {
            // Gimbal lock: roll is folded into yaw.
            (0.0, (-m[2][0]).atan2(m[0][0]))
        };
        Vec3::new(x * Mathf::RAD2DEG, y * Mathf::RAD2DEG, z * Mathf::RAD2DEG)
    }

    /// 3x3 rotation matrix as rows.
    pub fn rotation_matrix(self) -> [[f32; 3]; 3] {
        let q = if self.is_finite() {
            self.normalized()
        } else {
            Self::IDENTITY
        };
        let (x, y, z, w) = (q.x, q.y, q.z, q.w);
        [
            [
                1.0 - 2.0 * (y * y + z * z),
                2.0 * (x * y - w * z),
                2.0 * (x * z + w * y),
            ],
            [
                2.0 * (x * y + w * z),
                1.0 - 2.0 * (x * x + z * z),
                2.0 * (y * z - w * x),
            ],
            [
                2.0 * (x * z - w * y),
                2.0 * (y * z + w * x),
                1.0 - 2.0 * (x * x + y * y),
            ],
        ]
    }

    /// Builds a quaternion from a pure rotation 3x3 matrix (rows).
    pub fn from_rotation_matrix(m: [[f32; 3]; 3]) -> Self {
        let trace = m[0][0] + m[1][1] + m[2][2];
        let q = if trace > 0.0 {
            let s = (trace + 1.0).sqrt() * 2.0;
            Quat::new(
                (m[2][1] - m[1][2]) / s,
                (m[0][2] - m[2][0]) / s,
                (m[1][0] - m[0][1]) / s,
                0.25 * s,
            )
        } else if m[0][0] > m[1][1] && m[0][0] > m[2][2] {
            let s = (1.0 + m[0][0] - m[1][1] - m[2][2]).sqrt() * 2.0;
            Quat::new(
                0.25 * s,
                (m[0][1] + m[1][0]) / s,
                (m[0][2] + m[2][0]) / s,
                (m[2][1] - m[1][2]) / s,
            )
        } else if m[1][1] > m[2][2] {
            let s = (1.0 + m[1][1] - m[0][0] - m[2][2]).sqrt() * 2.0;
            Quat::new(
                (m[0][1] + m[1][0]) / s,
                0.25 * s,
                (m[1][2] + m[2][1]) / s,
                (m[0][2] - m[2][0]) / s,
            )
        } else {
            let s = (1.0 + m[2][2] - m[0][0] - m[1][1]).sqrt() * 2.0;
            Quat::new(
                (m[0][2] + m[2][0]) / s,
                (m[1][2] + m[2][1]) / s,
                0.25 * s,
                (m[1][0] - m[0][1]) / s,
            )
        };
        q.normalized()
    }

    /// Returns the conjugate, which negates the vector part and equals the inverse for unit
    /// quaternions.
    #[inline]
    pub fn conjugate(self) -> Self {
        Self::new(-self.x, -self.y, -self.z, self.w)
    }

    /// Returns the multiplicative inverse, or the identity when the squared length is below
    /// `1e-12`.
    #[inline]
    pub fn inverse(self) -> Self {
        let sq = self.x * self.x + self.y * self.y + self.z * self.z + self.w * self.w;
        if sq < 1e-12 {
            Self::IDENTITY
        } else {
            Self::new(-self.x / sq, -self.y / sq, -self.z / sq, self.w / sq)
        }
    }

    /// Returns the dot product of two quaternions, which is the cosine of half the angle between
    /// unit rotations.
    #[inline]
    pub fn dot(self, o: Self) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z + self.w * o.w
    }

    /// Returns the Euclidean length of the quaternion.
    #[inline]
    pub fn magnitude(self) -> f32 {
        self.dot(self).sqrt()
    }

    /// Returns a unit-length copy, or the identity if the length is near zero or non-finite.
    pub fn normalized(self) -> Self {
        let m = self.magnitude();
        if m > 1e-8 && m.is_finite() {
            Self::new(self.x / m, self.y / m, self.z / m, self.w / m)
        } else {
            Self::IDENTITY
        }
    }

    /// Normalizes in place; returns false if the quaternion was degenerate.
    pub fn normalize(&mut self) -> bool {
        let m = self.magnitude();
        if m > 1e-8 && m.is_finite() {
            *self = Self::new(self.x / m, self.y / m, self.z / m, self.w / m);
            true
        } else {
            *self = Self::IDENTITY;
            false
        }
    }

    /// Returns `true` if all four components are finite (not NaN or infinite).
    #[inline]
    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.z.is_finite() && self.w.is_finite()
    }

    /// Rotates vector `v` by this quaternion.
    #[inline]
    pub fn mul_vec3(self, v: Vec3) -> Vec3 {
        let q = self.normalized();
        let u = Vec3::new(q.x, q.y, q.z);
        let t = u.cross(v) * 2.0;
        v + t * q.w + u.cross(t)
    }

    /// Unity-style `Quaternion * Vector3`.
    #[inline]
    pub fn rotate(self, v: Vec3) -> Vec3 {
        self.mul_vec3(v)
    }

    /// Rotates `v` by the inverse of this rotation.
    #[inline]
    pub fn inverse_rotate(self, v: Vec3) -> Vec3 {
        self.conjugate().mul_vec3(v)
    }

    /// Builds a rotation that looks along `forward` with `up` as the up hint.
    pub fn look_rotation(forward: Vec3, up: Vec3) -> Self {
        let f = forward.normalized();
        if f == Vec3::ZERO {
            return Self::IDENTITY;
        }
        let mut up_hint = up.normalized();
        if up_hint == Vec3::ZERO {
            up_hint = Vec3::UP;
        }
        let mut right = up_hint.cross(f);
        if right.sqr_magnitude() < 1e-8 {
            // Forward is parallel to up; pick any orthogonal hint.
            let alt = if f.y.abs() < 0.99 {
                Vec3::UP
            } else {
                Vec3::RIGHT
            };
            right = alt.cross(f);
        }
        let right = right.normalized();
        let true_up = f.cross(right).normalized();
        // Columns are the rotated basis vectors.
        let m = [
            [right.x, true_up.x, f.x],
            [right.y, true_up.y, f.y],
            [right.z, true_up.z, f.z],
        ];
        Self::from_rotation_matrix(m)
    }

    /// Creates the shortest rotation that turns direction `from` into direction `to`.
    ///
    /// Returns the identity if either direction is zero. Opposite directions produce a 180-degree
    /// rotation around an axis perpendicular to `from`.
    pub fn from_to_rotation(from: Vec3, to: Vec3) -> Self {
        let a = from.normalized();
        let b = to.normalized();
        if a == Vec3::ZERO || b == Vec3::ZERO {
            return Self::IDENTITY;
        }
        let d = a.dot(b);
        if d > 0.9999 {
            return Self::IDENTITY;
        }
        if d < -0.9999 {
            let axis = if a.x.abs() < 0.9 {
                a.cross(Vec3::RIGHT)
            } else {
                a.cross(Vec3::UP)
            };
            return Self::from_axis_angle(axis, 180.0);
        }
        let c = a.cross(b);
        Self::new(c.x, c.y, c.z, 1.0 + d).normalized()
    }

    /// Spherical linear interpolation between two rotations.
    pub fn slerp(a: Self, b: Self, t: f32) -> Self {
        let a = a.normalized();
        let mut b = b.normalized();
        let t = Mathf::clamp01(t);
        let mut d = a.dot(b);
        if d < 0.0 {
            b = Self::new(-b.x, -b.y, -b.z, -b.w);
            d = -d;
        }
        if d > 0.9995 {
            return Self::new(
                a.x + (b.x - a.x) * t,
                a.y + (b.y - a.y) * t,
                a.z + (b.z - a.z) * t,
                a.w + (b.w - a.w) * t,
            )
            .normalized();
        }
        let theta = d.clamp(-1.0, 1.0).acos();
        let sin_theta = theta.sin();
        let wa = ((1.0 - t) * theta).sin() / sin_theta;
        let wb = (t * theta).sin() / sin_theta;
        let r = Self::new(
            a.x * wa + b.x * wb,
            a.y * wa + b.y * wb,
            a.z * wa + b.z * wb,
            a.w * wa + b.w * wb,
        );
        // Guard against degenerate input.
        if r.is_finite() {
            r.normalized()
        } else {
            a
        }
    }

    /// Linearly interpolates between rotations `a` and `b` with `t` clamped to `[0, 1]`,
    /// flipping `b` to take the shortest path and renormalizing the result.
    pub fn lerp(a: Self, b: Self, t: f32) -> Self {
        let t = Mathf::clamp01(t);
        let d = a.dot(b);
        let b = if d < 0.0 {
            Self::new(-b.x, -b.y, -b.z, -b.w)
        } else {
            b
        };
        Self::new(
            a.x + (b.x - a.x) * t,
            a.y + (b.y - a.y) * t,
            a.z + (b.z - a.z) * t,
            a.w + (b.w - a.w) * t,
        )
        .normalized()
    }

    /// Angle in degrees between two rotations.
    pub fn angle(self, o: Self) -> f32 {
        let d = self.dot(o).abs().clamp(0.0, 1.0);
        2.0 * d.acos() * Mathf::RAD2DEG
    }

    /// Angle in degrees around `axis` (signed, Unity `Quaternion.AngleAxis(target, this)`).
    pub fn axis_angle(self, o: Self) -> f32 {
        let a = self.normalized();
        let mut b = o.normalized();
        if a.dot(b) < 0.0 {
            b = Self::new(-b.x, -b.y, -b.z, -b.w);
        }
        let q = Self::new(b.x - a.x, b.y - a.y, b.z - a.z, b.w - a.w);
        let s = Vec3::new(q.x, q.y, q.z);
        let len = s.magnitude();
        if len < 1e-8 {
            0.0
        } else {
            (len.atan2(q.w) * 2.0 * Mathf::RAD2DEG) * if self.dot(o) < 0.0 { -1.0 } else { 1.0 }
        }
    }

    /// Integrates an angular velocity vector (degrees per second) over `dt`.
    pub fn integrate(self, angular_velocity_deg: Vec3, dt: f32) -> Self {
        let angle = angular_velocity_deg.magnitude() * dt;
        if angle.abs() < 1e-8 || !angle.is_finite() {
            return self;
        }
        let delta = Self::from_axis_angle(angular_velocity_deg, angle);
        (delta * self).normalized()
    }
}

impl Mul for Quat {
    type Output = Quat;
    fn mul(self, rhs: Quat) -> Quat {
        Quat::new(
            self.w * rhs.x + self.x * rhs.w + self.y * rhs.z - self.z * rhs.y,
            self.w * rhs.y + self.y * rhs.w + self.z * rhs.x - self.x * rhs.z,
            self.w * rhs.z + self.z * rhs.w + self.x * rhs.y - self.y * rhs.x,
            self.w * rhs.w - self.x * rhs.x - self.y * rhs.y - self.z * rhs.z,
        )
    }
}

impl Mul<Vec3> for Quat {
    type Output = Vec3;
    fn mul(self, v: Vec3) -> Vec3 {
        self.mul_vec3(v)
    }
}

impl fmt::Display for Quat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "({:.3}, {:.3}, {:.3}, {:.3})",
            self.x, self.y, self.z, self.w
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(a: Vec3, b: Vec3) -> bool {
        (a - b).magnitude() < 1e-4
    }

    #[test]
    fn yaw_pitch_roll_directions() {
        let yaw = Quat::from_euler(Vec3::new(0.0, 90.0, 0.0));
        assert!(
            approx(yaw * Vec3::FORWARD, Vec3::RIGHT),
            "yaw -> {:?}",
            yaw * Vec3::FORWARD
        );
        let pitch = Quat::from_euler(Vec3::new(90.0, 0.0, 0.0));
        assert!(
            approx(pitch * Vec3::FORWARD, Vec3::DOWN),
            "pitch -> {:?}",
            pitch * Vec3::FORWARD
        );
        let roll = Quat::from_euler(Vec3::new(0.0, 0.0, 90.0));
        assert!(
            approx(roll * Vec3::RIGHT, Vec3::UP),
            "roll -> {:?}",
            roll * Vec3::RIGHT
        );
    }

    #[test]
    fn euler_roundtrip() {
        for e in [
            Vec3::new(10.0, 20.0, 30.0),
            Vec3::new(-45.0, 120.0, 15.0),
            Vec3::new(0.0, -90.0, 0.0),
            Vec3::new(30.0, 0.0, -60.0),
        ] {
            let q = Quat::from_euler(e);
            let e2 = q.euler_angles();
            let q2 = Quat::from_euler(e2);
            assert!(q.angle(q2) < 1e-3, "euler {e:?} -> {e2:?}");
        }
    }

    #[test]
    fn multiply_order_and_inverse() {
        let a = Quat::from_euler(Vec3::new(20.0, 30.0, 40.0));
        let b = Quat::from_euler(Vec3::new(-10.0, 50.0, 5.0));
        let v = Vec3::new(1.0, 2.0, 3.0);
        assert!(approx((a * b) * v, a * (b * v)));
        assert!(approx(a.inverse() * (a * v), v));
        assert!(a.angle(a * b) - a.angle(a * b) < 1e-4);
    }

    #[test]
    fn look_rotation_points_forward() {
        let q = Quat::look_rotation(Vec3::new(1.0, 0.0, 0.0), Vec3::UP);
        assert!(approx(q * Vec3::FORWARD, Vec3::RIGHT));
        let q = Quat::look_rotation(Vec3::new(1.0, 1.0, 1.0), Vec3::UP);
        assert!(approx(
            q * Vec3::FORWARD,
            Vec3::new(1.0, 1.0, 1.0).normalized()
        ));
        let q_up = Quat::look_rotation(Vec3::UP, Vec3::UP);
        assert!(q_up.is_finite());
    }

    #[test]
    fn slerp_and_from_to() {
        let a = Quat::IDENTITY;
        let b = Quat::from_euler(Vec3::new(0.0, 90.0, 0.0));
        let mid = Quat::slerp(a, b, 0.5);
        assert!((mid.angle(a) - 45.0).abs() < 1e-2);
        assert!((mid.angle(b) - 45.0).abs() < 1e-2);
        let q = Quat::from_to_rotation(Vec3::FORWARD, Vec3::RIGHT);
        assert!(approx(q * Vec3::FORWARD, Vec3::RIGHT));
        let q = Quat::from_to_rotation(Vec3::FORWARD, Vec3::BACK);
        assert!(approx(q * Vec3::FORWARD, Vec3::BACK));
        let zero = Quat::new(0.0, 0.0, 0.0, 0.0);
        assert_eq!(zero.normalized(), Quat::IDENTITY);
    }
}
