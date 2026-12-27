//! 2D textures stored as row-major sRGB pixels, top row first. UV `(0, 0)` is the top-left corner.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::math::{Color, Vec2};

use super::png;

/// A CPU texture stored as row-major sRGB pixels, with `(0, 0)` at the top-left.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Texture2D {
    /// Name used for lookups, diagnostics and as the file stem when loading a PNG.
    pub name: String,
    /// Width in pixels (at least 1).
    pub width: usize,
    /// Height in pixels (at least 1).
    pub height: usize,
    /// Row-major pixels, `y = 0` is the top row.
    pub pixels: Vec<Color>,
}

impl Default for Texture2D {
    fn default() -> Self {
        Self::new("Default", 1, 1, Color::WHITE)
    }
}

impl Texture2D {
    /// Creates a texture filled with `fill`. `width` and `height` are clamped to at least 1.
    pub fn new(name: impl Into<String>, width: usize, height: usize, fill: Color) -> Self {
        let width = width.max(1);
        let height = height.max(1);
        Self {
            name: name.into(),
            width,
            height,
            pixels: vec![fill; width * height],
        }
    }

    /// Creates a texture by calling `f(x, y)` for every pixel in row-major order (top row first).
    ///
    /// `width` and `height` are clamped to at least 1.
    pub fn from_fn(
        name: impl Into<String>,
        width: usize,
        height: usize,
        mut f: impl FnMut(usize, usize) -> Color,
    ) -> Self {
        let width = width.max(1);
        let height = height.max(1);
        let mut pixels = Vec::with_capacity(width * height);
        for y in 0..height {
            for x in 0..width {
                pixels.push(f(x, y));
            }
        }
        Self {
            name: name.into(),
            width,
            height,
            pixels,
        }
    }

    /// Creates a texture from tightly packed RGBA8 bytes in row-major order.
    ///
    /// Pixels without four available bytes become `Color::CLEAR`; extra bytes are ignored.
    /// `width` and `height` are clamped to at least 1.
    pub fn from_rgba8(name: impl Into<String>, width: usize, height: usize, data: &[u8]) -> Self {
        let width = width.max(1);
        let height = height.max(1);
        let mut pixels = Vec::with_capacity(width * height);
        for i in 0..width * height {
            let b = i * 4;
            if b + 3 < data.len() {
                pixels.push(Color::from_rgba8(
                    data[b],
                    data[b + 1],
                    data[b + 2],
                    data[b + 3],
                ));
            } else {
                pixels.push(Color::CLEAR);
            }
        }
        Self {
            name: name.into(),
            width,
            height,
            pixels,
        }
    }

    /// Creates a texture from RGBA8 pixel tuples, storing one pixel per slice entry.
    ///
    /// The slice is used as-is; `width` and `height` are clamped to at least 1 but are not
    /// checked against `pixels.len()`.
    pub fn from_rgba_u8_slice(
        name: impl Into<String>,
        width: usize,
        height: usize,
        pixels: &[[u8; 4]],
    ) -> Self {
        Self {
            name: name.into(),
            width: width.max(1),
            height: height.max(1),
            pixels: pixels
                .iter()
                .map(|p| Color::from_rgba8(p[0], p[1], p[2], p[3]))
                .collect(),
        }
    }

    /// Returns row-major RGBA8 pixels, one `[r, g, b, a]` per `(x, y)` in `width * height`.
    ///
    /// Missing pixels (when the buffer is shorter than `width * height`) become transparent black.
    pub fn to_rgba_u8(&self) -> Vec<[u8; 4]> {
        let mut out = Vec::with_capacity(self.width * self.height);
        for y in 0..self.height {
            for x in 0..self.width {
                out.push(self.get_pixel(x, y).to_rgba8());
            }
        }
        out
    }

    /// Two-color checkerboard for tests and prototypes.
    pub fn checker(name: impl Into<String>, size: usize, cell: usize, a: Color, b: Color) -> Self {
        let cell = cell.max(1);
        Self::from_fn(name, size, size, |x, y| {
            if ((x / cell) + (y / cell)) % 2 == 0 {
                a
            } else {
                b
            }
        })
    }

