use crate::core::{Entity, Scene};
use crate::math::{Vec2, Vec3};

use super::components::TilemapCollider;
use super::layer_matches;
use super::map::Tilemap;

/// World-space oriented box of one solid tile. `angle` is the tilemap's world Z rotation in
/// radians.
#[derive(Clone, Debug, PartialEq)]
pub struct TileCollider {
    /// Entity that owns the tilemap.
    pub entity: Entity,
    /// Grid cell of the solid tile.
    pub cell: (i32, i32),
    /// World-space XY center of the tile box.
    pub center: Vec2,
    /// Half extents of the tile box after the tilemap's world scale; rotate them by `angle`
    /// to get the box orientation.
    pub half: Vec2,
    /// World-space Z rotation in radians (counter-clockwise).
    pub angle: f32,
}

/// Collects a world-space box for every solid tile of every active entity with an enabled
/// [`TilemapCollider`] and [`Tilemap`]. Coordinates are world XY; the tilemap transform
/// (position, Z rotation and scale) is applied.
pub fn solid_tile_colliders(scene: &Scene) -> Vec<TileCollider> {
    let mut out = Vec::new();
    scene.walk(|entity, obj| {
        if !scene.is_active(entity) {
            return;
        }
        let (Some(tilemap), Some(collider)) = (obj.get::<Tilemap>(), obj.get::<TilemapCollider>())
        else {
            return;
        };
        if !tilemap.enabled || !collider.enabled || tilemap.tiles.is_empty() {
            return;
        }
        let matrix = scene.world_matrix(entity);
        let scale = scene.lossy_scale(entity);
        let sx = if scale.x.is_finite() {
            scale.x.abs()
        } else {
            0.0
        };
        let sy = if scale.y.is_finite() {
            scale.y.abs()
        } else {
            0.0
        };
        if sx <= 1e-6 || sy <= 1e-6 {
            return;
        }
        let angle = scene.euler_angles(entity).z.to_radians();
        if !angle.is_finite() {
            return;
        }
        let cell = tilemap.grid.safe_cell_size();
        // Half extents after world scale, rotated as an oriented box.
        let half = Vec2::new(cell.x * 0.5 * sx, cell.y * 0.5 * sy);
        for (key, tile) in &tilemap.tiles {
            if !tile.solid {
                continue;
            }
            let local_center = tilemap.grid.cell_to_world((key.x, key.y));
            let world = matrix.transform_point(Vec3::new(local_center.x, local_center.y, 0.0));
            if !world.is_finite() {
                continue;
            }
            out.push(TileCollider {
                entity,
                cell: (key.x, key.y),
                center: Vec2::new(world.x, world.y),
                half,
                angle,
            });
        }
    });
    out
}

fn ray_box2_local(origin: Vec2, dir: Vec2, center: Vec2, half: Vec2) -> Option<(f32, Vec2)> {
    let mut tmin = f32::NEG_INFINITY;
    let mut tmax = f32::INFINITY;
    let mut normal = Vec2::ZERO;
    let min = center - half;
    let max = center + half;
    for axis in 0..2 {
        let o = if axis == 0 { origin.x } else { origin.y };
        let d = if axis == 0 { dir.x } else { dir.y };
        let lo = if axis == 0 { min.x } else { min.y };
        let hi = if axis == 0 { max.x } else { max.y };
        if d.abs() < 1e-9 {
            if o < lo || o > hi {
                return None;
            }
            continue;
        }
        let inv = 1.0 / d;
        let mut t1 = (lo - o) * inv;
        let mut t2 = (hi - o) * inv;
        if t1 > t2 {
            std::mem::swap(&mut t1, &mut t2);
        }
        let near_sign = if d > 0.0 { -1.0 } else { 1.0 };
        if t1 > tmin {
            tmin = t1;
            normal = if axis == 0 {
                Vec2::new(near_sign, 0.0)
            } else {
                Vec2::new(0.0, near_sign)
            };
        }
        tmax = tmax.min(t2);
        if tmin > tmax {
            return None;
        }
    }
    if !(tmin.is_finite() && tmax.is_finite()) || tmin < 0.0 || tmax < 0.0 {
        return None;
    }
    Some((tmin, normal))
}

