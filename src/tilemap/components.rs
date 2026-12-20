use serde::{Deserialize, Serialize};

use crate::math::Color;

/// Enables rendering of the [`Tilemap`](crate::tilemap::Tilemap) on the same GameObject.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TilemapRenderer {
    /// When `false`, the tilemap on this object is not drawn.
    pub enabled: bool,
    /// Higher sorting orders draw on top of lower ones.
    pub sorting_order: i32,
    /// Multiplied with each tile's own color.
    pub color: Color,
}

impl Default for TilemapRenderer {
    fn default() -> Self {
        Self {
            enabled: true,
            sorting_order: 0,
            color: Color::WHITE,
        }
    }
}

impl TilemapRenderer {
    /// Creates a renderer with default settings (enabled, sorting order `0`, white tint).
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the sorting order; higher values draw on top of lower ones.
    pub fn with_sorting_order(mut self, order: i32) -> Self {
        self.sorting_order = order;
        self
    }

    /// Sets the tint multiplied with each tile's color.
    pub fn with_color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }
}

crate::impl_component!(TilemapRenderer, "TilemapRenderer");

/// Enables 2D collision against solid tiles of the [`Tilemap`](crate::tilemap::Tilemap) on the same GameObject.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TilemapCollider {
    /// When `false`, solid tiles are not exposed to collision queries and raycasts.
    pub enabled: bool,
}

impl Default for TilemapCollider {
    fn default() -> Self {
        Self { enabled: true }
    }
}

impl TilemapCollider {
    /// Creates an enabled collider marker.
    pub fn new() -> Self {
        Self::default()
    }
}

crate::impl_component!(TilemapCollider, "TilemapCollider");
