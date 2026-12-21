//! 2D physics step: integration, contact solving and trigger events.

use std::collections::{BTreeSet, HashMap};

use crate::core::{Entity, Scene};
use crate::math::{Vec2, Vec3};

use crate::physics::broadphase::{self, BoundsState};
use crate::physics::world::ColliderPair;

use super::components::{
    BodyType2D, Collider2D, Collider2DShape, Rigidbody2D, RigidbodyConstraints2D,
};
use super::geometry::{contact_geoms2, rot2, Geom2};
use super::types::{Collision2D, Physics2DEvents, Physics2DRuntime, Physics2DSettings};

#[derive(Clone, Debug)]
struct Body2 {
    entity: Entity,
    inv_mass: f32,
    pos: Vec2,
    angle_deg: f32,
    velocity: Vec2,
    angular_velocity: f32,
    is_kinematic: bool,
    gravity_scale: f32,
    drag: f32,
    angular_drag: f32,
    constraints: RigidbodyConstraints2D,
}

#[derive(Clone, Debug)]
struct Collider2Entry {
    entity: Entity,
    body: Option<usize>,
    shape: Collider2DShape,
    offset: Vec2,
    static_pos: Vec3,
    static_angle: f32,
    scale: Vec3,
    is_trigger: bool,
    bounciness: f32,
    friction: f32,
}

impl Collider2Entry {
    fn geom(&self, bodies: &[Body2]) -> Geom2 {
        let angle_rad;
        let center_base;
        if let Some(i) = self.body {
            let b = &bodies[i];
            angle_rad = b.angle_deg.to_radians();
            center_base = b.pos;
        } else {
            angle_rad = self.static_angle.to_radians();
            center_base = Vec2::new(self.static_pos.x, self.static_pos.y);
        }
        let sx = self.scale.x.abs().max(1e-5);
        let sy = self.scale.y.abs().max(1e-5);
        let off = rot2(Vec2::new(self.offset.x * sx, self.offset.y * sy), angle_rad);
        let center = center_base + off;
        match &self.shape {
            Collider2DShape::Circle { radius } => Geom2::Circle {
                center,
                radius: (radius.abs() * sx.max(sy)).max(1e-4),
            },
            Collider2DShape::Box { size } => Geom2::Box {
                center,
                half: Vec2::new(
                    (size.x.abs() * sx * 0.5).max(1e-4),
                    (size.y.abs() * sy * 0.5).max(1e-4),
                ),
                angle: angle_rad,
            },
        }
    }
}

struct Contact2Data {
    a: Option<usize>,
    b: Option<usize>,
    lo: Entity,
    hi: Entity,
    normal: Vec2,
    penetration: f32,
    point: Vec2,
    bounciness: f32,
    friction: f32,
}

fn pair_key(a: Entity, b: Entity) -> (Entity, Entity) {
    if a <= b {
        (a, b)
    } else {
        (b, a)
    }
}

