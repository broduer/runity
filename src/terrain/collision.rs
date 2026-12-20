//! Terrain raycasts and height sampling against scene transforms for physics integration.

use crate::core::{Entity, Scene};
use crate::math::{Mat4, Vec3};

use super::{Terrain, TerrainCollider, TerrainData};

/// A ray hit against a terrain heightfield in world space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TerrainRayHit {
    /// World-space intersection point.
    pub point: Vec3,
    /// World-space surface normal at the hit, oriented against the ray direction.
    pub normal: Vec3,
    /// Distance along the normalized ray direction.
    pub distance: f32,
    /// Entity that owns the hit terrain.
    pub entity: Entity,
}

fn terrain_enabled(obj: &crate::core::GameObject) -> bool {
    match obj.get::<TerrainCollider>() {
        Some(tc) => tc.enabled,
        None => true,
    }
}

fn data_usable(data: &TerrainData) -> bool {
    data.resolution_x >= 2
        && data.resolution_z >= 2
        && data.size.is_finite()
        && data.size.x > 1e-6
        && data.size.y > 1e-6
        && data.heights.len() == data.resolution_x * data.resolution_z
}

/// Möller–Trumbore ray/triangle intersection, double sided. `dir` need not be normalized.
/// Returns the ray parameter `t`.
fn ray_triangle(origin: Vec3, dir: Vec3, a: Vec3, b: Vec3, c: Vec3) -> Option<f32> {
    let e1 = b - a;
    let e2 = c - a;
    let p = dir.cross(e2);
    let det = e1.dot(p);
    if !det.is_finite() || det.abs() < 1e-12 {
        return None;
    }
    let inv = 1.0 / det;
    let tvec = origin - a;
    let u = tvec.dot(p) * inv;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = tvec.cross(e1);
    let v = dir.dot(q) * inv;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let t = e2.dot(q) * inv;
    if t.is_finite() {
        Some(t)
    } else {
        None
    }
}

