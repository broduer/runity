//! Grid-based layered navigation mesh with A* pathfinding, stacked surfaces with vertical
//! headroom under overhangs, clearance checks, off-mesh links and scene baking.

use serde::{Deserialize, Serialize};

use crate::core::Scene;
use crate::math::{Mat4, Vec3};
use crate::terrain::Terrain;

mod bake;
mod path;

pub(crate) use bake::scene_geometry_signature;

/// A directed or bidirectional off-mesh connection between two world positions.
#[derive(Clone, Debug, PartialEq)]
pub struct NavLink {
    /// World-space start position of the link.
    pub from: Vec3,
    /// World-space end position of the link.
    pub to: Vec3,
    /// Optional traversal cost in world units. `None` uses the straight-line distance.
    pub cost: Option<f32>,
    /// When `true` the link can be traversed in both directions; otherwise only from `from` to
    /// `to`.
    pub bidirectional: bool,
}

/// Settings for baking a navigation mesh from scene geometry.
///
/// Used by [`NavMesh::bake_from_scene`], [`NavMeshSurface::with_auto_bake`](crate::ai::NavMeshSurface::with_auto_bake)
/// and [`NavMeshSurface::bake_from_scene`](crate::ai::NavMeshSurface::bake_from_scene).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct NavMeshBakeSettings {
    /// Edge length of one navigation cell in world units; invalid or non-positive values use
    /// `1.0`. Very large scenes are coarsened automatically so neither grid axis exceeds 256
    /// cells.
    pub cell_size: f32,
    /// Clearance radius stored on the baked navmesh; invalid or negative values use `0.5`.
    pub agent_radius: f32,
    /// Maximum walkable surface angle from `+Y` in degrees; invalid values use `45.0` and
    /// values are clamped to `0..=90`.
    pub max_slope_deg: f32,
    /// Maximum height difference in world units between adjacent cells; invalid or negative
    /// values use `0.0`.
    pub climb: f32,
}

impl Default for NavMeshBakeSettings {
    fn default() -> Self {
        Self {
            cell_size: 1.0,
            agent_radius: 0.5,
            max_slope_deg: 45.0,
            climb: 0.5,
        }
    }
}

/// Tolerance used when comparing navigation heights and clearances.
const HEIGHT_EPS: f32 = 1e-4;

/// One walkable surface in a navigation cell.
///
/// A cell can hold stacked surfaces: for example the ground beneath a bridge and the bridge
/// deck above it. `height` is the world-space Y of the surface and `headroom` is the vertical
/// distance from this surface to the nearest geometry above it (`f32::INFINITY` when open).
/// Pathfinding that receives an agent height ignores layers whose headroom is smaller than the
/// agent.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct NavLayer {
    /// World-space Y of this walkable surface.
    pub height: f32,
    /// Vertical clearance from this surface to the nearest geometry above it.
    #[serde(with = "open_headroom_serde")]
    pub headroom: f32,
}

