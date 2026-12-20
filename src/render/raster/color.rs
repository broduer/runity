//! Small linear RGB helpers used by the rasterizer.

use crate::math::Color;

// ---------------------------------------------------------------------------
// Small vector helpers for linear RGB shading
// ---------------------------------------------------------------------------

pub(super) type Rgb = [f32; 3];

#[inline]
pub(super) fn rgb_of(c: Color) -> Rgb {
    let l = c.to_linear();
    [l.r, l.g, l.b]
}

#[inline]
pub(super) fn add3(a: Rgb, b: Rgb) -> Rgb {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

#[inline]
pub(super) fn mul3(a: Rgb, b: Rgb) -> Rgb {
    [a[0] * b[0], a[1] * b[1], a[2] * b[2]]
}

#[inline]
pub(super) fn scale3(a: Rgb, s: f32) -> Rgb {
    [a[0] * s, a[1] * s, a[2] * s]
}

#[inline]
pub(super) fn mix3(a: Rgb, b: Rgb, t: f32) -> Rgb {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

#[inline]
pub(super) fn safe3(a: Rgb) -> Rgb {
    [
        if a[0].is_finite() { a[0].max(0.0) } else { 0.0 },
        if a[1].is_finite() { a[1].max(0.0) } else { 0.0 },
        if a[2].is_finite() { a[2].max(0.0) } else { 0.0 },
    ]
}