    /// Vertical gradient from `top` to `bottom`.
    pub fn gradient(
        name: impl Into<String>,
        width: usize,
        height: usize,
        top: Color,
        bottom: Color,
    ) -> Self {
        let h = height.max(1);
        Self::from_fn(name, width, h, |_, y| {
            Color::lerp(top, bottom, y as f32 / (h - 1).max(1) as f32)
        })
    }

    /// Procedural noise texture (alpha 1).
    pub fn noise(name: impl Into<String>, width: usize, height: usize, scale: f32) -> Self {
        let s = if scale.abs() < 1e-4 { 1.0 } else { scale };
        Self::from_fn(name, width, height, |x, y| {
            let n = crate::math::fbm2(x as f32 * s, y as f32 * s, 4, 2.0, 0.5) * 0.5 + 0.5;
            Color::rgb(n, n, n)
        })
    }

    /// Generates a soft radial disc (white, transparent outside) useful for particles and UI
    /// sprites.
    pub fn radial(name: impl Into<String>, size: usize, inner: Color, outer: Color) -> Self {
        let s = size.max(2);
        let c = (s - 1) as f32 * 0.5;
        Self::from_fn(name, s, s, |x, y| {
            let d = ((x as f32 - c).powi(2) + (y as f32 - c).powi(2)).sqrt() / c;
            let t = (1.0 - d).clamp(0.0, 1.0);
            let col = Color::lerp(outer, inner, t);
            Color::new(col.r, col.g, col.b, t.clamp(0.0, 1.0) * inner.a)
        })
    }

    /// Returns the color at pixel `(x, y)`, or `Color::CLEAR` when out of bounds. `(0, 0)` is
    /// top-left.
    pub fn get_pixel(&self, x: usize, y: usize) -> Color {
        if x < self.width && y < self.height && y * self.width + x < self.pixels.len() {
            self.pixels[y * self.width + x]
        } else {
            Color::CLEAR
        }
    }

    /// Sets the color at pixel `(x, y)`; out-of-bounds coordinates are ignored.
    pub fn set_pixel(&mut self, x: usize, y: usize, color: Color) {
        if x < self.width && y < self.height {
            let idx = y * self.width + x;
            if idx < self.pixels.len() {
                self.pixels[idx] = color;
            }
        }
    }

    /// Flips the pixel rows in place so the top row becomes the bottom row.
    ///
    /// Does nothing when `pixels.len()` does not equal `width * height`.
    pub fn flip_vertical(&mut self) {
        let w = self.width;
        let h = self.height;
        if self.pixels.len() != w * h {
            return;
        }
        for y in 0..h / 2 {
            for x in 0..w {
                let a = y * w + x;
                let b = (h - 1 - y) * w + x;
                self.pixels.swap(a, b);
            }
        }
    }

    fn texel(&self, x: i32, y: i32) -> Color {
        if self.width == 0 || self.height == 0 || self.pixels.is_empty() {
            return Color::WHITE;
        }
        let w = self.width as i32;
        let h = self.height as i32;
        let xx = x.rem_euclid(w) as usize;
        let yy = y.rem_euclid(h) as usize;
        self.pixels
            .get(yy * self.width + xx)
            .copied()
            .unwrap_or(Color::WHITE)
    }

    fn texel_clamped(&self, x: i32, y: i32) -> Color {
        if self.width == 0 || self.height == 0 || self.pixels.is_empty() {
            return Color::WHITE;
        }
        let xx = x.clamp(0, self.width as i32 - 1) as usize;
        let yy = y.clamp(0, self.height as i32 - 1) as usize;
        self.pixels
            .get(yy * self.width + xx)
            .copied()
            .unwrap_or(Color::WHITE)
    }

    fn texel_mode(&self, x: i32, y: i32, repeat: bool) -> Color {
        if repeat {
            self.texel(x, y)
        } else {
            self.texel_clamped(x, y)
        }
    }

    fn sample_nearest_mode(&self, uv: Vec2, repeat: bool) -> Color {
        if !uv.x.is_finite() || !uv.y.is_finite() {
            return Color::WHITE;
        }
        let x = (uv.x * self.width as f32).floor() as i32;
        let y = (uv.y * self.height as f32).floor() as i32;
        self.texel_mode(x, y, repeat)
    }

