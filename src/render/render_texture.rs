//! Offscreen camera render targets.

use serde::{Deserialize, Serialize};

use crate::math::Color;

use super::{ImageBuffer, Texture2D};

/// Offscreen color and depth target for cameras.
///
/// Set `Camera::target_texture` to this target's name to render a camera into it instead of the
/// main image. Clear flags apply to the target's stored image and depth, so `DepthOnly` and
/// `Nothing` preserve earlier content across cameras or frames. New targets start transparent
/// black with an empty depth buffer.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RenderTexture {
    /// Target name used by `Camera::target_texture` and engine lookups.
    pub name: String,
    /// Latest sRGB color image. New targets start transparent black.
    pub image: ImageBuffer,
    /// World-surface depth buffer for the latest render, row-major, top row first;
    /// `f32::INFINITY` means empty and `0.0..=1.0` are NDC depths.
    #[serde(default)]
    pub depth: Vec<f32>,
}

impl RenderTexture {
    /// Creates a transparent black target with an empty depth buffer. `width` and `height` are
    /// clamped to at least 1.
    pub fn new(name: impl Into<String>, width: usize, height: usize) -> Self {
        let width = width.max(1);
        let height = height.max(1);
        Self {
            name: name.into(),
            image: ImageBuffer::new(width, height, Color::CLEAR),
            depth: vec![f32::INFINITY; width * height],
        }
    }

    /// Width in pixels.
    pub fn width(&self) -> usize {
        self.image.width
    }

    /// Height in pixels.
    pub fn height(&self) -> usize {
        self.image.height
    }

    /// Returns the pixel at `(x, y)`, or [`Color::CLEAR`] when the coordinates are out of
    /// bounds.
    pub fn pixel(&self, x: usize, y: usize) -> Color {
        self.image.pixel(x, y)
    }

    /// Returns the rendered pixels as a named [`Texture2D`].
    pub fn to_texture(&self) -> Texture2D {
        self.image.to_texture(self.name.clone())
    }

    /// Makes the image pixel and depth buffers match the image dimensions.
    ///
    /// Zero dimensions are clamped to 1. Short pixel or depth buffers are extended with
    /// transparent black pixels and empty depth values; extra entries are removed.
    pub(crate) fn normalize(&mut self) {
        if self.image.width == 0 {
            self.image.width = 1;
        }
        if self.image.height == 0 {
            self.image.height = 1;
        }
        let len = self.image.width.saturating_mul(self.image.height);
        if self.image.pixels.len() < len {
            self.image.pixels.resize(len, Color::CLEAR);
        } else if self.image.pixels.len() > len {
            self.image.pixels.truncate(len);
        }
        if self.depth.len() != len {
            self.depth.resize(len, f32::INFINITY);
        }
    }
}
