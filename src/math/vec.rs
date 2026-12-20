//! 2D, 3D and 4D vector types.

use serde::{Deserialize, Serialize};
use std::fmt;
use std::ops::{
    Add, AddAssign, Div, DivAssign, Index, IndexMut, Mul, MulAssign, Neg, Sub, SubAssign,
};

use super::Mathf;

/// A 2D vector (Unity `Vector2`).
#[derive(Copy, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Vec2 {
    /// Horizontal component.
    pub x: f32,
    /// Vertical component.
    pub y: f32,
}

impl Vec2 {
    /// The `(0, 0)` vector.
    pub const ZERO: Vec2 = Vec2 { x: 0.0, y: 0.0 };
    /// The `(1, 1)` vector.
    pub const ONE: Vec2 = Vec2 { x: 1.0, y: 1.0 };
    /// Unit vector pointing up: `(0, 1)`.
    pub const UP: Vec2 = Vec2 { x: 0.0, y: 1.0 };
    /// Unit vector pointing down: `(0, -1)`.
    pub const DOWN: Vec2 = Vec2 { x: 0.0, y: -1.0 };
    /// Unit vector pointing left: `(-1, 0)`.
    pub const LEFT: Vec2 = Vec2 { x: -1.0, y: 0.0 };
    /// Unit vector pointing right: `(1, 0)`.
    pub const RIGHT: Vec2 = Vec2 { x: 1.0, y: 0.0 };

    /// Creates a vector from `x` and `y` components.
    #[inline]
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    /// Creates a vector with both components set to `v`.
    #[inline]
    pub fn splat(v: f32) -> Self {
        Self { x: v, y: v }
    }

    /// Dot product of `self` and `o`.
    #[inline]
    pub fn dot(self, o: Self) -> f32 {
        self.x * o.x + self.y * o.y
    }

    /// Squared length. Faster than [`Self::magnitude`] because it avoids the square root.
    #[inline]
    pub fn sqr_magnitude(self) -> f32 {
        self.dot(self)
    }

    /// Length (Euclidean norm) of the vector.
    #[inline]
    pub fn magnitude(self) -> f32 {
        self.sqr_magnitude().sqrt()
    }

    /// Returns a vector with the same direction and length `1`, or [`Self::ZERO`] when the length
    /// is below `1e-8`.
    #[inline]
    pub fn normalized(self) -> Self {
        let len = self.magnitude();
        if len > 1e-8 {
            self / len
        } else {
            Self::ZERO
        }
    }

    /// Normalizes in place and returns the previous length.
    #[inline]
    pub fn normalize(&mut self) -> f32 {
        let len = self.magnitude();
        if len > 1e-8 {
            *self = *self / len;
        } else {
            *self = Self::ZERO;
        }
        len
    }

    /// Euclidean distance between `self` and `o`.
    #[inline]
    pub fn distance(self, o: Self) -> f32 {
        (self - o).magnitude()
    }

    /// Linearly interpolates from `a` to `b`, with `t` clamped to `0..=1`.
    #[inline]
    pub fn lerp(a: Self, b: Self, t: f32) -> Self {
        let t = Mathf::clamp01(t);
        a + (b - a) * t
    }

    /// Linearly interpolates from `a` to `b` without clamping `t`.
    #[inline]
    pub fn lerp_unclamped(a: Self, b: Self, t: f32) -> Self {
        a + (b - a) * t
    }

    /// When the length exceeds `max`, scales the vector to length `max` while keeping its
    /// direction. `max` is expected to be non-negative.
    #[inline]
    pub fn clamp_magnitude(self, max: f32) -> Self {
        let sq = self.sqr_magnitude();
        if sq > max * max && sq > 0.0 {
            self * (max / sq.sqrt())
        } else {
            self
        }
    }

    /// Rotates the vector 90 degrees counter-clockwise.
    #[inline]
    pub fn perp(self) -> Self {
        Self::new(-self.y, self.x)
    }

    /// Creates a unit vector pointing at `radians` (`(cos, sin)`).
    #[inline]
    pub fn from_angle(radians: f32) -> Self {
        Self::new(radians.cos(), radians.sin())
    }

    /// Angle of the vector in radians, measured counter-clockwise from the +X axis (`atan2(y, x)`).
    #[inline]
    pub fn angle(self) -> f32 {
        self.y.atan2(self.x)
    }

