use serde::{Deserialize, Serialize};

use crate::math::{Bounds, Vec2, Vec3};

use super::layer::{sanitize_color, TerrainLayer};
use super::MAX_TERRAIN_RESOLUTION;

/// Heightfield terrain data in terrain-local space.
///
/// The terrain spans `x in 0..=size.x` and `z in 0..=size.y`. Heights are stored row-major with
/// `z` (rows) slowest: `heights[iz * resolution_x + ix]`. Splatmaps have one grid per layer with
/// the same layout and normalized weights per vertex.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TerrainData {
    /// Number of height samples along local X (columns).
    pub resolution_x: usize,
    /// Number of height samples along local Z (rows).
    pub resolution_z: usize,
    /// World size along local X and Z.
    pub size: Vec2,
    /// Derived display range (kept in sync with the heights by `sanitize`).
    pub min_height: f32,
    /// Derived upper bound of the height range (kept in sync with the heights by `sanitize`).
    pub max_height: f32,
    /// Row-major heights in terrain-local space: `heights[iz * resolution_x + ix]`.
    pub heights: Vec<f32>,
    /// Paint layers; each layer has a matching splatmap in `splatmaps`.
    pub layers: Vec<TerrainLayer>,
    /// `splatmaps[layer][iz * resolution_x + ix]`, normalized across layers at each vertex.
    pub splatmaps: Vec<Vec<f32>>,
}

impl Default for TerrainData {
    fn default() -> Self {
        Self::new(33, 33, Vec2::new(100.0, 100.0))
    }
}

impl TerrainData {
    /// Creates a flat terrain at height 0 with one default ground layer.
    pub fn new(resolution_x: usize, resolution_z: usize, size: Vec2) -> Self {
        let rx = resolution_x.clamp(2, MAX_TERRAIN_RESOLUTION);
        let rz = resolution_z.clamp(2, MAX_TERRAIN_RESOLUTION);
        let size = sanitize_size(size);
        let count = rx * rz;
        let layer = TerrainLayer::default();
        Self {
            resolution_x: rx,
            resolution_z: rz,
            size,
            min_height: 0.0,
            max_height: 0.01,
            heights: vec![0.0; count],
            layers: vec![layer],
            splatmaps: vec![vec![1.0; count]],
        }
    }

    /// Adds a layer with zero weight everywhere. Returns its index.
    pub fn add_layer(&mut self, layer: TerrainLayer) -> usize {
        self.layers.push(layer);
        let count = self.heights.len();
        self.splatmaps.push(vec![0.0; count]);
        self.layers.len() - 1
    }

    /// Total number of grid vertices (`resolution_x * resolution_z`, saturating).
    pub fn vertex_count(&self) -> usize {
        self.resolution_x.saturating_mul(self.resolution_z)
    }

    /// Grid index for a cell coordinate, or `None` when out of range.
    pub fn grid_index(&self, ix: usize, iz: usize) -> Option<usize> {
        if ix < self.resolution_x && iz < self.resolution_z {
            Some(iz * self.resolution_x + ix)
        } else {
            None
        }
    }

    /// Raw height at a grid vertex.
    pub fn grid_height(&self, ix: usize, iz: usize) -> Option<f32> {
        self.grid_index(ix, iz)
            .and_then(|i| self.heights.get(i).copied())
    }

    /// Checks structural validity (dimensions, buffer lengths, finite values).
    pub fn validate(&self) -> Result<(), String> {
        if self.resolution_x < 2 || self.resolution_z < 2 {
            return Err(format!(
                "terrain resolution must be at least 2x2, got {}x{}",
                self.resolution_x, self.resolution_z
            ));
        }
        if self.resolution_x > MAX_TERRAIN_RESOLUTION || self.resolution_z > MAX_TERRAIN_RESOLUTION
        {
            return Err(format!(
                "terrain resolution exceeds maximum {MAX_TERRAIN_RESOLUTION}"
            ));
        }
        if !self.size.is_finite() || self.size.x <= 0.0 || self.size.y <= 0.0 {
            return Err(format!(
                "terrain size must be finite and positive, got {:?}",
                self.size
            ));
        }
        let expected = self.resolution_x * self.resolution_z;
        if self.heights.len() != expected {
            return Err(format!(
                "terrain heights length {} does not match {}x{} grid ({expected})",
                self.heights.len(),
                self.resolution_x,
                self.resolution_z
            ));
        }
        if self.heights.iter().any(|h| !h.is_finite()) {
            return Err("terrain heights contain non-finite values".into());
        }
        if self.layers.is_empty() {
            return Err("terrain has no layers".into());
        }
        if self.splatmaps.len() != self.layers.len() {
            return Err(format!(
                "terrain splatmap count {} does not match layer count {}",
                self.splatmaps.len(),
                self.layers.len()
            ));
        }
        for (i, map) in self.splatmaps.iter().enumerate() {
            if map.len() != expected {
                return Err(format!(
                    "splatmap {i} length {} does not match grid ({expected})",
                    map.len()
                ));
            }
        }
        Ok(())
    }

