//! Scene queries: raycasts, sphere casts and sphere overlaps in 3D.

use crate::core::{Entity, Scene};
use crate::math::{Mat4, Plane, Quat, Ray, Vec3};

use super::collision::{point_distance_and_normal, ColliderGeom};
use super::components::{Collider, ColliderShape};

/// Result of a raycast or sphere cast against the 3D scene.
#[derive(Clone, Debug, PartialEq)]
pub struct RaycastHit {
    /// World-space hit point; for an initial sphere-cast overlap this is the cast origin.
    pub point: Vec3,
    /// World-space unit surface normal at the hit point.
    pub normal: Vec3,
    /// Distance from the cast origin to the hit along the ray, in world units; `0.0` for an
    /// initial sphere-cast overlap.
    pub distance: f32,
    /// Entity whose collider was hit.
    pub entity: Entity,
}

fn layer_matches(layer: i32, mask: u32) -> bool {
    if (0..32).contains(&layer) {
        (mask & (1u32 << layer)) != 0
    } else {
        true
    }
}

#[derive(Clone)]
struct ColliderRef {
    entity: Entity,
    shape: ColliderShape,
    center: Vec3,
    matrix: Mat4,
    rotation: Quat,
}

fn for_each_collider(
    scene: &Scene,
    layer_mask: u32,
    query_triggers: bool,
    mut f: impl FnMut(ColliderRef) -> bool,
) {
    let mut items: Vec<ColliderRef> = Vec::new();
    scene.walk(|entity, obj| {
        if !scene.is_active(entity) {
            return;
        }
        if !layer_matches(obj.layer, layer_mask) {
            return;
        }
        let matrix = scene.world_matrix(entity);
        let rotation = scene.rotation(entity);
        for collider in obj.all::<Collider>() {
            if !collider.enabled {
                continue;
            }
            if collider.is_trigger && !query_triggers {
                continue;
            }
            items.push(ColliderRef {
                entity,
                shape: collider.shape.clone(),
                center: collider.center,
                matrix,
                rotation,
            });
        }
    });
    for item in items {
        if !f(item) {
            break;
        }
    }
}

/// Slab intersection of a ray with an axis-aligned box in the same coordinate space.
/// `dir` need not be normalized; the returned parameter matches the ray parameter.
fn ray_aabb(origin: Vec3, dir: Vec3, center: Vec3, half: Vec3) -> Option<(f32, Vec3)> {
    let min = center - half;
    let max = center + half;
    let mut tmin = f32::NEG_INFINITY;
    let mut tmax = f32::INFINITY;
    let mut normal = Vec3::ZERO;
    for axis in 0..3 {
        let o = origin[axis];
        let d = dir[axis];
        if d.abs() < 1e-9 {
            if o < min[axis] || o > max[axis] {
                return None;
            }
            continue;
        }
        let inv = 1.0 / d;
        let mut t1 = (min[axis] - o) * inv;
        let mut t2 = (max[axis] - o) * inv;
        if t1 > t2 {
            std::mem::swap(&mut t1, &mut t2);
        }
        // The ray enters through the face it travels against: +d enters the min face (-axis),
        // -d enters the max face (+axis).
        let near_normal_sign = if d > 0.0 { -1.0 } else { 1.0 };
        if t1 > tmin {
            tmin = t1;
            normal = Vec3::ZERO;
            normal[axis] = near_normal_sign;
        }
        tmax = tmax.min(t2);
        if tmin > tmax {
            return None;
        }
    }
    if tmax < 0.0 || tmin < 0.0 {
        // Either completely behind or the origin is inside the box.
        return None;
    }
    Some((tmin, normal))
}

fn ray_sphere_local(o: Vec3, d: Vec3, center: Vec3, radius: f32) -> Option<(f32, Vec3)> {
    let m = o - center;
    let a = d.dot(d);
    if a < 1e-12 {
        return None;
    }
    let b = m.dot(d);
    let c = m.dot(m) - radius * radius;
    let disc = b * b - a * c;
    if disc < 0.0 {
        return None;
    }
    let sq = disc.sqrt();
    let t1 = (-b - sq) / a;
    let t2 = (-b + sq) / a;
    let t = if t1 >= 0.0 {
        t1
    } else if t2 >= 0.0 {
        return None; // origin inside the sphere
    } else {
        return None;
    };
    let p = o + d * t;
    let n = (p - center).normalized();
    Some((t, if n == Vec3::ZERO { Vec3::UP } else { n }))
}

