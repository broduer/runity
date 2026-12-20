//! Rectangles, bounds, rays, planes and colors.

use serde::{Deserialize, Serialize};
use std::fmt;
use std::ops::{Add, Mul};

use super::{Mathf, Vec2, Vec3};

/// Axis-aligned rectangle in 2D space, stored as a corner and a size.
#[derive(Copy, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    /// X coordinate of the corner.
    pub x: f32,
    /// Y coordinate of the corner.
    pub y: f32,
    /// Width along the X axis. Negative values are allowed; the min/max helpers
    /// normalize them.
    pub width: f32,
    /// Height along the Y axis. Negative values are allowed; the min/max helpers
    /// normalize them.
    pub height: f32,
}

impl Rect {
    /// Creates a rectangle from its corner `(x, y)` and size `(width, height)`.
    #[inline]
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// Creates a rectangle from its center point and full size.
    pub fn from_center_size(center: Vec2, size: Vec2) -> Self {
        Self::new(
            center.x - size.x * 0.5,
            center.y - size.y * 0.5,
            size.x,
            size.y,
        )
    }

    /// Creates a rectangle from its minimum and maximum corners.
    pub fn from_min_max(min: Vec2, max: Vec2) -> Self {
        Self::new(min.x, min.y, max.x - min.x, max.y - min.y)
    }

    /// Smallest X coordinate covered by the rectangle.
    #[inline]
    pub fn x_min(&self) -> f32 {
        self.x.min(self.x + self.width)
    }
    /// Largest X coordinate covered by the rectangle.
    #[inline]
    pub fn x_max(&self) -> f32 {
        self.x.max(self.x + self.width)
    }
    /// Smallest Y coordinate covered by the rectangle.
    #[inline]
    pub fn y_min(&self) -> f32 {
        self.y.min(self.y + self.height)
    }
    /// Largest Y coordinate covered by the rectangle.
    #[inline]
    pub fn y_max(&self) -> f32 {
        self.y.max(self.y + self.height)
    }
    /// Center point of the rectangle.
    #[inline]
    pub fn center(&self) -> Vec2 {
        Vec2::new(self.x + self.width * 0.5, self.y + self.height * 0.5)
    }
    /// Size as `(width, height)`.
    #[inline]
    pub fn size(&self) -> Vec2 {
        Vec2::new(self.width, self.height)
    }
    /// Horizontal extent as `(min, max)`.
    #[inline]
    pub fn x_min_max(&self) -> (f32, f32) {
        (self.x_min(), self.x_max())
    }
    /// Vertical extent as `(min, max)`.
    #[inline]
    pub fn y_min_max(&self) -> (f32, f32) {
        (self.y_min(), self.y_max())
    }

    /// True when `point` lies inside or on the border of the rectangle.
    pub fn contains(&self, point: Vec2) -> bool {
        point.x >= self.x_min()
            && point.x <= self.x_max()
            && point.y >= self.y_min()
            && point.y <= self.y_max()
    }

    /// True when the rectangles overlap with positive area (touching edges do not count).
    pub fn overlaps(&self, other: &Rect) -> bool {
        self.x_min() < other.x_max()
            && self.x_max() > other.x_min()
            && self.y_min() < other.y_max()
            && self.y_max() > other.y_min()
    }

    /// Returns a copy grown by `amount` on every side (negative values shrink it).
    pub fn expand(&self, amount: f32) -> Rect {
        Rect::new(
            self.x - amount,
            self.y - amount,
            self.width + amount * 2.0,
            self.height + amount * 2.0,
        )
    }

    /// Returns the overlapping rectangle, or `None` when the intersection has no positive area.
    pub fn intersect(&self, other: &Rect) -> Option<Rect> {
        let x0 = self.x_min().max(other.x_min());
        let x1 = self.x_max().min(other.x_max());
        let y0 = self.y_min().max(other.y_min());
        let y1 = self.y_max().min(other.y_max());
        if x1 > x0 && y1 > y0 {
            Some(Rect::new(x0, y0, x1 - x0, y1 - y0))
        } else {
            None
        }
    }
}

