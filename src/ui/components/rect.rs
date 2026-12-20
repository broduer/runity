//! RectTransform placement and anchor math.

use serde::{Deserialize, Serialize};

use crate::math::{Rect, Vec2};

// ---------------------------------------------------------------------------
// RectTransform
// ---------------------------------------------------------------------------

/// Placement of a UI element inside its parent rectangle.
///
/// All values are in screen pixels with the origin at the bottom-left, +Y up. When
/// `anchor_min == anchor_max` on an axis the element has a fixed size (`size_delta`); when the
/// anchors differ the element stretches with the parent and `size_delta` is added to that
/// stretched size.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RectTransform {
    /// Lower-left anchor in normalized parent space (0 = left/bottom, 1 = right/top); defaults to
    /// center (0.5, 0.5).
    pub anchor_min: Vec2,
    /// Upper-right anchor in normalized parent space; equal to `anchor_min` for a fixed-size
    /// element.
    pub anchor_max: Vec2,
    /// Pivot position relative to the anchor reference (or offsets when stretched).
    pub anchored_position: Vec2,
    /// Size in pixels for fixed anchors, or extra size added to the stretched span when anchors
    /// differ; defaults to (100, 100).
    pub size_delta: Vec2,
    /// Normalized pivot inside this rect (0 = left/bottom, 0.5 = center, 1 = right/top); defaults
    /// to (0.5, 0.5).
    pub pivot: Vec2,
}

impl Default for RectTransform {
    fn default() -> Self {
        Self {
            anchor_min: Vec2::new(0.5, 0.5),
            anchor_max: Vec2::new(0.5, 0.5),
            anchored_position: Vec2::ZERO,
            size_delta: Vec2::new(100.0, 100.0),
            pivot: Vec2::new(0.5, 0.5),
        }
    }
}

impl RectTransform {
    /// Creates a 100x100 element centered in its parent (anchors and pivot at 0.5).
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the normalized anchor minimum and maximum, then returns the element.
    pub fn with_anchors(mut self, min: Vec2, max: Vec2) -> Self {
        self.anchor_min = min;
        self.anchor_max = max;
        self
    }

    /// Sets the normalized pivot inside the element, then returns it.
    pub fn with_pivot(mut self, pivot: Vec2) -> Self {
        self.pivot = pivot;
        self
    }

    /// Sets the anchored position in pixels relative to the anchor reference, then returns the
    /// element.
    pub fn with_anchored_position(mut self, position: Vec2) -> Self {
        self.anchored_position = position;
        self
    }

    /// Sets `size_delta` in pixels and returns the element.
    pub fn with_size(mut self, size: Vec2) -> Self {
        self.size_delta = size;
        self
    }

    /// Configures pixel insets from the anchor edges for a stretched element and returns it.
    /// Sets `size_delta` to the negated horizontal and vertical inset sums and places
    /// `anchored_position` so the rect starts `left`/`bottom` pixels from the anchor minimum.
    pub fn with_offsets(mut self, left: f32, bottom: f32, right: f32, top: f32) -> Self {
        // For a stretched axis: size_delta = -(left + right) / -(bottom + top) and
        // anchored_position shifts the rect minimum by (left, bottom).
        let pivot = self.pivot;
        self.size_delta = Vec2::new(-(left + right), -(bottom + top));
        self.anchored_position = Vec2::new(
            left + pivot.x * self.size_delta.x,
            bottom + pivot.y * self.size_delta.y,
        );
        self
    }

    /// Stretches the element over the whole parent.
    pub fn stretch_full() -> Self {
        Self {
            anchor_min: Vec2::ZERO,
            anchor_max: Vec2::ONE,
            anchored_position: Vec2::ZERO,
            size_delta: Vec2::ZERO,
            pivot: Vec2::new(0.5, 0.5),
        }
    }

    /// Stretches horizontally with a fixed height anchored to the top edge.
    pub fn top_stretch(height: f32) -> Self {
        Self {
            anchor_min: Vec2::new(0.0, 1.0),
            anchor_max: Vec2::new(1.0, 1.0),
            anchored_position: Vec2::new(0.0, 0.0),
            size_delta: Vec2::new(0.0, height),
            pivot: Vec2::new(0.5, 1.0),
        }
    }

    /// Stretches horizontally with a fixed height anchored to the bottom edge.
    pub fn bottom_stretch(height: f32) -> Self {
        Self {
            anchor_min: Vec2::new(0.0, 0.0),
            anchor_max: Vec2::new(1.0, 0.0),
            anchored_position: Vec2::new(0.0, 0.0),
            size_delta: Vec2::new(0.0, height),
            pivot: Vec2::new(0.5, 0.0),
        }
    }