    /// Repairs dimensions, buffers, non-finite values and splat weights in place.
    ///
    /// Always recomputes `min_height`/`max_height` from the actual heights and guarantees every
    /// vertex has normalized splat weights summing to 1.
    pub fn sanitize(&mut self) {
        self.resolution_x = self.resolution_x.clamp(2, MAX_TERRAIN_RESOLUTION);
        self.resolution_z = self.resolution_z.clamp(2, MAX_TERRAIN_RESOLUTION);
        let count = self.resolution_x.saturating_mul(self.resolution_z);
        self.size = sanitize_size(self.size);
        self.heights.resize(count, 0.0);
        for h in &mut self.heights {
            if !h.is_finite() {
                *h = 0.0;
            }
        }
        if self.layers.is_empty() {
            self.layers.push(TerrainLayer::default());
        }
        for layer in &mut self.layers {
            layer.color = sanitize_color(layer.color);
            if !layer.smoothness.is_finite() {
                layer.smoothness = 0.2;
            }
            layer.smoothness = layer.smoothness.clamp(0.0, 1.0);
            if !layer.metallic.is_finite() {
                layer.metallic = 0.0;
            }
            layer.metallic = layer.metallic.clamp(0.0, 1.0);
            if !layer.tile_size.is_finite() || layer.tile_size <= 1e-4 {
                layer.tile_size = 4.0;
            }
        }
        let layers = self.layers.len();
        self.splatmaps.resize(layers, Vec::new());
        for map in &mut self.splatmaps {
            map.resize(count, 0.0);
            for w in map.iter_mut() {
                if !w.is_finite() || *w < 0.0 {
                    *w = 0.0;
                }
            }
        }
        for idx in 0..count {
            let sum: f32 = self.splatmaps.iter().map(|m| m[idx]).sum();
            if sum.is_finite() && sum > 1e-8 {
                for map in &mut self.splatmaps {
                    map[idx] /= sum;
                }
            } else {
                for (l, map) in self.splatmaps.iter_mut().enumerate() {
                    map[idx] = if l == 0 { 1.0 } else { 0.0 };
                }
            }
        }
        let _ = layers;
        let mut min_h = f32::INFINITY;
        let mut max_h = f32::NEG_INFINITY;
        for h in &self.heights {
            min_h = min_h.min(*h);
            max_h = max_h.max(*h);
        }
        if !min_h.is_finite() || !max_h.is_finite() {
            min_h = 0.0;
            max_h = 0.0;
        }
        if max_h - min_h < 0.01 {
            max_h = min_h + 0.01;
        }
        self.min_height = min_h;
        self.max_height = max_h;
    }

    /// Local-space bounds of the terrain: X/Z span `0..=size`, Y spans the actual height range.
    pub fn bounds(&self) -> Bounds {
        let (mut min_h, mut max_h) = (f32::INFINITY, f32::NEG_INFINITY);
        for h in &self.heights {
            if h.is_finite() {
                min_h = min_h.min(*h);
                max_h = max_h.max(*h);
            }
        }
        if !min_h.is_finite() || !max_h.is_finite() {
            min_h = 0.0;
            max_h = 0.0;
        }
        let sx = if self.size.x.is_finite() {
            self.size.x.abs().max(1e-4)
        } else {
            1.0
        };
        let sz = if self.size.y.is_finite() {
            self.size.y.abs().max(1e-4)
        } else {
            1.0
        };
        Bounds::from_min_max(Vec3::new(0.0, min_h, 0.0), Vec3::new(sx, max_h, sz))
    }

    /// Serializes the terrain after sanitizing a copy.
    pub fn to_json(&self) -> Result<String, String> {
        let mut clean = self.clone();
        clean.sanitize();
        serde_json::to_string(&clean).map_err(|e| format!("failed to serialize terrain: {e}"))
    }

    /// Parses terrain JSON and sanitizes the result so malformed optional fields cannot panic.
    pub fn from_json(json: &str) -> Result<TerrainData, String> {
        let mut data: TerrainData =
            serde_json::from_str(json).map_err(|e| format!("invalid terrain JSON: {e}"))?;
        data.sanitize();
        Ok(data)
    }
}

fn sanitize_size(size: Vec2) -> Vec2 {
    if !size.is_finite() || size.x <= 1e-4 || size.y <= 1e-4 {
        Vec2::new(100.0, 100.0)
    } else {
        size
    }
}