/// Axis-aligned 3D bounding box stored as a center and half-extents.
#[derive(Copy, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Bounds {
    /// Center of the box.
    pub center: Vec3,
    /// Half-size of the box along each axis.
    pub extents: Vec3,
}

impl Bounds {
    /// Creates bounds from center and full size (Unity convention).
    pub fn new(center: Vec3, size: Vec3) -> Self {
        Self {
            center,
            extents: size.abs() * 0.5,
        }
    }

    /// Creates bounds that enclose the given minimum and maximum corners.
    pub fn from_min_max(min: Vec3, max: Vec3) -> Self {
        let center = (min + max) * 0.5;
        Self {
            center,
            extents: (max - min).abs() * 0.5,
        }
    }

    /// Minimum corner (`center - extents`).
    pub fn min(&self) -> Vec3 {
        self.center - self.extents
    }

    /// Maximum corner (`center + extents`).
    pub fn max(&self) -> Vec3 {
        self.center + self.extents
    }

    /// Full size of the box (`extents * 2`).
    pub fn size(&self) -> Vec3 {
        self.extents * 2.0
    }

    /// Grows the bounds to include `point`.
    pub fn encapsulate(&mut self, point: Vec3) {
        let min = self.min().min(point);
        let max = self.max().max(point);
        *self = Bounds::from_min_max(min, max);
    }

    /// Expands the bounds on every axis by `amount` (the absolute value is used).
    pub fn expand(&mut self, amount: f32) {
        self.extents += Vec3::splat(amount.abs());
    }

    /// True when `point` lies inside or on the surface of the bounds.
    pub fn contains(&self, point: Vec3) -> bool {
        let min = self.min();
        let max = self.max();
        point.x >= min.x
            && point.x <= max.x
            && point.y >= min.y
            && point.y <= max.y
            && point.z >= min.z
            && point.z <= max.z
    }

    /// True when the two bounds intersect or touch.
    pub fn intersects(&self, other: &Bounds) -> bool {
        let a_min = self.min();
        let a_max = self.max();
        let b_min = other.min();
        let b_max = other.max();
        a_min.x <= b_max.x
            && a_max.x >= b_min.x
            && a_min.y <= b_max.y
            && a_max.y >= b_min.y
            && a_min.z <= b_max.z
            && a_max.z >= b_min.z
    }

    /// True when the center and extents contain only finite values.
    pub fn is_finite(&self) -> bool {
        self.center.is_finite() && self.extents.is_finite()
    }

    /// Slab test; returns entry distance along the ray when it hits.
    pub fn ray_intersect(&self, ray: &Ray) -> Option<f32> {
        let min = self.min();
        let max = self.max();
        let mut tmin = 0.0_f32;
        let mut tmax = f32::INFINITY;
        for axis in 0..3 {
            let o = ray.origin[axis];
            let d = ray.direction[axis];
            if d.abs() < 1e-8 {
                if o < min[axis] || o > max[axis] {
                    return None;
                }
            } else {
                let mut t1 = (min[axis] - o) / d;
                let mut t2 = (max[axis] - o) / d;
                if t1 > t2 {
                    std::mem::swap(&mut t1, &mut t2);
                }
                tmin = tmin.max(t1);
                tmax = tmax.min(t2);
                if tmin > tmax {
                    return None;
                }
            }
        }
        Some(tmin)
    }
}

/// A ray with an origin and a unit-length direction.
#[derive(Copy, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Ray {
    /// Starting point of the ray.
    pub origin: Vec3,
    /// Travel direction; [`Ray::new`] normalizes it to unit length.
    pub direction: Vec3,
}

impl Ray {
    /// Creates a ray from `origin` in `direction`. `direction` is normalized; a zero vector
    /// falls back to `Vec3::FORWARD`.
    pub fn new(origin: Vec3, direction: Vec3) -> Self {
        let mut direction = direction;
        if direction.normalize() == 0.0 {
            direction = Vec3::FORWARD;
        }
        Self { origin, direction }
    }

    /// Returns the point at `distance` units along the ray.
    #[inline]
    pub fn get_point(&self, distance: f32) -> Vec3 {
        self.origin + self.direction * distance
    }