    /// Fixed-size element placed at a corner or edge anchor.
    pub fn anchored(anchor: Vec2, pivot: Vec2, position: Vec2, size: Vec2) -> Self {
        Self {
            anchor_min: anchor,
            anchor_max: anchor,
            anchored_position: position,
            size_delta: size,
            pivot,
        }
    }

    /// Creates a fixed-size element anchored to the top-left corner, inset by `margin` pixels from
    /// the top and left edges.
    pub fn top_left(size: Vec2, margin: f32) -> Self {
        Self::anchored(
            Vec2::new(0.0, 1.0),
            Vec2::new(0.0, 1.0),
            Vec2::new(margin, -margin),
            size,
        )
    }

    /// Creates a fixed-size element anchored to the top-right corner, inset by `margin` pixels from
    /// the top and right edges.
    pub fn top_right(size: Vec2, margin: f32) -> Self {
        Self::anchored(
            Vec2::new(1.0, 1.0),
            Vec2::new(1.0, 1.0),
            Vec2::new(-margin, -margin),
            size,
        )
    }

    /// Creates a fixed-size element anchored to the bottom-left corner, inset by `margin` pixels
    /// from the bottom and left edges.
    pub fn bottom_left(size: Vec2, margin: f32) -> Self {
        Self::anchored(
            Vec2::new(0.0, 0.0),
            Vec2::new(0.0, 0.0),
            Vec2::new(margin, margin),
            size,
        )
    }

    /// Creates a fixed-size element anchored to the bottom-right corner, inset by `margin` pixels
    /// from the bottom and right edges.
    pub fn bottom_right(size: Vec2, margin: f32) -> Self {
        Self::anchored(
            Vec2::new(1.0, 0.0),
            Vec2::new(1.0, 0.0),
            Vec2::new(-margin, margin),
            size,
        )
    }

    /// Creates a fixed-size element centered in its parent (anchors and pivot at 0.5, zero
    /// position).
    pub fn center(size: Vec2) -> Self {
        Self::anchored(Vec2::new(0.5, 0.5), Vec2::new(0.5, 0.5), Vec2::ZERO, size)
    }

    /// Computes the element rectangle inside `parent` (parent rect is `x, y, width, height`).
    pub fn rect_in_parent(&self, parent: Rect) -> Rect {
        let safe = |v: f32, fallback: f32| if v.is_finite() { v } else { fallback };
        let px = safe(parent.x, 0.0);
        let py = safe(parent.y, 0.0);
        let pw = safe(parent.width, 0.0).max(0.0);
        let ph = safe(parent.height, 0.0).max(0.0);
        let amin_x = safe(self.anchor_min.x, 0.5).clamp(0.0, 1.0);
        let amax_x = safe(self.anchor_max.x, 0.5).clamp(0.0, 1.0);
        let amin_y = safe(self.anchor_min.y, 0.5).clamp(0.0, 1.0);
        let amax_y = safe(self.anchor_max.y, 0.5).clamp(0.0, 1.0);
        let pivot_x = safe(self.pivot.x, 0.5).clamp(0.0, 1.0);
        let pivot_y = safe(self.pivot.y, 0.5).clamp(0.0, 1.0);
        let anchor_min_x = px + amin_x * pw;
        let anchor_max_x = px + amax_x * pw;
        let anchor_min_y = py + amin_y * ph;
        let anchor_max_y = py + amax_y * ph;
        let span_x = anchor_max_x - anchor_min_x;
        let span_y = anchor_max_y - anchor_min_y;
        let delta_x = safe(self.size_delta.x, 0.0);
        let delta_y = safe(self.size_delta.y, 0.0);
        let size_x = (span_x + delta_x).max(0.0);
        let size_y = (span_y + delta_y).max(0.0);
        let ap_x = safe(self.anchored_position.x, 0.0);
        let ap_y = safe(self.anchored_position.y, 0.0);
        // For a stretched axis, anchored_position offsets the rect minimum (anchorMin corner)
        // and the pivot only offsets within size_delta; for fixed anchors the pivot sits at
        // anchor + anchored_position.
        let x = anchor_min_x + ap_x - pivot_x * delta_x;
        let y = anchor_min_y + ap_y - pivot_y * delta_y;
        Rect::new(x, y, size_x, size_y)
    }

    /// World-space position of the pivot inside the parent rectangle.
    pub fn pivot_position_in_parent(&self, parent: Rect) -> Vec2 {
        let r = self.rect_in_parent(parent);
        let pivot_x = if self.pivot.x.is_finite() {
            self.pivot.x.clamp(0.0, 1.0)
        } else {
            0.5
        };
        let pivot_y = if self.pivot.y.is_finite() {
            self.pivot.y.clamp(0.0, 1.0)
        } else {
            0.5
        };
        Vec2::new(r.x + pivot_x * r.width, r.y + pivot_y * r.height)
    }
}

crate::impl_component!(RectTransform, "RectTransform");
