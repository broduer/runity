//! 2D raycasts and overlap queries.

use crate::core::{Entity, Scene};
use crate::math::Vec2;

use super::components::Collider2D;
use super::geometry::{geom_at, layer_matches, ray_box2, ray_circle2, rot2, Geom2};

/// One hit returned by [`raycast_2d`] or [`raycast_all_2d`].
#[derive(Clone, Debug, PartialEq)]
pub struct RaycastHit2D {
    /// World-space XY intersection point.
    pub point: Vec2,
    /// Unit surface normal at the hit point; falls back to `Vec2::UP` for degenerate circle
    /// hits.
    pub normal: Vec2,
    /// Distance from the ray origin to the hit along the normalized ray direction.
    pub distance: f32,
    /// Entity whose collider or tilemap was hit.
    pub entity: Entity,
}

/// Casts a 2D ray and returns the closest hit.
pub fn raycast_2d(
    scene: &Scene,
    origin: Vec2,
    direction: Vec2,
    max_distance: f32,
    layer_mask: u32,
    query_triggers: bool,
) -> Option<RaycastHit2D> {
    raycast_all_2d(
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

/// All 2D collider hits along the ray, sorted by distance.
pub fn raycast_all_2d(
    scene: &Scene,
    origin: Vec2,
    direction: Vec2,
    max_distance: f32,
    layer_mask: u32,
    query_triggers: bool,
) -> Vec<RaycastHit2D> {
    if !(max_distance.is_finite() && max_distance >= 0.0 && direction.is_finite()) {
        return Vec::new();
    }
    let len = direction.magnitude();
    if len < 1e-8 {
        return Vec::new();
    }
    let dir = direction / len;
    let mut hits = Vec::new();
    scene.walk(|entity, obj| {
        if !scene.is_active(entity) || !layer_matches(obj.layer, layer_mask) {
            return;
        }
        for c in obj.all::<Collider2D>() {
            if !c.enabled || (c.is_trigger && !query_triggers) {
                continue;
            }
            match geom_at(scene, entity, &c.shape, c.offset) {
                Geom2::Circle { center, radius } => {
                    if let Some(t) = ray_circle2(origin, dir, center, radius) {
                        if t <= max_distance {
                            let p = origin + dir * t;
                            let n = (p - center).normalized();
                            hits.push(RaycastHit2D {
                                point: p,
                                normal: if n == Vec2::ZERO { Vec2::UP } else { n },
                                distance: t,
                                entity,
                            });
                        }
                    }
                }
                Geom2::Box {
                    center,
                    half,
                    angle,
                } => {
                    if let Some((t, n)) = ray_box2(origin, dir, center, half, angle) {
                        if t <= max_distance {
                            hits.push(RaycastHit2D {
                                point: origin + dir * t,
                                normal: n,
                                distance: t,
                                entity,
                            });
                        }
                    }
                }
            }
        }
    });
    if let Some((t, normal, entity)) =
        crate::tilemap::raycast_tilemaps_2d(scene, origin, direction, max_distance, layer_mask)
    {
        hits.push(RaycastHit2D {
            point: origin + dir * t,
            normal,
            distance: t,
            entity,
        });
    }
    hits.sort_by(|a, b| {
        a.distance
            .partial_cmp(&b.distance)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    hits
}

/// Entities whose 2D colliders overlap a circle, sorted and deduplicated.
pub fn overlap_circle_2d(
    scene: &Scene,
    center: Vec2,
    radius: f32,
    layer_mask: u32,
    query_triggers: bool,
) -> Vec<Entity> {
    if !(radius.is_finite() && radius >= 0.0) {
        return Vec::new();
    }
    let mut out = Vec::new();
    scene.walk(|entity, obj| {
        if !scene.is_active(entity) || !layer_matches(obj.layer, layer_mask) {
            return;
        }
        for c in obj.all::<Collider2D>() {
            if !c.enabled || (c.is_trigger && !query_triggers) {
                continue;
            }
            let geom = geom_at(scene, entity, &c.shape, c.offset);
            let hit = match geom {
                Geom2::Circle {
                    center: cc,
                    radius: cr,
                } => (center - cc).magnitude() <= radius + cr,
                Geom2::Box {
                    center: bc,
                    half,
                    angle,
                } => {
                    let local = rot2(center - bc, -angle);
                    let clamped = Vec2::new(
                        local.x.clamp(-half.x, half.x),
                        local.y.clamp(-half.y, half.y),
                    );
                    (local - clamped).magnitude() <= radius
                }
            };
            if hit {
                out.push(entity);
            }
        }
    });
    for tc in crate::tilemap::solid_tile_colliders(scene) {
        let (s, c) = tc.angle.sin_cos();
        let delta = Vec2::new(center.x - tc.center.x, center.y - tc.center.y);
        let local = Vec2::new(delta.x * c + delta.y * s, -delta.x * s + delta.y * c);
        let clamped = Vec2::new(
            local.x.clamp(-tc.half.x, tc.half.x),
            local.y.clamp(-tc.half.y, tc.half.y),
        );
        if (local - clamped).magnitude() <= radius {
            out.push(tc.entity);
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}