/// JSON has no infinity, so open headroom (`f32::INFINITY`) serializes as `f32::MAX` and is
/// restored on deserialize.
mod open_headroom_serde {
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(value: &f32, serializer: S) -> Result<S::Ok, S::Error> {
        let encoded = if *value == f32::INFINITY {
            f32::MAX
        } else if *value == f32::NEG_INFINITY {
            f32::MIN
        } else {
            *value
        };
        serializer.serialize_f32(encoded)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<f32, D::Error> {
        let raw = f32::deserialize(deserializer)?;
        Ok(if raw == f32::MAX {
            f32::INFINITY
        } else if raw == f32::MIN {
            f32::NEG_INFINITY
        } else {
            raw
        })
    }
}

/// A uniform grid of navigation cells on the XZ plane.
///
/// Cells are indexed `(x, z)` with `x` in `0..width` and `z` in `0..depth`.
/// `heights` stores absolute world-space Y values, one per cell in row-major order
/// (`z * width + x`). `walkable` uses the same layout. A cell may contain several stacked
/// walkable surfaces; see [`NavMesh::cell_layers`]. `walkable` and `heights` mirror the highest
/// layer of each cell.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NavMesh {
    /// World position of the minimum corner of cell `(0, 0)`.
    pub origin: Vec3,
    /// Edge length of one cell in world units (always > 0).
    pub cell_size: f32,
    /// Number of cells along the X axis.
    pub width: usize,
    /// Number of cells along the Z axis.
    pub depth: usize,
    /// Row-major walkability flags (`z * width + x`).
    pub walkable: Vec<bool>,
    /// Row-major world-space heights (`z * width + x`).
    pub heights: Vec<f32>,
    /// Stacked walkable surfaces per cell, row-major like `walkable`. Each list is sorted from
    /// highest to lowest; blocked cells have an empty list.
    #[serde(default)]
    pub(crate) layers: Vec<Vec<NavLayer>>,
    /// Clearance radius required around the agent while pathfinding.
    pub agent_radius: f32,
    /// Maximum height difference (world units) allowed between adjacent cells.
    pub climb: f32,
}

fn sanitize_params(origin: Vec3, cell_size: f32, _width: usize, _depth: usize) -> (Vec3, f32) {
    let origin = if origin.is_finite() {
        origin
    } else {
        Vec3::ZERO
    };
    let cell_size = if cell_size.is_finite() && cell_size > 1e-4 {
        cell_size
    } else {
        1.0
    };
    (origin, cell_size)
}

impl Default for NavMesh {
    fn default() -> Self {
        Self {
            origin: Vec3::ZERO,
            cell_size: 1.0,
            width: 0,
            depth: 0,
            walkable: Vec::new(),
            heights: Vec::new(),
            layers: Vec::new(),
            agent_radius: 0.5,
            climb: 0.5,
        }
    }
}

impl NavMesh {
    /// Creates a flat, fully walkable grid at height `origin.y`.
    pub fn new(origin: Vec3, cell_size: f32, width: usize, depth: usize) -> Self {
        let (origin, cell_size) = sanitize_params(origin, cell_size, width, depth);
        let len = width.saturating_mul(depth);
        let layer = NavLayer {
            height: origin.y,
            headroom: f32::INFINITY,
        };
        Self {
            origin,
            cell_size,
            width,
            depth,
            walkable: vec![true; len],
            heights: vec![origin.y; len],
            layers: vec![vec![layer]; len],
            agent_radius: 0.5,
            climb: 0.5,
        }
    }

    /// Builds a grid by calling `f(x, z) -> (walkable, world_height)` for each cell.
    pub fn from_fn(
        origin: Vec3,
        cell_size: f32,
        width: usize,
        depth: usize,
        mut f: impl FnMut(usize, usize) -> (bool, f32),
    ) -> Self {
        let (origin, cell_size) = sanitize_params(origin, cell_size, width, depth);
        let len = width.saturating_mul(depth);
        let mut walkable = Vec::with_capacity(len);
        let mut heights = Vec::with_capacity(len);
        let mut layers = Vec::with_capacity(len);
        for z in 0..depth {
            for x in 0..width {
                let (w, h) = f(x, z);
                let valid_h = h.is_finite();
                let open = w && valid_h;
                walkable.push(open);
                heights.push(if valid_h { h } else { origin.y });
                layers.push(if open {
                    vec![NavLayer {
                        height: h,
                        headroom: f32::INFINITY,
                    }]
                } else {
                    Vec::new()
                });
            }
        }
        Self {
            origin,
            cell_size,
            width,
            depth,
            walkable,
            heights,
            layers,
            agent_radius: 0.5,
            climb: 0.5,
        }
    }

