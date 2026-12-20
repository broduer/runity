//! Clipping components.

use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------
// Clipping
// ---------------------------------------------------------------------------

/// Clips child graphics to this element's rectangle (maskable graphics only).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Mask {
    /// When true (default), the entity's own graphic is also drawn; when false, the graphic is
    /// hidden while the rect still clips descendants.
    pub show_mask_graphic: bool,
    /// When false, clipping is disabled and the graphic is drawn normally; defaults to true.
    pub enabled: bool,
}

impl Default for Mask {
    fn default() -> Self {
        Self {
            show_mask_graphic: true,
            enabled: true,
        }
    }
}

crate::impl_component!(Mask, "Mask");

/// Rectangular clipping for children, independent of any graphic.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RectMask2D {
    /// When true, descendants are clipped to this element's rect; defaults to true.
    pub enabled: bool,
}

impl Default for RectMask2D {
    fn default() -> Self {
        Self { enabled: true }
    }
}

impl RectMask2D {
    /// Creates an enabled rectangular mask.
    pub fn new() -> Self {
        Self::default()
    }
}

crate::impl_component!(RectMask2D, "RectMask2D");
