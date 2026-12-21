//! Narrow-phase collision detection for the supported primitive shapes.

use crate::core::Entity;
use crate::math::{Mat4, Quat, Vec3};

use super::broadphase::BoundsState;
use super::components::ColliderShape;

/// A contact between two colliding entities, reported to scripts and physics callbacks.
#[derive(Clone, Debug, PartialEq)]
pub struct Contact {
    /// Entity of the first object. `normal` points from this entity to `entity_b`.
    pub entity_a: Entity,
    /// Entity of the second object.
    pub entity_b: Entity,
    /// Contact point in world space computed by narrow phase (a surface or triangle
    /// intersection point for primitive and mesh contacts, or the center of the overlapping
    /// face for box-box contacts).
    pub point: Vec3,
    /// Unit vector from A to B.
    pub normal: Vec3,
    /// Penetration depth along `normal` in world units; positive values mean the shapes overlap.
    pub penetration: f32,
}

#[derive(Clone, Debug)]
pub(crate) enum ColliderGeom {
    Sphere {
        center: Vec3,
        radius: f32,
    },
    Box {
        center: Vec3,
        half: Vec3,
        rotation: Quat,
    },
    Capsule {
        center: Vec3,
        axis: Vec3,
        radius: f32,
        half_len: f32,
    },
    Plane {
        point: Vec3,
        normal: Vec3,
    },
    Mesh {
        /// World-space triangles (only valid, non-degenerate triangles).
        triangles: Vec<[Vec3; 3]>,
        /// World-space bounds center used to orient mesh-versus-mesh contact normals.
        bounds_center: Vec3,
        /// World-space AABB minimum of the kept triangles.
        bounds_min: Vec3,
        /// World-space AABB maximum of the kept triangles.
        bounds_max: Vec3,
    },
}

impl ColliderGeom {
    /// Broad-phase bounds for this geometry.
    ///
    /// Planes are unbounded, meshes with no valid triangles are empty, and mesh bounds include
    /// the maximum mesh-mesh speculative skin so broad-phase culling never drops a contact that
    /// the narrow phase would keep.
    pub(crate) fn bounds(&self) -> BoundsState<3> {
        match self {
            ColliderGeom::Sphere { center, radius } => {
                let r = *radius;
                BoundsState::finite(
                    [center.x - r, center.y - r, center.z - r],
                    [center.x + r, center.y + r, center.z + r],
                    0.0,
                )
            }
            ColliderGeom::Box {
                center,
                half,
                rotation,
            } => {
                let ax = *rotation * Vec3::new(half.x, 0.0, 0.0);
                let ay = *rotation * Vec3::new(0.0, half.y, 0.0);
                let az = *rotation * Vec3::new(0.0, 0.0, half.z);
                let ext = Vec3::new(
                    ax.x.abs() + ay.x.abs() + az.x.abs(),
                    ax.y.abs() + ay.y.abs() + az.y.abs(),
                    ax.z.abs() + ay.z.abs() + az.z.abs(),
                );
                BoundsState::finite(
                    [center.x - ext.x, center.y - ext.y, center.z - ext.z],
                    [center.x + ext.x, center.y + ext.y, center.z + ext.z],
                    0.0,
                )
            }
            ColliderGeom::Capsule {
                center,
                axis,
                radius,
                half_len,
            } => {
                let end = *axis * *half_len;
                let a = *center - end;
                let b = *center + end;
                let lo = a.min(b) - Vec3::splat(*radius);
                let hi = a.max(b) + Vec3::splat(*radius);
                BoundsState::finite([lo.x, lo.y, lo.z], [hi.x, hi.y, hi.z], 0.0)
            }
            ColliderGeom::Plane { .. } => BoundsState::Unbounded,
            ColliderGeom::Mesh {
                bounds_min,
                bounds_max,
                ..
            } => {
                if bounds_min.x > bounds_max.x {
                    return BoundsState::Empty;
                }
                // Mirrors the maximum motion skin used for parallel mesh faces (0.5).
                BoundsState::finite(
                    [bounds_min.x, bounds_min.y, bounds_min.z],
                    [bounds_max.x, bounds_max.y, bounds_max.z],
                    0.5,
                )
            }
        }
    }

    /// Builds world-space collision geometry from a local shape and transform.
    pub(crate) fn from_shape(
        shape: &ColliderShape,
        local_center: Vec3,
        position: Vec3,
        rotation: Quat,
        scale: Vec3,
    ) -> ColliderGeom {
        let rotation = if rotation.is_finite() {
            rotation.normalized()
        } else {
            Quat::IDENTITY
        };
        let scale = Vec3::new(
            if scale.x.abs() < 1e-5 {
                1.0
            } else {
                scale.x.abs()
            },
            if scale.y.abs() < 1e-5 {
                1.0
            } else {
                scale.y.abs()
            },
            if scale.z.abs() < 1e-5 {
                1.0
            } else {
                scale.z.abs()
            },
        );
        let center = position + rotation * scale.scale(local_center);
        match shape {
            ColliderShape::Sphere { radius } => {
                let r = radius.abs() * scale.x.max(scale.y).max(scale.z);
                ColliderGeom::Sphere {
                    center,
                    radius: r.max(1e-4),
                }
            }
            ColliderShape::Box { size } => {
                let half = Vec3::new(
                    size.x.abs() * scale.x * 0.5,
                    size.y.abs() * scale.y * 0.5,
                    size.z.abs() * scale.z * 0.5,
                )
                .max(Vec3::splat(1e-4));
                ColliderGeom::Box {
                    center,
                    half,
                    rotation,
                }
            }
            ColliderShape::Capsule { radius, height } => {
                let r = (radius.abs() * scale.x.max(scale.z)).max(1e-4);
                let total = (height.abs() * scale.y).max(r * 2.0);
                let half_len = (total * 0.5 - r).max(0.0);
                let axis = rotation * Vec3::UP;
                ColliderGeom::Capsule {
                    center,
                    axis,
                    radius: r,
                    half_len,
                }
            }
            ColliderShape::Plane => {
                let normal = (rotation * Vec3::UP).normalized();
                ColliderGeom::Plane {
                    point: center,
                    normal: if normal == Vec3::ZERO {
                        Vec3::UP
                    } else {
                        normal
                    },
                }
            }
            ColliderShape::Mesh { vertices, indices } => {
                let (bounds_center, _) = shape.local_bounds();
                let c = position + rotation * scale.scale(local_center + bounds_center);
                let mut triangles = Vec::with_capacity(indices.len() / 3);
                let mut bounds_min = Vec3::splat(f32::INFINITY);
                let mut bounds_max = Vec3::splat(f32::NEG_INFINITY);
                for tri in indices.chunks_exact(3) {
                    let (ia, ib, ic) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
                    if ia >= vertices.len() || ib >= vertices.len() || ic >= vertices.len() {
                        continue;
                    }
                    let local = [vertices[ia], vertices[ib], vertices[ic]];
                    if !local.iter().all(|v| v.is_finite()) {
                        continue;
                    }
                    let world = local.map(|v| position + rotation * scale.scale(local_center + v));
                    // Keep only triangles with a usable normal; degenerate slivers cannot
                    // produce a stable contact normal.
                    let n = (world[1] - world[0]).cross(world[2] - world[0]);
                    if n.is_finite() && n.sqr_magnitude() > 1e-16 {
                        for v in world {
                            bounds_min = bounds_min.min(v);
                            bounds_max = bounds_max.max(v);
                        }
                        triangles.push(world);
                    }
                }
                ColliderGeom::Mesh {
                    triangles,
                    bounds_center: c,
                    bounds_min,
                    bounds_max,
                }
            }
        }
    }