    /// Builds a grid from world-space heights. Non-finite heights mark cells blocked.
    /// `heights` is row-major (`z * width + x`); missing entries are blocked.
    pub fn from_heights(
        origin: Vec3,
        cell_size: f32,
        width: usize,
        depth: usize,
        heights: &[f32],
        climb: f32,
    ) -> Self {
        let (origin, cell_size) = sanitize_params(origin, cell_size, width, depth);
        let len = width.saturating_mul(depth);
        let mut walkable = Vec::with_capacity(len);
        let mut out_heights = Vec::with_capacity(len);
        let mut layers = Vec::with_capacity(len);
        for i in 0..len {
            match heights.get(i).copied() {
                Some(h) if h.is_finite() => {
                    walkable.push(true);
                    out_heights.push(h);
                    layers.push(vec![NavLayer {
                        height: h,
                        headroom: f32::INFINITY,
                    }]);
                }
                _ => {
                    walkable.push(false);
                    out_heights.push(origin.y);
                    layers.push(Vec::new());
                }
            }
        }
        let climb = if climb.is_finite() && climb >= 0.0 {
            climb
        } else {
            0.0
        };
        Self {
            origin,
            cell_size,
            width,
            depth,
            walkable,
            heights: out_heights,
            layers,
            agent_radius: 0.5,
            climb,
        }
    }

    /// Builds a walkable navmesh grid sampled from a terrain heightfield.
    ///
    /// `origin` is the world-space position of the terrain's local origin (terrain spans local
    /// X in `0..=size.x` and Z in `0..=size.y`). Cells are `cell_size` wide; each cell height is
    /// the terrain height sampled at the cell center plus `origin.y`. This constructor applies
    /// only a translation and keeps the grid aligned to world axes; every cell is walkable and
    /// the climb limit is 0.5. Use [`NavMesh::from_terrain_transformed`] to honor rotation and
    /// scale from a full world matrix.
    pub fn from_terrain(
        terrain: &Terrain,
        origin: Vec3,
        cell_size: f32,
        agent_radius: f32,
    ) -> Self {
        Self::from_terrain_sampled(terrain, origin, cell_size, agent_radius)
    }

    /// Builds a world-aligned navmesh grid over a terrain placed by `world` (translation,
    /// rotation and scale).
    ///
    /// The grid covers the transformed terrain footprint in world XZ, bounded by the eight
    /// transformed corners of the terrain's local bounds. Each cell center casts a world-space
    /// vertical ray against the transformed heightfield via
    /// [`terrain_raycast_data`](crate::terrain::terrain_raycast_data); a hit marks the cell
    /// walkable and stores the world-space hit height, while a miss (for example outside a
    /// yawed or tilted footprint) leaves the cell blocked. Cells are at most `cell_size` wide,
    /// but very large footprints are coarsened so neither axis exceeds 256 cells; the effective
    /// cell size is written to [`NavMesh::cell_size`]. `agent_radius` and `climb` are sanitized
    /// like the other constructors (climb defaults to `0.5`). Invalid or singular transforms
    /// return an empty mesh. Slopes are not filtered here; use [`NavMesh::bake_from_scene`] for
    /// slope-limited baking.
    pub fn from_terrain_transformed(
        terrain: &Terrain,
        world: Mat4,
        cell_size: f32,
        agent_radius: f32,
    ) -> Self {
        Self::from_terrain_transformed_sampled(terrain, world, cell_size, agent_radius)
    }

