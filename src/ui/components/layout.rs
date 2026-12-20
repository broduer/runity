//! Layout components: padding, layout groups and fitters.

use serde::{Deserialize, Serialize};

use crate::math::Vec2;

use super::graphics::TextAlignment;

// ---------------------------------------------------------------------------
// Layout
// ---------------------------------------------------------------------------

/// Padding or inset values in pixels around one UI rect; all fields default to 0.0.
#[derive(Copy, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UiPadding {
    /// Inset from the left edge in pixels; defaults to 0.0.
    pub left: f32,
    /// Inset from the right edge in pixels; defaults to 0.0.
    pub right: f32,
    /// Inset from the top edge in pixels; defaults to 0.0.
    pub top: f32,
    /// Inset from the bottom edge in pixels; defaults to 0.0.
    pub bottom: f32,
}

impl UiPadding {
    /// Creates padding with the same pixel value on all four sides.
    pub fn all(value: f32) -> Self {
        Self {
            left: value,
            right: value,
            top: value,
            bottom: value,
        }
    }

    /// Creates padding with `horizontal` on the left and right and `vertical` on the top and
    /// bottom.
    pub fn symmetric(horizontal: f32, vertical: f32) -> Self {
        Self {
            left: horizontal,
            right: horizontal,
            top: vertical,
            bottom: vertical,
        }
    }
}

/// Overrides the size a layout group assigns to this element.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct LayoutElement {
    /// When true, layout groups, fitters and preferred-size queries ignore this element. Its own
    /// `RectTransform` placement is left unchanged. Defaults to false.
    pub ignore_layout: bool,
    /// Optional minimum width in pixels, used by [`ContentSizeFitter`] in `MinSize` mode; unset
    /// values count as 0.0 there.
    pub min_width: Option<f32>,
    /// Optional minimum height in pixels, used by [`ContentSizeFitter`] in `MinSize` mode; unset
    /// values count as 0.0 there.
    pub min_height: Option<f32>,
    /// Optional preferred width in pixels, used by layout groups, [`ContentSizeFitter`] and
    /// preferred-size queries; unset values fall back to the current width.
    pub preferred_width: Option<f32>,
    /// Optional preferred height in pixels, used by layout groups, [`ContentSizeFitter`] and
    /// preferred-size queries; unset values fall back to the current height.
    pub preferred_height: Option<f32>,
    /// Optional flexible width weight used when a [`HorizontalLayoutGroup`] distributes extra
    /// width; unset or non-positive values count as 0.0.
    pub flexible_width: Option<f32>,
    /// Optional flexible height weight used when a [`VerticalLayoutGroup`] distributes extra
    /// height; unset or non-positive values count as 0.0.
    pub flexible_height: Option<f32>,
}

impl LayoutElement {
    /// Creates a layout element with preferred width and height set to the given pixel values.
    pub fn preferred(width: f32, height: f32) -> Self {
        Self {
            preferred_width: Some(width),
            preferred_height: Some(height),
            ..Self::default()
        }
    }

    /// Creates a layout element with `ignore_layout` set to true.
    pub fn ignore() -> Self {
        Self {
            ignore_layout: true,
            ..Self::default()
        }
    }
}

crate::impl_component!(LayoutElement, "LayoutElement");

/// Arranges direct UI children left to right with optional padding, spacing and cross-axis
/// alignment. Children are placed in the padded content area of this element's rect.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HorizontalLayoutGroup {
    /// Padding in pixels applied inside the group's rect before placing children; defaults to zero.
    pub padding: UiPadding,
    /// Gap in pixels between adjacent children (negative or non-finite values are treated as 0.0);
    /// defaults to 0.0.
    pub spacing: f32,
    /// Cross-axis alignment of each child. Uses the vertical component (upper, middle, lower)
    /// of the alignment; defaults to `UpperLeft`.
    pub child_alignment: TextAlignment,
    /// When true, each child uses its preferred width from layout data instead of its current
    /// width; defaults to false.
    pub control_child_width: bool,
    /// When true, each child is stretched to the group's content height; defaults to true.
    pub control_child_height: bool,
    /// When true, leftover width is shared among children in proportion to their
    /// `LayoutElement::flexible_width` (equally if none is set); defaults to false.
    pub child_force_expand_width: bool,
    /// When true, children expand to the group's content height even if
    /// `control_child_height` is false; defaults to false.
    pub child_force_expand_height: bool,
    /// When true, children are arranged in reverse order; defaults to false.
    pub reverse_arrangement: bool,
    /// When false, the group leaves children where they are; defaults to true.
    pub enabled: bool,
}

