//! Tilemaps: grid settings, tile storage, tilemap rendering and 2D collision helpers.
//!
//! A [`Tilemap`] embeds its own [`Grid`] settings, so it works standalone without a separate
//! grid object. Tiles live in a sorted map and serialize with the scene as text keys (`"x,y"`).
//! Rendering and 2D physics helpers are self-contained and read-only over the scene; the
//! physics and engine integration call them to draw maps and collide against solid tiles.

use crate::math::Color;

mod collision;
mod components;
mod grid;
mod map;
mod render;
mod tile;

pub use collision::{point_in_solid_tile, raycast_tilemaps_2d, solid_tile_colliders, TileCollider};
pub use components::{TilemapCollider, TilemapRenderer};
pub use grid::Grid;
pub use map::Tilemap;
pub use render::{render_tilemaps, render_tilemaps_for_entity, render_tilemaps_with_occlusion};
pub use tile::{Cell, Tile};

/// Maximum number of cells a single [`Tilemap::fill_rect`] call may create.
pub const MAX_FILL_CELLS: usize = 1_000_000;
/// Upper bound on tiles drawn in one render pass.
pub const MAX_RENDERED_TILES: usize = 250_000;

fn layer_matches(layer: i32, mask: u32) -> bool {
    if (0..32).contains(&layer) {
        (mask & (1u32 << layer)) != 0
    } else {
        true
    }
}

fn safe_color(c: Color) -> Color {
    let f = |v: f32| {
        if v.is_finite() {
            v.clamp(0.0, 1.0)
        } else {
            1.0
        }
    };
    Color::new(f(c.r), f(c.g), f(c.b), f(c.a))
}

#[cfg(test)]
mod tests;