/// Result of the local-space heightfield raycast: (ray parameter, local normal facing the ray).
fn raycast_local(
    data: &TerrainData,
    origin: Vec3,
    dir: Vec3,
    max_distance: f32,
) -> Option<(f32, Vec3)> {
    let sx = data.size.x;
    let sz = data.size.y;
    let rx = data.resolution_x;
    let rz = data.resolution_z;
    let cells_x = rx - 1;
    let cells_z = rz - 1;
    let dx = sx / cells_x as f32;
    let dz = sz / cells_z as f32;
    if !(dx.is_finite() && dz.is_finite() && dx > 0.0 && dz > 0.0) {
        return None;
    }

    // Clip the ray against the terrain's XZ footprint.
    let mut t_enter = 0.0_f32;
    let mut t_exit = max_distance;
    for (o, d, size) in [(origin.x, dir.x, sx), (origin.z, dir.z, sz)] {
        if d.abs() < 1e-9 {
            if o < 0.0 || o > size {
                return None;
            }
        } else {
            let mut t1 = (0.0 - o) / d;
            let mut t2 = (size - o) / d;
            if t1 > t2 {
                std::mem::swap(&mut t1, &mut t2);
            }
            t_enter = t_enter.max(t1);
            t_exit = t_exit.min(t2);
            if t_enter > t_exit {
                return None;
            }
        }
    }
    if t_exit < 0.0 || max_distance < 0.0 {
        return None;
    }
    t_enter = t_enter.max(0.0);
    if t_enter > max_distance {
        return None;
    }

    let start = origin + dir * t_enter;
    let mut ix = (start.x.clamp(0.0, sx - 1e-5) / dx).floor() as i64;
    let mut iz = (start.z.clamp(0.0, sz - 1e-5) / dz).floor() as i64;
    ix = ix.clamp(0, cells_x as i64 - 1);
    iz = iz.clamp(0, cells_z as i64 - 1);

    let max_steps = cells_x + cells_z + 4;
    for _ in 0..max_steps {
        if ix < 0 || iz < 0 || ix >= cells_x as i64 || iz >= cells_z as i64 {
            break;
        }
        let cx = ix as usize;
        let cz = iz as usize;
        let a_idx = cz * rx + cx;
        let b_idx = a_idx + 1;
        let c_idx = a_idx + rx;
        let d_idx = c_idx + 1;
        let ha = data.heights.get(a_idx).copied().unwrap_or(f32::NAN);
        let hb = data.heights.get(b_idx).copied().unwrap_or(f32::NAN);
        let hc = data.heights.get(c_idx).copied().unwrap_or(f32::NAN);
        let hd = data.heights.get(d_idx).copied().unwrap_or(f32::NAN);
        if ha.is_finite() && hb.is_finite() && hc.is_finite() && hd.is_finite() {
            let x0 = cx as f32 * dx;
            let x1 = x0 + dx;
            let z0 = cz as f32 * dz;
            let z1 = z0 + dz;
            let a = Vec3::new(x0, ha, z0);
            let b = Vec3::new(x1, hb, z0);
            let c = Vec3::new(x0, hc, z1);
            let d = Vec3::new(x1, hd, z1);
            let mut best: Option<(f32, Vec3)> = None;
            for (p0, p1, p2) in [(a, c, b), (b, c, d)] {
                if let Some(t) = ray_triangle(origin, dir, p0, p1, p2) {
                    if t >= -1e-5 && t <= max_distance + 1e-5 {
                        let t = t.max(0.0);
                        if best.map(|(bt, _)| t < bt).unwrap_or(true) {
                            let mut n = (p1 - p0).cross(p2 - p0).normalized();
                            if n == Vec3::ZERO {
                                n = Vec3::UP;
                            }
                            if n.dot(dir) > 0.0 {
                                n = -n;
                            }
                            best = Some((t, n));
                        }
                    }
                }
            }
            if let Some(hit) = best {
                return Some(hit);
            }
        }

        // Advance to the next cell in XZ (Amanatides–Woo style using absolute crossing params).
        let next_x = if dir.x > 1e-9 {
            (((ix + 1) as f32 * dx) - origin.x) / dir.x
        } else if dir.x < -1e-9 {
            ((ix as f32 * dx) - origin.x) / dir.x
        } else {
            f32::INFINITY
        };
        let next_z = if dir.z > 1e-9 {
            (((iz + 1) as f32 * dz) - origin.z) / dir.z
        } else if dir.z < -1e-9 {
            ((iz as f32 * dz) - origin.z) / dir.z
        } else {
            f32::INFINITY
        };
        let next_t = next_x.min(next_z);
        if !next_t.is_finite() || next_t > max_distance + 1e-5 {
            break;
        }
        if (next_x - next_z).abs() <= 1e-6 * next_t.abs().max(1.0) {
            ix += if dir.x > 0.0 { 1 } else { -1 };
            iz += if dir.z > 0.0 { 1 } else { -1 };
        } else if next_x < next_z {
            ix += if dir.x > 0.0 { 1 } else { -1 };
        } else {
            iz += if dir.z > 0.0 { 1 } else { -1 };
        }
    }
    None
}

fn raycast_data(
    data: &TerrainData,
    origin: Vec3,
    dir: Vec3,
    max_distance: f32,
) -> Option<(f32, Vec3)> {
    if data_usable(data) {
        raycast_local(data, origin, dir, max_distance)
    } else {
        let mut clean = data.clone();
        clean.sanitize();
        raycast_local(&clean, origin, dir, max_distance)
    }
}