    /// Bakes a layered, height-aware navigation grid from active scene geometry.
    ///
    /// Sources are active, collision-enabled [`Terrain`] heightfields, enabled non-trigger
    /// [`Collider`](crate::physics::Collider) components (box, sphere, capsule and triangle-mesh
    /// shapes; infinite planes do not contribute bounds), and enabled
    /// [`MeshRenderer`](crate::render::MeshRenderer)/
    /// [`MeshFilter`](crate::render::MeshFilter) render meshes even
    /// when they have no collider. Render meshes on objects that also have a `Terrain` component
    /// are skipped because the heightfield is sampled directly.
    ///
    /// The grid covers the world-space XZ bounds of those sources. Each cell center samples every
    /// surface along a vertical line. Every upward-facing hit whose normal is within
    /// `max_slope_deg` of `+Y` becomes a [`NavLayer`]; stacked layers are stored highest first,
    /// with `headroom` measured to the next geometry event above. A ground surface beneath an
    /// overhang or bridge is therefore baked alongside the top surface, and enclosed solid space
    /// (zero headroom) is not baked. `walkable` and `heights` mirror the highest layer, and
    /// `climb` is stored as the adjacent-cell height limit. Use [`NavMesh::cell_layers`] to
    /// inspect all layers and [`NavMesh::find_path_for_agent`] to filter layers by agent height.
    ///
    /// Baking is deterministic. Invalid `cell_size` uses `1.0`; invalid slope uses `45.0` (and
    /// slopes clamp to `0..=90`); non-finite or negative `agent_radius`/`climb` become safe
    /// defaults (`0.5` and `0.0`). Huge scenes are coarsened so neither axis exceeds 256 cells
    /// (see [`NavMesh::cell_size`]).
    pub fn bake_from_scene(
        scene: &Scene,
        cell_size: f32,
        agent_radius: f32,
        max_slope_deg: f32,
        climb: f32,
    ) -> Self {
        Self::bake_layered_from_scene(scene, cell_size, agent_radius, max_slope_deg, climb)
    }

    /// Row-major index of a cell, or `None` when out of bounds.
    pub fn cell_index(&self, x: i32, z: i32) -> Option<usize> {
        if x < 0 || z < 0 || x as usize >= self.width || z as usize >= self.depth {
            return None;
        }
        let idx = z as usize * self.width + x as usize;
        if idx < self.walkable.len() && idx < self.heights.len() {
            Some(idx)
        } else {
            None
        }
    }

    /// Whether the cell exists and is marked walkable.
    pub fn is_walkable(&self, x: i32, z: i32) -> bool {
        self.cell_index(x, z)
            .map(|i| self.walkable.get(i).copied().unwrap_or(false))
            .unwrap_or(false)
    }

    /// World-space height of the highest layer in a cell, when it exists.
    pub fn cell_height(&self, x: i32, z: i32) -> Option<f32> {
        self.cell_index(x, z)
            .and_then(|i| self.heights.get(i).copied())
            .filter(|h| h.is_finite())
    }

    /// Returns all walkable layers of a cell, sorted from highest to lowest.
    ///
    /// A layer stores its world-space `height` and vertical `headroom` beneath geometry above
    /// it. Blocked and out-of-bounds cells return an empty list. Meshes without layered bake data
    /// return one layer with infinite headroom for each walkable cell.
    pub fn cell_layers(&self, x: i32, z: i32) -> Vec<NavLayer> {
        let Some(idx) = self.cell_index(x, z) else {
            return Vec::new();
        };
        let mut list = self.effective_cell_layers(idx);
        list.sort_by(|a, b| b.height.total_cmp(&a.height));
        list
    }

    fn effective_cell_layers(&self, idx: usize) -> Vec<NavLayer> {
        if !self.walkable.get(idx).copied().unwrap_or(false) {
            return Vec::new();
        }
        if let Some(list) = self.layers.get(idx) {
            if !list.is_empty() {
                return list.clone();
            }
        }
        let height = self
            .heights
            .get(idx)
            .copied()
            .filter(|h| h.is_finite())
            .unwrap_or(self.origin.y);
        vec![NavLayer {
            height,
            headroom: f32::INFINITY,
        }]
    }

    fn ensure_layers(&mut self) {
        let len = self.width.saturating_mul(self.depth);
        let missing = self.layers.len() != len;
        let legacy = self.layers.iter().all(|list| list.is_empty())
            && self.walkable.iter().take(len).any(|w| *w);
        if missing || legacy {
            self.normalize_layers();
        }
    }