/// Ray vs capsule aligned with the local Y axis, with a local-space ray.
fn ray_capsule_local(
    o: Vec3,
    d: Vec3,
    center: Vec3,
    radius: f32,
    half_len: f32,
) -> Option<(f32, Vec3)> {
    let o = o - center;
    let mut best: Option<(f32, Vec3)> = None;
    // Cylinder part.
    let a = d.x * d.x + d.z * d.z;
    if a > 1e-12 {
        let b = 2.0 * (o.x * d.x + o.z * d.z);
        let c = o.x * o.x + o.z * o.z - radius * radius;
        let disc = b * b - 4.0 * a * c;
        if disc >= 0.0 {
            let sq = disc.sqrt();
            for t in [(-b - sq) / (2.0 * a), (-b + sq) / (2.0 * a)] {
                if t >= 0.0 {
                    let y = o.y + d.y * t;
                    if y >= -half_len && y <= half_len {
                        let p = o + d * t;
                        let mut n = Vec3::new(p.x, 0.0, p.z).normalized();
                        if n == Vec3::ZERO {
                            n = Vec3::new(0.0, 0.0, 1.0);
                        }
                        if best.map(|(bt, _)| t < bt).unwrap_or(true) {
                            best = Some((t, n));
                        }
                    }
                }
            }
        }
    }
    // Spherical caps.
    for cap_y in [-half_len, half_len] {
        if let Some((t, n)) = ray_sphere_local(o, d, Vec3::new(0.0, cap_y, 0.0), radius) {
            if best.map(|(bt, _)| t < bt).unwrap_or(true) {
                best = Some((t, n));
            }
        }
    }
    best
}