impl Default for HorizontalLayoutGroup {
    fn default() -> Self {
        Self {
            padding: UiPadding::default(),
            spacing: 0.0,
            child_alignment: TextAlignment::UpperLeft,
            control_child_width: false,
            control_child_height: true,
            child_force_expand_width: false,
            child_force_expand_height: false,
            reverse_arrangement: false,
            enabled: true,
        }
    }
}

impl HorizontalLayoutGroup {
    /// Creates an enabled horizontal layout group with the given spacing (clamped to at least 0.0)
    /// and default settings.
    pub fn new(spacing: f32) -> Self {
        Self {
            spacing: spacing.max(0.0),
            ..Self::default()
        }
    }

    /// Sets the inner padding and returns the group.
    pub fn with_padding(mut self, padding: UiPadding) -> Self {
        self.padding = padding;
        self
    }

    /// Sets the cross-axis child alignment and returns the group.
    pub fn with_child_alignment(mut self, alignment: TextAlignment) -> Self {
        self.child_alignment = alignment;
        self
    }
}

crate::impl_component!(HorizontalLayoutGroup, "HorizontalLayoutGroup");

/// Arranges direct UI children top to bottom with optional padding, spacing and cross-axis
/// alignment. Children are placed in the padded content area of this element's rect.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VerticalLayoutGroup {
    /// Padding in pixels applied inside the group's rect before placing children; defaults to zero.
    pub padding: UiPadding,
    /// Gap in pixels between adjacent children (negative or non-finite values are treated as 0.0);
    /// defaults to 0.0.
    pub spacing: f32,
    /// Cross-axis alignment of each child. Uses the horizontal component (left, center, right)
    /// of the alignment; defaults to `UpperLeft`.
    pub child_alignment: TextAlignment,
    /// When true, each child is stretched to the group's content width; defaults to true.
    pub control_child_width: bool,
    /// When true, each child uses its preferred height from layout data instead of its current
    /// height; defaults to false.
    pub control_child_height: bool,
    /// When true, children expand to the group's content width even if `control_child_width` is
    /// false; defaults to false.
    pub child_force_expand_width: bool,
    /// When true, leftover height is shared among children in proportion to their
    /// `LayoutElement::flexible_height` (equally if none is set); defaults to false.
    pub child_force_expand_height: bool,
    /// When true, children are arranged in reverse order; defaults to false.
    pub reverse_arrangement: bool,
    /// When false, the group leaves children where they are; defaults to true.
    pub enabled: bool,
}

impl Default for VerticalLayoutGroup {
    fn default() -> Self {
        Self {
            padding: UiPadding::default(),
            spacing: 0.0,
            child_alignment: TextAlignment::UpperLeft,
            control_child_width: true,
            control_child_height: false,
            child_force_expand_width: false,
            child_force_expand_height: false,
            reverse_arrangement: false,
            enabled: true,
        }
    }
}

impl VerticalLayoutGroup {
    /// Creates an enabled vertical layout group with the given spacing (clamped to at least 0.0)
    /// and default settings.
    pub fn new(spacing: f32) -> Self {
        Self {
            spacing: spacing.max(0.0),
            ..Self::default()
        }
    }

    /// Sets the inner padding and returns the group.
    pub fn with_padding(mut self, padding: UiPadding) -> Self {
        self.padding = padding;
        self
    }

    /// Sets the cross-axis child alignment and returns the group.
    pub fn with_child_alignment(mut self, alignment: TextAlignment) -> Self {
        self.child_alignment = alignment;
        self
    }
}

crate::impl_component!(VerticalLayoutGroup, "VerticalLayoutGroup");