    /// Returns `true` when both components are finite (not NaN or infinite).
    #[inline]
    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }

    /// Returns `true` when both components differ from `o` by less than `1e-4`.
    #[inline]
    pub fn approx(self, o: Self) -> bool {
        (self.x - o.x).abs() < 1e-4 && (self.y - o.y).abs() < 1e-4
    }
}

impl Add for Vec2 {
    type Output = Vec2;
    fn add(self, o: Vec2) -> Vec2 {
        Vec2::new(self.x + o.x, self.y + o.y)
    }
}
impl Sub for Vec2 {
    type Output = Vec2;
    fn sub(self, o: Vec2) -> Vec2 {
        Vec2::new(self.x - o.x, self.y - o.y)
    }
}
impl Mul<f32> for Vec2 {
    type Output = Vec2;
    fn mul(self, s: f32) -> Vec2 {
        Vec2::new(self.x * s, self.y * s)
    }
}
impl Div<f32> for Vec2 {
    type Output = Vec2;
    fn div(self, s: f32) -> Vec2 {
        if s == 0.0 {
            Vec2::ZERO
        } else {
            Vec2::new(self.x / s, self.y / s)
        }
    }
}
impl Neg for Vec2 {
    type Output = Vec2;
    fn neg(self) -> Vec2 {
        Vec2::new(-self.x, -self.y)
    }
}
impl AddAssign for Vec2 {
    fn add_assign(&mut self, o: Vec2) {
        self.x += o.x;
        self.y += o.y;
    }
}
impl SubAssign for Vec2 {
    fn sub_assign(&mut self, o: Vec2) {
        self.x -= o.x;
        self.y -= o.y;
    }
}
impl MulAssign<f32> for Vec2 {
    fn mul_assign(&mut self, s: f32) {
        self.x *= s;
        self.y *= s;
    }
}
impl fmt::Display for Vec2 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "({:.3}, {:.3})", self.x, self.y)
    }
}

/// A 3D vector (Unity `Vector3`).
#[derive(Copy, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Vec3 {
    /// X component (right/left axis).
    pub x: f32,
    /// Y component (up/down axis).
    pub y: f32,
    /// Z component (forward/back axis).
    pub z: f32,
}

impl Vec3 {
    /// The `(0, 0, 0)` vector.
    pub const ZERO: Vec3 = Vec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    /// The `(1, 1, 1)` vector.
    pub const ONE: Vec3 = Vec3 {
        x: 1.0,
        y: 1.0,
        z: 1.0,
    };
    /// Unit vector pointing up: `(0, 1, 0)`.
    pub const UP: Vec3 = Vec3 {
        x: 0.0,
        y: 1.0,
        z: 0.0,
    };
    /// Unit vector pointing down: `(0, -1, 0)`.
    pub const DOWN: Vec3 = Vec3 {
        x: 0.0,
        y: -1.0,
        z: 0.0,
    };
    /// Unit vector pointing left: `(-1, 0, 0)`.
    pub const LEFT: Vec3 = Vec3 {
        x: -1.0,
        y: 0.0,
        z: 0.0,
    };
    /// Unit vector pointing right: `(1, 0, 0)`.
    pub const RIGHT: Vec3 = Vec3 {
        x: 1.0,
        y: 0.0,
        z: 0.0,
    };
    /// Unit vector pointing forward (+Z): `(0, 0, 1)`.
    pub const FORWARD: Vec3 = Vec3 {
        x: 0.0,
        y: 0.0,
        z: 1.0,
    };
    /// Unit vector pointing back (-Z): `(0, 0, -1)`.
    pub const BACK: Vec3 = Vec3 {
        x: 0.0,
        y: 0.0,
        z: -1.0,
    };

    /// Creates a vector from `x`, `y` and `z` components.
    #[inline]
    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    /// Creates a vector from `[x, y, z]` array components.
    #[inline]
    pub const fn from_array(a: [f32; 3]) -> Self {
        Self {
            x: a[0],
            y: a[1],
            z: a[2],
        }
    }

    /// Returns the components as `[x, y, z]`.
    #[inline]
    pub const fn to_array(self) -> [f32; 3] {
        [self.x, self.y, self.z]
    }

    /// Creates a vector with all three components set to `v`.
    #[inline]
    pub fn splat(v: f32) -> Self {
        Self::new(v, v, v)
    }