    /// Ray/sphere intersection. Returns the nearest non-negative distance.
    pub fn intersect_sphere(&self, center: Vec3, radius: f32) -> Option<f32> {
        let m = self.origin - center;
        let b = m.dot(self.direction);
        let c = m.dot(m) - radius * radius;
        if c > 0.0 && b > 0.0 {
            return None;
        }
        let disc = b * b - c;
        if disc < 0.0 {
            return None;
        }
        let t = -b - disc.sqrt();
        if t >= 0.0 {
            Some(t)
        } else if c <= 0.0 {
            Some(0.0)
        } else {
            None
        }
    }

    /// Ray/plane intersection (plane defined by normal and distance from origin).
    pub fn intersect_plane(&self, plane: &Plane) -> Option<f32> {
        let denom = plane.normal.dot(self.direction);
        if denom.abs() < 1e-8 {
            return None;
        }
        let t = -(plane.normal.dot(self.origin) + plane.distance) / denom;
        if t >= 0.0 {
            Some(t)
        } else {
            None
        }
    }
}

/// A plane defined by a unit normal and a signed distance from the world origin.
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Plane {
    /// Unit normal pointing toward the positive side of the plane.
    pub normal: Vec3,
    /// Signed distance from the origin along `normal`; points on the plane satisfy
    /// `normal.dot(p) + distance == 0`.
    pub distance: f32,
}

impl Default for Plane {
    fn default() -> Self {
        Plane {
            normal: Vec3::UP,
            distance: 0.0,
        }
    }
}

impl Plane {
    /// Creates a plane with unit `normal` that passes through `point`.
    pub fn new(normal: Vec3, point: Vec3) -> Self {
        let n = normal.normalized();
        Self {
            normal: n,
            distance: -n.dot(point),
        }
    }

    /// Signed distance from `point` to the plane (positive on the normal side).
    pub fn signed_distance(&self, point: Vec3) -> f32 {
        self.normal.dot(point) + self.distance
    }
}

/// RGBA color with components in the range 0..=1 (authored in sRGB space).
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Color {
    /// Red component in `0.0..=1.0` (sRGB).
    pub r: f32,
    /// Green component in `0.0..=1.0` (sRGB).
    pub g: f32,
    /// Blue component in `0.0..=1.0` (sRGB).
    pub b: f32,
    /// Alpha (opacity) in `0.0..=1.0`; `0.0` is transparent and `1.0` is opaque.
    pub a: f32,
}

impl Default for Color {
    fn default() -> Self {
        Self::WHITE
    }
}

impl Color {
    /// Opaque white `(1, 1, 1, 1)`.
    pub const WHITE: Color = Color {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 1.0,
    };
    /// Opaque black `(0, 0, 0, 1)`.
    pub const BLACK: Color = Color {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 1.0,
    };
    /// Transparent black `(0, 0, 0, 0)`.
    pub const CLEAR: Color = Color {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 0.0,
    };
    /// Opaque red `(1, 0, 0, 1)`.
    pub const RED: Color = Color {
        r: 1.0,
        g: 0.0,
        b: 0.0,
        a: 1.0,
    };
    /// Opaque green `(0, 1, 0, 1)`.
    pub const GREEN: Color = Color {
        r: 0.0,
        g: 1.0,
        b: 0.0,
        a: 1.0,
    };
    /// Opaque blue `(0, 0, 1, 1)`.
    pub const BLUE: Color = Color {
        r: 0.0,
        g: 0.0,
        b: 1.0,
        a: 1.0,
    };
    /// Opaque yellow `(1, 0.92, 0.016, 1)`.
    pub const YELLOW: Color = Color {
        r: 1.0,
        g: 0.92,
        b: 0.016,
        a: 1.0,
    };
    /// Opaque cyan `(0, 1, 1, 1)`.
    pub const CYAN: Color = Color {
        r: 0.0,
        g: 1.0,
        b: 1.0,
        a: 1.0,
    };
    /// Opaque magenta `(1, 0, 1, 1)`.
    pub const MAGENTA: Color = Color {
        r: 1.0,
        g: 0.0,
        b: 1.0,
        a: 1.0,
    };
    /// Opaque mid-gray `(0.5, 0.5, 0.5, 1)`.
    pub const GRAY: Color = Color {
        r: 0.5,
        g: 0.5,
        b: 0.5,
        a: 1.0,
    };

