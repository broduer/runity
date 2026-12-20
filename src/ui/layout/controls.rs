//! Geometry helpers shared by sliders, scrollbars and dropdowns.

use crate::math::Vec2;
use crate::ui::components::SliderDirection;

use super::rect::UiRect;

/// Fraction (0..=1) of `point` along a directional control rectangle (slider / scrollbar).
pub fn directional_fraction(rect: UiRect, point: Vec2, direction: SliderDirection) -> f32 {
    let raw = match direction {
        SliderDirection::LeftToRight => {
            if rect.width > 1e-6 {
                (point.x - rect.x) / rect.width
            } else {
                0.0
            }
        }
        SliderDirection::RightToLeft => {
            if rect.width > 1e-6 {
                1.0 - (point.x - rect.x) / rect.width
            } else {
                0.0
            }
        }
        SliderDirection::BottomToTop => {
            if rect.height > 1e-6 {
                (point.y - rect.y) / rect.height
            } else {
                0.0
            }
        }
        SliderDirection::TopToBottom => {
            if rect.height > 1e-6 {
                1.0 - (point.y - rect.y) / rect.height
            } else {
                0.0
            }
        }
    };
    if raw.is_finite() {
        raw.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// Converts a normalized value (0..1) to a position along a directional axis.
/// Returns `(value_axis_position, cross_axis_center)` in UI coordinates.
pub fn directional_point(rect: UiRect, t: f32, direction: SliderDirection) -> (f32, f32) {
    let t = if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else {
        0.0
    };
    match direction {
        SliderDirection::LeftToRight => (rect.x + t * rect.width, rect.y + rect.height * 0.5),
        SliderDirection::RightToLeft => {
            (rect.x + (1.0 - t) * rect.width, rect.y + rect.height * 0.5)
        }
        SliderDirection::BottomToTop => (rect.x + rect.width * 0.5, rect.y + t * rect.height),
        SliderDirection::TopToBottom => {
            (rect.x + rect.width * 0.5, rect.y + (1.0 - t) * rect.height)
        }
    }
}

/// Rectangles of a dropdown's popup options (below the dropdown rect, top option first).
pub fn dropdown_option_rects(rect: UiRect, count: usize, item_height: f32) -> Vec<UiRect> {
    let item_h = if item_height.is_finite() {
        item_height.max(1.0)
    } else {
        24.0
    };
    let mut out = Vec::with_capacity(count);
    let mut top = rect.y;
    for i in 0..count {
        if i > 0 || true {
            top -= item_h;
            out.push(UiRect::new(rect.x, top, rect.width, item_h));
        }
    }
    out
}