/// Casts a world-space ray against heightfield `data` placed by `world` without a scene lookup.
///
/// The full transform is applied (translation, rotation and scale). `direction` is normalized
/// internally, so the returned distance is measured in world units along the normalized ray,
/// matching [`terrain_raycast`](crate::terrain::terrain_raycast) and
/// [`crate::physics::raycast`]. Returns `(world_point, world_normal, distance)` for the closest
/// hit, with the normal oriented against the ray. Invalid inputs, singular transforms and
/// malformed heightfields return `None`; malformed heightfields are sanitized on a copy first.
///
/// This is the transform-aware sampling primitive used by navigation mesh generation. The
/// heightfield is tested as its triangulated grid, so tilted terrains produce exact ray hits.
pub fn terrain_raycast_data(
    data: &TerrainData,
    world: &Mat4,
    origin: Vec3,
    direction: Vec3,
    max_distance: f32,
) -> Option<(Vec3, Vec3, f32)> {
    if !origin.is_finite()
        || !direction.is_finite()
        || !max_distance.is_finite()
        || max_distance < 0.0
        || !world.is_finite()
    {
        return None;
    }
    let mut dir = direction;
    if dir.normalize() == 0.0 || !dir.is_finite() {
        return None;
    }
    let inv = world.inverse()?;
    if !inv.is_finite() {
        return None;
    }
    let local_origin = inv.transform_point(origin);
    let local_dir = inv.transform_vector(dir);
    if !local_origin.is_finite() || !local_dir.is_finite() || local_dir == Vec3::ZERO {
        return None;
    }
    let mut clean;
    let usable = if data_usable(data) {
        data
    } else {
        clean = data.clone();
        clean.sanitize();
        &clean
    };
    let (t, normal_local) = raycast_data(usable, local_origin, local_dir, max_distance)?;
    if !t.is_finite() || t < -1e-5 || t > max_distance + 1e-5 {
        return None;
    }
    let t = t.max(0.0);
    let point = origin + dir * t;
    let normal_matrix = inv.transpose();
    let mut normal = normal_matrix.transform_vector(normal_local).normalized();
    if normal == Vec3::ZERO || !normal.is_finite() {
        normal = Vec3::UP;
    }
    if normal.dot(dir) > 0.0 {
        normal = -normal;
    }
    Some((point, normal, t))
}

/// Casts a world-space ray against all active terrain heightfields with an enabled
/// [`TerrainCollider`] (terrains without a collider component are treated as enabled).
///
/// The returned distance is measured along the normalized `direction`, matching
/// [`crate::physics::raycast`] conventions. Returns the closest hit.
pub fn terrain_raycast(
    scene: &Scene,
    origin: Vec3,
    direction: Vec3,
    max_distance: f32,
) -> Option<TerrainRayHit> {
    if !origin.is_finite()
        || !direction.is_finite()
        || !max_distance.is_finite()
        || max_distance < 0.0
    {
        return None;
    }
    let mut dir = direction;
    if dir.normalize() == 0.0 {
        return None;
    }
    let mut best: Option<TerrainRayHit> = None;
    scene.walk(|entity, obj| {
        if !scene.is_active(entity) {
            return;
        }
        let Some(terrain) = obj.get::<Terrain>() else {
            return;
        };
        if !terrain_enabled(obj) {
            return;
        }
        let world = scene.world_matrix(entity);
        let Some(inv) = world.inverse() else { return };
        let local_origin = inv.transform_point(origin);
        let local_dir = inv.transform_vector(dir);
        let limit = max_distance.min(best.as_ref().map(|b| b.distance).unwrap_or(f32::INFINITY));
        if let Some((t, normal_local)) = raycast_data(&terrain.data, local_origin, local_dir, limit)
        {
            if t >= 0.0 && t <= max_distance + 1e-5 {
                let normal_matrix = inv.transpose();
                let mut normal = normal_matrix.transform_vector(normal_local).normalized();
                if normal == Vec3::ZERO || !normal.is_finite() {
                    normal = Vec3::UP;
                }
                let point = world.transform_point(local_origin + local_dir * t);
                let hit = TerrainRayHit {
                    point,
                    normal,
                    distance: t,
                    entity,
                };
                if best
                    .as_ref()
                    .map(|b| hit.distance < b.distance)
                    .unwrap_or(true)
                {
                    best = Some(hit);
                }
            }
        }
    });
    best
}