/// Nearest solid-tile hit along a 2D ray in world space.
///
/// `direction` need not be normalized. Returns `(distance, world_normal, tilemap_entity)`.
/// Triggers and layers are not relevant for tilemaps; `layer_mask` filters tilemap entities.
pub fn raycast_tilemaps_2d(
    scene: &Scene,
    origin: Vec2,
    direction: Vec2,
    max_distance: f32,
    layer_mask: u32,
) -> Option<(f32, Vec2, Entity)> {
    if !origin.is_finite()
        || !direction.is_finite()
        || !(max_distance.is_finite() && max_distance >= 0.0)
    {
        return None;
    }
    let len = direction.magnitude();
    if len < 1e-8 || !len.is_finite() {
        return None;
    }
    let dir_world = direction / len;
    let mut best: Option<(f32, Vec2, Entity)> = None;
    scene.walk(|entity, obj| {
        if !scene.is_active(entity) || !layer_matches(obj.layer, layer_mask) {
            return;
        }
        let (Some(tilemap), Some(collider)) = (obj.get::<Tilemap>(), obj.get::<TilemapCollider>())
        else {
            return;
        };
        if !tilemap.enabled || !collider.enabled || tilemap.tiles.is_empty() {
            return;
        }
        let Some(inv) = scene.world_matrix(entity).inverse() else {
            return;
        };
        let local_origin3 = inv.transform_point(Vec3::new(origin.x, origin.y, 0.0));
        let local_dir3 = inv.transform_vector(Vec3::new(dir_world.x, dir_world.y, 0.0));
        if !local_origin3.is_finite() || !local_dir3.is_finite() {
            return;
        }
        let local_origin = Vec2::new(local_origin3.x, local_origin3.y);
        let local_dir = Vec2::new(local_dir3.x, local_dir3.y);
        // `local_dir` is the image of a unit world direction, so the ray parameter equals world distance.
        let normal_matrix = scene.world_matrix(entity).inverse().map(|m| m.transpose());
        let mut tile_best: Option<(f32, Vec2)> = None;
        for (key, tile) in &tilemap.tiles {
            if !tile.solid {
                continue;
            }
            let (center, half) = tilemap.grid.cell_bounds((key.x, key.y));
            if let Some((t, n_local)) = ray_box2_local(local_origin, local_dir, center, half) {
                if t <= max_distance && tile_best.map(|(bt, _)| t < bt).unwrap_or(true) {
                    let n_world = match normal_matrix {
                        Some(nm) => {
                            let n = nm.transform_vector(Vec3::new(n_local.x, n_local.y, 0.0));
                            let n2 = Vec2::new(n.x, n.y);
                            if n2.is_finite() && n2.magnitude() > 1e-8 {
                                n2.normalized()
                            } else {
                                dir_world * -1.0
                            }
                        }
                        None => dir_world * -1.0,
                    };
                    tile_best = Some((t, n_world));
                }
            }
        }
        if let Some((t, normal)) = tile_best {
            if best.as_ref().map(|b| t < b.0).unwrap_or(true) {
                best = Some((t, normal, entity));
            }
        }
    });
    best
}

/// True when `world_point` lies inside a solid tile of any active, enabled tilemap+collider.
pub fn point_in_solid_tile(scene: &Scene, world_point: Vec2) -> bool {
    if !world_point.is_finite() {
        return false;
    }
    let mut hit = false;
    scene.walk(|entity, obj| {
        if hit || !scene.is_active(entity) {
            return;
        }
        let (Some(tilemap), Some(collider)) = (obj.get::<Tilemap>(), obj.get::<TilemapCollider>())
        else {
            return;
        };
        if !tilemap.enabled || !collider.enabled {
            return;
        }
        let Some(inv) = scene.world_matrix(entity).inverse() else {
            return;
        };
        let local3 = inv.transform_point(Vec3::new(world_point.x, world_point.y, 0.0));
        let local = Vec2::new(local3.x, local3.y);
        let Some(cell) = tilemap.grid.world_to_cell(local) else {
            return;
        };
        if tilemap.get_tile(cell).map(|t| t.solid).unwrap_or(false) {
            hit = true;
        }
    });
    hit
}