/// Advances 2D physics and writes XY positions and Z rotation back to the scene.
pub fn step_physics2d(
    scene: &mut Scene,
    settings: &Physics2DSettings,
    runtime: &mut Physics2DRuntime,
    dt: f32,
) -> Physics2DEvents {
    let dt = if dt.is_finite() && dt > 0.0 {
        dt.min(0.1)
    } else {
        0.0
    };
    let mut bodies: Vec<Body2> = Vec::new();
    let mut body_index: HashMap<Entity, usize> = HashMap::new();
    scene.walk(|entity, obj| {
        if !scene.is_active(entity) {
            return;
        }
        let Some(rb) = obj.get::<Rigidbody2D>() else {
            return;
        };
        let p = scene.position(entity);
        let a = scene.euler_angles(entity).z;
        let idx = bodies.len();
        body_index.insert(entity, idx);
        bodies.push(Body2 {
            entity,
            inv_mass: rb.inverse_mass(),
            pos: Vec2::new(p.x, p.y),
            angle_deg: a,
            velocity: if rb.velocity.is_finite() {
                rb.velocity
            } else {
                Vec2::ZERO
            },
            angular_velocity: if rb.angular_velocity.is_finite() {
                rb.angular_velocity
            } else {
                0.0
            },
            is_kinematic: rb.body_type == BodyType2D::Kinematic,
            gravity_scale: rb.gravity_scale,
            drag: rb.drag.max(0.0),
            angular_drag: rb.angular_drag.max(0.0),
            constraints: rb.constraints,
        });
    });
    let mut colliders: Vec<Collider2Entry> = Vec::new();
    scene.walk(|entity, obj| {
        if !scene.is_active(entity) {
            return;
        }
        let body = body_index.get(&entity).copied();
        let pos = scene.position(entity);
        let angle = scene.euler_angles(entity).z;
        let scale = scene.lossy_scale(entity);
        for c in obj.all::<Collider2D>() {
            if !c.enabled {
                continue;
            }
            colliders.push(Collider2Entry {
                entity,
                body,
                shape: c.shape.clone(),
                offset: c.offset,
                static_pos: pos,
                static_angle: angle,
                scale,
                is_trigger: c.is_trigger,
                bounciness: c.bounciness.clamp(0.0, 1.0),
                friction: c.friction.max(0.0),
            });
        }
    });

    // Solid tilemap tiles behave as static boxes.
    for tc in crate::tilemap::solid_tile_colliders(scene) {
        colliders.push(Collider2Entry {
            entity: tc.entity,
            body: None,
            shape: Collider2DShape::Box {
                size: tc.half * 2.0,
            },
            offset: Vec2::ZERO,
            static_pos: Vec3::new(tc.center.x, tc.center.y, 0.0),
            static_angle: tc.angle.to_degrees(),
            scale: Vec3::ONE,
            is_trigger: false,
            bounciness: 0.0,
            friction: 0.4,
        });
    }

    for b in &mut bodies {
        let mut v = b.velocity;
        let mut w = b.angular_velocity;
        if b.constraints.freeze_position_x {
            v.x = 0.0;
        }
        if b.constraints.freeze_position_y {
            v.y = 0.0;
        }
        if b.constraints.freeze_rotation {
            w = 0.0;
        }
        if b.inv_mass > 0.0 {
            v += settings.gravity * (b.gravity_scale * dt);
        }
        if b.drag > 0.0 {
            v = v / (1.0 + b.drag * dt);
        }
        if b.angular_drag > 0.0 {
            w = w / (1.0 + b.angular_drag * dt);
        }
        b.velocity = v;
        b.angular_velocity = w;
        if !b.constraints.freeze_position_x {
            b.pos.x += v.x * dt;
        }
        if !b.constraints.freeze_position_y {
            b.pos.y += v.y * dt;
        }
        if !b.constraints.freeze_rotation {
            b.angle_deg += w * dt;
        }
    }

    let geoms: Vec<Geom2> = colliders.iter().map(|c| c.geom(&bodies)).collect();
    let mut contacts: Vec<Contact2Data> = Vec::new();
    let mut current_triggers: BTreeSet<(Entity, Entity)> = BTreeSet::new();
    let mut current_collisions: BTreeSet<(Entity, Entity)> = BTreeSet::new();
    let candidate_pairs = if settings.broad_phase {
        let bounds: Vec<BoundsState<2>> = geoms.iter().map(|g| g.bounds()).collect();
        let has_body: Vec<bool> = colliders.iter().map(|c| c.body.is_some()).collect();
        broadphase::candidate_pairs(&bounds, &has_body)
    } else {
        broadphase::all_pairs(colliders.len())
    };
    for (i, j) in candidate_pairs {
        let ca = &colliders[i];
        let cb = &colliders[j];
        if ca.entity == cb.entity || (ca.body.is_none() && cb.body.is_none()) {
            continue;
        }
        let Some(gc) = contact_geoms2(&geoms[i], &geoms[j]) else {
            continue;
        };
        let (lo, hi) = pair_key(ca.entity, cb.entity);
        let swapped = ca.entity != lo;
        let normal = if swapped { -gc.normal } else { gc.normal };
        if ca.is_trigger || cb.is_trigger {
            current_triggers.insert((lo, hi));
        } else {
            let ia = ca.body.map(|k| bodies[k].inv_mass).unwrap_or(0.0);
            let ib = cb.body.map(|k| bodies[k].inv_mass).unwrap_or(0.0);
            if ia + ib <= 0.0 {
                continue;
            }
            current_collisions.insert((lo, hi));
            let (a, b) = if swapped {
                (cb.body, ca.body)
            } else {
                (ca.body, cb.body)
            };
            contacts.push(Contact2Data {
                a,
                b,
                lo,
                hi,
                normal,
                penetration: gc.penetration,
                point: gc.point,
                bounciness: ca.bounciness.max(cb.bounciness),
                friction: (ca.friction * cb.friction).sqrt().clamp(0.0, 1.0),
            });
        }
    }

    let iterations = settings.solver_iterations.clamp(1, 32);
    for _ in 0..iterations {
        for c in &contacts {
            let (ia, ib, va, vb) = match (c.a, c.b) {
                (None, None) => continue,
                (Some(a), Some(b)) => (
                    bodies[a].inv_mass,
                    bodies[b].inv_mass,
                    bodies[a].velocity,
                    bodies[b].velocity,
                ),
                (Some(a), None) => (bodies[a].inv_mass, 0.0, bodies[a].velocity, Vec2::ZERO),
                (None, Some(b)) => (0.0, bodies[b].inv_mass, Vec2::ZERO, bodies[b].velocity),
            };
            let sum = ia + ib;
            if sum <= 0.0 {
                continue;
            }
            let rv = vb - va;
            let vn = rv.dot(c.normal);
            let mut jn = 0.0;
            if vn < 0.0 {
                let e = if vn < -settings.restitution_threshold {
                    c.bounciness
                } else {
                    0.0
                };
                jn = -(1.0 + e) * vn / sum;
                if let Some(a) = c.a {
                    bodies[a].velocity -= c.normal * (jn * ia);
                }
                if let Some(b) = c.b {
                    bodies[b].velocity += c.normal * (jn * ib);
                }
            }
            let rv2 = match (c.a, c.b) {
                (None, None) => Vec2::ZERO,
                (Some(a), Some(b)) => bodies[b].velocity - bodies[a].velocity,
                (Some(a), None) => -bodies[a].velocity,
                (None, Some(b)) => bodies[b].velocity,
            };
            let vt = rv2 - c.normal * rv2.dot(c.normal);
            let vt_len = vt.magnitude();
            if vt_len > 1e-6 && jn > 0.0 {
                let t = vt / vt_len;
                let jt = -(rv2.dot(t)) / sum;
                let max_f = c.friction * jn;
                let jt = jt.clamp(-max_f, max_f);
                if let Some(a) = c.a {
                    bodies[a].velocity -= t * (jt * ia);
                }
                if let Some(b) = c.b {
                    bodies[b].velocity += t * (jt * ib);
                }
            }
        }
    }

    let percent = settings.position_correction.clamp(0.0, 1.0);
    for c in &contacts {
        let slop = 0.0005;
        if c.penetration <= slop {
            continue;
        }
        let (ia, ib) = match (c.a, c.b) {
            (Some(a), Some(b)) => (bodies[a].inv_mass, bodies[b].inv_mass),
            (Some(a), None) => (bodies[a].inv_mass, 0.0),
            (None, Some(b)) => (0.0, bodies[b].inv_mass),
            (None, None) => continue,
        };
        let sum = ia + ib;
        if sum <= 0.0 {
            continue;
        }
        let corr = (c.penetration - slop) * percent / sum;
        if let Some(a) = c.a {
            bodies[a].pos -= c.normal * (corr * ia);
        }
        if let Some(b) = c.b {
            bodies[b].pos += c.normal * (corr * ib);
        }
    }

    // Events.
    let mut events = Physics2DEvents::default();
    let name_of = |e: Entity| {
        scene
            .get(e)
            .map(|o| o.name.clone())
            .unwrap_or_else(|| format!("Entity {e}"))
    };
    let make = |lo: Entity, hi: Entity, normal: Vec2, point: Vec2, pen: f32| -> Collision2D {
        let rel = match (
            bodies.iter().find(|b| b.entity == lo),
            bodies.iter().find(|b| b.entity == hi),
        ) {
            (Some(a), Some(b)) => b.velocity - a.velocity,
            (Some(a), None) => -a.velocity,
            (None, Some(b)) => b.velocity,
            (None, None) => Vec2::ZERO,
        };
        Collision2D {
            entity: lo,
            entity_name: name_of(lo),
            other: hi,
            other_name: name_of(hi),
            normal,
            point,
            penetration: pen,
            relative_velocity: rel,
        }
    };
    let mut by_pair: std::collections::BTreeMap<(Entity, Entity), (Vec2, Vec2, f32)> =
        std::collections::BTreeMap::new();
    for c in &contacts {
        by_pair
            .entry((c.lo, c.hi))
            .or_insert((c.normal, c.point, c.penetration));
    }
    for pair in &current_collisions {
        let (normal, point, pen) =
            by_pair
                .get(pair)
                .copied()
                .unwrap_or((Vec2::UP, Vec2::ZERO, 0.0));
        let col = make(pair.0, pair.1, normal, point, pen);
        if runtime.prev_collisions.contains(pair) {
            events.collision_stays.push(col);
        } else {
            events.collision_enters.push(col);
        }
    }
    for pair in &runtime.prev_collisions {
        if !current_collisions.contains(pair) {
            events
                .collision_exits
                .push(make(pair.0, pair.1, Vec2::UP, Vec2::ZERO, 0.0));
        }
    }
    for pair in &current_triggers {
        let cp = ColliderPair {
            entity_a: pair.0,
            entity_b: pair.1,
        };
        if runtime.prev_triggers.contains(pair) {
            events.trigger_stays.push(cp);
        } else {
            events.trigger_enters.push(cp);
        }
    }
    for pair in &runtime.prev_triggers {
        if !current_triggers.contains(pair) {
            events.trigger_exits.push(ColliderPair {
                entity_a: pair.0,
                entity_b: pair.1,
            });
        }
    }
    runtime.prev_collisions = current_collisions;
    runtime.prev_triggers = current_triggers;

    // Write back.
    for b in &bodies {
        let cur = scene.position(b.entity);
        scene.set_position(b.entity, Vec3::new(b.pos.x, b.pos.y, cur.z));
        if !b.is_kinematic {
            scene.set_rotation(
                b.entity,
                crate::math::Quat::from_euler(Vec3::new(0.0, 0.0, b.angle_deg)),
            );
        }
        if let Some(obj) = scene.get_mut(b.entity) {
            if let Some(rb) = obj.get_mut::<Rigidbody2D>() {
                rb.velocity = b.velocity;
                rb.angular_velocity = b.angular_velocity;
            }
        }
    }
    events
}