    /// Dot product of `self` and `o`.
    #[inline]
    pub fn dot(self, o: Self) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }

    /// Cross product `self x o`, a vector perpendicular to both inputs.
    #[inline]
    pub fn cross(self, o: Self) -> Self {
        Self::new(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }

    /// Squared length. Faster than [`Self::magnitude`] because it avoids the square root.
    #[inline]
    pub fn sqr_magnitude(self) -> f32 {
        self.dot(self)
    }

    /// Length (Euclidean norm) of the vector.
    #[inline]
    pub fn magnitude(self) -> f32 {
        self.sqr_magnitude().sqrt()
    }

    /// Returns a vector with the same direction and length `1`, or [`Self::ZERO`] when the length
    /// is below `1e-8` or not finite.
    #[inline]
    pub fn normalized(self) -> Self {
        let len = self.magnitude();
        if len > 1e-8 && len.is_finite() {
            self / len
        } else {
            Self::ZERO
        }
    }

    /// Normalizes in place and returns the previous length.
    #[inline]
    pub fn normalize(&mut self) -> f32 {
        let len = self.magnitude();
        if len > 1e-8 && len.is_finite() {
            *self = *self / len;
        } else {
            *self = Self::ZERO;
        }
        len
    }

    /// Euclidean distance between `self` and `o`.
    #[inline]
    pub fn distance(self, o: Self) -> f32 {
        (self - o).magnitude()
    }

    /// Multiplies each component of `self` by the matching component of `o` (component-wise scale).
    #[inline]
    pub fn scale(self, o: Self) -> Self {
        Self::new(self.x * o.x, self.y * o.y, self.z * o.z)
    }

    /// Linearly interpolates from `a` to `b`, with `t` clamped to `0..=1`.
    #[inline]
    pub fn lerp(a: Self, b: Self, t: f32) -> Self {
        let t = Mathf::clamp01(t);
        a + (b - a) * t
    }

    /// Linearly interpolates from `a` to `b` without clamping `t`.
    #[inline]
    pub fn lerp_unclamped(a: Self, b: Self, t: f32) -> Self {
        a + (b - a) * t
    }

    /// Returns a vector holding the component-wise minimum of `self` and `o`.
    #[inline]
    pub fn min(self, o: Self) -> Self {
        Self::new(self.x.min(o.x), self.y.min(o.y), self.z.min(o.z))
    }

    /// Returns a vector holding the component-wise maximum of `self` and `o`.
    #[inline]
    pub fn max(self, o: Self) -> Self {
        Self::new(self.x.max(o.x), self.y.max(o.y), self.z.max(o.z))
    }

    /// Returns a vector with the absolute value of each component.
    #[inline]
    pub fn abs(self) -> Self {
        Self::new(self.x.abs(), self.y.abs(), self.z.abs())
    }

    /// Clamps each component to the `min..=max` range.
    #[inline]
    pub fn clamp(self, min: Self, max: Self) -> Self {
        self.min(max).max(min)
    }

    /// When the length exceeds `max`, scales the vector to length `max` while keeping its
    /// direction. `max` is expected to be non-negative.
    #[inline]
    pub fn clamp_magnitude(self, max: f32) -> Self {
        let sq = self.sqr_magnitude();
        if sq > max * max && sq > 0.0 {
            self * (max / sq.sqrt())
        } else {
            self
        }
    }

    /// Projects `self` onto `onto` (vector projection). Returns [`Self::ZERO`] when `onto` has
    /// near-zero length.
    #[inline]
    pub fn project(self, onto: Self) -> Self {
        let d = onto.dot(onto);
        if d.abs() < 1e-12 {
            Self::ZERO
        } else {
            onto * (self.dot(onto) / d)
        }
    }

    /// Projects `self` onto the plane with the given `normal` (assumed normalized).
    #[inline]
    pub fn project_on_plane(self, normal: Self) -> Self {
        self - normal * self.dot(normal)
    }

    /// Reflects `self` across a plane with the given `normal` (assumed normalized).
    #[inline]
    pub fn reflect(self, normal: Self) -> Self {
        self - normal * (2.0 * self.dot(normal))
    }

    /// Angle in degrees between two directions.
    #[inline]
    pub fn angle(self, o: Self) -> f32 {
        let denom = self.magnitude() * o.magnitude();
        if denom < 1e-8 {
            0.0
        } else {
            Mathf::clamp(self.dot(o) / denom, -1.0, 1.0).acos() * Mathf::RAD2DEG
        }
    }

    /// Moves `self` toward `target` by at most `max_delta`, without overshooting.
    #[inline]
    pub fn move_towards(self, target: Self, max_delta: f32) -> Self {
        let delta = target - self;
        let dist = delta.magnitude();
        if dist <= max_delta || dist < 1e-8 {
            target
        } else {
            self + delta / dist * max_delta
        }
    }

    /// Returns `true` when all three components are finite (not NaN or infinite).
    #[inline]
    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.z.is_finite()
    }

    /// Returns `true` when all components differ from `o` by less than `1e-4`.
    #[inline]
    pub fn approx(self, o: Self) -> bool {
        (self.x - o.x).abs() < 1e-4 && (self.y - o.y).abs() < 1e-4 && (self.z - o.z).abs() < 1e-4
    }
}