    pub(crate) fn normalize_layers(&mut self) {
        let len = self.width.saturating_mul(self.depth);
        let mut layers = Vec::with_capacity(len);
        for idx in 0..len {
            let mut list = self.effective_cell_layers(idx);
            list.sort_by(|a, b| b.height.total_cmp(&a.height));
            layers.push(list);
        }
        self.layers = layers;
        for idx in 0..len {
            self.sync_primary(idx);
        }
    }

    fn sync_primary(&mut self, idx: usize) {
        if idx >= self.walkable.len() || idx >= self.heights.len() {
            return;
        }
        if let Some(top) = self.layers.get(idx).and_then(|list| list.first()).copied() {
            self.walkable[idx] = true;
            self.heights[idx] = top.height;
        } else {
            self.walkable[idx] = false;
        }
    }

    /// Removes layers from a cell that do not satisfy `keep`, keeping the primary
    /// `walkable`/`heights` values in sync.
    pub(crate) fn retain_cell_layers(
        &mut self,
        x: i32,
        z: i32,
        mut keep: impl FnMut(NavLayer) -> bool,
    ) -> bool {
        self.ensure_layers();
        let Some(idx) = self.cell_index(x, z) else {
            return false;
        };
        if !self.walkable.get(idx).copied().unwrap_or(false) {
            return false;
        }
        let Some(list) = self.layers.get_mut(idx) else {
            return false;
        };
        let before = list.len();
        list.retain(|layer| keep(*layer));
        if list.len() == before {
            return false;
        }
        list.sort_by(|a, b| b.height.total_cmp(&a.height));
        self.sync_primary(idx);
        true
    }

    /// Changes the walkability flag of an existing cell. Returns `true` when applied.
    ///
    /// Disabling a cell clears all of its layers. Enabling a blocked cell restores one layer at
    /// the stored cell height with infinite headroom.
    pub fn set_walkable(&mut self, x: i32, z: i32, walkable: bool) -> bool {
        self.ensure_layers();
        let Some(i) = self.cell_index(x, z) else {
            return false;
        };
        if walkable {
            let height = self
                .heights
                .get(i)
                .copied()
                .filter(|h| h.is_finite())
                .unwrap_or(self.origin.y);
            if let Some(list) = self.layers.get_mut(i) {
                if list.is_empty() {
                    list.push(NavLayer {
                        height,
                        headroom: f32::INFINITY,
                    });
                }
                list.sort_by(|a, b| b.height.total_cmp(&a.height));
            }
            self.sync_primary(i);
        } else {
            self.walkable[i] = false;
            if let Some(list) = self.layers.get_mut(i) {
                list.clear();
            }
        }
        true
    }

    /// Sets the height of the highest layer in a cell (or the stored height of a blocked cell).
    /// Non-finite heights are rejected. The layer list is kept sorted after the change.
    pub fn set_height(&mut self, x: i32, z: i32, height: f32) -> bool {
        if !height.is_finite() {
            return false;
        }
        self.ensure_layers();
        let Some(i) = self.cell_index(x, z) else {
            return false;
        };
        if let Some(slot) = self.heights.get_mut(i) {
            *slot = height;
        } else {
            return false;
        }
        if let Some(list) = self.layers.get_mut(i) {
            if list.is_empty() && self.walkable.get(i).copied().unwrap_or(false) {
                list.push(NavLayer {
                    height,
                    headroom: f32::INFINITY,
                });
            } else if let Some(top) = list.first_mut() {
                let old_height = top.height;
                top.height = height;
                // Keep the ceiling fixed in world space: lowering a surface gains headroom and
                // raising it toward the ceiling loses headroom.
                if !top.headroom.is_infinite() {
                    let ceiling = old_height + top.headroom;
                    let new_headroom = ceiling - height;
                    top.headroom = if new_headroom.is_finite() && new_headroom > 0.0 {
                        new_headroom
                    } else {
                        0.0
                    };
                }
            }
            if !list.is_empty() {
                list.sort_by(|a, b| b.height.total_cmp(&a.height));
                self.sync_primary(i);
            }
        }
        true
    }

