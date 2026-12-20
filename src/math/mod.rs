//! Math types and helpers using Unity conventions.
//!
//! Runity uses a left-handed coordinate system: X right, Y up, Z forward.
//! Euler angles are in degrees and are applied in Z, X, Y order.

mod geometry;
mod mat4;
mod noise;
mod quat;
mod rng;
mod vec;

pub use geometry::{Bounds, Color, Plane, Ray, Rect};
pub use mat4::Mat4;
pub use noise::{fbm2, perlin2, perlin3, value_noise2};
pub use quat::Quat;
pub use rng::Rng;
pub use vec::{Vec2, Vec3, Vec4};

/// Scalar helpers modelled after Unity's `Mathf` class.
pub struct Mathf;

impl Mathf {
    /// Ratio of a circle's circumference to its diameter (`π`).
    pub const PI: f32 = std::f32::consts::PI;
    /// Full circle in radians (`2π`).
    pub const TAU: f32 = std::f32::consts::TAU;
    /// Multiplier that converts degrees to radians (`π / 180`).
    pub const DEG2RAD: f32 = std::f32::consts::PI / 180.0;
    /// Multiplier that converts radians to degrees (`180 / π`).
    pub const RAD2DEG: f32 = 180.0 / std::f32::consts::PI;
    /// Smallest positive `f32` value distinguishable from `1.0`.
    pub const EPSILON: f32 = f32::EPSILON;
    /// Positive infinity.
    pub const INFINITY: f32 = f32::INFINITY;

    /// Clamps `v` to the inclusive range `min..=max`.
    #[inline]
    pub fn clamp(v: f32, min: f32, max: f32) -> f32 {
        if v < min {
            min
        } else if v > max {
            max
        } else {
            v
        }
    }

    /// Clamps `v` to `0.0..=1.0`.
    #[inline]
    pub fn clamp01(v: f32) -> f32 {
        Self::clamp(v, 0.0, 1.0)
    }

    /// Linearly interpolates from `a` to `b` with `t` clamped to `0.0..=1.0`.
    #[inline]
    pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
        a + (b - a) * Self::clamp01(t)
    }

    /// Linearly interpolates from `a` to `b` without clamping `t`.
    #[inline]
    pub fn lerp_unclamped(a: f32, b: f32, t: f32) -> f32 {
        a + (b - a) * t
    }

    /// Returns where `v` lies between `a` and `b`, clamped to `0.0..=1.0` (`0.0` when
    /// `a` and `b` are equal).
    #[inline]
    pub fn inverse_lerp(a: f32, b: f32, v: f32) -> f32 {
        if (b - a).abs() < f32::EPSILON {
            0.0
        } else {
            Self::clamp01((v - a) / (b - a))
        }
    }

    /// Smoothstep interpolates from `from` to `to` with `t` clamped to `0.0..=1.0`
    /// (flat tangents at both ends).
    #[inline]
    pub fn smooth_step(from: f32, to: f32, t: f32) -> f32 {
        let t = Self::clamp01(t);
        let t = t * t * (3.0 - 2.0 * t);
        from + (to - from) * t
    }

    /// Moves `current` toward `target` by at most `max_delta` without overshooting.
    #[inline]
    pub fn move_towards(current: f32, target: f32, max_delta: f32) -> f32 {
        let delta = target - current;
        if delta.abs() <= max_delta {
            target
        } else {
            current + delta.signum() * max_delta
        }
    }

    /// Moves an angle in degrees toward `target` by at most `max_delta`, taking the shortest
    /// path around the circle.
    #[inline]
    pub fn move_towards_angle(current: f32, target: f32, max_delta: f32) -> f32 {
        let delta = Self::delta_angle(current, target);
        if delta.abs() <= max_delta {
            target
        } else {
            current + delta.signum() * max_delta
        }
    }

    /// Shortest signed angle in degrees from `current` to `target`, in `-180.0..=180.0`.
    #[inline]
    pub fn delta_angle(current: f32, target: f32) -> f32 {
        let mut delta = (target - current) % 360.0;
        if delta > 180.0 {
            delta -= 360.0;
        } else if delta < -180.0 {
            delta += 360.0;
        }
        delta
    }

    /// Ping-pongs `t` back and forth between `0.0` and `length` (returns `0.0` when
    /// `length <= 0.0`).
    #[inline]
    pub fn ping_pong(t: f32, length: f32) -> f32 {
        if length <= 0.0 {
            return 0.0;
        }
        let t = Self::repeat(t, length * 2.0);
        if t <= length {
            t
        } else {
            length * 2.0 - t
        }
    }

    /// Wraps `t` into `0.0..length` like a repeating signal (returns `0.0` when
    /// `length <= 0.0`).
    #[inline]
    pub fn repeat(t: f32, length: f32) -> f32 {
        if length <= 0.0 {
            return 0.0;
        }
        (t - length * (t / length).floor()).clamp(0.0, length)
    }

    /// True when `a` and `b` differ by less than
    /// `max(1e-5, 8 * f32::EPSILON * max(|a|, |b|))`.
    #[inline]
    pub fn approximately(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-5_f32.max(f32::EPSILON * 8.0 * a.abs().max(b.abs()))
    }

    /// Returns `1.0` when `v` is zero or positive, and `-1.0` when `v` is negative.
    #[inline]
    pub fn sign(v: f32) -> f32 {
        if v >= 0.0 {
            1.0
        } else {
            -1.0
        }
    }

    /// True when `v` is neither infinite nor NaN.
    #[inline]
    pub fn is_finite(v: f32) -> bool {
        v.is_finite()
    }

    /// Basic smoothstep interpolation on `[0, 1]`.
    #[inline]
    pub fn smooth(t: f32) -> f32 {
        let t = Self::clamp01(t);
        t * t * (3.0 - 2.0 * t)
    }
}
