use serde::{Deserialize, Serialize};

use crate::math::Vec2;

/// Grid settings shared by tilemaps: cell size (world units) and world-space grid origin.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Grid {
    /// Size of one cell in world units along X and Y. Always positive and finite.
    pub cell_size: Vec2,
    /// World-space XY location of the minimum corner of cell `(0, 0)`.
    pub origin: Vec2,
}

impl Default for Grid {
    fn default() -> Self {
        Self {
            cell_size: Vec2::new(1.0, 1.0),
            origin: Vec2::ZERO,
        }
    }
}

impl Grid {
    /// Creates grid settings, sanitizing non-finite or non-positive cell sizes.
    pub fn new(cell_size: Vec2, origin: Vec2) -> Self {
        let sx = if cell_size.x.is_finite() && cell_size.x.abs() > 1e-5 {
            cell_size.x.abs()
        } else {
            1.0
        };
        let sy = if cell_size.y.is_finite() && cell_size.y.abs() > 1e-5 {
            cell_size.y.abs()
        } else {
            1.0
        };
        let ox = if origin.x.is_finite() { origin.x } else { 0.0 };
        let oy = if origin.y.is_finite() { origin.y } else { 0.0 };
        Self {
            cell_size: Vec2::new(sx, sy),
            origin: Vec2::new(ox, oy),
        }
    }

    /// Size of a single cell, sanitized.
    pub fn safe_cell_size(&self) -> Vec2 {
        Self::new(self.cell_size, self.origin).cell_size
    }

    /// World-space center of the given cell (in tilemap-local coordinates when used by a tilemap).
    pub fn cell_to_world(&self, cell: (i32, i32)) -> Vec2 {
        let c = self.safe_cell_size();
        let ox = if self.origin.x.is_finite() {
            self.origin.x
        } else {
            0.0
        };
        let oy = if self.origin.y.is_finite() {
            self.origin.y
        } else {
            0.0
        };
        let x = (ox as f64) + (cell.0 as f64 + 0.5) * (c.x as f64);
        let y = (oy as f64) + (cell.1 as f64 + 0.5) * (c.y as f64);
        Vec2::new(x as f32, y as f32)
    }

    /// Cell containing the given world point, or `None` for non-finite / out-of-range input.
    pub fn world_to_cell(&self, world: Vec2) -> Option<(i32, i32)> {
        if !world.is_finite() {
            return None;
        }
        let c = self.safe_cell_size();
        let ox = if self.origin.x.is_finite() {
            self.origin.x
        } else {
            0.0
        };
        let oy = if self.origin.y.is_finite() {
            self.origin.y
        } else {
            0.0
        };
        let fx = ((world.x as f64 - ox as f64) / c.x as f64).floor();
        let fy = ((world.y as f64 - oy as f64) / c.y as f64).floor();
        if fx < i32::MIN as f64
            || fx > i32::MAX as f64
            || fy < i32::MIN as f64
            || fy > i32::MAX as f64
        {
            return None;
        }
        Some((fx as i32, fy as i32))
    }

    /// Full world-space rectangle of a cell as `(center, half_extents)`.
    pub fn cell_bounds(&self, cell: (i32, i32)) -> (Vec2, Vec2) {
        let c = self.safe_cell_size();
        (self.cell_to_world(cell), c * 0.5)
    }
}

crate::impl_component!(Grid, "Grid");
