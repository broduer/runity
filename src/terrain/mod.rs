//! Heightfield terrain: layers, splat painting, sculpting brushes, mesh generation and
//! heightfield raycasts/ground sampling for physics.
//!
//! Terrain data lives in terrain-local space: it spans `x in 0..=size.x` and `z in 0..=size.y`
//! with `y` up. Attach [`Terrain`] and [`TerrainCollider`] to a `GameObject`; its transform places
//! the terrain in the world, and [`terrain_raycast`] / [`terrain_height_at`] account for it.
//! [`terrain_raycast_data`] provides the same transform-aware raycast for standalone heightfield
//! data and an arbitrary world matrix (used by navigation mesh baking).

mod collision;
mod data;
mod mesh;

use serde::{Deserialize, Serialize};

use crate::render::Mesh;

pub use collision::{terrain_height_at, terrain_raycast, terrain_raycast_data, TerrainRayHit};
pub use data::{TerrainData, TerrainLayer, MAX_TERRAIN_RESOLUTION};
pub use mesh::{build_terrain_mesh, terrain_material};

/// Terrain component: wraps heightfield data in a scene object.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Terrain {
    /// Heightfield data, layers and resolution of this terrain.
    pub data: TerrainData,
}

impl Default for Terrain {
    fn default() -> Self {
        Self {
            data: TerrainData::default(),
        }
    }
}

impl Terrain {
    /// Creates a terrain component that wraps `data`.
    pub fn new(data: TerrainData) -> Self {
        Self { data }
    }

    /// Builds the terrain mesh from data (associated function, callable as
    /// `Terrain::build_mesh(&data)`).
    pub fn build_mesh(data: &TerrainData) -> Mesh {
        build_terrain_mesh(data)
    }

    /// Builds a mesh from this component's data.
    pub fn mesh(&self) -> Mesh {
        build_terrain_mesh(&self.data)
    }

    /// Terrain-local bilinear height at XZ.
    pub fn height_at(&self, x: f32, z: f32) -> f32 {
        self.data.height_at(x, z)
    }
}

crate::impl_component!(Terrain, "Terrain");

/// Enables terrain collision and terrain raycasts. Without this component a [`Terrain`] is
/// treated as enabled; add it with `enabled = false` to disable collision temporarily.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TerrainCollider {
    /// Whether terrain collision and terrain raycasts are active.
    pub enabled: bool,
}

impl Default for TerrainCollider {
    fn default() -> Self {
        Self { enabled: true }
    }
}

impl TerrainCollider {
    /// Creates an enabled terrain collider.
    pub fn new() -> Self {
        Self::default()
    }
}

crate::impl_component!(TerrainCollider, "TerrainCollider");
