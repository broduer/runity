//! Selectable widgets: buttons, toggles, sliders, scrollbars and scroll views.

use serde::{Deserialize, Serialize};

use crate::math::Color;

// ---------------------------------------------------------------------------
// Selectable widgets
// ---------------------------------------------------------------------------

/// Visual transition style for selectable widgets.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SelectableTransition {
    /// No visual change on hover or press.
    None,
    /// Swaps the tint with hover, press and disabled state; the default.
    ColorTint,
}

impl Default for SelectableTransition {
    fn default() -> Self {
        SelectableTransition::ColorTint
    }
}

/// Clickable push button. It draws a built-in background (or a tint overlay over an attached
/// [`Image`](super::graphics::Image)) and emits a `Click` event when released inside its rect.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Button {
    /// When false, the button is disabled: clicks are ignored and the disabled tint is drawn;
    /// defaults to true.
    pub interactable: bool,
    /// Visual transition style used for hover and press feedback; defaults to `ColorTint`.
    pub transition: SelectableTransition,
    /// Tint used when interactable, enabled and neither hovered nor pressed; defaults to rgb(220,
    /// 224, 232).
    pub normal_color: Color,
    /// Tint used while hovered (and not pressed); defaults to rgb(238, 241, 246).
    pub highlighted_color: Color,
    /// Tint used while pressed; defaults to rgb(176, 184, 198).
    pub pressed_color: Color,
    /// Tint used when disabled or non-interactable; defaults to rgb(120, 124, 132).
    pub disabled_color: Color,
    /// When false, the button is treated as disabled and ignored by input; defaults to true.
    pub enabled: bool,
    /// Transient hover state set by `step_ui` each frame; not serialized; defaults to false.
    #[serde(skip)]
    pub is_hovered: bool,
    /// Transient press state set while the pointer goes down on the button; not serialized;
    /// defaults to false.
    #[serde(skip)]
    pub is_pressed: bool,
}

impl Default for Button {
    fn default() -> Self {
        Self {
            interactable: true,
            transition: SelectableTransition::ColorTint,
            normal_color: Color::from_rgb8(220, 224, 232),
            highlighted_color: Color::from_rgb8(238, 241, 246),
            pressed_color: Color::from_rgb8(176, 184, 198),
            disabled_color: Color::from_rgb8(120, 124, 132),
            enabled: true,
            is_hovered: false,
            is_pressed: false,
        }
    }
}

impl Button {
    /// Creates an enabled, interactable button with default colors and color-tint transition.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets whether the button is interactable and returns it.
    pub fn with_interactable(mut self, interactable: bool) -> Self {
        self.interactable = interactable;
        self
    }

    /// Current tint for the color-tint transition.
    pub fn current_tint(&self) -> Color {
        if !self.interactable || !self.enabled {
            self.disabled_color
        } else if self.is_pressed {
            self.pressed_color
        } else if self.is_hovered {
            self.highlighted_color
        } else {
            self.normal_color
        }
    }
}

crate::impl_component!(Button, "Button");

/// Check box toggle. Clicking toggles `is_on` and emits `ValueChanged` plus `Toggle`. Inside a
/// [`ToggleGroup`], other toggles in the same group turn off.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Toggle {
    /// Current checked state; defaults to false.
    pub is_on: bool,
    /// When false, clicks are ignored and the disabled visuals are drawn; defaults to true.
    pub interactable: bool,
    /// When false, the toggle is ignored by input and drawn disabled; defaults to true.
    pub enabled: bool,
    /// Fill color of the inner check mark while `is_on` is true; defaults to rgb(70, 150, 255).
    pub check_color: Color,
    /// Fill color of the check box; defaults to rgb(235, 238, 244).
    pub box_color: Color,
    /// Side length of the check box in pixels. A value of 0 selects an automatic size from the
    /// rect height (clamped to 6..=28, limited by the rect width); defaults to 0.0.
    pub box_size: f32,
}

impl Default for Toggle {
    fn default() -> Self {
        Self {
            is_on: false,
            interactable: true,
            enabled: true,
            check_color: Color::from_rgb8(70, 150, 255),
            box_color: Color::from_rgb8(235, 238, 244),
            box_size: 0.0,
        }
    }
}

impl Toggle {
    /// Creates a toggle in the given checked state with default styling.
    pub fn new(is_on: bool) -> Self {
        Self {
            is_on,
            ..Self::default()
        }
    }

    /// Sets whether the toggle is interactable and returns it.
    pub fn with_interactable(mut self, interactable: bool) -> Self {
        self.interactable = interactable;
        self
    }
}

crate::impl_component!(Toggle, "Toggle");

/// Put on a Toggle or any ancestor to make sibling toggles exclusive.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ToggleGroup {
    /// When true, clicking the active toggle may turn it off; when false, one toggle in the group
    /// stays on; defaults to false.
    pub allow_switch_off: bool,
    /// When false, ancestor searches skip this group; defaults to true.
    pub enabled: bool,
}

