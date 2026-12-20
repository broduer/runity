//! UI rectangles and small size helpers.

use serde::{Deserialize, Serialize};

use crate::math::{Rect, Vec2};

/// Rectangle in UI screen space (pixels, origin bottom-left, +Y up).
#[derive(Copy, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UiRect {
    /// Left edge in screen pixels.
    pub x: f32,
    /// Bottom edge in screen pixels.
    pub y: f32,
    /// Width in pixels (non-negative after [`UiRect::new`]).
    pub width: f32,
    /// Height in pixels (non-negative after [`UiRect::new`]).
    pub height: f32,
}

impl UiRect {
    /// Creates a rectangle, replacing non-finite inputs with `0.0` and clamping negative width
    /// and height to `0.0`.
    pub fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        let fix = |v: f32| if v.is_finite() { v } else { 0.0 };
        Self {
            x: fix(x),
            y: fix(y),
            width: fix(width).max(0.0),
            height: fix(height).max(0.0),
        }
    }

    /// Converts a math [`Rect`] into a UI rectangle, applying the same sanitization as
    /// [`UiRect::new`].
    pub fn from_rect(r: Rect) -> Self {
        Self::new(r.x, r.y, r.width, r.height)
    }

    /// Converts this rectangle to a math [`Rect`].
    pub fn to_rect(self) -> Rect {
        Rect::new(self.x, self.y, self.width, self.height)
    }

    /// Left edge (`x`).
    pub fn x_min(self) -> f32 {
        self.x
    }

    /// Right edge (`x + width`).
    pub fn x_max(self) -> f32 {
        self.x + self.width
    }

    /// Bottom edge (`y`).
    pub fn y_min(self) -> f32 {
        self.y
    }

    /// Top edge (`y + height`).
    pub fn y_max(self) -> f32 {
        self.y + self.height
    }

    /// Center point of the rectangle.
    pub fn center(self) -> Vec2 {
        Vec2::new(self.x + self.width * 0.5, self.y + self.height * 0.5)
    }

    /// Width and height as a vector.
    pub fn size(self) -> Vec2 {
        Vec2::new(self.width, self.height)
    }

    /// True when `point` lies inside or on the boundary of the rectangle.
    pub fn contains(self, point: Vec2) -> bool {
        point.x >= self.x
            && point.x <= self.x + self.width
            && point.y >= self.y
            && point.y <= self.y + self.height
    }

    /// True when `point` lies inside the rectangle, excluding the right and top edges.
    pub fn contains_strict(self, point: Vec2) -> bool {
        point.x >= self.x
            && point.x < self.x + self.width
            && point.y >= self.y
            && point.y < self.y + self.height
    }

    /// Intersection with `other`, or `None` when the rectangles do not overlap with positive
    /// area.
    pub fn intersect(self, other: UiRect) -> Option<UiRect> {
        let x0 = self.x.max(other.x);
        let x1 = self.x_max().min(other.x_max());
        let y0 = self.y.max(other.y);
        let y1 = self.y_max().min(other.y_max());
        if x1 > x0 && y1 > y0 {
            Some(UiRect::new(x0, y0, x1 - x0, y1 - y0))
        } else {
            None
        }
    }

    /// Shrinks the rectangle by the given edge amounts in pixels; width and height never go
    /// below zero. The new origin is `(x + left, y + bottom)`.
    pub fn inset(self, left: f32, right: f32, top: f32, bottom: f32) -> UiRect {
        let w = (self.width - left - right).max(0.0);
        let h = (self.height - top - bottom).max(0.0);
        UiRect::new(self.x + left, self.y + bottom, w, h)
    }

    /// Expands all four edges outward by `amount` pixels; negative values shrink the rectangle
    /// and non-finite values are treated as `0.0`. Width and height never go below zero.
    pub fn expand(self, amount: f32) -> UiRect {
        let a = if amount.is_finite() { amount } else { 0.0 };
        UiRect::new(
            self.x - a,
            self.y - a,
            (self.width + 2.0 * a).max(0.0),
            (self.height + 2.0 * a).max(0.0),
        )
    }
}

pub(super) fn clamp_size(v: f32) -> f32 {
    if v.is_finite() {
        v.max(0.0)
    } else {
        0.0
    }
}