/// Corner of the grid where the first cell is placed; also sets the fill direction.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GridStartCorner {
    /// Starts at the top-left and fills left to right, top to bottom; the default.
    UpperLeft,
    /// Starts at the top-right and fills right to left, top to bottom.
    UpperRight,
    /// Starts at the bottom-left and fills left to right, bottom to top.
    LowerLeft,
    /// Starts at the bottom-right and fills right to left, bottom to top.
    LowerRight,
}

impl Default for GridStartCorner {
    fn default() -> Self {
        GridStartCorner::UpperLeft
    }
}

/// Order in which a grid layout fills cells.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GridStartAxis {
    /// Fills across columns first (row-major), wrapping to the next row; the default.
    Horizontal,
    /// Fills down rows first (column-major), wrapping to the next column.
    Vertical,
}

impl Default for GridStartAxis {
    fn default() -> Self {
        GridStartAxis::Horizontal
    }
}

/// How a [`GridLayoutGroup`] decides how many columns to use.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GridConstraint {
    /// Fits as many columns as the content width allows for `cell_size.x` and `spacing.x` (at least
    /// one); the default.
    Flexible,
    /// Uses exactly `constraint_count` columns (at least one).
    FixedColumnCount,
    /// Uses `constraint_count` rows (at least one); the column count is derived from the child
    /// count.
    FixedRowCount,
}

impl Default for GridConstraint {
    fn default() -> Self {
        GridConstraint::Flexible
    }
}

/// Arranges direct UI children in a uniform grid of fixed-size cells. Cells are laid out in the
/// padded content area of this element's rect.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GridLayoutGroup {
    /// Width and height of each grid cell in pixels; defaults to (80, 80). Negative or
    /// non-finite values are clamped to 0.0 when arranging.
    pub cell_size: Vec2,
    /// Horizontal and vertical gaps in pixels between cells; defaults to zero. Negative or
    /// non-finite values are clamped to 0.0 when arranging.
    pub spacing: Vec2,
    /// Padding in pixels applied inside the group's rect before placing cells; defaults to zero.
    pub padding: UiPadding,
    /// Corner where the first cell is placed and the directions in which rows and columns grow;
    /// defaults to `UpperLeft`.
    pub start_corner: GridStartCorner,
    /// Whether cells fill across rows first or down columns first; defaults to `Horizontal`.
    pub start_axis: GridStartAxis,
    /// Policy for choosing the column count; defaults to `Flexible`.
    pub constraint: GridConstraint,
    /// Number of columns for `FixedColumnCount` or rows for `FixedRowCount` (clamped to at
    /// least one when arranging); ignored by `Flexible`; defaults to 2.
    pub constraint_count: usize,
    /// Aligns the whole grid inside the padded content area using both the horizontal and
    /// vertical components (upper = top, middle = centered, lower = bottom); defaults to
    /// `UpperLeft`.
    pub child_alignment: TextAlignment,
    /// When false, the group leaves children where they are; defaults to true.
    pub enabled: bool,
}

impl Default for GridLayoutGroup {
    fn default() -> Self {
        Self {
            cell_size: Vec2::new(80.0, 80.0),
            spacing: Vec2::ZERO,
            padding: UiPadding::default(),
            start_corner: GridStartCorner::UpperLeft,
            start_axis: GridStartAxis::Horizontal,
            constraint: GridConstraint::Flexible,
            constraint_count: 2,
            child_alignment: TextAlignment::UpperLeft,
            enabled: true,
        }
    }
}

impl GridLayoutGroup {
    /// Creates an enabled grid layout group with the given cell size (negative components clamped
    /// to 0.0) and default settings.
    pub fn new(cell_size: Vec2) -> Self {
        Self {
            cell_size: Vec2::new(cell_size.x.max(0.0), cell_size.y.max(0.0)),
            ..Self::default()
        }
    }

    /// Sets the horizontal and vertical gaps between cells and returns the group.
    pub fn with_spacing(mut self, spacing: Vec2) -> Self {
        self.spacing = spacing;
        self
    }