    pub(crate) fn from_transform(
        shape: &ColliderShape,
        local_center: Vec3,
        matrix: Mat4,
        rotation: Quat,
    ) -> ColliderGeom {
        let position = matrix.translation_part();
        let scale = matrix.lossy_scale();
        Self::from_shape(shape, local_center, position, rotation, scale)
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct GeoContact {
    /// Unit normal from A to B.
    pub normal: Vec3,
    pub penetration: f32,
    pub point: Vec3,
}

impl GeoContact {
    fn inverted(self) -> Self {
        Self {
            normal: -self.normal,
            penetration: self.penetration,
            point: self.point,
        }
    }
}

fn closest_point_on_segment(a: Vec3, b: Vec3, p: Vec3) -> Vec3 {
    let ab = b - a;
    let denom = ab.sqr_magnitude();
    if denom < 1e-12 {
        return a;
    }
    let t = ((p - a).dot(ab) / denom).clamp(0.0, 1.0);
    a + ab * t
}

/// Closest points between segments `p1-q1` and `p2-q2` (Ericson, Real-Time Collision Detection).
pub(crate) fn closest_points_segments(p1: Vec3, q1: Vec3, p2: Vec3, q2: Vec3) -> (Vec3, Vec3) {
    let d1 = q1 - p1;
    let d2 = q2 - p2;
    let r = p1 - p2;
    let a = d1.dot(d1);
    let e = d2.dot(d2);
    let f = d2.dot(r);
    let (mut s, mut t);
    let eps = 1e-10;
    if a <= eps && e <= eps {
        return (p1, p2);
    }
    if a <= eps {
        s = 0.0;
        t = (f / e).clamp(0.0, 1.0);
    } else {
        let c = d1.dot(r);
        if e <= eps {
            t = 0.0;
            s = (-c / a).clamp(0.0, 1.0);
        } else {
            let b = d1.dot(d2);
            let denom = a * e - b * b;
            s = if denom > eps {
                ((b * f - c * e) / denom).clamp(0.0, 1.0)
            } else {
                0.0
            };
            t = (b * s + f) / e;
            if t < 0.0 {
                t = 0.0;
                s = (-c / a).clamp(0.0, 1.0);
            } else if t > 1.0 {
                t = 1.0;
                s = ((b - c) / a).clamp(0.0, 1.0);
            }
        }
    }
    (p1 + d1 * s, p2 + d2 * t)
}

fn sphere_sphere(ca: Vec3, ra: f32, cb: Vec3, rb: f32) -> Option<GeoContact> {
    let delta = cb - ca;
    let dist = delta.magnitude();
    let sum = ra + rb;
    if dist >= sum {
        return None;
    }
    let normal = if dist > 1e-8 { delta / dist } else { Vec3::UP };
    Some(GeoContact {
        normal,
        penetration: sum - dist,
        point: ca + normal * (ra - (sum - dist) * 0.5),
    })
}

fn sphere_plane(c: Vec3, r: f32, plane_point: Vec3, plane_normal: Vec3) -> Option<GeoContact> {
    let d = (c - plane_point).dot(plane_normal);
    if d >= r {
        return None;
    }
    Some(GeoContact {
        // Normal from sphere to plane points opposite the plane normal.
        normal: -plane_normal,
        penetration: r - d,
        point: c - plane_normal * d,
    })
}

fn box_sphere(
    box_center: Vec3,
    half: Vec3,
    rot: Quat,
    sphere_center: Vec3,
    radius: f32,
) -> Option<GeoContact> {
    let inv_rot = rot.inverse();
    let local = inv_rot * (sphere_center - box_center);
    let clamped = local.clamp(-half, half);
    let delta = local - clamped;
    let dist2 = delta.sqr_magnitude();
    if dist2 > 1e-12 {
        let dist = dist2.sqrt();
        if dist >= radius {
            return None;
        }
        let normal_local = delta / dist;
        let normal = rot * normal_local;
        return Some(GeoContact {
            normal,
            penetration: radius - dist,
            point: box_center + rot * clamped,
        });
    }
    // Sphere center is inside the box: push out through the nearest face.
    let dx = half.x - local.x.abs();
    let dy = half.y - local.y.abs();
    let dz = half.z - local.z.abs();
    let (axis, dist, sign) = if dx <= dy && dx <= dz {
        (Vec3::RIGHT, dx, if local.x >= 0.0 { 1.0 } else { -1.0 })
    } else if dy <= dz {
        (Vec3::UP, dy, if local.y >= 0.0 { 1.0 } else { -1.0 })
    } else {
        (Vec3::FORWARD, dz, if local.z >= 0.0 { 1.0 } else { -1.0 })
    };
    let normal_local = axis * sign;
    Some(GeoContact {
        normal: rot * normal_local,
        penetration: radius + dist,
        point: sphere_center - rot * normal_local * radius,
    })
}

fn box_plane(
    center: Vec3,
    half: Vec3,
    rot: Quat,
    plane_point: Vec3,
    plane_normal: Vec3,
) -> Option<GeoContact> {
    let mut min_d = f32::INFINITY;
    let mut deepest = Vec3::ZERO;
    let mut below = 0;
    let mut sum = Vec3::ZERO;
    for i in 0..8 {
        let local = Vec3::new(
            if i & 1 == 0 { -half.x } else { half.x },
            if i & 2 == 0 { -half.y } else { half.y },
            if i & 4 == 0 { -half.z } else { half.z },
        );
        let corner = center + rot * local;
        let d = (corner - plane_point).dot(plane_normal);
        if d < min_d {
            min_d = d;
            deepest = corner;
        }
        if d < 0.0 {
            below += 1;
            sum += corner;
        }
    }
    if min_d >= 0.0 {
        return None;
    }
    let penetration = -min_d;
    let point = if below > 0 {
        sum / below as f32
    } else {
        deepest
    };
    Some(GeoContact {
        normal: -plane_normal,
        penetration,
        point,
    })
}

/// Oriented box vs oriented box using the full 15-axis SAT: three face axes per box plus the
/// nine edge-edge cross axes. Face axes are preferred when overlaps are nearly equal to keep
/// resting contacts stable; an edge axis wins when it gives a clearly smaller overlap.
fn box_box(ac: Vec3, ah: Vec3, arot: Quat, bc: Vec3, bh: Vec3, brot: Quat) -> Option<GeoContact> {
    let axes_a = [arot * Vec3::RIGHT, arot * Vec3::UP, arot * Vec3::FORWARD];
    let axes_b = [brot * Vec3::RIGHT, brot * Vec3::UP, brot * Vec3::FORWARD];
    let diff = bc - ac;
    let mut best_face: Option<(f32, Vec3, f32)> = None;
    let mut best_edge: Option<(f32, Vec3, f32)> = None;

    let mut test_axis = |axis: Vec3, face: bool| -> bool {
        let len2 = axis.sqr_magnitude();
        if !axis.is_finite() || len2 < 1e-12 {
            return true;
        }
        let axis = axis / len2.sqrt();
        let ra = ah.x * axis.dot(axes_a[0]).abs()
            + ah.y * axis.dot(axes_a[1]).abs()
            + ah.z * axis.dot(axes_a[2]).abs();
        let rb = bh.x * axis.dot(axes_b[0]).abs()
            + bh.y * axis.dot(axes_b[1]).abs()
            + bh.z * axis.dot(axes_b[2]).abs();
        let dist = diff.dot(axis);
        let overlap = ra + rb - dist.abs();
        if overlap <= 0.0 {
            return false;
        }
        let normal = if dist >= 0.0 { axis } else { -axis };
        let candidate = (overlap, normal, ra);
        let slot = if face { &mut best_face } else { &mut best_edge };
        if slot.map(|(best, _, _)| overlap < best).unwrap_or(true) {
            *slot = Some(candidate);
        }
        true
    };

    for axis in axes_a.iter().chain(axes_b.iter()) {
        if !test_axis(*axis, true) {
            return None;
        }
    }
    for a in &axes_a {
        for b in &axes_b {
            let axis = a.cross(*b);
            if axis.sqr_magnitude() > 1e-10 {
                if !test_axis(axis, false) {
                    return None;
                }
            }
        }
    }

    let face = best_face?;
    let (best_overlap, best_normal, best_ra) = match best_edge {
        Some(edge) if edge.0 < face.0 * 0.98 - 1e-5 => edge,
        _ => face,
    };
    let point = ac + best_normal * (best_ra - best_overlap * 0.5);
    Some(GeoContact {
        normal: best_normal,
        penetration: best_overlap,
        point,
    })
}

fn closest_point_on_triangle(p: Vec3, a: Vec3, b: Vec3, c: Vec3) -> Vec3 {
    let ab = b - a;
    let ac = c - a;
    let ap = p - a;
    let d1 = ab.dot(ap);
    let d2 = ac.dot(ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = p - b;
    let d3 = ab.dot(bp);
    let d4 = ac.dot(bp);
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let denom = d1 - d3;
        return if denom.abs() > 1e-12 {
            a + ab * (d1 / denom)
        } else {
            a
        };
    }
    let cp = p - c;
    let d5 = ab.dot(cp);
    let d6 = ac.dot(cp);
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let denom = d2 - d6;
        return if denom.abs() > 1e-12 {
            a + ac * (d2 / denom)
        } else {
            a
        };
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let denom = (d4 - d3) + (d5 - d6);
        return if denom.abs() > 1e-12 {
            b + (c - b) * ((d4 - d3) / denom)
        } else {
            b
        };
    }
    let denom = va + vb + vc;
    if denom.abs() < 1e-12 || !denom.is_finite() {
        // Degenerate triangle: fall back to the nearest edge.
        let candidates = [
            (
                closest_point_on_segment(a, b, p),
                (p - closest_point_on_segment(a, b, p)).sqr_magnitude(),
            ),
            (
                closest_point_on_segment(b, c, p),
                (p - closest_point_on_segment(b, c, p)).sqr_magnitude(),
            ),
            (
                closest_point_on_segment(c, a, p),
                (p - closest_point_on_segment(c, a, p)).sqr_magnitude(),
            ),
        ];
        return candidates
            .into_iter()
            .min_by(|x, y| x.1.partial_cmp(&y.1).unwrap_or(std::cmp::Ordering::Equal))
            .map(|(pt, _)| pt)
            .unwrap_or(a);
    }
    let inv = 1.0 / denom;
    let v = vb * inv;
    let w = vc * inv;
    a + ab * v + ac * w
}

fn triangle_normal(a: Vec3, b: Vec3, c: Vec3) -> Option<Vec3> {
    let n = (b - a).cross(c - a);
    let len2 = n.sqr_magnitude();
    if n.is_finite() && len2 > 1e-16 {
        Some(n / len2.sqrt())
    } else {
        None
    }
}

fn sphere_mesh_contact(center: Vec3, radius: f32, triangles: &[[Vec3; 3]]) -> Option<GeoContact> {
    let mut best: Option<GeoContact> = None;
    let r2 = radius * radius;
    for tri in triangles {
        let closest = closest_point_on_triangle(center, tri[0], tri[1], tri[2]);
        let delta = closest - center;
        let dist2 = delta.sqr_magnitude();
        let contact = if dist2 > 1e-12 {
            let dist = dist2.sqrt();
            if dist2 >= r2 {
                continue;
            }
            GeoContact {
                normal: delta / dist,
                penetration: radius - dist,
                point: closest,
            }
        } else {
            let n = triangle_normal(tri[0], tri[1], tri[2])?;
            GeoContact {
                normal: -n,
                penetration: radius,
                point: closest,
            }
        };
        if best
            .as_ref()
            .map(|b| contact.penetration > b.penetration)
            .unwrap_or(true)
        {
            best = Some(contact);
        }
    }
    best
}

fn capsule_mesh_contact(
    center: Vec3,
    axis: Vec3,
    half_len: f32,
    radius: f32,
    triangles: &[[Vec3; 3]],
) -> Option<GeoContact> {
    let p0 = center - axis * half_len;
    let p1 = center + axis * half_len;
    let r2 = radius * radius;
    let mut best: Option<GeoContact> = None;
    for tri in triangles {
        let mut pair = (p0, closest_point_on_triangle(p0, tri[0], tri[1], tri[2]));
        let c1 = closest_point_on_triangle(p1, tri[0], tri[1], tri[2]);
        if (p1 - c1).sqr_magnitude() < (pair.0 - pair.1).sqr_magnitude() {
            pair = (p1, c1);
        }
        for i in 0..3 {
            let (s, t) = closest_points_segments(p0, p1, tri[i], tri[(i + 1) % 3]);
            if (s - t).sqr_magnitude() < (pair.0 - pair.1).sqr_magnitude() {
                pair = (s, t);
            }
        }
        // A segment that crosses the triangle plane inside the triangle has a zero-distance
        // intersection even when both endpoints are far from the triangle edges.
        if let Some(n) = triangle_normal(tri[0], tri[1], tri[2]) {
            let d0 = (p0 - tri[0]).dot(n);
            let d1 = (p1 - tri[0]).dot(n);
            if d0 * d1 <= 0.0 {
                let denom = d0 - d1;
                if denom.abs() > 1e-9 {
                    let t = (d0 / denom).clamp(0.0, 1.0);
                    let cross = p0 + (p1 - p0) * t;
                    let closest = closest_point_on_triangle(cross, tri[0], tri[1], tri[2]);
                    if (cross - closest).sqr_magnitude() < 1e-10 {
                        pair = (cross, closest);
                    }
                }
            }
        }
        let (seg_pt, tri_pt) = pair;
        let delta = tri_pt - seg_pt;
        let dist2 = delta.sqr_magnitude();
        let contact = if dist2 > 1e-12 {
            let dist = dist2.sqrt();
            if dist2 >= r2 {
                continue;
            }
            GeoContact {
                normal: delta / dist,
                penetration: radius - dist,
                point: tri_pt,
            }
        } else {
            let n = triangle_normal(tri[0], tri[1], tri[2])?;
            let side = if n.dot(center - tri[0]) < 0.0 { -n } else { n };
            GeoContact {
                normal: -side,
                penetration: radius,
                point: tri_pt,
            }
        };
        if best
            .as_ref()
            .map(|b| contact.penetration > b.penetration)
            .unwrap_or(true)
        {
            best = Some(contact);
        }
    }
    best
}

/// Plane vs mesh. The plane is treated as a solid half-space on its negative side; a mesh
/// vertex below the plane produces a contact whose normal points from the plane to the mesh.
fn plane_mesh_contact(
    plane_point: Vec3,
    plane_normal: Vec3,
    triangles: &[[Vec3; 3]],
) -> Option<GeoContact> {
    let mut best: Option<GeoContact> = None;
    for tri in triangles {
        let mut below = 0usize;
        let mut sum = Vec3::ZERO;
        let mut min_d = f32::INFINITY;
        for v in tri {
            let d = (*v - plane_point).dot(plane_normal);
            if d < min_d {
                min_d = d;
            }
            if d < 0.0 {
                below += 1;
                sum += *v;
            }
        }
        if below == 0 || !min_d.is_finite() {
            continue;
        }
        let contact = GeoContact {
            normal: plane_normal,
            penetration: -min_d,
            point: sum / below as f32,
        };
        if best
            .as_ref()
            .map(|b| contact.penetration > b.penetration)
            .unwrap_or(true)
        {
            best = Some(contact);
        }
    }
    best
}

/// Box vs a single triangle using SAT: box faces, triangle normal and edge cross axes.
fn box_triangle_contact(
    box_center: Vec3,
    box_half: Vec3,
    box_rot: Quat,
    tri: &[Vec3; 3],
    triangle_normal: Vec3,
) -> Option<GeoContact> {
    let box_axes = [
        box_rot * Vec3::RIGHT,
        box_rot * Vec3::UP,
        box_rot * Vec3::FORWARD,
    ];
    let tri_edges = [tri[1] - tri[0], tri[2] - tri[1], tri[0] - tri[2]];
    let mut axes: Vec<Vec3> = Vec::with_capacity(13);
    axes.extend_from_slice(&box_axes);
    axes.push(triangle_normal);
    for ba in &box_axes {
        for te in &tri_edges {
            let c = ba.cross(*te);
            if c.sqr_magnitude() > 1e-10 {
                axes.push(c.normalized());
            }
        }
    }
    let mut best: Option<(f32, Vec3)> = None;
    for axis in axes {
        if !axis.is_finite() {
            continue;
        }
        let len2 = axis.sqr_magnitude();
        if len2 < 1e-12 {
            continue;
        }
        let axis = axis / len2.sqrt();
        let box_radius = box_half.x * axis.dot(box_axes[0]).abs()
            + box_half.y * axis.dot(box_axes[1]).abs()
            + box_half.z * axis.dot(box_axes[2]).abs();
        let center_proj = box_center.dot(axis);
        let p0 = tri[0].dot(axis);
        let p1 = tri[1].dot(axis);
        let p2 = tri[2].dot(axis);
        let tri_min = p0.min(p1).min(p2);
        let tri_max = p0.max(p1).max(p2);
        // Use center/radius overlap, not interval intersection: a zero-thickness triangle
        // inside the box projection must still report the translation needed to separate it.
        let tri_center = (tri_min + tri_max) * 0.5;
        let tri_radius = (tri_max - tri_min) * 0.5;
        let overlap = box_radius + tri_radius - (center_proj - tri_center).abs();
        if overlap <= 1e-7 || !overlap.is_finite() {
            return None;
        }
        if best.map(|(b, _)| overlap < b).unwrap_or(true) {
            let centroid = (tri[0] + tri[1] + tri[2]) / 3.0;
            let sign = if (centroid - box_center).dot(axis) < 0.0 {
                -1.0
            } else {
                1.0
            };
            best = Some((overlap, axis * sign));
        }
    }
    let (penetration, normal) = best?;
    let point = closest_point_on_triangle(box_center, tri[0], tri[1], tri[2]);
    Some(GeoContact {
        normal,
        penetration,
        point,
    })
}

fn box_mesh_contact(
    box_center: Vec3,
    box_half: Vec3,
    box_rot: Quat,
    triangles: &[[Vec3; 3]],
) -> Option<GeoContact> {
    let mut best: Option<GeoContact> = None;
    // Bounds rejection keeps large meshes cheap and deterministic.
    let inv = box_rot.inverse();
    for tri in triangles {
        let local = tri.map(|v| inv * (v - box_center));
        let tri_min = local[0].min(local[1]).min(local[2]);
        let tri_max = local[0].max(local[1]).max(local[2]);
        let outside = tri_min.x > box_half.x + 1e-4
            || tri_min.y > box_half.y + 1e-4
            || tri_min.z > box_half.z + 1e-4
            || tri_max.x < -box_half.x - 1e-4
            || tri_max.y < -box_half.y - 1e-4
            || tri_max.z < -box_half.z - 1e-4;
        if outside {
            continue;
        }
        let Some(n) = triangle_normal(tri[0], tri[1], tri[2]) else {
            continue;
        };
        if let Some(contact) = box_triangle_contact(box_center, box_half, box_rot, tri, n) {
            if best
                .as_ref()
                .map(|b| contact.penetration > b.penetration)
                .unwrap_or(true)
            {
                best = Some(contact);
            }
        }
    }
    best
}

fn invert_geo(contact: GeoContact) -> GeoContact {
    contact.inverted()
}

fn capsule_endpoint_spheres(center: Vec3, axis: Vec3, half_len: f32) -> (Vec3, Vec3) {
    (center - axis * half_len, center + axis * half_len)
}

fn capsule_sphere(
    center: Vec3,
    axis: Vec3,
    half_len: f32,
    radius: f32,
    sc: Vec3,
    sr: f32,
) -> Option<GeoContact> {
    let (a, b) = capsule_endpoint_spheres(center, axis, half_len);
    let closest = closest_point_on_segment(a, b, sc);
    sphere_sphere(closest, radius, sc, sr)
}

fn capsule_plane(
    center: Vec3,
    axis: Vec3,
    half_len: f32,
    radius: f32,
    plane_point: Vec3,
    plane_normal: Vec3,
) -> Option<GeoContact> {
    let (a, b) = capsule_endpoint_spheres(center, axis, half_len);
    let da = (a - plane_point).dot(plane_normal);
    let db = (b - plane_point).dot(plane_normal);
    let (d, p) = if da <= db { (da, a) } else { (db, b) };
    if d >= radius {
        return None;
    }
    Some(GeoContact {
        normal: -plane_normal,
        penetration: radius - d,
        point: p - plane_normal * d,
    })
}

/// Closest points between a segment `a-b` and an axis-aligned box centered at the origin.
/// Returns `(point_on_segment, point_on_box)`. The segment is split at every box-plane
/// crossing; on each piece the squared distance is quadratic, so its exact minimum is checked.
fn closest_points_segment_aabb(a: Vec3, b: Vec3, half: Vec3) -> (Vec3, Vec3) {
    let d = b - a;
    let av = [a.x, a.y, a.z];
    let dv = [d.x, d.y, d.z];
    let hv = [half.x, half.y, half.z];
    let mut cuts = vec![0.0_f32, 1.0_f32];
    for i in 0..3 {
        if dv[i].abs() > 1e-12 {
            for bound in [-hv[i], hv[i]] {
                let t = (bound - av[i]) / dv[i];
                if t > 0.0 && t < 1.0 {
                    cuts.push(t);
                }
            }
        }
    }
    cuts.sort_by(|x, y| x.total_cmp(y));
    cuts.dedup_by(|x, y| (*x - *y).abs() < 1e-6);

    // On each interval each axis is either inside the box (zero error) or outside with a fixed
    // clamp bound, so the squared distance is a quadratic in t. Collect every candidate minimum
    // first, then choose the exact minimum before applying a relative tie-break.
    let mut candidates = cuts.clone();
    for pair in cuts.windows(2) {
        let (t0, t1) = (pair[0], pair[1]);
        if t1 - t0 < 1e-9 {
            continue;
        }
        let tm = (t0 + t1) * 0.5;
        let pm = a + d * tm;
        let pv = [pm.x, pm.y, pm.z];
        let mut qa = 0.0_f32;
        let mut qb = 0.0_f32;
        let mut outside = false;
        for i in 0..3 {
            let bound = if pv[i] > hv[i] {
                Some(hv[i])
            } else if pv[i] < -hv[i] {
                Some(-hv[i])
            } else {
                None
            };
            if let Some(c) = bound {
                outside = true;
                let ai = av[i] - c;
                qa += dv[i] * dv[i];
                qb += 2.0 * ai * dv[i];
            }
        }
        if outside && qa > 1e-12 {
            candidates.push(((-qb / (2.0 * qa)).clamp(t0, t1)).clamp(0.0, 1.0));
        } else {
            candidates.push(tm);
        }
    }
    let eval = |t: f32| -> (f32, Vec3, Vec3) {
        let p = a + d * t;
        let q = p.clamp(-half, half);
        ((p - q).sqr_magnitude(), p, q)
    };
    let mut min_dist2 = f32::INFINITY;
    for &t in &candidates {
        let d2 = eval(t).0;
        if d2 < min_dist2 {
            min_dist2 = d2;
        }
    }
    if min_dist2 <= 1e-12 {
        // Segment crosses or touches the box: return an interior point; capsule_box selects the
        // separating axis rather than using this point's direction.
        let (_, p, q) = eval(candidates[candidates.len() / 2]);
        return (p, q);
    }
    // Among near-equal closest points (for example a shaft parallel to a box face) choose the
    // one nearest the box center; the tolerance is relative to the true minimum distance.
    let tolerance = (min_dist2 * 1e-3).max(1e-10);
    let mut chosen = (f32::INFINITY, Vec3::ZERO, Vec3::ZERO);
    for &t in &candidates {
        let (d2, p, q) = eval(t);
        if d2 <= min_dist2 + tolerance {
            let tie = p.sqr_magnitude();
            if tie < chosen.0 {
                chosen = (tie, p, q);
            }
        }
    }
    (chosen.1, chosen.2)
}

fn capsule_box(
    center: Vec3,
    axis: Vec3,
    half_len: f32,
    radius: f32,
    bc: Vec3,
    half: Vec3,
    brot: Quat,
) -> Option<GeoContact> {
    let inv = brot.inverse();
    let c_local = inv * (center - bc);
    let axis_local = (inv * axis).normalized();
    let a_local = c_local - axis_local * half_len;
    let b_local = c_local + axis_local * half_len;
    let (seg_local, box_local) = closest_points_segment_aabb(a_local, b_local, half);
    let delta_local = box_local - seg_local;
    let dist2 = delta_local.sqr_magnitude();

    // Axis is outside the box: the closest-point distance is exact for a capsule.
    if dist2 > 1e-12 {
        let dist = dist2.sqrt();
        if dist >= radius {
            return None;
        }
        let seg_world = bc + brot * seg_local;
        let box_world = bc + brot * box_local;
        let normal = ((box_world - seg_world) / dist).normalized();
        return Some(GeoContact {
            normal,
            penetration: radius - dist,
            point: box_world,
        });
    }

    // The segment touches or crosses the box: find the minimum separating axis of the box
    // against a capsule around the segment. Axes are the three box faces and the three edge
    // directions perpendicular to the capsule axis.
    let box_axes = [Vec3::RIGHT, Vec3::UP, Vec3::FORWARD];
    let c_axes = [c_local.x, c_local.y, c_local.z];
    let h_axes = [half.x, half.y, half.z];
    let d_axes = [axis_local.x, axis_local.y, axis_local.z];
    let mut best: Option<(f32, Vec3, bool, usize)> = None;
    for i in 0..3 {
        let extent = half_len * d_axes[i].abs();
        let overlap = h_axes[i] + radius + extent - c_axes[i].abs();
        if overlap > 0.0 {
            let sign = if c_axes[i] >= 0.0 { -1.0 } else { 1.0 };
            let normal = box_axes[i] * sign;
            if best.map(|(b, _, _, _)| overlap < b).unwrap_or(true) {
                best = Some((overlap, normal, true, i));
            }
        }
    }
    for i in 0..3 {
        let axis = axis_local.cross(box_axes[i]);
        let len2 = axis.sqr_magnitude();
        if len2 < 1e-10 {
            continue;
        }
        let axis = axis / len2.sqrt();
        let box_radius = half.x * axis.x.abs() + half.y * axis.y.abs() + half.z * axis.z.abs();
        let center_dist = c_local.dot(axis);
        let overlap = box_radius + radius - center_dist.abs();
        if overlap > 0.0 {
            let sign = if center_dist >= 0.0 { -1.0 } else { 1.0 };
            let normal = axis * sign;
            if best.map(|(b, _, _, _)| overlap < b).unwrap_or(true) {
                best = Some((overlap, normal, false, i));
            }
        }
    }
    let (penetration, normal_local, face_axis, axis_index) = best?;
    let mut point_local = c_local + normal_local * (radius - penetration * 0.5);
    if face_axis {
        let face = -normal_local[axis_index].signum() * h_axes[axis_index];
        let mut p = c_local;
        let dir_component = d_axes[axis_index];
        if dir_component.abs() > 1e-9 {
            let h = (face - c_axes[axis_index]) / dir_component;
            let clamped = h.clamp(-half_len, half_len);
            p = c_local + axis_local * clamped;
        }
        let mut arr = [p.x, p.y, p.z];
        arr[axis_index] = face;
        for j in 0..3 {
            if j != axis_index {
                arr[j] = arr[j].clamp(-h_axes[j], h_axes[j]);
            }
        }
        point_local = Vec3::new(arr[0], arr[1], arr[2]);
    }
    Some(GeoContact {
        normal: (brot * normal_local).normalized(),
        penetration,
        point: bc + brot * point_local,
    })
}

fn capsule_capsule(
    ac: Vec3,
    aaxis: Vec3,
    ah: f32,
    ar: f32,
    bc: Vec3,
    baxis: Vec3,
    bh: f32,
    br: f32,
) -> Option<GeoContact> {
    let (a1, a2) = capsule_endpoint_spheres(ac, aaxis, ah);
    let (b1, b2) = capsule_endpoint_spheres(bc, baxis, bh);
    let (pa, pb) = closest_points_segments(a1, a2, b1, b2);
    sphere_sphere(pa, ar, pb, br)
}

fn triangle_aabb(tri: &[Vec3; 3]) -> (Vec3, Vec3) {
    (
        tri[0].min(tri[1]).min(tri[2]),
        tri[0].max(tri[1]).max(tri[2]),
    )
}

fn project_triangle(tri: &[Vec3; 3], axis: Vec3) -> (f32, f32) {
    let p0 = tri[0].dot(axis);
    let p1 = tri[1].dot(axis);
    let p2 = tri[2].dot(axis);
    (p0.min(p1).min(p2), p0.max(p1).max(p2))
}

fn triangle_plane_section(tri: &[Vec3; 3], d: [f32; 3], eps: f32) -> Vec<Vec3> {
    let mut pts: Vec<Vec3> = Vec::new();
    for i in 0..3 {
        if d[i].abs() <= eps {
            pts.push(tri[i]);
        }
    }
    for i in 0..3 {
        let j = (i + 1) % 3;
        let (di, dj) = (d[i], d[j]);
        if (di > eps && dj < -eps) || (di < -eps && dj > eps) {
            let t = di / (di - dj);
            pts.push(tri[i] + (tri[j] - tri[i]) * t);
        }
    }
    let mut unique: Vec<Vec3> = Vec::new();
    for p in pts {
        if !unique.iter().any(|q| (*q - p).sqr_magnitude() < 1e-10) {
            unique.push(p);
        }
    }
    unique
}

/// Vertices of the projected overlap of two parallel triangles, on triangle A's plane.
fn parallel_triangle_overlap_points(a: &[Vec3; 3], b: &[Vec3; 3], normal: Vec3) -> Vec<Vec3> {
    let drop = if normal.x.abs() >= normal.y.abs() && normal.x.abs() >= normal.z.abs() {
        0
    } else if normal.y.abs() >= normal.z.abs() {
        1
    } else {
        2
    };
    let project = |p: Vec3| -> (f32, f32) {
        match drop {
            0 => (p.y, p.z),
            1 => (p.x, p.z),
            _ => (p.x, p.y),
        }
    };
    let a2 = [project(a[0]), project(a[1]), project(a[2])];
    let b_proj = b.map(|v| v - normal * (v - a[0]).dot(normal));
    let b2 = [project(b_proj[0]), project(b_proj[1]), project(b_proj[2])];
    let cross2 = |o: (f32, f32), p: (f32, f32), q: (f32, f32)| -> f32 {
        (p.0 - o.0) * (q.1 - o.1) - (p.1 - o.1) * (q.0 - o.0)
    };
    let edge_len = |p: (f32, f32), q: (f32, f32)| -> f32 {
        ((q.0 - p.0).powi(2) + (q.1 - p.1).powi(2)).sqrt()
    };
    let inside = |p: (f32, f32), t: [(f32, f32); 3]| -> bool {
        let lens = [
            edge_len(t[0], t[1]).max(1e-12),
            edge_len(t[1], t[2]).max(1e-12),
            edge_len(t[2], t[0]).max(1e-12),
        ];
        let eps = 1e-5 * lens[0].max(lens[1]).max(lens[2]);
        let d0 = cross2(t[0], t[1], p) / lens[0];
        let d1 = cross2(t[1], t[2], p) / lens[1];
        let d2 = cross2(t[2], t[0], p) / lens[2];
        (d0 >= -eps && d1 >= -eps && d2 >= -eps) || (d0 <= eps && d1 <= eps && d2 <= eps)
    };
    let mut points = Vec::with_capacity(6);
    let mut push = |p: Vec3| {
        if p.is_finite() {
            points.push(p);
        }
    };
    for i in 0..3 {
        if inside(a2[i], b2) {
            push(a[i]);
        }
    }
    for i in 0..3 {
        if inside(project(b_proj[i]), a2) {
            push(b_proj[i]);
        }
    }
    for i in 0..3 {
        let (p, p2) = (a2[i], a2[(i + 1) % 3]);
        let r = (p2.0 - p.0, p2.1 - p.1);
        for j in 0..3 {
            let (q, q2) = (b2[j], b2[(j + 1) % 3]);
            let s = (q2.0 - q.0, q2.1 - q.1);
            let denom = r.0 * s.1 - r.1 * s.0;
            let r_len = (r.0 * r.0 + r.1 * r.1).sqrt();
            let s_len = (s.0 * s.0 + s.1 * s.1).sqrt();
            if denom.abs() <= 1e-9 * r_len * s_len + 1e-12 {
                continue;
            }
            let qp = (q.0 - p.0, q.1 - p.1);
            let t = (qp.0 * s.1 - qp.1 * s.0) / denom;
            let u = (qp.0 * r.1 - qp.1 * r.0) / denom;
            if (-1e-5..=1.0 + 1e-5).contains(&t) && (-1e-5..=1.0 + 1e-5).contains(&u) {
                push(a[i] + (a[(i + 1) % 3] - a[i]) * t.clamp(0.0, 1.0));
            }
        }
    }
    points
}

struct TriangleContactData {
    normal: Vec3,
    penetration: f32,
    point: Vec3,
    candidates: Vec<Vec3>,
    parallel_crossing: bool,
}

fn triangle_triangle_contact_data(
    a: &[Vec3; 3],
    b: &[Vec3; 3],
    hint_a: Vec3,
    hint_b: Vec3,
    skin: f32,
    approach: Vec3,
) -> Option<TriangleContactData> {
    const TRI_EPS: f32 = 1e-4;
    let na = triangle_normal(a[0], a[1], a[2])?;
    let nb = triangle_normal(b[0], b[1], b[2])?;
    let ca = (a[0] + a[1] + a[2]) / 3.0;
    let cb = (b[0] + b[1] + b[2]) / 3.0;
    let dir = na.cross(nb);
    let parallel = dir.sqr_magnitude() <= 1e-10;
    // Parallel faces use the motion-based skin to catch face-on-face approaches; intersecting
    // triangles only need a tiny numerical tolerance.
    let plane_margin = if parallel {
        skin.max(2.0 * TRI_EPS)
    } else {
        TRI_EPS
    };
    let da = [
        (a[0] - b[0]).dot(nb),
        (a[1] - b[0]).dot(nb),
        (a[2] - b[0]).dot(nb),
    ];
    let db = [
        (b[0] - a[0]).dot(na),
        (b[1] - a[0]).dot(na),
        (b[2] - a[0]).dot(na),
    ];
    if da.iter().all(|d| *d > plane_margin) || da.iter().all(|d| *d < -plane_margin) {
        return None;
    }
    if db.iter().all(|d| *d > plane_margin) || db.iter().all(|d| *d < -plane_margin) {
        return None;
    }

    let plane_gap = (b[0] - a[0]).dot(na);
    let mut best_axis = na;
    let mut best_overlap = f32::INFINITY;
    let point;
    let mut candidates: Vec<Vec3> = Vec::new();
    let mut parallel_contact = false;

    if parallel {
        if plane_gap.abs() > plane_margin {
            return None;
        }
        // Coplanar-ish triangles: check overlap along in-plane edge normals, but keep the
        // shared face normal for the contact normal so the solver pushes faces apart.
        for tri in [a, b] {
            for i in 0..3 {
                let edge = tri[(i + 1) % 3] - tri[i];
                let axis = na.cross(edge);
                let len2 = axis.sqr_magnitude();
                if len2 < 1e-12 {
                    continue;
                }
                let axis = axis / len2.sqrt();
                let (amin, amax) = project_triangle(a, axis);
                let (bmin, bmax) = project_triangle(b, axis);
                let overlap = amax.min(bmax) - amin.max(bmin);
                if overlap < -TRI_EPS {
                    return None;
                }
            }
        }
        // In-plane projection SAT above proves the triangles overlap; the planes are within the
        // skin, so the overlap boundary gives a small support manifold while the center stays
        // the representative point for single-contact queries.
        let overlap_points = parallel_triangle_overlap_points(a, b, na);
        point = if overlap_points.is_empty() {
            let b_proj = b.map(|v| v - na * (v - a[0]).dot(na));
            let center = (a[0] + a[1] + a[2] + b_proj[0] + b_proj[1] + b_proj[2]) / 6.0;
            center + na * plane_gap * 0.5
        } else {
            let center = overlap_points.iter().fold(Vec3::ZERO, |sum, p| sum + *p)
                / overlap_points.len() as f32;
            center + na * plane_gap * 0.5
        };
        candidates = overlap_points
            .into_iter()
            .map(|p| p + na * plane_gap * 0.5)
            .collect();
        if candidates.is_empty() {
            candidates.push(point);
        }
        best_axis = na;
        parallel_contact = true;
        best_overlap = 0.0;
    } else {
        // Non-parallel triangles: intersect triangle A and B with the other's plane.
        let section_a = triangle_plane_section(a, da, TRI_EPS);
        let section_b = triangle_plane_section(b, db, TRI_EPS);
        if section_a.is_empty() || section_b.is_empty() {
            return None;
        }
        let dir_unit = dir / dir.sqr_magnitude().sqrt();
        let interval = |pts: &[Vec3]| -> (f32, f32) {
            let mut lo = f32::INFINITY;
            let mut hi = f32::NEG_INFINITY;
            for p in pts {
                let s = p.dot(dir_unit);
                lo = lo.min(s);
                hi = hi.max(s);
            }
            (lo, hi)
        };
        let (alo, ahi) = interval(&section_a);
        let (blo, bhi) = interval(&section_b);
        let lo = alo.max(blo);
        let hi = ahi.min(bhi);
        let overlap = hi - lo;
        if overlap < -TRI_EPS {
            return None;
        }
        let mid = (lo + hi) * 0.5;
        let at = |pts: &[Vec3], s: f32| -> Vec3 {
            if pts.len() == 1 {
                return pts[0];
            }
            let mut lo = 0usize;
            let mut hi = 0usize;
            for i in 1..pts.len() {
                if pts[i].dot(dir_unit) < pts[lo].dot(dir_unit) {
                    lo = i;
                }
                if pts[i].dot(dir_unit) > pts[hi].dot(dir_unit) {
                    hi = i;
                }
            }
            let slo = pts[lo].dot(dir_unit);
            let shi = pts[hi].dot(dir_unit);
            if (shi - slo).abs() < 1e-9 {
                return pts[lo];
            }
            pts[lo] + (pts[hi] - pts[lo]) * ((s - slo) / (shi - slo))
        };
        let pa = at(&section_a, mid.clamp(alo, ahi));
        let pb = at(&section_b, mid.clamp(blo, bhi));
        point = (pa + pb) * 0.5;
        if hi - lo > 1e-5 {
            let pa_lo = at(&section_a, lo.clamp(alo, ahi));
            let pb_lo = at(&section_b, lo.clamp(blo, bhi));
            let pa_hi = at(&section_a, hi.clamp(alo, ahi));
            let pb_hi = at(&section_b, hi.clamp(blo, bhi));
            candidates.push((pa_lo + pb_lo) * 0.5);
            candidates.push((pa_hi + pb_hi) * 0.5);
        } else {
            candidates.push(point);
        }

        // SAT axes: both face normals plus the nine edge-cross axes.
        let edges_a = [a[1] - a[0], a[2] - a[1], a[0] - a[2]];
        let edges_b = [b[1] - b[0], b[2] - b[1], b[0] - b[2]];
        let mut axes: Vec<Vec3> = vec![na, nb];
        for ea in &edges_a {
            for eb in &edges_b {
                let cross = ea.cross(*eb);
                if cross.sqr_magnitude() > 1e-10 {
                    axes.push(cross.normalized());
                }
            }
        }
        let mut valid = true;
        for axis in axes {
            let (amin, amax) = project_triangle(a, axis);
            let (bmin, bmax) = project_triangle(b, axis);
            let overlap = amax.min(bmax) - amin.max(bmin);
            if overlap < -TRI_EPS {
                valid = false;
                break;
            }
            if overlap < best_overlap - 1e-7 {
                best_overlap = overlap;
                best_axis = axis;
            }
        }
        if !valid {
            return None;
        }
    }

    let mut normal = best_axis.normalized();
    let mut oriented = false;
    let mut parallel_crossing = false;
    if parallel_contact {
        // Parallel faces keep the spatial side they occupy. If this step's relative motion
        // carried B across A's plane, use the side B came from so the solver resolves the
        // crossing instead of letting a thin mesh tunnel through.
        let along = if approach.is_finite() {
            approach.dot(na)
        } else {
            0.0
        };
        let previous_gap = plane_gap - along;
        const CROSS_EPS: f32 = 1e-6;
        let crossed = (previous_gap > CROSS_EPS && plane_gap < -CROSS_EPS)
            || (previous_gap < -CROSS_EPS && plane_gap > CROSS_EPS);
        let side = if crossed { previous_gap } else { plane_gap };
        normal = if side >= 0.0 { na } else { -na };
        parallel_crossing = crossed;
        oriented = true;
    }
    if !oriented {
        let orient = |v: Vec3| {
            if v.dot(normal).abs() > 1e-5 {
                Some(v)
            } else {
                None
            }
        };
        if let Some(v) = orient(cb - ca).or_else(|| orient(hint_b - hint_a)) {
            if v.dot(normal) < 0.0 {
                normal = -normal;
            }
        }
    }
    // Intersecting zero-thickness triangles overlap by zero along one face plane; keep a small
    // positive contact depth so events and the solver treat it as an active contact. Parallel
    // contacts within the motion skin are speculative while separated; once a face crosses
    // behind its support plane, correct by the crossed depth.
    let penetration = if parallel_contact {
        let signed_gap = plane_gap * normal.dot(na);
        (-signed_gap).max(0.0) + 1e-4
    } else if best_overlap < 0.0 && best_overlap.is_finite() {
        -best_overlap + 1e-4
    } else {
        1e-4
    };
    Some(TriangleContactData {
        normal,
        penetration,
        point,
        candidates,
        parallel_crossing,
    })
}

fn triangle_triangle_manifold_with_crossing(
    a: &[Vec3; 3],
    b: &[Vec3; 3],
    hint_a: Vec3,
    hint_b: Vec3,
    skin: f32,
    approach: Vec3,
) -> Option<(Vec<GeoContact>, bool)> {
    let data = triangle_triangle_contact_data(a, b, hint_a, hint_b, skin, approach)?;
    let TriangleContactData {
        normal,
        penetration,
        point,
        mut candidates,
        parallel_crossing,
    } = data;
    if candidates.is_empty() {
        candidates.push(point);
    }
    let contacts = candidates
        .into_iter()
        .map(|point| GeoContact {
            normal,
            penetration,
            point,
        })
        .collect();
    Some((contacts, parallel_crossing))
}

#[cfg(test)]
fn triangle_triangle_contact(
    a: &[Vec3; 3],
    b: &[Vec3; 3],
    hint_a: Vec3,
    hint_b: Vec3,
    skin: f32,
    approach: Vec3,
) -> Option<GeoContact> {
    triangle_triangle_contact_data(a, b, hint_a, hint_b, skin, approach).map(|data| GeoContact {
        normal: data.normal,
        penetration: data.penetration,
        point: data.point,
    })
}

fn mesh_mesh_contact_with_crossing(
    triangles_a: &[[Vec3; 3]],
    triangles_b: &[[Vec3; 3]],
    hint_a: Vec3,
    hint_b: Vec3,
    skin: f32,
    approach: Vec3,
) -> Option<(GeoContact, bool)> {
    let mut manifold =
        mesh_mesh_manifold_with_crossing(triangles_a, triangles_b, hint_a, hint_b, skin, approach)?;
    let first = manifold.remove(0);
    Some((first.contact, first.parallel_crossing))
}

#[cfg(test)]
fn mesh_mesh_contact(
    triangles_a: &[[Vec3; 3]],
    triangles_b: &[[Vec3; 3]],
    hint_a: Vec3,
    hint_b: Vec3,
    skin: f32,
    approach: Vec3,
) -> Option<GeoContact> {
    mesh_mesh_contact_with_crossing(triangles_a, triangles_b, hint_a, hint_b, skin, approach)
        .map(|(contact, _)| contact)
}

const MESH_MANIFOLD_MAX: usize = 4;
const MESH_MANIFOLD_MIN_SEP: f32 = 1e-4;

pub(crate) struct ManifoldPoint {
    pub(crate) contact: GeoContact,
    pub(crate) parallel_crossing: bool,
}

/// Keeps the deepest contact and then greedily adds the point farthest from the chosen set.
/// This bounds mesh-mesh manifolds to four spread points without relying on triangle order.
fn select_mesh_manifold(mut candidates: Vec<ManifoldPoint>) -> Vec<ManifoldPoint> {
    if candidates.is_empty() {
        return candidates;
    }
    candidates.sort_by(|a, b| b.contact.penetration.total_cmp(&a.contact.penetration));
    let mut remaining = candidates;
    let mut selected: Vec<ManifoldPoint> = Vec::with_capacity(MESH_MANIFOLD_MAX);
    selected.push(remaining.remove(0));
    let min_sep2 = MESH_MANIFOLD_MIN_SEP * MESH_MANIFOLD_MIN_SEP;
    while selected.len() < MESH_MANIFOLD_MAX && !remaining.is_empty() {
        let mut best: Option<(usize, f32)> = None;
        for (i, candidate) in remaining.iter().enumerate() {
            let nearest = selected
                .iter()
                .map(|s| (s.contact.point - candidate.contact.point).sqr_magnitude())
                .fold(f32::INFINITY, f32::min);
            if nearest <= min_sep2 {
                continue;
            }
            if best.map(|(_, d)| nearest > d).unwrap_or(true) {
                best = Some((i, nearest));
            }
        }
        match best {
            Some((index, _)) => selected.push(remaining.remove(index)),
            None => break,
        }
    }
    selected
}

fn mesh_mesh_manifold_with_crossing(
    triangles_a: &[[Vec3; 3]],
    triangles_b: &[[Vec3; 3]],
    hint_a: Vec3,
    hint_b: Vec3,
    skin: f32,
    approach: Vec3,
) -> Option<Vec<ManifoldPoint>> {
    let margin = skin.max(1e-4);
    let mut candidates: Vec<ManifoldPoint> = Vec::new();
    for ta in triangles_a {
        let (amin, amax) = triangle_aabb(ta);
        for tb in triangles_b {
            let (bmin, bmax) = triangle_aabb(tb);
            if amin.x > bmax.x + margin
                || amax.x < bmin.x - margin
                || amin.y > bmax.y + margin
                || amax.y < bmin.y - margin
                || amin.z > bmax.z + margin
                || amax.z < bmin.z - margin
            {
                continue;
            }
            if let Some((contacts, crossed)) =
                triangle_triangle_manifold_with_crossing(ta, tb, hint_a, hint_b, skin, approach)
            {
                candidates.extend(contacts.into_iter().map(|contact| ManifoldPoint {
                    contact,
                    parallel_crossing: crossed,
                }));
            }
        }
    }
    if candidates.is_empty() {
        return None;
    }
    Some(select_mesh_manifold(candidates))
}

/// World-space support points of a collider used to sample terrain under its rotated footprint.
pub(crate) fn terrain_footprint_points(geom: &ColliderGeom) -> Vec<Vec3> {
    match geom {
        ColliderGeom::Sphere { center, radius } => vec![*center - Vec3::UP * *radius],
        ColliderGeom::Box {
            center,
            half,
            rotation,
        } => {
            let mut points = Vec::with_capacity(8);
            for sx in [-1.0_f32, 1.0] {
                for sy in [-1.0_f32, 1.0] {
                    for sz in [-1.0_f32, 1.0] {
                        points.push(
                            *center + *rotation * Vec3::new(half.x * sx, half.y * sy, half.z * sz),
                        );
                    }
                }
            }
            points
        }
        ColliderGeom::Capsule {
            center,
            axis,
            radius,
            half_len,
        } => {
            let (a, b) = capsule_endpoint_spheres(*center, *axis, *half_len);
            vec![a - Vec3::UP * *radius, b - Vec3::UP * *radius]
        }
        ColliderGeom::Mesh { triangles, .. } => {
            let mut points: Vec<Vec3> = Vec::new();
            for tri in triangles {
                for v in tri {
                    if !points.iter().any(|p| (*p - *v).sqr_magnitude() < 1e-8) {
                        points.push(*v);
                    }
                }
            }
            points
        }
        ColliderGeom::Plane { .. } => Vec::new(),
    }
}

/// Contact between two collider geometries. The normal points from `a` to `b`. `skin` widens
/// parallel mesh-mesh proximity tests for one step of relative motion, and `approach` is that
/// step's relative displacement (B minus A). The boolean result is true when parallel mesh
/// faces crossed each other's plane during the step.
pub(crate) fn contact_geoms_with_skin(
    a: &ColliderGeom,
    b: &ColliderGeom,
    skin: f32,
    approach: Vec3,
) -> Option<(GeoContact, bool)> {
    use ColliderGeom::*;
    let mut parallel_crossing = false;
    let contact = match (a, b) {
        (
            Sphere {
                center: ca,
                radius: ra,
            },
            Sphere {
                center: cb,
                radius: rb,
            },
        ) => sphere_sphere(*ca, *ra, *cb, *rb),
        (
            Sphere {
                center: c,
                radius: r,
            },
            Plane {
                point: pp,
                normal: pn,
            },
        ) => sphere_plane(*c, *r, *pp, *pn),
        (
            Plane {
                point: pp,
                normal: pn,
            },
            Sphere {
                center: c,
                radius: r,
            },
        ) => sphere_plane(*c, *r, *pp, *pn).map(|x| x.inverted()),
        (
            Sphere {
                center: sc,
                radius: sr,
            },
            Box {
                center: bc,
                half,
                rotation,
            },
        ) => box_sphere(*bc, *half, *rotation, *sc, *sr).map(|x| x.inverted()),
        (
            Box {
                center: bc,
                half,
                rotation,
            },
            Sphere {
                center: sc,
                radius: sr,
            },
        ) => box_sphere(*bc, *half, *rotation, *sc, *sr),
        (
            Box {
                center: bc,
                half,
                rotation,
            },
            Plane {
                point: pp,
                normal: pn,
            },
        ) => box_plane(*bc, *half, *rotation, *pp, *pn),
        (
            Plane {
                point: pp,
                normal: pn,
            },
            Box {
                center: bc,
                half,
                rotation,
            },
        ) => box_plane(*bc, *half, *rotation, *pp, *pn).map(|x| x.inverted()),
        (
            Box {
                center: ac,
                half: ah,
                rotation: ar,
            },
            Box {
                center: bc,
                half: bh,
                rotation: br,
            },
        ) => box_box(*ac, *ah, *ar, *bc, *bh, *br),
        (
            Capsule {
                center: c,
                axis,
                radius: r,
                half_len,
            },
            Sphere {
                center: sc,
                radius: sr,
            },
        ) => capsule_sphere(*c, *axis, *half_len, *r, *sc, *sr),
        (
            Sphere {
                center: sc,
                radius: sr,
            },
            Capsule {
                center: c,
                axis,
                radius: r,
                half_len,
            },
        ) => capsule_sphere(*c, *axis, *half_len, *r, *sc, *sr).map(|x| x.inverted()),
        (
            Capsule {
                center: c,
                axis,
                radius: r,
                half_len,
            },
            Plane {
                point: pp,
                normal: pn,
            },
        ) => capsule_plane(*c, *axis, *half_len, *r, *pp, *pn),
        (
            Plane {
                point: pp,
                normal: pn,
            },
            Capsule {
                center: c,
                axis,
                radius: r,
                half_len,
            },
        ) => capsule_plane(*c, *axis, *half_len, *r, *pp, *pn).map(|x| x.inverted()),
        (
            Capsule {
                center: c,
                axis,
                radius: r,
                half_len,
            },
            Box {
                center: bc,
                half,
                rotation,
            },
        ) => capsule_box(*c, *axis, *half_len, *r, *bc, *half, *rotation),
        (
            Box {
                center: bc,
                half,
                rotation,
            },
            Capsule {
                center: c,
                axis,
                radius: r,
                half_len,
            },
        ) => capsule_box(*c, *axis, *half_len, *r, *bc, *half, *rotation).map(|x| x.inverted()),
        (
            Capsule {
                center: ac,
                axis: aaxis,
                radius: ar,
                half_len: ah,
            },
            Capsule {
                center: bc,
                axis: baxis,
                radius: br,
                half_len: bh,
            },
        ) => capsule_capsule(*ac, *aaxis, *ah, *ar, *bc, *baxis, *bh, *br),
        (
            Sphere {
                center: c,
                radius: r,
            },
            Mesh { triangles, .. },
        ) => sphere_mesh_contact(*c, *r, triangles),
        (
            Mesh { triangles, .. },
            Sphere {
                center: c,
                radius: r,
            },
        ) => sphere_mesh_contact(*c, *r, triangles).map(invert_geo),
        (
            Capsule {
                center: c,
                axis,
                radius: r,
                half_len,
            },
            Mesh { triangles, .. },
        ) => capsule_mesh_contact(*c, *axis, *half_len, *r, triangles),
        (
            Mesh { triangles, .. },
            Capsule {
                center: c,
                axis,
                radius: r,
                half_len,
            },
        ) => capsule_mesh_contact(*c, *axis, *half_len, *r, triangles).map(invert_geo),
        (
            Plane {
                point: pp,
                normal: pn,
            },
            Mesh { triangles, .. },
        ) => plane_mesh_contact(*pp, *pn, triangles),
        (
            Mesh { triangles, .. },
            Plane {
                point: pp,
                normal: pn,
            },
        ) => plane_mesh_contact(*pp, *pn, triangles).map(invert_geo),
        (
            Box {
                center: bc,
                half,
                rotation,
            },
            Mesh { triangles, .. },
        ) => box_mesh_contact(*bc, *half, *rotation, triangles),
        (
            Mesh { triangles, .. },
            Box {
                center: bc,
                half,
                rotation,
            },
        ) => box_mesh_contact(*bc, *half, *rotation, triangles).map(invert_geo),
        (
            Mesh {
                triangles: ta,
                bounds_center: ac,
                ..
            },
            Mesh {
                triangles: tb,
                bounds_center: bc,
                ..
            },
        ) => match mesh_mesh_contact_with_crossing(ta, tb, *ac, *bc, skin, approach) {
            Some((contact, crossed)) => {
                parallel_crossing = crossed;
                Some(contact)
            }
            None => None,
        },
        (Plane { .. }, Plane { .. }) => None,
    };
    contact.map(|contact| (contact, parallel_crossing))
}

/// One or more contact points for a collider pair. Mesh-mesh pairs can return a small spread
/// manifold; all other shape pairs return a single contact.
pub(crate) struct ContactManifold {
    pub contacts: Vec<ManifoldPoint>,
}

/// Like [`contact_geoms_with_skin`], but collects a multi-point manifold for mesh-mesh pairs.
pub(crate) fn contact_geoms_manifold_with_skin(
    a: &ColliderGeom,
    b: &ColliderGeom,
    skin: f32,
    approach: Vec3,
) -> Option<ContactManifold> {
    if let (
        ColliderGeom::Mesh {
            triangles: ta,
            bounds_center: ac,
            ..
        },
        ColliderGeom::Mesh {
            triangles: tb,
            bounds_center: bc,
            ..
        },
    ) = (a, b)
    {
        let contacts = mesh_mesh_manifold_with_crossing(ta, tb, *ac, *bc, skin, approach)?;
        return Some(ContactManifold { contacts });
    }
    contact_geoms_with_skin(a, b, skin, approach).map(|(contact, parallel_crossing)| {
        ContactManifold {
            contacts: vec![ManifoldPoint {
                contact,
                parallel_crossing,
            }],
        }
    })
}

/// Distance from a point to a geometry; returns (distance, outward direction from geometry to
/// point).
pub(crate) fn point_distance_and_normal(geom: &ColliderGeom, p: Vec3) -> (f32, Vec3) {
    match geom {
        ColliderGeom::Sphere { center, radius } => {
            let d = p - *center;
            let dist = d.magnitude();
            let n = if dist > 1e-8 { d / dist } else { Vec3::UP };
            ((dist - radius).max(0.0), n)
        }
        ColliderGeom::Box {
            center,
            half,
            rotation,
        } => {
            let local = rotation.inverse() * (p - *center);
            let clamped = local.clamp(-*half, *half);
            let delta = local - clamped;
            if delta.sqr_magnitude() > 1e-12 {
                let dist = delta.magnitude();
                (dist, *rotation * (delta / dist))
            } else {
                let dx = half.x - local.x.abs();
                let dy = half.y - local.y.abs();
                let dz = half.z - local.z.abs();
                let (axis, sign) = if dx <= dy && dx <= dz {
                    (Vec3::RIGHT, if local.x >= 0.0 { 1.0 } else { -1.0 })
                } else if dy <= dz {
                    (Vec3::UP, if local.y >= 0.0 { 1.0 } else { -1.0 })
                } else {
                    (Vec3::FORWARD, if local.z >= 0.0 { 1.0 } else { -1.0 })
                };
                (0.0, *rotation * (axis * sign))
            }
        }
        ColliderGeom::Capsule {
            center,
            axis,
            radius,
            half_len,
        } => {
            let a = *center - *axis * *half_len;
            let b = *center + *axis * *half_len;
            let closest = closest_point_on_segment(a, b, p);
            let d = p - closest;
            let dist = d.magnitude();
            let n = if dist > 1e-8 { d / dist } else { Vec3::UP };
            ((dist - radius).max(0.0), n)
        }
        ColliderGeom::Plane { point, normal } => {
            let d = (p - *point).dot(*normal);
            (d.max(0.0), *normal)
        }
        ColliderGeom::Mesh { triangles, .. } => {
            let mut best_dist = f32::INFINITY;
            let mut best_point = p;
            for tri in triangles {
                let c = closest_point_on_triangle(p, tri[0], tri[1], tri[2]);
                let d = (p - c).sqr_magnitude();
                if d < best_dist {
                    best_dist = d;
                    best_point = c;
                }
            }
            if !best_dist.is_finite() {
                return (0.0, Vec3::UP);
            }
            let dist = best_dist.sqrt();
            let n = if dist > 1e-8 {
                (p - best_point) / dist
            } else {
                Vec3::UP
            };
            (dist, n)
        }
    }
}

/// Signed penetration test used by the character controller: returns (outward normal, push depth).
pub(crate) fn sphere_penetration(
    center: Vec3,
    radius: f32,
    geom: &ColliderGeom,
) -> Option<(Vec3, f32)> {
    match geom {
        ColliderGeom::Sphere {
            center: c,
            radius: r,
        } => {
            let delta = center - *c;
            let dist = delta.magnitude();
            let pen = radius + r - dist;
            if pen <= 0.0 {
                None
            } else {
                Some((if dist > 1e-8 { delta / dist } else { Vec3::UP }, pen))
            }
        }
        ColliderGeom::Box {
            center: c,
            half,
            rotation,
        } => {
            let local = rotation.inverse() * (center - *c);
            let clamped = local.clamp(-*half, *half);
            let delta = local - clamped;
            let dist2 = delta.sqr_magnitude();
            if dist2 > 1e-12 {
                let dist = dist2.sqrt();
                let pen = radius - dist;
                if pen <= 0.0 {
                    None
                } else {
                    Some((*rotation * (delta / dist), pen))
                }
            } else {
                let dx = half.x - local.x.abs();
                let dy = half.y - local.y.abs();
                let dz = half.z - local.z.abs();
                let (axis, d, sign) = if dx <= dy && dx <= dz {
                    (Vec3::RIGHT, dx, if local.x >= 0.0 { 1.0 } else { -1.0 })
                } else if dy <= dz {
                    (Vec3::UP, dy, if local.y >= 0.0 { 1.0 } else { -1.0 })
                } else {
                    (Vec3::FORWARD, dz, if local.z >= 0.0 { 1.0 } else { -1.0 })
                };
                Some((*rotation * (axis * sign), radius + d))
            }
        }
        ColliderGeom::Capsule {
            center: c,
            axis,
            radius: r,
            half_len,
        } => {
            let a = *c - *axis * *half_len;
            let b = *c + *axis * *half_len;
            let closest = closest_point_on_segment(a, b, center);
            let delta = center - closest;
            let dist = delta.magnitude();
            let pen = radius + r - dist;
            if pen <= 0.0 {
                None
            } else {
                Some((if dist > 1e-8 { delta / dist } else { Vec3::UP }, pen))
            }
        }
        ColliderGeom::Plane { point, normal } => {
            let d = (center - *point).dot(*normal);
            let pen = radius - d;
            if pen <= 0.0 {
                None
            } else {
                Some((*normal, pen))
            }
        }
        ColliderGeom::Mesh { triangles, .. } => {
            sphere_mesh_contact(center, radius, triangles).map(|c| (-c.normal, c.penetration))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn box_axes(q: Quat) -> [Vec3; 3] {
        [q * Vec3::RIGHT, q * Vec3::UP, q * Vec3::FORWARD]
    }

    fn overlap_on_axis(a: &[Vec3; 3], b: &[Vec3; 3], diff: Vec3, axis: Vec3) -> f32 {
        let axis = axis.normalized();
        let ra: f32 = a.iter().map(|v| axis.dot(*v).abs()).sum();
        let rb: f32 = b.iter().map(|v| axis.dot(*v).abs()).sum();
        ra + rb - diff.dot(axis).abs()
    }

    #[test]
    fn box_box_edge_cross_axis_wins_for_overlapping_rotated_boxes() {
        let a_rot = Quat::from_axis_angle(Vec3::UP, 27.732281)
            * Quat::from_axis_angle(Vec3::RIGHT, 54.534975);
        let b_rot = Quat::from_axis_angle(Vec3::FORWARD, 54.612156)
            * Quat::from_axis_angle(Vec3::RIGHT, 52.308362);
        let half = Vec3::ONE;
        let diff = Vec3::new(-1.708086, -0.346652, -0.532341);
        let a_axes = box_axes(a_rot);
        let b_axes = box_axes(b_rot);
        let face_best = a_axes
            .iter()
            .chain(b_axes.iter())
            .map(|axis| overlap_on_axis(&a_axes, &b_axes, diff, *axis))
            .fold(f32::INFINITY, f32::min);
        let mut edge_best = f32::INFINITY;
        let mut edge_axis = Vec3::UP;
        for a in &a_axes {
            for b in &b_axes {
                let cross = a.cross(*b);
                if cross.sqr_magnitude() < 1e-10 {
                    continue;
                }
                let overlap = overlap_on_axis(&a_axes, &b_axes, diff, cross);
                if overlap < edge_best {
                    edge_best = overlap;
                    edge_axis = cross.normalized();
                }
            }
        }
        assert!(face_best > 1.29, "face-only SAT overlap: {face_best}");
        assert!(
            edge_best < face_best * 0.98 - 1e-5,
            "edge {edge_best} must beat face {face_best}"
        );
        let contact = box_box(Vec3::ZERO, half, a_rot, diff, half, b_rot)
            .expect("edge-edge overlap must produce a contact");
        let expected = if diff.dot(edge_axis) >= 0.0 {
            edge_axis
        } else {
            -edge_axis
        };
        assert!(
            contact.normal.dot(expected) > 0.999,
            "normal {:?} should align with edge-cross axis {expected:?}",
            contact.normal
        );
        assert!(
            (contact.penetration - edge_best).abs() < 1e-4,
            "penetration {} expected {edge_best}",
            contact.penetration
        );
    }

    #[test]
    fn capsule_box_uses_shaft_closest_point() {
        let half = Vec3::splat(0.5);
        // Horizontal capsule whose endpoints are far outside the box but whose shaft passes
        // through the top-face contact region.
        let contact = capsule_box(
            Vec3::new(0.0, 0.9, 0.0),
            Vec3::RIGHT,
            1.5,
            0.5,
            Vec3::ZERO,
            half,
            Quat::IDENTITY,
        )
        .expect("capsule shaft must collide with the box top");
        assert!(
            contact.normal.dot(Vec3::DOWN) > 0.999,
            "normal should point from capsule to box: {:?}",
            contact.normal
        );
        assert!(
            (contact.penetration - 0.1).abs() < 1e-4,
            "penetration {} should be 0.1",
            contact.penetration
        );
        assert!(
            (contact.point.y - 0.5).abs() < 1e-4 && contact.point.x.abs() < 1e-3,
            "contact point should sit on the box top under the shaft: {:?}",
            contact.point
        );
        assert!(
            capsule_box(
                Vec3::new(0.0, 1.01, 0.0),
                Vec3::RIGHT,
                1.5,
                0.5,
                Vec3::ZERO,
                half,
                Quat::IDENTITY,
            )
            .is_none(),
            "shaft separation must reject contact"
        );
    }

    #[test]
    fn mesh_mesh_uses_triangle_intersections() {
        let a = [
            Vec3::new(-2.0, 0.0, -2.0),
            Vec3::new(2.0, 0.0, -2.0),
            Vec3::new(0.0, 0.0, 2.0),
        ];
        let crossing = [
            Vec3::new(-1.0, -0.2, 0.0),
            Vec3::new(1.0, -0.2, 0.0),
            Vec3::new(0.0, 2.0, 0.0),
        ];
        let contact = triangle_triangle_contact(
            &a,
            &crossing,
            Vec3::ZERO,
            Vec3::new(0.0, 0.6, 0.0),
            0.0,
            Vec3::ZERO,
        )
        .expect("crossing triangles must contact");
        assert!(
            contact.point.y.abs() < 1e-3 && contact.point.z.abs() < 1e-3,
            "contact point must lie on both triangle planes: {:?}",
            contact.point
        );
        assert!(
            contact.normal.y.abs() > 0.9,
            "contact normal should be perpendicular to the floor triangle: {:?}",
            contact.normal
        );

        // The bounds of these two triangles overlap, but the triangles themselves are disjoint.
        let upper_left = [
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(2.0, 0.0, 0.0),
            Vec3::new(0.0, 2.0, 0.0),
        ];
        let lower_right = [
            Vec3::new(1.5, 1.5, 1.0),
            Vec3::new(1.5, 1.5, -1.0),
            Vec3::new(3.0, 1.5, 0.0),
        ];
        assert!(
            mesh_mesh_contact(
                &[upper_left],
                &[lower_right],
                Vec3::new(0.7, 0.7, 0.0),
                Vec3::new(2.0, 1.5, 0.0),
                0.0,
                Vec3::ZERO,
            )
            .is_none(),
            "bounds overlap must not create a mesh contact when triangles miss"
        );

        // Coplanar overlapping triangles must push apart along the shared face normal, not
        // sideways along an in-plane edge normal.
        let coplanar = [
            Vec3::new(-1.0, 0.0, -1.0),
            Vec3::new(2.0, 0.0, -1.0),
            Vec3::new(0.5, 0.0, 1.5),
        ];
        let contact =
            triangle_triangle_contact(&a, &coplanar, Vec3::ZERO, Vec3::ZERO, 0.0, Vec3::ZERO)
                .expect("coplanar overlapping triangles must contact");
        assert!(
            contact.normal.y.abs() > 0.99,
            "coplanar contact normal must be the face normal: {:?}",
            contact.normal
        );
        assert!(
            contact.point.y.abs() < 1e-3,
            "coplanar contact point must lie in the shared plane: {:?}",
            contact.point
        );
    }

    #[test]
    fn mesh_mesh_manifold_returns_spread_contacts() {
        let floor = [
            Vec3::new(-2.0, 0.0, -2.0),
            Vec3::new(2.0, 0.0, -2.0),
            Vec3::new(0.0, 0.0, 3.0),
        ];
        let sheet = [
            Vec3::new(-0.5, 0.05, -0.5),
            Vec3::new(0.5, 0.05, -0.5),
            Vec3::new(0.0, 0.05, 0.5),
        ];
        let contacts = mesh_mesh_manifold_with_crossing(
            &[floor],
            &[sheet],
            Vec3::ZERO,
            Vec3::new(0.0, 0.1, 0.0),
            0.2,
            Vec3::ZERO,
        )
        .expect("overlapping parallel triangles must produce a manifold");
        assert!(contacts.len() >= 3 && contacts.len() <= MESH_MANIFOLD_MAX);
        for (i, point) in contacts.iter().enumerate() {
            let a = &point.contact;
            assert!(!point.parallel_crossing);
            assert!(a.normal.y > 0.99, "parallel normal: {:?}", a.normal);
            assert!(
                (a.point.y - 0.025).abs() < 1e-3,
                "midplane point: {:?}",
                a.point
            );
            for other in contacts.iter().skip(i + 1) {
                let b = &other.contact;
                assert!(
                    (a.point - b.point).magnitude() > MESH_MANIFOLD_MIN_SEP,
                    "manifold points must be distinct: {:?} vs {:?}",
                    a.point,
                    b.point
                );
            }
        }

        let crossing = [
            Vec3::new(-1.0, -0.2, 0.0),
            Vec3::new(1.0, -0.2, 0.0),
            Vec3::new(0.0, 2.0, 0.0),
        ];
        let (contacts, _) = triangle_triangle_manifold_with_crossing(
            &floor,
            &crossing,
            Vec3::ZERO,
            Vec3::new(0.0, 0.6, 0.0),
            0.0,
            Vec3::ZERO,
        )
        .expect("crossing triangles must produce intersection endpoints");
        assert!(
            contacts.len() >= 2,
            "crossing segment must have two endpoints"
        );
        assert!(
            (contacts[0].point - contacts[1].point).magnitude() > 0.5,
            "intersection endpoints must span the crossing segment: {:?}",
            contacts
        );
    }

    #[test]
    fn parallel_overlap_points_are_scale_independent() {
        let build = |scale: f32| {
            let a = [
                Vec3::new(-1.0, 0.0, -1.0) * scale,
                Vec3::new(1.0, 0.0, -1.0) * scale,
                Vec3::new(0.0, 0.0, 1.0) * scale,
            ];
            let b = [
                Vec3::new(-1.7, 0.0, -0.8) * scale,
                Vec3::new(0.3, 0.0, -0.8) * scale,
                Vec3::new(-0.7, 0.0, 1.2) * scale,
            ];
            parallel_triangle_overlap_points(&a, &b, Vec3::UP)
        };
        let large = build(1.0);
        let small = build(1e-3);
        assert!(large.len() >= 2, "triangles must have a real overlap");
        assert_eq!(
            small.len(),
            large.len(),
            "small overlap point count must match the scaled-up geometry"
        );
        for p in &small {
            assert!(
                large.iter().any(|q| (*q * 1e-3 - *p).magnitude() < 1e-6),
                "small overlap point {p:?} must match a scaled large point"
            );
        }
    }

    #[test]
    fn mesh_mesh_manifold_caps_candidates_to_four_spread_points() {
        let point = |x: f32, z: f32, penetration: f32| ManifoldPoint {
            contact: GeoContact {
                normal: Vec3::UP,
                penetration,
                point: Vec3::new(x, 0.0, z),
            },
            parallel_crossing: false,
        };
        let mut candidates = vec![
            point(1.0, 0.0, 0.01),
            point(0.5, 0.866, 0.01),
            point(-0.5, 0.866, 0.01),
            point(-1.0, 0.0, 0.5),
            point(-0.5, -0.866, 0.01),
            point(0.5, -0.866, 0.01),
        ];
        candidates[3].parallel_crossing = true;
        let selected = select_mesh_manifold(candidates);
        assert_eq!(selected.len(), MESH_MANIFOLD_MAX);
        let deepest = selected
            .iter()
            .find(|p| p.contact.penetration == 0.5)
            .expect("deepest contact must always be kept");
        assert!(
            deepest.parallel_crossing,
            "crossing flag must stay attached to its own contact"
        );
        assert!(
            selected
                .iter()
                .filter(|p| p.contact.penetration != 0.5)
                .all(|p| !p.parallel_crossing),
            "other manifold points must not inherit a crossing flag"
        );
        for (i, a) in selected.iter().enumerate() {
            for b in selected.iter().skip(i + 1) {
                assert!((a.contact.point - b.contact.point).magnitude() > MESH_MANIFOLD_MIN_SEP);
            }
        }

        let floor = [
            [
                Vec3::new(-2.0, 0.0, -2.0),
                Vec3::new(-2.0, 0.0, 2.0),
                Vec3::new(2.0, 0.0, 2.0),
            ],
            [
                Vec3::new(-2.0, 0.0, -2.0),
                Vec3::new(2.0, 0.0, 2.0),
                Vec3::new(2.0, 0.0, -2.0),
            ],
        ];
        let v0 = Vec3::new(-1.35, 0.05, -1.75);
        let v1 = Vec3::new(-1.35, 0.05, 1.45);
        let v2 = Vec3::new(1.85, 0.05, 1.45);
        let v3 = Vec3::new(1.85, 0.05, -1.75);
        let sheet = [[v0, v1, v2], [v0, v2, v3]];
        let contacts = mesh_mesh_manifold_with_crossing(
            &floor,
            &sheet,
            Vec3::ZERO,
            Vec3::new(0.0, 0.1, 0.0),
            0.2,
            Vec3::ZERO,
        )
        .expect("two-triangle meshes must overlap");
        assert_eq!(contacts.len(), MESH_MANIFOLD_MAX);
        for p in &contacts {
            assert!((p.contact.point.y - 0.025).abs() < 1e-3);
            assert!(p.contact.point.x.abs() <= 2.0 && p.contact.point.z.abs() <= 2.0);
        }
    }

    #[test]
    fn box_box_edge_cross_axis_rejects_separation_missed_by_faces() {
        let a_rot = Quat::from_axis_angle(Vec3::UP, 31.309606)
            * Quat::from_axis_angle(Vec3::RIGHT, 57.965677);
        let b_rot = Quat::from_axis_angle(Vec3::FORWARD, 66.404462)
            * Quat::from_axis_angle(Vec3::RIGHT, 74.536980);
        let half = Vec3::ONE;
        let diff = Vec3::new(-0.899729, 2.057278, 2.219468);
        let a_axes = box_axes(a_rot);
        let b_axes = box_axes(b_rot);
        for axis in a_axes.iter().chain(b_axes.iter()) {
            assert!(
                overlap_on_axis(&a_axes, &b_axes, diff, *axis) > 0.0,
                "face axis must overlap so only an edge axis can reject"
            );
        }
        let mut separated = false;
        for a in &a_axes {
            for b in &b_axes {
                let cross = a.cross(*b);
                if cross.sqr_magnitude() > 1e-10
                    && overlap_on_axis(&a_axes, &b_axes, diff, cross) <= 0.0
                {
                    separated = true;
                }
            }
        }
        assert!(separated, "an edge-cross axis separates these boxes");
        assert!(
            box_box(Vec3::ZERO, half, a_rot, diff, half, b_rot).is_none(),
            "15-axis SAT must reject the false positive from face axes"
        );
    }
}
