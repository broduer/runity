//! Kinematic capsule character controller with collide-and-slide movement.

use serde::{Deserialize, Serialize};

use crate::core::{Entity, Scene};
use crate::math::{Vec2, Vec3};

use super::collision::{sphere_penetration, ColliderGeom};
use super::components::Collider;

/// Kinematic capsule character controller moved by [`character_move`].
///
/// The capsule is upright along +Y; slopes at or below `slope_limit` count as ground.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CharacterController {
    /// Capsule radius in local units; scaled by the object's largest X/Z scale (minimum `0.001`).
    pub radius: f32,
    /// Total capsule height including both caps.
    pub height: f32,
    /// Local-space center of the capsule.
    pub center: Vec3,
    /// Maximum walkable slope in degrees.
    pub slope_limit: f32,
    /// Maximum obstacle height in world units that [`character_move`] can step onto while
    /// walking horizontally. Larger obstacles still block the capsule.
    pub step_offset: f32,
    /// Skin distance in world units that offsets the ground probe below the capsule and widens
    /// its radius.
    pub skin_width: f32,
    /// Whether the controller was standing on walkable ground after the last move.
    pub is_grounded: bool,
    /// World-space velocity in units per second; updated from the actual displacement divided by
    /// `dt` when `dt` is positive and finite, otherwise kept.
    pub velocity: Vec3,
    /// When `false`, [`character_move`] leaves the object in place and returns an empty result.
    pub enabled: bool,
}

impl Default for CharacterController {
    fn default() -> Self {
        Self {
            radius: 0.5,
            height: 2.0,
            center: Vec3::ZERO,
            slope_limit: 45.0,
            step_offset: 0.3,
            skin_width: 0.02,
            is_grounded: false,
            velocity: Vec3::ZERO,
            enabled: true,
        }
    }
}

impl CharacterController {
    /// Creates a controller with the given radius and height. Both values are made absolute;
    /// radius has a minimum of `0.001` and height is at least twice the radius. Other fields use
    /// defaults.
    pub fn new(radius: f32, height: f32) -> Self {
        let radius = radius.abs().max(1e-3);
        Self {
            radius,
            height: height.abs().max(radius * 2.0),
            ..Self::default()
        }
    }

    /// Sets the local-space center of the capsule and returns the controller.
    pub fn with_center(mut self, center: Vec3) -> Self {
        self.center = center;
        self
    }
}

crate::impl_component!(CharacterController, "CharacterController");

/// Outcome of one [`character_move`] call.
#[derive(Clone, Debug, PartialEq)]
pub struct CharacterMoveResult {
    /// Actual world-space displacement applied to the object.
    pub displacement: Vec3,
    /// Whether the capsule touched walkable ground during the move.
    pub grounded: bool,
    /// Whether the capsule hit or was pushed by an obstacle or the terrain floor.
    pub hit: bool,
}

fn gather_obstacles(scene: &Scene, ignore: Entity) -> Vec<ColliderGeom> {
    let mut out = Vec::new();
    scene.walk(|entity, obj| {
        if entity == ignore || !scene.is_active(entity) {
            return;
        }
        let matrix = scene.world_matrix(entity);
        let rotation = scene.rotation(entity);
        for c in obj.all::<Collider>() {
            if !c.enabled || c.is_trigger {
                continue;
            }
            out.push(ColliderGeom::from_transform(
                &c.shape, c.center, matrix, rotation,
            ));
        }
    });
    out
}

/// Resolves a capsule pose against terrain and colliders. Returns `(position, hit, grounded)`.
fn resolve_capsule(
    scene: &Scene,
    mut pos: Vec3,
    obstacles: &[ColliderGeom],
    radius: f32,
    center_offset: Vec3,
    height: f32,
    slope_cos: f32,
) -> (Vec3, bool, bool) {
    let up = Vec3::UP;
    let half_seg = (height * 0.5 - radius).max(0.0);
    let mut hit = false;
    let mut grounded = false;
    // Terrain acts as a heightfield floor under the capsule.
    if let Some((_, ground_y, normal)) = crate::terrain::terrain_height_at(scene, pos.x, pos.z) {
        let feet_y = pos.y + center_offset.y - height * 0.5;
        if feet_y < ground_y {
            pos.y += ground_y - feet_y;
            hit = true;
            if normal.y >= slope_cos && normal.y > 0.1 {
                grounded = true;
            }
        }
    }
    for _ in 0..4 {
        let mid = pos + center_offset;
        let centers = [mid - up * half_seg, mid + up * half_seg];
        let mut push = Vec3::ZERO;
        let mut deepest = 0.0;
        for center in centers {
            for geom in obstacles {
                if let Some((normal, pen)) = sphere_penetration(center, radius, geom) {
                    hit = true;
                    if normal.y >= slope_cos && normal.y > 0.1 {
                        grounded = true;
                    }
                    if pen > deepest {
                        deepest = pen;
                        push = normal * pen;
                    }
                }
            }
        }
        if deepest <= 1e-6 {
            break;
        }
        pos += push;
    }
    (pos, hit, grounded)
}