    /// Creates a color from RGBA components. Values are stored as given; no clamping is
    /// applied.
    #[inline]
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    /// Creates an opaque color from RGB components with alpha `1.0`.
    #[inline]
    pub const fn rgb(r: f32, g: f32, b: f32) -> Self {
        Self { r, g, b, a: 1.0 }
    }

    /// Creates an opaque color from 8-bit RGB channels (`0..=255`).
    pub fn from_rgb8(r: u8, g: u8, b: u8) -> Self {
        Self::rgb(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0)
    }

    /// Creates a color from 8-bit RGBA channels (`0..=255`).
    pub fn from_rgba8(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self::new(
            r as f32 / 255.0,
            g as f32 / 255.0,
            b as f32 / 255.0,
            a as f32 / 255.0,
        )
    }

    /// Parses `#RRGGBB`, `#RRGGBBAA`, `RRGGBB` or `RRGGBBAA`.
    pub fn from_hex(hex: &str) -> Option<Color> {
        let s = hex.trim().trim_start_matches('#');
        let parse = |s: &str| u8::from_str_radix(s, 16).ok();
        match s.len() {
            6 => Some(Color::from_rgb8(
                parse(&s[0..2])?,
                parse(&s[2..4])?,
                parse(&s[4..6])?,
            )),
            8 => Some(Color::from_rgba8(
                parse(&s[0..2])?,
                parse(&s[2..4])?,
                parse(&s[4..6])?,
                parse(&s[6..8])?,
            )),
            _ => None,
        }
    }

    /// Formats the color as lowercase `#rrggbbaa` hex.
    pub fn to_hex(&self) -> String {
        let [r, g, b, a] = self.to_rgba8();
        format!("#{r:02x}{g:02x}{b:02x}{a:02x}")
    }

    /// Converts to 8-bit RGBA. Channels are clamped to `0.0..=1.0`; non-finite channels
    /// become `0`.
    pub fn to_rgba8(self) -> [u8; 4] {
        [to_u8(self.r), to_u8(self.g), to_u8(self.b), to_u8(self.a)]
    }

    /// Converts to 8-bit RGB. Channels are clamped to `0.0..=1.0`; non-finite channels
    /// become `0`.
    pub fn to_rgb8(self) -> [u8; 3] {
        [to_u8(self.r), to_u8(self.g), to_u8(self.b)]
    }

    /// Linearly interpolates each component from `a` to `b` with `t` clamped to
    /// `0.0..=1.0`.
    #[inline]
    pub fn lerp(a: Color, b: Color, t: f32) -> Color {
        let t = Mathf::clamp01(t);
        Color::new(
            a.r + (b.r - a.r) * t,
            a.g + (b.g - a.g) * t,
            a.b + (b.b - a.b) * t,
            a.a + (b.a - a.a) * t,
        )
    }

    /// Linearly interpolates each component from `a` to `b` without clamping `t`.
    #[inline]
    pub fn lerp_unclamped(a: Color, b: Color, t: f32) -> Color {
        Color::new(
            a.r + (b.r - a.r) * t,
            a.g + (b.g - a.g) * t,
            a.b + (b.b - a.b) * t,
            a.a + (b.a - a.a) * t,
        )
    }

    /// Multiplies RGB and A component-wise.
    #[inline]
    pub fn multiply(self, o: Color) -> Color {
        Color::new(self.r * o.r, self.g * o.g, self.b * o.b, self.a * o.a)
    }

    /// Returns a copy with the alpha component replaced by `a`.
    #[inline]
    pub fn with_alpha(self, a: f32) -> Color {
        Color::new(self.r, self.g, self.b, a)
    }

    /// Converts sRGB components to linear RGB (alpha unchanged).
    pub fn to_linear(self) -> Color {
        Color::new(
            srgb_to_linear(self.r),
            srgb_to_linear(self.g),
            srgb_to_linear(self.b),
            self.a,
        )
    }

    /// Converts linear RGB components to sRGB (alpha unchanged).
    pub fn from_linear(self) -> Color {
        Color::new(
            linear_to_srgb(self.r),
            linear_to_srgb(self.g),
            linear_to_srgb(self.b),
            self.a,
        )
    }