fn ray_triangle(origin: Vec3, dir: Vec3, a: Vec3, b: Vec3, c: Vec3) -> Option<(f32, Vec3)> {
    let e1 = b - a;
    let e2 = c - a;
    let p = dir.cross(e2);
    let det = e1.dot(p);
    if det.abs() < 1e-9 {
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
    if t < 0.0 {
        return None;
    }
    let n = e1.cross(e2).normalized();
    Some((t, if n == Vec3::ZERO { Vec3::UP } else { n }))
}

/// Casts a ray against a single collider. Returns (distance, world normal).
fn ray_single(c: &ColliderRef, ray: &Ray, max_distance: f32) -> Option<(f32, Vec3)> {
    let dir = ray.direction;
    let world_center = c.matrix.transform_point(c.center);
    let normal_matrix = c
        .matrix
        .inverse()
        .map(|m| m.transpose())
        .unwrap_or(c.matrix);
    let (t, normal) = match &c.shape {
        ColliderShape::Sphere { radius } => {
            let scale = c.matrix.lossy_scale();
            let r = radius.abs() * scale.x.max(scale.y).max(scale.z);
            let t = ray.intersect_sphere(world_center, r)?;
            let p = ray.get_point(t);
            let n = (p - world_center).normalized();
            (t, if n == Vec3::ZERO { Vec3::UP } else { n })
        }
        ColliderShape::Box { size } => {
            let inv = c.matrix.inverse()?;
            let o = inv.transform_point(ray.origin);
            let d = inv.transform_vector(dir);
            let half = Vec3::new(
                (size.x.abs() * 0.5).max(1e-5),
                (size.y.abs() * 0.5).max(1e-5),
                (size.z.abs() * 0.5).max(1e-5),
            );
            let (t, n_local) = ray_aabb(o, d, c.center, half)?;
            let n = normal_matrix.transform_vector(n_local).normalized();
            (t, if n == Vec3::ZERO { Vec3::UP } else { n })
        }
        ColliderShape::Capsule { radius, height } => {
            let inv = c.matrix.inverse()?;
            let scale = c.matrix.lossy_scale();
            let r = (radius.abs() * scale.x.max(scale.z)).max(1e-4);
            let total = (height.abs() * scale.y).max(r * 2.0);
            let half_len = (total * 0.5 - r).max(0.0) / scale.y.max(1e-4);
            let o = inv.transform_point(ray.origin);
            let d = inv.transform_vector(dir);
            let (t, n_local) = ray_capsule_local(o, d, c.center, radius.abs(), half_len)?;
            let n = normal_matrix.transform_vector(n_local).normalized();
            (t, if n == Vec3::ZERO { Vec3::UP } else { n })
        }
        ColliderShape::Plane => {
            let point = world_center;
            let normal = (c.rotation * Vec3::UP).normalized();
            let t = ray.intersect_plane(&Plane::new(normal, point))?;
            let n = if normal.dot(dir) > 0.0 {
                -normal
            } else {
                normal
            };
            (t, n)
        }
        ColliderShape::Mesh { vertices, indices } => {
            let inv = c.matrix.inverse()?;
            let o = inv.transform_point(ray.origin);
            let d = inv.transform_vector(dir);
            let mut best: Option<(f32, Vec3)> = None;
            for tri in indices.chunks_exact(3) {
                let (a, b, cc) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
                if a >= vertices.len() || b >= vertices.len() || cc >= vertices.len() {
                    continue;
                }
                if let Some((t, n_local)) =
                    ray_triangle(o - c.center, d, vertices[a], vertices[b], vertices[cc])
                {
                    if best.map(|(bt, _)| t < bt).unwrap_or(true) {
                        best = Some((t, n_local));
                    }
                }
            }
            let (t, n_local) = best?;
            let mut n = normal_matrix.transform_vector(n_local).normalized();
            if n == Vec3::ZERO {
                n = Vec3::UP;
            }
            if n.dot(dir) > 0.0 {
                n = -n;
            }
            (t, n)
        }
    };
    if t.is_finite() && t >= 0.0 && t <= max_distance {
        Some((t, normal))
    } else {
        None
    }
}

/// Returns every collider hit along the ray, sorted by distance.
pub fn raycast_all(
    scene: &Scene,
    origin: Vec3,
    direction: Vec3,
    max_distance: f32,
    layer_mask: u32,
    query_triggers: bool,
) -> Vec<RaycastHit> {
    if !(max_distance.is_finite() && max_distance >= 0.0) {
        return Vec::new();
    }
    let mut dir = direction;
    if !origin.is_finite() || dir.normalize() == 0.0 {
        return Vec::new();
    }
    let ray = Ray::new(origin, dir);
    let mut hits = Vec::new();
    for_each_collider(scene, layer_mask, query_triggers, |c| {
        if let Some((t, normal)) = ray_single(&c, &ray, max_distance) {
            hits.push(RaycastHit {
                point: ray.get_point(t),
                normal,
                distance: t,
                entity: c.entity,
            });
        }
        true
    });
    if let Some(hit) = crate::terrain::terrain_raycast(scene, origin, dir, max_distance) {
        let layer = scene.get(hit.entity).map(|o| o.layer).unwrap_or(0);
        if layer_matches(layer, layer_mask) {
            hits.push(RaycastHit {
                point: hit.point,
                normal: hit.normal,
                distance: hit.distance,
                entity: hit.entity,
            });
        }
    }
    hits.sort_by(|a, b| {
        a.distance
            .partial_cmp(&b.distance)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    hits
}

/// Casts a ray and returns the closest hit.
pub fn raycast(
    scene: &Scene,
    origin: Vec3,
    direction: Vec3,
    max_distance: f32,
    layer_mask: u32,
    query_triggers: bool,
) -> Option<RaycastHit> {
    raycast_all(
        scene,
        origin,
        direction,
        max_distance,
        layer_mask,
        query_triggers,
    )
    .into_iter()
    .next()
}

fn overlap_single(geom: &ColliderGeom, center: Vec3, radius: f32) -> bool {
    match geom {
        ColliderGeom::Plane { point, normal } => ((center - *point).dot(*normal)).abs() <= radius,
        _ => point_distance_and_normal(geom, center).0 <= radius,
    }
}

/// All active colliders overlapping a sphere, sorted by entity id and deduplicated.
pub fn overlap_sphere(
    scene: &Scene,
    center: Vec3,
    radius: f32,
    layer_mask: u32,
    query_triggers: bool,
) -> Vec<Entity> {
    if !(radius.is_finite() && radius >= 0.0) {
        return Vec::new();
    }
    let mut result: Vec<Entity> = Vec::new();
    for_each_collider(scene, layer_mask, query_triggers, |c| {
        let geom = ColliderGeom::from_transform(&c.shape, c.center, c.matrix, c.rotation);
        if overlap_single(&geom, center, radius) {
            result.push(c.entity);
        }
        true
    });
    result.sort_unstable();
    result.dedup();
    result
}

/// Casts an inflated sphere against one collider. Returns (distance along ray, hit normal).
fn sphere_cast_single(c: &ColliderRef, ray: &Ray, radius: f32, dir: Vec3) -> Option<(f32, Vec3)> {
    let scale = c.matrix.lossy_scale();
    let normal_matrix = c
        .matrix
        .inverse()
        .map(|m| m.transpose())
        .unwrap_or(c.matrix);
    let origin = ray.origin;
    match &c.shape {
        ColliderShape::Sphere { radius: r } => {
            let rw = r.abs() * scale.x.max(scale.y).max(scale.z);
            let center = c.matrix.transform_point(c.center);
            let t = ray.intersect_sphere(center, rw + radius)?;
            let p = ray.get_point(t);
            let n = (p - center).normalized();
            Some((t, if n == Vec3::ZERO { Vec3::UP } else { n }))
        }
        ColliderShape::Plane => {
            let point = c.matrix.transform_point(c.center);
            let normal = (c.rotation * Vec3::UP).normalized();
            let denom = normal.dot(dir);
            if denom >= -1e-6 {
                None
            } else {
                let shifted = point + normal * radius;
                let t = (shifted - origin).dot(normal) / denom;
                if t >= 0.0 {
                    Some((t, normal))
                } else {
                    None
                }
            }
        }
        ColliderShape::Box { size } => {
            let inv = c.matrix.inverse()?;
            let o = inv.transform_point(origin);
            let d = inv.transform_vector(dir);
            let local_scale = Vec3::new(scale.x.max(1e-4), scale.y.max(1e-4), scale.z.max(1e-4));
            let inflate = Vec3::new(
                radius / local_scale.x,
                radius / local_scale.y,
                radius / local_scale.z,
            );
            let half =
                Vec3::new(size.x.abs() * 0.5, size.y.abs() * 0.5, size.z.abs() * 0.5) + inflate;
            let (t, n_local) = ray_aabb(o, d, c.center, half)?;
            let n = normal_matrix.transform_vector(n_local).normalized();
            Some((t, if n == Vec3::ZERO { Vec3::UP } else { n }))
        }
        ColliderShape::Capsule { radius: r, height } => {
            let inv = c.matrix.inverse()?;
            let rw = r.abs() * scale.x.max(scale.z).max(1e-4);
            let total = height.abs() * scale.y;
            let half_world = (total * 0.5 - rw).max(0.0);
            let o = inv.transform_point(origin);
            let d = inv.transform_vector(dir);
            let half_len = half_world / scale.y.max(1e-4);
            let inflated = r.abs() + radius / scale.x.max(scale.z).max(1e-4);
            let (t, n_local) = ray_capsule_local(o, d, c.center, inflated, half_len)?;
            let n = normal_matrix.transform_vector(n_local).normalized();
            Some((t, if n == Vec3::ZERO { Vec3::UP } else { n }))
        }
        ColliderShape::Mesh { .. } => {
            let (bc, bh) = c.shape.local_bounds();
            let half = bh + Vec3::splat(radius / scale.x.max(scale.y).max(scale.z).max(1e-4));
            let inv = c.matrix.inverse()?;
            let o = inv.transform_point(origin);
            let d = inv.transform_vector(dir);
            let (t, n_local) = ray_aabb(o, d, c.center + bc, half.max(Vec3::splat(1e-4)))?;
            let n = normal_matrix.transform_vector(n_local).normalized();
            Some((t, if n == Vec3::ZERO { Vec3::UP } else { n }))
        }
    }
}

/// Casts a sphere along a ray and returns the first hit.
pub fn sphere_cast(
    scene: &Scene,
    origin: Vec3,
    radius: f32,
    direction: Vec3,
    max_distance: f32,
    layer_mask: u32,
    query_triggers: bool,
) -> Option<RaycastHit> {
    if !(radius.is_finite() && radius >= 0.0 && max_distance.is_finite() && max_distance >= 0.0) {
        return None;
    }
    let radius = radius.max(0.0);
    let mut dir = direction;
    if dir.normalize() == 0.0 {
        return None;
    }
    let ray = Ray::new(origin, dir);
    let mut best: Option<RaycastHit> = None;
    for_each_collider(scene, layer_mask, query_triggers, |c| {
        let geom = ColliderGeom::from_transform(&c.shape, c.center, c.matrix, c.rotation);
        // Initial overlap: report a zero-distance hit.
        if overlap_single(&geom, origin, radius) {
            let (_, n) = point_distance_and_normal(&geom, origin);
            let hit = RaycastHit {
                point: origin,
                normal: n,
                distance: 0.0,
                entity: c.entity,
            };
            if best
                .as_ref()
                .map(|b| hit.distance < b.distance)
                .unwrap_or(true)
            {
                best = Some(hit);
            }
            return true;
        }
        let result = sphere_cast_single(&c, &ray, radius, dir);
        if let Some((t, normal)) = result {
            if t >= 0.0 && t <= max_distance {
                let center_at_hit = ray.get_point(t);
                let hit = RaycastHit {
                    point: center_at_hit - normal * radius,
                    normal,
                    distance: t,
                    entity: c.entity,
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
        true
    });
    best
}