    /// Sets the constraint policy and its count, then returns the group.
    pub fn with_constraint(mut self, constraint: GridConstraint, count: usize) -> Self {
        self.constraint = constraint;
        self.constraint_count = count;
        self
    }
}

crate::impl_component!(GridLayoutGroup, "GridLayoutGroup");

/// How a [`ContentSizeFitter`] sizes one axis to its content.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FitMode {
    /// Leaves the current size unchanged; the default.
    Unconstrained,
    /// Uses the measured minimum size of the content.
    MinSize,
    /// Uses the measured preferred size of the content.
    PreferredSize,
}

impl Default for FitMode {
    fn default() -> Self {
        FitMode::Unconstrained
    }
}

/// Resizes its rect to fit content along each axis according to [`FitMode`], keeping the pivot
/// position fixed. Content size comes from an attached layout group, [`LayoutElement`],
/// measured [`Text`](super::graphics::Text), or the bounds of the direct children.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ContentSizeFitter {
    /// Fit mode for the width; defaults to `Unconstrained`.
    pub horizontal_fit: FitMode,
    /// Fit mode for the height; defaults to `Unconstrained`.
    pub vertical_fit: FitMode,
    /// When false, the fitter leaves the rect unchanged; defaults to true.
    pub enabled: bool,
}

impl Default for ContentSizeFitter {
    fn default() -> Self {
        Self {
            horizontal_fit: FitMode::Unconstrained,
            vertical_fit: FitMode::Unconstrained,
            enabled: true,
        }
    }
}

impl ContentSizeFitter {
    /// Creates an enabled fitter that uses `PreferredSize` on both axes.
    pub fn preferred_size() -> Self {
        Self {
            horizontal_fit: FitMode::PreferredSize,
            vertical_fit: FitMode::PreferredSize,
            enabled: true,
        }
    }

    /// Sets the horizontal and vertical fit modes and returns the fitter.
    pub fn with_fit(mut self, horizontal: FitMode, vertical: FitMode) -> Self {
        self.horizontal_fit = horizontal;
        self.vertical_fit = vertical;
        self
    }
}

crate::impl_component!(ContentSizeFitter, "ContentSizeFitter");

/// How an [`AspectRatioFitter`] uses `aspect_ratio` (width divided by height) to size its rect.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AspectMode {
    /// No aspect adjustment; the default.
    None,
    /// Keeps the current width and sets height to width divided by the ratio.
    WidthControlsHeight,
    /// Keeps the current height and sets width to height times the ratio.
    HeightControlsWidth,
    /// Picks the largest rect with the aspect ratio that fits inside the parent, placing the
    /// pivot at the parent center.
    FitInParent,
    /// Picks the smallest rect with the aspect ratio that covers the parent, placing the
    /// pivot at the parent center.
    EnvelopeParent,
}

impl Default for AspectMode {
    fn default() -> Self {
        AspectMode::None
    }
}

/// Adjusts the element's rect to a target aspect ratio according to [`AspectMode`]. Resizing
/// keeps the pivot fixed, except in the parent-fit modes which place the pivot at the parent
/// center.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AspectRatioFitter {
    /// Sizing mode applied to the rect; defaults to `None`.
    pub aspect_mode: AspectMode,
    /// Width / height.
    pub aspect_ratio: f32,
    /// When false, the fitter leaves the rect unchanged; defaults to true.
    pub enabled: bool,
}

impl Default for AspectRatioFitter {
    fn default() -> Self {
        Self {
            aspect_mode: AspectMode::None,
            aspect_ratio: 1.0,
            enabled: true,
        }
    }
}

impl AspectRatioFitter {
    /// Creates an enabled fitter with the given mode and ratio; non-finite or non-positive ratios
    /// fall back to 1.0.
    pub fn new(aspect_mode: AspectMode, aspect_ratio: f32) -> Self {
        let ratio = if aspect_ratio.is_finite() && aspect_ratio > 0.0 {
            aspect_ratio
        } else {
            1.0
        };
        Self {
            aspect_mode,
            aspect_ratio: ratio,
            enabled: true,
        }
    }
}

crate::impl_component!(AspectRatioFitter, "AspectRatioFitter");
