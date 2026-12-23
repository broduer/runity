//! Final RGBA image buffer (sRGB) produced by the renderer or UI.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::math::Color;

use super::{png, Texture2D};

/// A CPU-rendered RGBA image stored as row-major sRGB pixels.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ImageBuffer {
    /// Image width in pixels.
    pub width: usize,
    /// Image height in pixels.
    pub height: usize,
    /// Row-major pixels, top row first.
    pub pixels: Vec<Color>,
}

impl Default for ImageBuffer {
    fn default() -> Self {
        Self::new(1, 1, Color::BLACK)
    }
}

impl ImageBuffer {
    /// Creates an image filled with `fill`; `width` and `height` are clamped to at least 1.
    pub fn new(width: usize, height: usize, fill: Color) -> Self {
        let width = width.max(1);
        let height = height.max(1);
        Self {
            width,
            height,
            pixels: vec![fill; width * height],
        }
    }

    /// Creates an image by calling `f(x, y)` for every pixel, row by row from the top.
    ///
    /// `width` and `height` are clamped to at least 1.
    pub fn from_fn(width: usize, height: usize, mut f: impl FnMut(usize, usize) -> Color) -> Self {
        let width = width.max(1);
        let height = height.max(1);
        let mut pixels = Vec::with_capacity(width * height);
        for y in 0..height {
            for x in 0..width {
                pixels.push(f(x, y));
            }
        }
        Self {
            width,
            height,
            pixels,
        }
    }

    /// Returns the pixel at `(x, y)`, or [`Color::CLEAR`] when the coordinates are out of
    /// bounds.
    pub fn pixel(&self, x: usize, y: usize) -> Color {
        if x < self.width && y < self.height {
            self.pixels
                .get(y * self.width + x)
                .copied()
                .unwrap_or(Color::CLEAR)
        } else {
            Color::CLEAR
        }
    }

    /// Returns the pixel at `(x, y)`, or `None` when the coordinates are out of bounds.
    pub fn get(&self, x: usize, y: usize) -> Option<Color> {
        if x < self.width && y < self.height {
            self.pixels.get(y * self.width + x).copied()
        } else {
            None
        }
    }

    /// Writes `color` to `(x, y)`; out-of-bounds coordinates are ignored.
    pub fn set_pixel(&mut self, x: usize, y: usize, color: Color) {
        if x < self.width && y < self.height {
            let idx = y * self.width + x;
            if idx < self.pixels.len() {
                self.pixels[idx] = color;
            }
        }
    }

    /// Sets every pixel to `color`.
    pub fn fill(&mut self, color: Color) {
        for p in &mut self.pixels {
            *p = color;
        }
    }

    /// Alpha-blends `color` over the pixel at `(x, y)` using straight-alpha source-over
    /// composition.
    ///
    /// The source alpha is clamped to `0..=1`; out-of-bounds coordinates and fully transparent
    /// colors are ignored. Over a transparent destination the stored color is `color.rgb` and
    /// the alpha is `a`. In general the destination alpha becomes `a + dst_alpha * (1 - a)` and
    /// the stored RGB is weighted by the destination alpha.
    pub fn blend_pixel(&mut self, x: i32, y: i32, color: Color) {
        if x < 0 || y < 0 || x as usize >= self.width || y as usize >= self.height {
            return;
        }
        let idx = y as usize * self.width + x as usize;
        if idx >= self.pixels.len() {
            return;
        }
        let a = color.a.clamp(0.0, 1.0);
        if a <= 0.0 {
            return;
        }
        let dst = self.pixels[idx];
        let dst_a = if dst.a.is_finite() {
            dst.a.clamp(0.0, 1.0)
        } else {
            0.0
        };
        if dst_a <= 0.0 {
            self.pixels[idx] = Color::new(color.r, color.g, color.b, a);
            return;
        }
        let out_a = a + dst_a * (1.0 - a);
        let inv = 1.0 / out_a;
        let dst_w = dst_a * (1.0 - a);
        self.pixels[idx] = Color::new(
            (color.r * a + dst.r * dst_w) * inv,
            (color.g * a + dst.g * dst_w) * inv,
            (color.b * a + dst.b * dst_w) * inv,
            out_a.clamp(0.0, 1.0),
        );
    }

    /// Copies the pixels into a new [`Texture2D`] with the given name.
    pub fn to_texture(&self, name: impl Into<String>) -> Texture2D {
        Texture2D {
            name: name.into(),
            width: self.width,
            height: self.height,
            pixels: self.pixels.clone(),
        }
    }

    /// Encodes the image as an RGBA8 PNG and returns the file bytes.
    ///
    /// Returns an error message when encoding fails.
    pub fn to_png_bytes(&self) -> Result<Vec<u8>, String> {
        let mut px = Vec::with_capacity(self.width * self.height);
        for y in 0..self.height {
            for x in 0..self.width {
                px.push(self.pixel(x, y).to_rgba8());
            }
        }
        png::encode_rgba(self.width, self.height, &px)
    }

    /// Encodes the image as PNG and writes it to `path`, creating parent directories when
    /// needed.
    ///
    /// Returns an error message when a directory cannot be created or the file cannot be
    /// written.
    pub fn save_png(&self, path: impl AsRef<Path>) -> Result<(), String> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
            }
        }
        std::fs::write(path, self.to_png_bytes()?)
            .map_err(|e| format!("cannot write {}: {e}", path.display()))
    }

    /// Writes the image as a binary PPM (`P6`, 8-bit RGB) to `path`.
    ///
    /// Parent directories are not created. Returns an error message when the file cannot be
    /// written.
    pub fn save_ppm(&self, path: impl AsRef<Path>) -> Result<(), String> {
        let path = path.as_ref();
        let mut out = Vec::with_capacity(self.width * self.height * 3 + 32);
        out.extend_from_slice(format!("P6\n{} {}\n255\n", self.width, self.height).as_bytes());
        for y in 0..self.height {
            for x in 0..self.width {
                out.extend_from_slice(&self.pixel(x, y).to_rgb8());
            }
        }
        std::fs::write(path, out).map_err(|e| format!("cannot write {}: {e}", path.display()))
    }

    /// Average luminance in 0..=1, used by tests and diagnostics.
    pub fn average_luminance(&self) -> f32 {
        if self.pixels.is_empty() {
            return 0.0;
        }
        self.pixels.iter().map(|c| c.luminance()).sum::<f32>() / self.pixels.len() as f32
    }

    /// Counts pixels that differ noticeably from `color`.
    pub fn count_pixels_different_from(&self, color: Color, tolerance: f32) -> usize {
        self.pixels
            .iter()
            .filter(|c| {
                (c.r - color.r).abs() > tolerance
                    || (c.g - color.g).abs() > tolerance
                    || (c.b - color.b).abs() > tolerance
            })
            .count()
    }
}
