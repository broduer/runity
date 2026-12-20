//! UI graphics: Image, RawImage and Text.

use serde::{Deserialize, Serialize};

use crate::math::{Color, Rect};
use crate::render::Texture2D;

// ---------------------------------------------------------------------------
// Graphics
// ---------------------------------------------------------------------------

/// A solid or textured UI image stretched over its RectTransform.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Image {
    /// Tint multiplied with the texture, or the solid fill color when no texture is set; defaults
    /// to white.
    pub color: Color,
    /// Optional texture to draw; when `None` the rect is filled with `color`.
    pub texture: Option<Texture2D>,
    /// When true (and enabled), the rect is a hit-test target; defaults to true.
    pub raycast_target: bool,
    /// When true, the texture is scaled to fit inside the rect with its aspect ratio and centered
    /// instead of stretched; defaults to false.
    pub preserve_aspect: bool,
    /// When false, the image is neither drawn nor raycast; defaults to true.
    pub enabled: bool,
}

impl Default for Image {
    fn default() -> Self {
        Self {
            color: Color::WHITE,
            texture: None,
            raycast_target: true,
            preserve_aspect: false,
            enabled: true,
        }
    }
}

impl Image {
    /// Creates a solid color image with no texture.
    pub fn colored(color: Color) -> Self {
        Self {
            color,
            ..Self::default()
        }
    }

    /// Creates an image that draws the given texture with a white tint.
    pub fn textured(texture: Texture2D) -> Self {
        Self {
            texture: Some(texture),
            ..Self::default()
        }
    }

    /// Replaces the tint or solid fill color and returns the image.
    pub fn with_color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    /// Sets the texture to draw and returns the image.
    pub fn with_texture(mut self, texture: Texture2D) -> Self {
        self.texture = Some(texture);
        self
    }

    /// Sets whether the image accepts pointer raycasts and returns it.
    pub fn with_raycast_target(mut self, raycast_target: bool) -> Self {
        self.raycast_target = raycast_target;
        self
    }
}

crate::impl_component!(Image, "Image");

/// Draws a texture region (`uv_rect`, normalized with origin at the top-left) over its rect.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RawImage {
    /// Optional texture to draw; when `None` the rect is filled with `color`.
    pub texture: Option<Texture2D>,
    /// Tint multiplied with the texture, or the solid fill color when no texture is set; defaults
    /// to white.
    pub color: Color,
    /// Normalized texture region to sample (`x`, `y`, `width`, `height`; origin at the top-left);
    /// defaults to the full texture (0, 0, 1, 1).
    pub uv_rect: Rect,
    /// When true (and enabled), the rect is a hit-test target; defaults to true.
    pub raycast_target: bool,
    /// When false, the image is neither drawn nor raycast; defaults to true.
    pub enabled: bool,
}

impl Default for RawImage {
    fn default() -> Self {
        Self {
            texture: None,
            color: Color::WHITE,
            uv_rect: Rect::new(0.0, 0.0, 1.0, 1.0),
            raycast_target: true,
            enabled: true,
        }
    }
}

impl RawImage {
    /// Creates a raw image that draws the full texture with a white tint.
    pub fn new(texture: Texture2D) -> Self {
        Self {
            texture: Some(texture),
            ..Self::default()
        }
    }

    /// Sets the normalized texture region to sample and returns the image.
    pub fn with_uv_rect(mut self, uv_rect: Rect) -> Self {
        self.uv_rect = uv_rect;
        self
    }
}

crate::impl_component!(RawImage, "RawImage");

/// Alignment of text inside its rect, combining a horizontal (left, center, right) and a vertical
/// (upper, middle, lower) position.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TextAlignment {
    /// Top-left corner; the default alignment.
    UpperLeft,
    /// Top edge, horizontally centered.
    UpperCenter,
    /// Top-right corner.
    UpperRight,
    /// Left edge, vertically centered.
    MiddleLeft,
    /// Centered both horizontally and vertically.
    MiddleCenter,
    /// Right edge, vertically centered.
    MiddleRight,
    /// Bottom-left corner.
    LowerLeft,
    /// Bottom edge, horizontally centered.
    LowerCenter,
    /// Bottom-right corner.
    LowerRight,
}

impl Default for TextAlignment {
    fn default() -> Self {
        TextAlignment::UpperLeft
    }
}

impl TextAlignment {
    /// Horizontal factor: 0 = left, 0.5 = center, 1 = right.
    pub fn horizontal(self) -> f32 {
        match self {
            TextAlignment::UpperLeft | TextAlignment::MiddleLeft | TextAlignment::LowerLeft => 0.0,
            TextAlignment::UpperCenter
            | TextAlignment::MiddleCenter
            | TextAlignment::LowerCenter => 0.5,
            TextAlignment::UpperRight | TextAlignment::MiddleRight | TextAlignment::LowerRight => {
                1.0
            }
        }
    }

    /// Vertical factor from the top of the rect: 0 = top, 0.5 = middle, 1 = bottom.
    pub fn vertical(self) -> f32 {
        match self {
            TextAlignment::UpperLeft | TextAlignment::UpperCenter | TextAlignment::UpperRight => {
                0.0
            }
            TextAlignment::MiddleLeft
            | TextAlignment::MiddleCenter
            | TextAlignment::MiddleRight => 0.5,
            TextAlignment::LowerLeft | TextAlignment::LowerCenter | TextAlignment::LowerRight => {
                1.0
            }
        }
    }
}

/// Bitmap text rendered inside its RectTransform.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Text {
    /// Text to draw; defaults to `"New Text"`.
    pub text: String,
    /// Glyph color (alpha blended); defaults to white.
    pub color: Color,
    /// Requested cap height in pixels. The built-in bitmap font scales in whole steps.
    pub font_size: f32,
    /// Alignment of the text block inside the rect; defaults to `UpperLeft`.
    pub alignment: TextAlignment,
    /// Word-wrap at the rect width when true.
    pub wrap: bool,
    /// Extra spacing between lines as a multiplier of the glyph line height.
    pub line_spacing: f32,
    /// When true (and enabled), the text rect accepts pointer raycasts; defaults to true.
    pub raycast_target: bool,
    /// When false, the text is neither drawn nor raycast; defaults to true.
    pub enabled: bool,
}

impl Default for Text {
    fn default() -> Self {
        Self {
            text: "New Text".to_string(),
            color: Color::WHITE,
            font_size: 10.0,
            alignment: TextAlignment::UpperLeft,
            wrap: false,
            line_spacing: 1.0,
            raycast_target: true,
            enabled: true,
        }
    }
}

impl Text {
    /// Creates a text element with the given content and font size, using default styling.
    pub fn new(text: impl Into<String>, font_size: f32) -> Self {
        Self {
            text: text.into(),
            font_size,
            ..Self::default()
        }
    }

    /// Sets the glyph color and returns the text element.
    pub fn with_color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    /// Sets the text alignment and returns the text element.
    pub fn with_alignment(mut self, alignment: TextAlignment) -> Self {
        self.alignment = alignment;
        self
    }

    /// Enables or disables word-wrap at the rect width and returns the text element.
    pub fn with_wrap(mut self, wrap: bool) -> Self {
        self.wrap = wrap;
        self
    }
}

crate::impl_component!(Text, "Text");