/// Moves a CharacterController capsule by `displacement`, sliding along obstacles and stepping
/// onto low ledges no taller than [`CharacterController::step_offset`].
///
/// The capsule is upright (axis +Y). Grounded state and velocity are written back to the
/// component. If the entity has no enabled CharacterController, the result is empty.
pub fn character_move(
    scene: &mut Scene,
    entity: Entity,
    displacement: Vec3,
    dt: f32,
) -> CharacterMoveResult {
    let Some(cc) = scene
        .get(entity)
        .and_then(|o| o.get::<CharacterController>())
        .cloned()
    else {
        return CharacterMoveResult {
            displacement: Vec3::ZERO,
            grounded: false,
            hit: false,
        };
    };
    if !cc.enabled || !scene.is_active(entity) || !displacement.is_finite() {
        return CharacterMoveResult {
            displacement: Vec3::ZERO,
            grounded: cc.is_grounded,
            hit: false,
        };
    }
    let scale = scene.lossy_scale(entity);
    let up = Vec3::UP;
    let radius = (cc.radius * scale.x.abs().max(scale.z.abs())).max(1e-3);
    let height = (cc.height * scale.y.abs()).max(radius * 2.0);
    let center_offset = scene.rotation(entity)
        * Vec3::new(
            cc.center.x * scale.x,
            cc.center.y * scale.y,
            cc.center.z * scale.z,
        );
    let half_seg = (height * 0.5 - radius).max(0.0);
    let slope_cos = cc.slope_limit.clamp(0.0, 89.0).to_radians().cos();
    let step_offset = if cc.step_offset.is_finite() {
        cc.step_offset.max(0.0)
    } else {
        0.0
    };
    let obstacles = gather_obstacles(scene, entity);

    let start = scene.position(entity);
    let mut pos = start;
    let mut hit_any = false;
    let mut grounded = false;
    let length = displacement.magnitude();
    let steps = ((length / (radius * 0.5).max(0.05)).ceil() as usize).clamp(1, 16);
    let step_delta = displacement / steps as f32;

    let sphere_centers = |base: Vec3| -> [Vec3; 2] {
        let mid = base + center_offset;
        [mid - up * half_seg, mid + up * half_seg]
    };

    for _ in 0..steps {
        let step_start = pos;
        let horizontal = Vec3::new(step_delta.x, 0.0, step_delta.z);
        let (moved, hit, was_grounded) = resolve_capsule(
            scene,
            step_start + step_delta,
            &obstacles,
            radius,
            center_offset,
            height,
            slope_cos,
        );
        let mut chosen = moved;
        let mut chosen_hit = hit;
        let mut chosen_grounded = was_grounded;

        // Try stepping up when horizontal movement was blocked and a low ledge is in the way.
        if hit && step_offset > 1e-4 && horizontal.magnitude() > 1e-6 {
            let (elevated, elevated_hit, elevated_grounded) = resolve_capsule(
                scene,
                step_start + up * step_offset + horizontal,
                &obstacles,
                radius,
                center_offset,
                height,
                slope_cos,
            );
            let normal_progress =
                Vec2::new(moved.x - step_start.x, moved.z - step_start.z).magnitude();
            let stepped_progress =
                Vec2::new(elevated.x - step_start.x, elevated.z - step_start.z).magnitude();
            let wanted = Vec2::new(horizontal.x, horizontal.z).magnitude();
            if normal_progress < wanted * 0.9
                && stepped_progress > normal_progress + 1e-4
                && elevated.y > moved.y + 1e-3
            {
                chosen = elevated;
                chosen_hit = elevated_hit || hit;
                chosen_grounded = elevated_grounded || was_grounded;
            }
        }
        pos = chosen;
        hit_any |= chosen_hit;
        grounded |= chosen_grounded;
    }

    // Ground probe: a small sphere just below the feet.
    let probe_radius = (cc.skin_width.max(0.02) + 0.03).min(radius);
    for center in sphere_centers(pos) {
        for geom in &obstacles {
            if let Some((normal, _)) = sphere_penetration(
                center - up * (radius - probe_radius) - up * cc.skin_width.max(0.0),
                probe_radius,
                geom,
            ) {
                if normal.y >= slope_cos && normal.y > 0.1 {
                    grounded = true;
                }
            }
        }
    }

    let actual = pos - start;
    scene.set_position(entity, pos);
    let velocity = if dt.is_finite() && dt > 0.0 {
        actual / dt
    } else {
        cc.velocity
    };
    if let Some(obj) = scene.get_mut(entity) {
        if let Some(comp) = obj.get_mut::<CharacterController>() {
            comp.is_grounded = grounded;
            comp.velocity = velocity;
        }
    }
    CharacterMoveResult {
        displacement: actual,
        grounded,
        hit: hit_any,
    }
}