    fn sample_bilinear_mode(&self, uv: Vec2, repeat: bool) -> Color {
        if !uv.x.is_finite() || !uv.y.is_finite() {
            return Color::WHITE;
        }
        if self.width == 0 || self.height == 0 || self.pixels.is_empty() {
            return Color::WHITE;
        }
        let fx = uv.x * self.width as f32 - 0.5;
        let fy = uv.y * self.height as f32 - 0.5;
        let x0 = fx.floor() as i32;
        let y0 = fy.floor() as i32;
        let tx = fx - x0 as f32;
        let ty = fy - y0 as f32;
        let c00 = self.texel_mode(x0, y0, repeat);
        let c10 = self.texel_mode(x0 + 1, y0, repeat);
        let c01 = self.texel_mode(x0, y0 + 1, repeat);
        let c11 = self.texel_mode(x0 + 1, y0 + 1, repeat);
        let top = Color::lerp(c00, c10, tx);
        let bottom = Color::lerp(c01, c11, tx);
        Color::lerp(top, bottom, ty)
    }

    /// Nearest-neighbour sample with repeat wrapping; UV origin is top-left.
    pub fn sample_nearest(&self, uv: Vec2) -> Color {
        self.sample_nearest_mode(uv, true)
    }

    /// Bilinear sample with repeat wrapping; UV origin is top-left.
    pub fn sample(&self, uv: Vec2) -> Color {
        self.sample_bilinear_mode(uv, true)
    }

    /// Nearest-neighbour sample honoring wrap and filter settings; UV origin is top-left.
    ///
    /// With `settings.wrap_repeat == false`, UVs outside `0..=1` clamp to the texture edges.
    pub fn sample_nearest_with_settings(
        &self,
        uv: Vec2,
        settings: &super::TextureSettings,
    ) -> Color {
        self.sample_nearest_mode(uv, settings.wrap_repeat)
    }

    /// Bilinear or nearest-neighbour sample honoring `wrap_repeat` and `filter_bilinear`; UV
    /// origin is top-left. When wrapping is disabled, out-of-range UVs clamp to edge texels.
    pub fn sample_with_settings(&self, uv: Vec2, settings: &super::TextureSettings) -> Color {
        if settings.filter_bilinear {
            self.sample_bilinear_mode(uv, settings.wrap_repeat)
        } else {
            self.sample_nearest_mode(uv, settings.wrap_repeat)
        }
    }

    /// CPU mip chain down to 1x1 using 2x2 box filters.
    pub fn mip_chain(&self) -> Vec<Texture2D> {
        let mut chain = vec![self.clone()];
        loop {
            let last = chain.last().unwrap();
            if last.width == 1 && last.height == 1 {
                break;
            }
            let nw = (last.width / 2).max(1);
            let nh = (last.height / 2).max(1);
            let mut next = Texture2D::new(last.name.clone(), nw, nh, Color::CLEAR);
            for y in 0..nh {
                for x in 0..nw {
                    let mut acc = Color::new(0.0, 0.0, 0.0, 0.0);
                    let mut n = 0.0;
                    for dy in 0..2 {
                        for dx in 0..2 {
                            let sx = (x * 2 + dx).min(last.width - 1);
                            let sy = (y * 2 + dy).min(last.height - 1);
                            let c = last.get_pixel(sx, sy);
                            acc = Color::new(acc.r + c.r, acc.g + c.g, acc.b + c.b, acc.a + c.a);
                            n += 1.0;
                        }
                    }
                    next.set_pixel(x, y, Color::new(acc.r / n, acc.g / n, acc.b / n, acc.a / n));
                }
            }
            chain.push(next);
        }
        chain
    }

    /// Encodes the texture as an RGBA PNG. Returns an error message when encoding fails.
    pub fn to_png_bytes(&self) -> Result<Vec<u8>, String> {
        let px = self.to_rgba_u8();
        png::encode_rgba(self.width, self.height, &px)
    }

    /// Decodes PNG bytes into an RGBA texture named `name`. Returns an error message for invalid
    /// data.
    pub fn from_png_bytes(name: impl Into<String>, bytes: &[u8]) -> Result<Self, String> {
        let (w, h, px) = png::decode_rgba(bytes)?;
        Ok(Self::from_rgba_u8_slice(name, w, h, &px))
    }

    /// Writes the texture as a PNG file to `path`, creating parent directories when needed.
    ///
    /// Returns an error message when the PNG cannot be encoded or the file cannot be written.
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