impl Default for ToggleGroup {
    fn default() -> Self {
        Self {
            allow_switch_off: false,
            enabled: true,
        }
    }
}

impl ToggleGroup {
    /// Creates an enabled group that does not allow switching the active toggle off.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets whether the active toggle can be switched off and returns the group.
    pub fn with_allow_switch_off(mut self, allow: bool) -> Self {
        self.allow_switch_off = allow;
        self
    }
}

crate::impl_component!(ToggleGroup, "ToggleGroup");

/// Orientation and direction of increasing value for sliders and scrollbars.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SliderDirection {
    /// Horizontal track with the minimum on the left and the maximum on the right; the default.
    LeftToRight,
    /// Horizontal track with the minimum on the right and the maximum on the left.
    RightToLeft,
    /// Vertical track with the minimum at the bottom and the maximum at the top.
    BottomToTop,
    /// Vertical track with the minimum at the top and the maximum at the bottom.
    TopToBottom,
}

impl Default for SliderDirection {
    fn default() -> Self {
        SliderDirection::LeftToRight
    }
}

/// Draggable value slider. Pointer clicks and drags map pointer positions along `direction`
/// onto the value range; arrow keys, Home and End step it when focused. Emits `ValueChanged`
/// with the value in real units and `Drag` with the normalized position.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Slider {
    /// Lower bound of the value range (swapped with `max_value` when reversed); defaults to 0.0.
    pub min_value: f32,
    /// Upper bound of the value range (swapped with `min_value` when reversed); defaults to 1.0.
    pub max_value: f32,
    /// Current value, kept between the bounds by the setters; defaults to 0.0.
    pub value: f32,
    /// When true, values are rounded to whole numbers; defaults to false.
    pub whole_numbers: bool,
    /// When false, user input is ignored and the slider is drawn dimmed; defaults to true.
    pub interactable: bool,
    /// When false, input is ignored and the slider is drawn dimmed; defaults to true.
    pub enabled: bool,
    /// Track orientation and the direction of increasing value; defaults to `LeftToRight`.
    pub direction: SliderDirection,
    /// Color of the filled portion up to the current value; defaults to rgb(70, 150, 255).
    pub fill_color: Color,
    /// Color of the draggable handle; defaults to white.
    pub handle_color: Color,
    /// Color of the full track behind the fill; defaults to rgb(70, 76, 88).
    pub track_color: Color,
}

impl Default for Slider {
    fn default() -> Self {
        Self {
            min_value: 0.0,
            max_value: 1.0,
            value: 0.0,
            whole_numbers: false,
            interactable: true,
            enabled: true,
            direction: SliderDirection::LeftToRight,
            fill_color: Color::from_rgb8(70, 150, 255),
            handle_color: Color::WHITE,
            track_color: Color::from_rgb8(70, 76, 88),
        }
    }
}

impl Slider {
    /// Creates a slider with the given range and value, normalizing swapped bounds and clamping
    /// `value` into range.
    pub fn new(min_value: f32, max_value: f32, value: f32) -> Self {
        let (lo, hi) = if min_value <= max_value {
            (min_value, max_value)
        } else {
            (max_value, min_value)
        };
        Self {
            min_value: lo,
            max_value: hi,
            value: value.clamp(lo, hi),
            ..Self::default()
        }
    }

    /// Sets the value through [`Slider::set_value`] (clamping and optional rounding) and returns
    /// the slider.
    pub fn with_value(mut self, value: f32) -> Self {
        self.set_value(value);
        self
    }

    /// Sets whether the slider is interactable and returns it.
    pub fn with_interactable(mut self, interactable: bool) -> Self {
        self.interactable = interactable;
        self
    }

