//! Terrain heightfield data, layers, splat weights and sculpting brushes.

mod core;
mod edit;
mod layer;
mod sampling;
mod splat;
#[cfg(test)]
mod tests;

pub use core::TerrainData;
pub use layer::TerrainLayer;

/// Maximum terrain grid resolution accepted by [`TerrainData::sanitize`].
pub const MAX_TERRAIN_RESOLUTION: usize = 1025;