    /// Relative luminance using Rec. 709 weights (`0.2126 R + 0.7152 G + 0.0722 B`).
    pub fn luminance(self) -> f32 {
        0.2126 * self.r + 0.7152 * self.g + 0.0722 * self.b
    }
}

fn to_u8(v: f32) -> u8 {
    if !v.is_finite() {
        return 0;
    }
    (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

#[inline]
pub fn srgb_to_linear(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

#[inline]
pub fn linear_to_srgb(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.0031308 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

impl Add for Color {
    type Output = Color;
    fn add(self, o: Color) -> Color {
        Color::new(self.r + o.r, self.g + o.g, self.b + o.b, self.a + o.a)
    }
}

impl Mul<f32> for Color {
    type Output = Color;
    fn mul(self, s: f32) -> Color {
        Color::new(self.r * s, self.g * s, self.b * s, self.a * s)
    }
}

impl fmt::Display for Color {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "RGBA({:.3}, {:.3}, {:.3}, {:.3})",
            self.r, self.g, self.b, self.a
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_ops() {
        let r = Rect::new(0.0, 0.0, 10.0, 5.0);
        assert!(r.contains(Vec2::new(5.0, 2.5)));
        assert!(!r.contains(Vec2::new(11.0, 2.5)));
        assert!(r.overlaps(&Rect::new(5.0, 2.0, 10.0, 10.0)));
        assert!(!r.overlaps(&Rect::new(20.0, 0.0, 1.0, 1.0)));
        assert_eq!(r.x_min_max(), (0.0, 10.0));
        assert_eq!(r.center(), Vec2::new(5.0, 2.5));
    }

    #[test]
    fn bounds_ray_hit() {
        let b = Bounds::new(Vec3::ZERO, Vec3::splat(2.0));
        let hit = b.ray_intersect(&Ray::new(Vec3::new(-5.0, 0.0, 0.0), Vec3::RIGHT));
        assert!((hit.unwrap() - 4.0).abs() < 1e-4);
        assert!(b
            .ray_intersect(&Ray::new(Vec3::new(-5.0, 5.0, 0.0), Vec3::RIGHT))
            .is_none());
        assert!(b.contains(Vec3::new(0.5, 0.5, 0.5)));
        assert!(b.intersects(&Bounds::new(Vec3::new(1.5, 0.0, 0.0), Vec3::ONE)));
    }

    #[test]
    fn ray_sphere_and_plane() {
        let ray = Ray::new(Vec3::new(0.0, 0.0, -5.0), Vec3::FORWARD);
        assert!((ray.intersect_sphere(Vec3::ZERO, 1.0).unwrap() - 4.0).abs() < 1e-4);
        assert!(ray
            .intersect_sphere(Vec3::new(10.0, 0.0, 0.0), 1.0)
            .is_none());
        let plane = Plane::new(Vec3::UP, Vec3::new(0.0, -2.0, 0.0));
        let down = Ray::new(Vec3::ZERO, Vec3::DOWN);
        assert!((down.intersect_plane(&plane).unwrap() - 2.0).abs() < 1e-4);
        let parallel = Ray::new(Vec3::ZERO, Vec3::RIGHT);
        assert!(parallel.intersect_plane(&plane).is_none());
        // Ray inside sphere.
        let inside = Ray::new(Vec3::ZERO, Vec3::RIGHT);
        assert_eq!(inside.intersect_sphere(Vec3::ZERO, 2.0), Some(0.0));
    }

    #[test]
    fn color_helpers() {
        assert_eq!(Color::from_hex("#ff8000").unwrap().to_rgb8(), [255, 128, 0]);
        assert_eq!(
            Color::from_hex("#ff800080").unwrap().to_rgba8(),
            [255, 128, 0, 128]
        );
        assert!(Color::from_hex("nope").is_none());
        let c = Color::from_rgb8(64, 128, 200);
        let round = c.to_linear().from_linear();
        assert!(
            (round.r - c.r).abs() < 1e-4
                && (round.g - c.g).abs() < 1e-4
                && (round.b - c.b).abs() < 1e-4
        );
    }
}