    /// Replaces all walkable layers of a cell and keeps `walkable`/`heights` synchronized.
    ///
    /// Layers are sorted from highest to lowest. Non-finite heights and negative or non-finite
    /// headroom values (other than positive infinity) are dropped. Passing an empty list blocks
    /// the cell. Returns `true` when the cell exists.
    pub fn set_cell_layers(&mut self, x: i32, z: i32, layers: &[NavLayer]) -> bool {
        self.ensure_layers();
        let Some(i) = self.cell_index(x, z) else {
            return false;
        };
        let Some(slot) = self.layers.get_mut(i) else {
            return false;
        };
        *slot = layers
            .iter()
            .copied()
            .filter(|layer| {
                layer.height.is_finite()
                    && ((layer.headroom.is_infinite() && layer.headroom > 0.0)
                        || (layer.headroom.is_finite() && layer.headroom >= 0.0))
            })
            .map(|layer| NavLayer {
                height: layer.height,
                headroom: if layer.headroom.is_infinite() {
                    f32::INFINITY
                } else {
                    layer.headroom
                },
            })
            .collect();
        slot.sort_by(|a, b| b.height.total_cmp(&a.height));
        self.sync_primary(i);
        true
    }

    /// Converts a world position into grid coordinates, or `None` when outside the grid.
    pub fn world_to_cell(&self, world: Vec3) -> Option<(i32, i32)> {
        if !world.is_finite() || self.cell_size <= 0.0 || self.width == 0 || self.depth == 0 {
            return None;
        }
        let fx = (world.x - self.origin.x) / self.cell_size;
        let fz = (world.z - self.origin.z) / self.cell_size;
        if !fx.is_finite() || !fz.is_finite() {
            return None;
        }
        let x = fx.floor();
        let z = fz.floor();
        if x < 0.0 || z < 0.0 || x >= self.width as f32 || z >= self.depth as f32 {
            return None;
        }
        Some((x as i32, z as i32))
    }

    /// World position of a cell's center, using the cell height (clamped to the grid).
    pub fn cell_to_world(&self, x: i32, z: i32) -> Vec3 {
        let cs = self.cell_size.max(1e-4);
        let cx = self.origin.x + (x as f32 + 0.5) * cs;
        let cz = self.origin.z + (z as f32 + 0.5) * cs;
        let y = self
            .cell_height(x, z)
            .or_else(|| self.heights.first().copied())
            .unwrap_or(self.origin.y);
        Vec3::new(cx, if y.is_finite() { y } else { self.origin.y }, cz)
    }

    /// True when the cell exists, is walkable, and has enough clearance for `agent_radius`.
    pub fn is_clear(&self, x: i32, z: i32) -> bool {
        if !self.is_walkable(x, z) {
            return false;
        }
        let radius = if self.agent_radius.is_finite() {
            self.agent_radius.max(0.0)
        } else {
            0.0
        };
        if radius <= 1e-6 {
            return true;
        }
        let cs = self.cell_size.max(1e-4);
        let r_cells = (radius / cs).ceil() as i32;
        let r_cells = r_cells.min(8);
        for dz in -r_cells..=r_cells {
            for dx in -r_cells..=r_cells {
                if dx == 0 && dz == 0 {
                    continue;
                }
                let dist = ((dx * dx + dz * dz) as f32).sqrt() * cs;
                if dist <= radius + 1e-4 && !self.is_walkable(x + dx, z + dz) {
                    return false;
                }
            }
        }
        true
    }

    /// Nearest cell to `world` that is walkable and satisfies agent clearance.
    pub fn nearest_clear(&self, world: Vec3) -> Option<(i32, i32)> {
        if self.width == 0 || self.depth == 0 || !world.is_finite() {
            return None;
        }
        let mut best: Option<((i32, i32), f32)> = None;
        for z in 0..self.depth as i32 {
            for x in 0..self.width as i32 {
                if !self.is_clear(x, z) {
                    continue;
                }
                let idx = z as usize * self.width + x as usize;
                let h = self.heights.get(idx).copied().unwrap_or(self.origin.y);
                let c = Vec3::new(
                    self.origin.x + (x as f32 + 0.5) * self.cell_size,
                    h,
                    self.origin.z + (z as f32 + 0.5) * self.cell_size,
                );
                let d = (c.x - world.x).powi(2) + (c.z - world.z).powi(2);
                if d.is_finite() && best.map(|(_, bd)| d < bd - 1e-9).unwrap_or(true) {
                    best = Some(((x, z), d));
                }
            }
        }
        best.map(|(c, _)| c)
    }