fn terrain_world_y_bounds(data: &TerrainData, world: &crate::math::Mat4) -> Option<(f32, f32)> {
    let mut min_h = f32::INFINITY;
    let mut max_h = f32::NEG_INFINITY;
    for h in &data.heights {
        if h.is_finite() {
            min_h = min_h.min(*h);
            max_h = max_h.max(*h);
        }
    }
    if !min_h.is_finite() || !max_h.is_finite() {
        return None;
    }
    let (sx, sz) = (data.size.x.max(0.0), data.size.y.max(0.0));
    let mut min_y = f32::INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for (lx, lz) in [(0.0, 0.0), (sx, 0.0), (0.0, sz), (sx, sz)] {
        for h in [min_h, max_h] {
            let p = world.transform_point(Vec3::new(lx, h, lz));
            if !p.is_finite() {
                return None;
            }
            min_y = min_y.min(p.y);
            max_y = max_y.max(p.y);
        }
    }
    Some((min_y, max_y))
}

/// Samples the terrain surface directly below world XZ.
///
/// Returns `(entity, world_surface_y, world_normal)` for the first active terrain containing the
/// point. The surface is found with a world-space vertical ray against the transformed heightfield,
/// so translation, rotation (including tilt) and non-uniform scale are exact. The returned normal
/// points upward (the side facing the downward probe ray).
pub fn terrain_height_at(scene: &Scene, x: f32, z: f32) -> Option<(Entity, f32, Vec3)> {
    if !x.is_finite() || !z.is_finite() {
        return None;
    }
    let mut result: Option<(Entity, f32, Vec3)> = None;
    scene.walk(|entity, obj| {
        if result.is_some() || !scene.is_active(entity) {
            return;
        }
        let Some(terrain) = obj.get::<Terrain>() else {
            return;
        };
        if !terrain_enabled(obj) {
            return;
        }
        let world = scene.world_matrix(entity);
        if !world.is_finite() || world.inverse().is_none() {
            return;
        }
        let mut clean;
        let data = if data_usable(&terrain.data) {
            &terrain.data
        } else {
            clean = terrain.data.clone();
            clean.sanitize();
            &clean
        };
        let Some((min_y, max_y)) = terrain_world_y_bounds(data, &world) else {
            return;
        };
        let margin = 1.0 + (max_y - min_y).abs().max(1.0) * 0.05;
        let top = max_y + margin;
        let bottom = min_y - margin;
        let max_dist = (top - bottom).max(1.0);
        if let Some((point, normal, _)) =
            terrain_raycast_data(data, &world, Vec3::new(x, top, z), Vec3::DOWN, max_dist)
        {
            if point.is_finite() && normal.is_finite() {
                result = Some((entity, point.y, normal));
            }
        }
    });
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::Scene;
    use crate::math::{Quat, Vec2, Vec3};

    #[test]
    fn terrain_height_sampling_handles_tilted_scaled_terrain() {
        let mut scene = Scene::new("tilted-terrain");
        let entity = scene.create_game_object("Terrain");
        let mut data = TerrainData::new(3, 3, Vec2::new(10.0, 10.0));
        for z in 0..3 {
            for x in 0..3 {
                data.set_grid_height(x, z, x as f32 * 0.5);
            }
        }
        scene.get_mut(entity).unwrap().add(Terrain::new(data));
        scene.set_position(entity, Vec3::new(1.0, 2.0, -1.0));
        scene.set_rotation(entity, Quat::from_euler(Vec3::new(0.0, 20.0, 25.0)));
        scene.set_scale(entity, Vec3::new(1.5, 1.0, 0.75));

        let expected = terrain_raycast(&scene, Vec3::new(3.0, 100.0, 2.0), Vec3::DOWN, 200.0)
            .expect("tilted terrain raycast");
        let sampled = terrain_height_at(&scene, 3.0, 2.0).expect("tilted terrain height");
        assert_eq!(sampled.0, entity);
        assert!(
            (sampled.1 - expected.point.y).abs() < 1e-4,
            "height {} vs raycast {}",
            sampled.1,
            expected.point.y
        );
        assert!(
            (sampled.2 - expected.normal).magnitude() < 1e-4,
            "normal {:?} vs {:?}",
            sampled.2,
            expected.normal
        );
        assert!(
            sampled.2.y > 0.5,
            "normal should face upward: {:?}",
            sampled.2
        );

        // A point outside the tilted footprint has no terrain below it.
        let far = terrain_height_at(&scene, 50.0, 50.0);
        assert!(far.is_none());
    }
}
