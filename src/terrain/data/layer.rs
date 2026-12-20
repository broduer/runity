use serde::{Deserialize, Serialize};

use crate::math::{Color, Vec2};
use crate::render::Texture2D;

/// A paintable terrain layer: base color, optional tileable texture and PBR hints.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TerrainLayer {
    /// Display name of the layer.
    pub name: String,
    /// Base color, multiplied by the texture sample when a texture is set.
    pub color: Color,
    /// 0 = rough, 1 = mirror-like.
    pub smoothness: f32,
    /// 0 = dielectric, 1 = metal.
    pub metallic: f32,
    /// Optional tileable texture. Its pixels are multiplied by `color`.
    pub texture: Option<Texture2D>,
    /// World units per texture repeat (in terrain-local XZ).
    pub tile_size: f32,
}

impl Default for TerrainLayer {
    fn default() -> Self {
        Self::new("Ground", Color::rgb(0.32, 0.52, 0.26))
    }
}

impl TerrainLayer {
    /// Creates a layer with the given name and color, default surface values (`smoothness`
    /// `0.2`, `metallic` `0.0`), no texture and a `tile_size` of `4.0` world units.
    pub fn new(name: impl Into<String>, color: Color) -> Self {
        Self {
            name: name.into(),
            color,
            smoothness: 0.2,
            metallic: 0.0,
            texture: None,
            tile_size: 4.0,
        }
    }

    /// Sets the tileable texture that is multiplied with the layer color.
    pub fn with_texture(mut self, texture: Texture2D) -> Self {
        self.texture = Some(texture);
        self
    }

    /// Sets world units per texture repeat. Non-finite values and values at or below `1e-4`
    /// are ignored.
    pub fn with_tile_size(mut self, tile_size: f32) -> Self {
        if tile_size.is_finite() && tile_size > 1e-4 {
            self.tile_size = tile_size;
        }
        self
    }

    /// Sets surface smoothness, clamped to `0.0..=1.0`; non-finite values are ignored.
    pub fn with_smoothness(mut self, smoothness: f32) -> Self {
        if smoothness.is_finite() {
            self.smoothness = smoothness.clamp(0.0, 1.0);
        }
        self
    }

    /// Sets metalness, clamped to `0.0..=1.0`; non-finite values are ignored.
    pub fn with_metallic(mut self, metallic: f32) -> Self {
        if metallic.is_finite() {
            self.metallic = metallic.clamp(0.0, 1.0);
        }
        self
    }

    /// Layer color at a terrain-local XZ position, including the tiled texture if present.
    pub fn sample_color(&self, local_x: f32, local_z: f32) -> Color {
        let mut color = sanitize_color(self.color);
        if let Some(texture) = &self.texture {
            let tile = if self.tile_size.is_finite() && self.tile_size > 1e-4 {
                self.tile_size
            } else {
                4.0
            };
            let x = if local_x.is_finite() { local_x } else { 0.0 };
            let z = if local_z.is_finite() { local_z } else { 0.0 };
            let u = (x / tile).rem_euclid(1.0);
            let v = (z / tile).rem_euclid(1.0);
            color = color.multiply(sanitize_color(texture.sample(Vec2::new(u, v))));
        }
        color
    }
}

pub(super) fn sanitize_color(c: Color) -> Color {
    let fix = |v: f32| {
        if v.is_finite() {
            v.clamp(0.0, 1.0)
        } else {
            0.0
        }
    };
    Color::new(fix(c.r), fix(c.g), fix(c.b), fix(c.a))
}