    /// Nearest walkable cell to `world` (ignoring clearance). Returns `None` on an empty grid.
    pub fn nearest_walkable(&self, world: Vec3) -> Option<(i32, i32)> {
        if self.width == 0 || self.depth == 0 || !world.is_finite() {
            return None;
        }
        let mut best: Option<((i32, i32), f32)> = None;
        for z in 0..self.depth as i32 {
            for x in 0..self.width as i32 {
                if !self.is_walkable(x, z) {
                    continue;
                }
                let idx = z as usize * self.width + x as usize;
                let h = self.heights.get(idx).copied().unwrap_or(self.origin.y);
                let c = Vec3::new(
                    self.origin.x + (x as f32 + 0.5) * self.cell_size,
                    h,
                    self.origin.z + (z as f32 + 0.5) * self.cell_size,
                );
                let d = (c.x - world.x).powi(2) + (c.z - world.z).powi(2);
                if d.is_finite() && best.map(|(_, bd)| d < bd - 1e-9).unwrap_or(true) {
                    best = Some(((x, z), d));
                }
            }
        }
        best.map(|(c, _)| c)
    }

    /// Finds a path of world-space waypoints from `start` to `goal`.
    ///
    /// Start and goal are snapped to the nearest clear walkable layer within one cell
    /// horizontally and `max(climb, 1.0)` vertically, preferring the layer closest to the
    /// point's height. All layers are eligible regardless of headroom; use
    /// [`NavMesh::find_path_for_agent`] to enforce an agent height. Returns `None` when either
    /// point cannot reach the mesh or no route exists. The final waypoint is the exact goal
    /// position (with layer height) when the goal itself is on a clear layer.
    pub fn find_path(&self, start: Vec3, goal: Vec3) -> Option<Vec<Vec3>> {
        self.find_path_layered(start, goal, &[], 0.0)
    }

    /// Finds a path using only layers whose overhead headroom fits `agent_height`.
    ///
    /// A non-finite or non-positive `agent_height` disables the headroom filter. Start and goal
    /// are snapped to the nearest clear layer that fits the height, so low overhangs are
    /// bypassed or rejected for tall agents while short agents can pass beneath them.
    pub fn find_path_for_agent(
        &self,
        start: Vec3,
        goal: Vec3,
        agent_height: f32,
    ) -> Option<Vec<Vec3>> {
        self.find_path_layered(start, goal, &[], agent_height)
    }

    /// Like [`NavMesh::find_path`], but also uses the supplied off-mesh links as extra edges.
    pub fn find_path_with_links(
        &self,
        start: Vec3,
        goal: Vec3,
        links: &[NavLink],
    ) -> Option<Vec<Vec3>> {
        self.find_path_layered(start, goal, links, 0.0)
    }

    /// Like [`NavMesh::find_path_for_agent`], but also uses the supplied off-mesh links as
    /// extra edges. Link endpoints snap to clear layers that fit `agent_height`, using the same
    /// horizontal and vertical snap limits as start and goal.
    pub fn find_path_with_links_and_height(
        &self,
        start: Vec3,
        goal: Vec3,
        links: &[NavLink],
        agent_height: f32,
    ) -> Option<Vec<Vec3>> {
        self.find_path_layered(start, goal, links, agent_height)
    }
}

fn sanitize_radius(value: f32) -> f32 {
    if value.is_finite() {
        value.max(0.0)
    } else {
        0.5
    }
}
