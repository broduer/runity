use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::math::Vec2;

use super::grid::Grid;
use super::tile::{Cell, Tile};
use super::MAX_FILL_CELLS;

/// Tilemap component: grid settings plus placed tiles in tilemap-local coordinates.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Tilemap {
    /// Grid settings that map cell coordinates to tilemap-local space.
    pub grid: Grid,
    /// Placed tiles keyed by cell coordinate.
    pub tiles: BTreeMap<Cell, Tile>,
    /// When `false`, rendering and collision helpers skip this tilemap.
    pub enabled: bool,
}

impl Default for Tilemap {
    fn default() -> Self {
        Self {
            grid: Grid::default(),
            tiles: BTreeMap::new(),
            enabled: true,
        }
    }
}

impl Tilemap {
    /// Creates an empty tilemap with the default grid.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates an empty tilemap that uses `grid`.
    pub fn with_grid(grid: Grid) -> Self {
        Self {
            grid,
            tiles: BTreeMap::new(),
            enabled: true,
        }
    }

    /// Creates a tilemap with the given square cell size.
    pub fn with_cell_size(cell_size: f32) -> Self {
        Self::with_grid(Grid::new(Vec2::new(cell_size, cell_size), Vec2::ZERO))
    }

    /// Places or replaces a tile at a cell. Returns the previous tile when one existed.
    pub fn set_tile(&mut self, cell: (i32, i32), tile: Tile) -> Option<Tile> {
        self.tiles.insert(Cell::from(cell), tile)
    }

    /// Returns the tile at a cell.
    pub fn get_tile(&self, cell: (i32, i32)) -> Option<&Tile> {
        self.tiles.get(&Cell::from(cell))
    }

    /// Returns a mutable reference to the tile at a cell.
    pub fn get_tile_mut(&mut self, cell: (i32, i32)) -> Option<&mut Tile> {
        self.tiles.get_mut(&Cell::from(cell))
    }

    /// Removes and returns the tile at a cell.
    pub fn remove_tile(&mut self, cell: (i32, i32)) -> Option<Tile> {
        self.tiles.remove(&Cell::from(cell))
    }

    /// Removes every tile. Grid settings are kept.
    pub fn clear(&mut self) {
        self.tiles.clear();
    }

    /// Number of placed tiles.
    pub fn tile_count(&self) -> usize {
        self.tiles.len()
    }

    /// True when no tiles are placed.
    pub fn is_empty(&self) -> bool {
        self.tiles.is_empty()
    }

    /// Fills a rectangle of cells with clones of `tile`.
    ///
    /// `min` is the lower-left cell, `size` is `(width, height)` in cells. Non-positive sizes
    /// insert nothing. The fill is capped at [`MAX_FILL_CELLS`]; out-of-range coordinates are
    /// skipped. Returns the number of cells written.
    pub fn fill_rect(&mut self, min: (i32, i32), size: (i32, i32), tile: Tile) -> usize {
        if size.0 <= 0 || size.1 <= 0 {
            return 0;
        }
        let total = (size.0 as i64).saturating_mul(size.1 as i64);
        if total > MAX_FILL_CELLS as i64 {
            // Refuse oversized fills instead of allocating or looping for too long.
            return 0;
        }
        let mut written = 0usize;
        for dy in 0..size.1 {
            for dx in 0..size.0 {
                let (Some(x), Some(y)) = (min.0.checked_add(dx), min.1.checked_add(dy)) else {
                    continue;
                };
                self.tiles.insert(Cell { x, y }, tile.clone());
                written += 1;
            }
        }
        written
    }

    /// Converts a tilemap-local point into a cell coordinate.
    pub fn world_to_cell(&self, local_point: Vec2) -> Option<(i32, i32)> {
        self.grid.world_to_cell(local_point)
    }

    /// Tilemap-local center of a cell.
    pub fn cell_to_world(&self, cell: (i32, i32)) -> Vec2 {
        self.grid.cell_to_world(cell)
    }

    /// Iterates tiles in cell order.
    pub fn iter(&self) -> impl Iterator<Item = ((i32, i32), &Tile)> {
        self.tiles.iter().map(|(c, t)| ((c.x, c.y), t))
    }
}

crate::impl_component!(Tilemap, "Tilemap");