    /// Reads and decodes a PNG file from `path`, using the file stem as the texture name.
    ///
    /// Returns an error message when the file cannot be read or is not a valid PNG.
    pub fn load_png(path: impl AsRef<Path>) -> Result<Self, String> {
        let path = path.as_ref();
        let bytes =
            std::fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Texture")
            .to_string();
        Self::from_png_bytes(name, &bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_and_png_roundtrip() {
        let tex = Texture2D::checker("checker", 8, 2, Color::RED, Color::BLUE);
        assert_eq!(tex.sample_nearest(Vec2::new(0.01, 0.01)), Color::RED);
        // Cell (1, 0) is odd, so it is blue.
        assert_eq!(tex.sample_nearest(Vec2::new(0.3, 0.01)), Color::BLUE);
        // Wrapping samples return the same color as the equivalent in-range location.
        let a = tex.sample_nearest(Vec2::new(1.3, 1.01));
        let b = tex.sample_nearest(Vec2::new(0.3, 0.01));
        assert_eq!(a, b);
        assert!(tex.sample(Vec2::new(f32::NAN, 0.0)) == Color::WHITE);
        let png = tex.to_png_bytes().unwrap();
        let back = Texture2D::from_png_bytes("back", &png).unwrap();
        assert_eq!(back.width, 8);
        assert_eq!(back.to_rgba_u8(), tex.to_rgba_u8());
        assert!(Texture2D::from_png_bytes("bad", b"nope").is_err());
    }

    #[test]
    fn mip_chain_and_helpers() {
        let tex = Texture2D::new("solid", 8, 8, Color::GREEN);
        let chain = tex.mip_chain();
        assert_eq!(chain.len(), 4);
        assert_eq!(chain.last().unwrap().get_pixel(0, 0), Color::GREEN);
        let radial = Texture2D::radial("glow", 16, Color::WHITE, Color::new(1.0, 1.0, 1.0, 0.0));
        assert!(radial.get_pixel(8, 8).a > 0.9);
        assert!(radial.get_pixel(0, 0).a < 0.05);
        let mut flip = Texture2D::gradient("g", 4, 4, Color::RED, Color::BLUE);
        let top = flip.get_pixel(0, 0);
        flip.flip_vertical();
        assert_eq!(flip.get_pixel(0, 3), top);
    }

    #[test]
    fn texture_settings_control_wrap_and_filtering() {
        let tex = Texture2D::from_fn("stripe", 2, 1, |x, _| {
            if x == 0 {
                Color::RED
            } else {
                Color::BLUE
            }
        });
        let clamp_nearest = crate::render::TextureSettings {
            wrap_repeat: false,
            filter_bilinear: false,
            aniso_level: 1,
        };
        let repeat_nearest = crate::render::TextureSettings {
            wrap_repeat: true,
            filter_bilinear: false,
            aniso_level: 1,
        };
        // UV x=1.25: with repeat nearest it wraps to texel 0 (red); clamped it is texel 1 (blue).
        assert_eq!(
            tex.sample_with_settings(Vec2::new(1.25, 0.5), &repeat_nearest),
            Color::RED
        );
        assert_eq!(
            tex.sample_with_settings(Vec2::new(1.25, 0.5), &clamp_nearest),
            Color::BLUE
        );
        assert_eq!(
            tex.sample_with_settings(Vec2::new(-0.25, 0.5), &clamp_nearest),
            Color::RED
        );
        // Bilinear repeat blends red and blue across the centre; nearest keeps a hard edge.
        let bilinear = crate::render::TextureSettings::default();
        let blend = tex.sample_with_settings(Vec2::new(0.5, 0.5), &bilinear);
        assert!(blend.r > 0.3 && blend.r < 0.7 && blend.b > 0.3 && blend.b < 0.7);
        let nearest = tex.sample_with_settings(Vec2::new(0.5, 0.5), &clamp_nearest);
        assert_eq!(nearest, Color::BLUE);
        // Out-of-range UVs stay finite and clamped at both ends.
        let high = tex.sample_with_settings(Vec2::new(99.0, 0.5), &clamp_nearest);
        assert_eq!(high, Color::BLUE);
        let low = tex.sample_with_settings(Vec2::new(-99.0, 0.5), &clamp_nearest);
        assert_eq!(low, Color::RED);
    }
}