    /// Returns the current value mapped to 0..=1 across the range, clamped to that interval.
    /// Returns 0.0 when the range is zero or non-finite.
    pub fn normalized_value(&self) -> f32 {
        let range = self.max_value - self.min_value;
        if range.is_finite() && range.abs() > 1e-9 {
            ((self.value - self.min_value) / range).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    /// Sets the value from a normalized position `t` in 0..=1 and returns the resulting value.
    /// Non-finite input maps to 0.0; swapped bounds are handled; `whole_numbers` rounds the result
    /// before clamping.
    pub fn set_normalized(&mut self, t: f32) -> f32 {
        let t = if t.is_finite() {
            t.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let (lo, hi) = if self.min_value <= self.max_value {
            (self.min_value, self.max_value)
        } else {
            (self.max_value, self.min_value)
        };
        let mut v = lo + (hi - lo) * t;
        if self.whole_numbers {
            v = v.round();
        }
        let v = if v.is_finite() { v.clamp(lo, hi) } else { lo };
        self.value = v;
        v
    }

    /// Sets the value clamped into range. Non-finite input selects the lower bound, and
    /// `whole_numbers` rounds to a whole number within the bounds.
    pub fn set_value(&mut self, value: f32) {
        let (lo, hi) = if self.min_value <= self.max_value {
            (self.min_value, self.max_value)
        } else {
            (self.max_value, self.min_value)
        };
        self.value = if value.is_finite() {
            value.clamp(lo, hi)
        } else {
            lo
        };
        if self.whole_numbers {
            self.value = self.value.round().clamp(lo, hi);
        }
    }
}

crate::impl_component!(Slider, "Slider");

/// Draggable one-dimensional scrollbar. The handle length reflects `size` and its position
/// reflects `value`; pointer drags and keyboard arrows update the value and emit `ValueChanged`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Scrollbar {
    /// Current scroll value in 0..=1.
    pub value: f32,
    /// Visible fraction of the content (handle length fraction, 0..=1).
    pub size: f32,
    /// When false, user input is ignored and the scrollbar is drawn dimmed; defaults to true.
    pub interactable: bool,
    /// When false, input is ignored and the scrollbar is drawn dimmed; defaults to true.
    pub enabled: bool,
    /// Orientation and direction of increasing value; defaults to `LeftToRight`.
    pub direction: SliderDirection,
    /// Fill color of the scrollbar handle; defaults to rgb(190, 196, 208).
    pub handle_color: Color,
    /// Fill color of the track; defaults to rgb(58, 64, 76).
    pub track_color: Color,
}

impl Default for Scrollbar {
    fn default() -> Self {
        Self {
            value: 0.0,
            size: 0.25,
            interactable: true,
            enabled: true,
            direction: SliderDirection::LeftToRight,
            handle_color: Color::from_rgb8(190, 196, 208),
            track_color: Color::from_rgb8(58, 64, 76),
        }
    }
}

impl Scrollbar {
    /// Creates a scrollbar whose handle covers `size` of the track.
    /// `size` is clamped to 0.05..=1.0; the value starts at 0.0.
    pub fn new(size: f32) -> Self {
        Self {
            size: size.clamp(0.05, 1.0),
            ..Self::default()
        }
    }

    /// Sets the scroll value clamped to 0..=1 (non-finite input selects 0.0) and returns the new
    /// value.
    pub fn set_value(&mut self, value: f32) -> f32 {
        self.value = if value.is_finite() {
            value.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.value
    }
}

crate::impl_component!(Scrollbar, "Scrollbar");

/// Scrolls its first direct UI child ("content") inside its own rect. Overflowing content is
/// clipped to the ScrollRect rectangle. Positions are normalized 0..=1.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ScrollRect {
    /// Enables horizontal scrolling and content shifting; defaults to false.
    pub horizontal: bool,
    /// Enables vertical scrolling and content shifting; defaults to true.
    pub vertical: bool,
    /// Multiplier for mouse-wheel scrolling (wheel delta times 0.1 times this value). Negative
    /// values are clamped to 0.0 and non-finite values fall back to 1.0; defaults to 1.0.
    pub scroll_sensitivity: f32,
    /// Normalized horizontal scroll position in 0..=1 (0 shows the content's left edge); used only
    /// when `horizontal` is true; defaults to 0.0.
    pub horizontal_normalized_position: f32,
    /// Normalized vertical scroll position in 0..=1: 0 aligns the content top with the viewport
    /// top, and 1 aligns the bottoms. Used only when `vertical` is true; defaults to 1.0.
    pub vertical_normalized_position: f32,
    /// When true, vertical dragging scrolls the content. When false, vertical drag input is
    /// ignored while horizontal drag and mouse-wheel scrolling still work. Defaults to true.
    pub inertia: bool,
    /// When false, the scroll rect does not shift or clip content and ignores input; defaults to
    /// true.
    pub enabled: bool,
}

impl Default for ScrollRect {
    fn default() -> Self {
        Self {
            horizontal: false,
            vertical: true,
            scroll_sensitivity: 1.0,
            horizontal_normalized_position: 0.0,
            vertical_normalized_position: 1.0,
            inertia: true,
            enabled: true,
        }
    }
}

impl ScrollRect {
    /// Creates an enabled vertical-only scroll rect with default scroll position 1.0 and
    /// wheel sensitivity 1.0.
    pub fn new() -> Self {
        Self::default()
    }

    /// Enables or disables horizontal scrolling and returns the scroll rect.
    pub fn with_horizontal(mut self, horizontal: bool) -> Self {
        self.horizontal = horizontal;
        self
    }

    /// Enables or disables vertical scrolling and returns the scroll rect.
    pub fn with_vertical(mut self, vertical: bool) -> Self {
        self.vertical = vertical;
        self
    }
}

crate::impl_component!(ScrollRect, "ScrollRect");