impl Index<usize> for Vec3 {
    type Output = f32;
    fn index(&self, i: usize) -> &f32 {
        match i {
            0 => &self.x,
            1 => &self.y,
            2 => &self.z,
            _ => panic!("Vec3 index out of range: {i}"),
        }
    }
}

impl IndexMut<usize> for Vec3 {
    fn index_mut(&mut self, i: usize) -> &mut f32 {
        match i {
            0 => &mut self.x,
            1 => &mut self.y,
            2 => &mut self.z,
            _ => panic!("Vec3 index out of range: {i}"),
        }
    }
}

impl From<[f32; 3]> for Vec3 {
    fn from(a: [f32; 3]) -> Self {
        Self::from_array(a)
    }
}

impl From<Vec3> for [f32; 3] {
    fn from(v: Vec3) -> Self {
        v.to_array()
    }
}

impl Add for Vec3 {
    type Output = Vec3;
    fn add(self, o: Vec3) -> Vec3 {
        Vec3::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}
impl Sub for Vec3 {
    type Output = Vec3;
    fn sub(self, o: Vec3) -> Vec3 {
        Vec3::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}
impl Mul<f32> for Vec3 {
    type Output = Vec3;
    fn mul(self, s: f32) -> Vec3 {
        Vec3::new(self.x * s, self.y * s, self.z * s)
    }
}
impl Div<f32> for Vec3 {
    type Output = Vec3;
    fn div(self, s: f32) -> Vec3 {
        if s == 0.0 {
            Vec3::ZERO
        } else {
            Vec3::new(self.x / s, self.y / s, self.z / s)
        }
    }
}
impl Neg for Vec3 {
    type Output = Vec3;
    fn neg(self) -> Vec3 {
        Vec3::new(-self.x, -self.y, -self.z)
    }
}
impl AddAssign for Vec3 {
    fn add_assign(&mut self, o: Vec3) {
        self.x += o.x;
        self.y += o.y;
        self.z += o.z;
    }
}
impl SubAssign for Vec3 {
    fn sub_assign(&mut self, o: Vec3) {
        self.x -= o.x;
        self.y -= o.y;
        self.z -= o.z;
    }
}
impl MulAssign<f32> for Vec3 {
    fn mul_assign(&mut self, s: f32) {
        self.x *= s;
        self.y *= s;
        self.z *= s;
    }
}
impl DivAssign<f32> for Vec3 {
    fn div_assign(&mut self, s: f32) {
        if s != 0.0 {
            self.x /= s;
            self.y /= s;
            self.z /= s;
        }
    }
}
impl fmt::Display for Vec3 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "({:.3}, {:.3}, {:.3})", self.x, self.y, self.z)
    }
}

/// A 4D vector (Unity `Vector4` / `Vector4` is also used for homogeneous coordinates and colors).
#[derive(Copy, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Vec4 {
    /// X component.
    pub x: f32,
    /// Y component.
    pub y: f32,
    /// Z component.
    pub z: f32,
    /// W component (often a homogeneous coordinate or alpha value).
    pub w: f32,
}

impl Vec4 {
    /// The `(0, 0, 0, 0)` vector.
    pub const ZERO: Vec4 = Vec4 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
        w: 0.0,
    };
    /// The `(1, 1, 1, 1)` vector.
    pub const ONE: Vec4 = Vec4 {
        x: 1.0,
        y: 1.0,
        z: 1.0,
        w: 1.0,
    };

    /// Creates a vector from `x`, `y`, `z` and `w` components.
    #[inline]
    pub const fn new(x: f32, y: f32, z: f32, w: f32) -> Self {
        Self { x, y, z, w }
    }

    /// Creates a vector with all four components set to `v`.
    #[inline]
    pub fn splat(v: f32) -> Self {
        Self::new(v, v, v, v)
    }

    /// Returns the `x`, `y` and `z` components as a [`Vec3`].
    #[inline]
    pub fn xyz(self) -> Vec3 {
        Vec3::new(self.x, self.y, self.z)
    }

    /// Dot product of `self` and `o`.
    #[inline]
    pub fn dot(self, o: Self) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z + self.w * o.w
    }

    /// Linearly interpolates from `a` to `b`, with `t` clamped to `0..=1`.
    #[inline]
    pub fn lerp(a: Self, b: Self, t: f32) -> Self {
        let t = Mathf::clamp01(t);
        a + (b - a) * t
    }

    /// Returns `true` when all four components are finite (not NaN or infinite).
    #[inline]
    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.z.is_finite() && self.w.is_finite()
    }
}

impl Index<usize> for Vec4 {
    type Output = f32;
    fn index(&self, i: usize) -> &f32 {
        match i {
            0 => &self.x,
            1 => &self.y,
            2 => &self.z,
            3 => &self.w,
            _ => panic!("Vec4 index out of range: {i}"),
        }
    }
}

impl IndexMut<usize> for Vec4 {
    fn index_mut(&mut self, i: usize) -> &mut f32 {
        match i {
            0 => &mut self.x,
            1 => &mut self.y,
            2 => &mut self.z,
            3 => &mut self.w,
            _ => panic!("Vec4 index out of range: {i}"),
        }
    }
}

impl Add for Vec4 {
    type Output = Vec4;
    fn add(self, o: Vec4) -> Vec4 {
        Vec4::new(self.x + o.x, self.y + o.y, self.z + o.z, self.w + o.w)
    }
}
impl Sub for Vec4 {
    type Output = Vec4;
    fn sub(self, o: Vec4) -> Vec4 {
        Vec4::new(self.x - o.x, self.y - o.y, self.z - o.z, self.w - o.w)
    }
}
impl Mul<f32> for Vec4 {
    type Output = Vec4;
    fn mul(self, s: f32) -> Vec4 {
        Vec4::new(self.x * s, self.y * s, self.z * s, self.w * s)
    }
}
impl Div<f32> for Vec4 {
    type Output = Vec4;
    fn div(self, s: f32) -> Vec4 {
        if s == 0.0 {
            Vec4::ZERO
        } else {
            Vec4::new(self.x / s, self.y / s, self.z / s, self.w / s)
        }
    }
}
impl Neg for Vec4 {
    type Output = Vec4;
    fn neg(self) -> Vec4 {
        Vec4::new(-self.x, -self.y, -self.z, -self.w)
    }
}
impl fmt::Display for Vec4 {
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

    #[test]
    fn vec3_basics() {
        let a = Vec3::new(1.0, 2.0, 3.0);
        let b = Vec3::new(4.0, 5.0, 6.0);
        assert_eq!(a + b, Vec3::new(5.0, 7.0, 9.0));
        assert_eq!(a.dot(b), 32.0);
        assert_eq!(Vec3::RIGHT.cross(Vec3::UP), Vec3::FORWARD);
        assert!((Vec3::new(3.0, 4.0, 0.0).magnitude() - 5.0).abs() < 1e-6);
        assert_eq!(Vec3::ZERO.normalized(), Vec3::ZERO);
        assert_eq!(
            Vec3::new(1.0, 0.0, 0.0).project_on_plane(Vec3::UP),
            Vec3::RIGHT
        );
        assert!(Vec3::new(1.0, 2.0, 3.0).is_finite());
    }

    #[test]
    fn vec2_basics() {
        let v = Vec2::new(1.0, 0.0);
        assert!(v.perp().approx(Vec2::new(0.0, 1.0)));
        assert!((Vec2::new(1.0, 1.0).magnitude() - 2f32.sqrt()).abs() < 1e-6);
    }

    #[test]
    fn vec4_dot() {
        assert_eq!(Vec4::new(1.0, 2.0, 3.0, 4.0).dot(Vec4::ONE), 10.0);
        assert_eq!(
            Vec4::new(1.0, 2.0, 3.0, 4.0).xyz(),
            Vec3::new(1.0, 2.0, 3.0)
        );
    }
}
