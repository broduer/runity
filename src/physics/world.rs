//! Fixed-step rigid body simulation with sequential impulses.

use std::collections::{BTreeSet, HashMap};

use crate::core::{Entity, Scene};
use crate::math::{Quat, Vec3};

const DEG2RAD: f32 = std::f32::consts::PI / 180.0;
const RAD2DEG: f32 = 180.0 / std::f32::consts::PI;

use super::broadphase::{self, BoundsState};
use super::collision::{contact_geoms_manifold_with_skin, terrain_footprint_points, ColliderGeom};
use super::components::{
    Collider, ColliderShape, Joint, PhysicsSettings, Rigidbody, RigidbodyConstraints,
};
use super::joints::{apply_rigid_joints, apply_spring_forces, JointData};

/// A collision or contact pair reported by the physics step.
#[derive(Clone, Debug, PartialEq)]
pub struct Collision {
    /// The object receiving the callback (in events produced by the solver, this is the
    /// lower entity id; call [`Collision::for_entity`] to get the other side's view).
    pub entity: Entity,
    /// Display name captured for `entity`, or `Entity <id>` when that entity no longer exists.
    pub entity_name: String,
    /// The other entity in the pair (the higher entity id in solver events).
    pub other: Entity,
    /// Display name captured for `other`, or `Entity <id>` when that entity no longer exists.
    pub other_name: String,
    /// Contact points from the solver; empty for exit events.
    pub contacts: Vec<super::Contact>,
    /// Velocity of `other` relative to `entity`, in units per second.
    pub relative_velocity: Vec3,
}

impl Collision {
    /// Returns the collision from `entity`'s point of view. If `entity` matches
    /// [`Collision::entity`] this returns a clone; otherwise the sides swap (the requested entity
    /// is stored in `entity`, the old `entity` in `other`), the names swap with them, contacts
    /// are reoriented with negated normals pointing from the requested entity toward `other`,
    /// and `relative_velocity` is negated.
    pub fn for_entity(&self, entity: Entity) -> Collision {
        if entity == self.entity {
            self.clone()
        } else {
            let contacts = self
                .contacts
                .iter()
                .map(|c| super::Contact {
                    entity_a: self.other,
                    entity_b: self.entity,
                    normal: -c.normal,
                    penetration: c.penetration,
                    point: c.point,
                })
                .collect();
            Collision {
                entity,
                entity_name: self.other_name.clone(),
                other: self.entity,
                other_name: self.entity_name.clone(),
                contacts,
                relative_velocity: -self.relative_velocity,
            }
        }
    }
}

/// Two entities that form a trigger or collision pair, ordered with `entity_a <= entity_b`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ColliderPair {
    /// First entity of the pair (the lower entity id).
    pub entity_a: Entity,
    /// Second entity of the pair (the higher entity id).
    pub entity_b: Entity,
}

/// Enter, stay and exit events produced by one physics step.
///
/// Collision events describe solid contacts; trigger events describe overlaps involving at least
/// one trigger collider. Events are cleared at the start of each step.
#[derive(Clone, Debug, Default)]
pub struct PhysicsEvents {
    /// Collisions that started during this step.
    pub collision_enters: Vec<Collision>,
    /// Collisions that were already active in the previous step and continue this step.
    pub collision_stays: Vec<Collision>,
    /// Collisions that ended during this step (with empty `contacts`).
    pub collision_exits: Vec<Collision>,
    /// Trigger overlaps that started during this step.
    pub trigger_enters: Vec<ColliderPair>,
    /// Trigger overlaps that were already active in the previous step and continue this step.
    pub trigger_stays: Vec<ColliderPair>,
    /// Trigger overlaps that ended during this step.
    pub trigger_exits: Vec<ColliderPair>,
}

impl PhysicsEvents {
    /// Returns `true` when no collision or trigger events were recorded.
    pub fn is_empty(&self) -> bool {
        self.collision_enters.is_empty()
            && self.collision_stays.is_empty()
            && self.collision_exits.is_empty()
            && self.trigger_enters.is_empty()
            && self.trigger_stays.is_empty()
            && self.trigger_exits.is_empty()
    }
}

/// Persistent state used for overlap transitions and automatic sleeping between steps.
#[derive(Clone, Debug, Default)]
pub struct PhysicsRuntime {
    /// Collision pairs (`(lower_id, higher_id)`) that overlapped during the previous step.
    pub prev_collisions: BTreeSet<(Entity, Entity)>,
    /// Trigger pairs (`(lower_id, higher_id)`) that overlapped during the previous step.
    pub prev_triggers: BTreeSet<(Entity, Entity)>,
    /// Entities that are currently asleep.
    pub sleeping: BTreeSet<Entity>,
    /// Seconds each awake entity has stayed below the sleep thresholds.
    pub sleep_timers: HashMap<Entity, f32>,
    /// Last simulated position of each body, used to wake it when another system moves it.
    pub sleep_positions: HashMap<Entity, Vec3>,
}

#[derive(Clone, Debug)]
pub(crate) struct SimBody {
    pub entity: Entity,
    pub inv_mass: f32,
    pub position: Vec3,
    pub rotation: Quat,
    pub velocity: Vec3,
    /// Angular velocity in degrees per second.
    pub angular_velocity: Vec3,
    pub is_kinematic: bool,
    pub use_gravity: bool,
    pub drag: f32,
    pub angular_drag: f32,
    pub constraints: RigidbodyConstraints,
    pub supported: bool,
    /// Inverse principal moments of inertia in body-local axes.
    pub local_inv_inertia: Vec3,
    pub sleeping: bool,
    pub sleep_timer: f32,
}

impl SimBody {
    pub(crate) fn effective_inv_mass(&self) -> f32 {
        if self.sleeping {
            0.0
        } else {
            self.inv_mass
        }
    }

    /// Angular velocity change in radians per second caused by `torque_impulse` (N*m*s).
    pub(crate) fn angular_response(&self, torque_impulse: Vec3) -> Vec3 {
        if self.sleeping || self.inv_mass <= 0.0 {
            return Vec3::ZERO;
        }
        let local = self.rotation.inverse() * torque_impulse;
        let inv = self.local_inv_inertia;
        let local_delta = Vec3::new(local.x * inv.x, local.y * inv.y, local.z * inv.z);
        self.rotation * local_delta
    }

    pub(crate) fn angular_velocity_rad(&self) -> Vec3 {
        self.angular_velocity * DEG2RAD
    }

    pub(crate) fn velocity_at(&self, point: Vec3) -> Vec3 {
        let r = point - self.position;
        self.velocity + self.angular_velocity_rad().cross(r)
    }

    pub(crate) fn apply_angular_impulse(&mut self, torque_impulse: Vec3) {
        let delta = self.angular_response(torque_impulse);
        if delta == Vec3::ZERO {
            return;
        }
        self.angular_velocity += delta * RAD2DEG;
        zero_frozen_angular(&mut self.angular_velocity, &self.constraints);
    }

    pub(crate) fn apply_impulse_at_point(&mut self, impulse: Vec3, point: Vec3) {
        if self.sleeping {
            return;
        }
        self.velocity += impulse * self.inv_mass;
        zero_frozen_velocity(&mut self.velocity, &self.constraints);
        let r = point - self.position;
        self.apply_angular_impulse(r.cross(impulse));
    }
}

struct ColliderEntry {
    entity: Entity,
    body: Option<usize>,
    shape: ColliderShape,
    local_center: Vec3,
    position: Vec3,
    rotation: Quat,
    scale: Vec3,
    is_trigger: bool,
    bounciness: f32,
    friction: f32,
}

impl ColliderEntry {
    fn geom(&self, bodies: &[SimBody]) -> ColliderGeom {
        if let Some(i) = self.body {
            let b = &bodies[i];
            ColliderGeom::from_shape(
                &self.shape,
                self.local_center,
                b.position,
                b.rotation,
                self.scale,
            )
        } else {
            ColliderGeom::from_shape(
                &self.shape,
                self.local_center,
                self.position,
                self.rotation,
                self.scale,
            )
        }
    }
}

struct ContactData {
    a: Option<usize>,
    b: Option<usize>,
    normal: Vec3,
    penetration: f32,
    point: Vec3,
    bounciness: f32,
    friction: f32,
    /// True for heightfield terrain manifold contacts (handled as one body-versus-floor pair).
    terrain: bool,
    /// True when parallel mesh faces crossed each other during this step.
    parallel_crossing: bool,
    /// Starting contact index of the narrow-phase manifold that produced this contact.
    group: usize,
}

fn compute_inertias(bodies: &mut [SimBody], colliders: &[ColliderEntry]) {
    let mut bounds: Vec<Option<(Vec3, Vec3)>> = vec![None; bodies.len()];
    let mut shape_counts = vec![0usize; bodies.len()];
    let mut single_sphere: Vec<Option<f32>> = vec![None; bodies.len()];
    for c in colliders {
        let Some(body) = c.body else { continue };
        if c.is_trigger || matches!(c.shape, ColliderShape::Plane) {
            continue;
        }
        shape_counts[body] += 1;
        let scale = Vec3::new(
            c.scale.x.abs().max(1e-5),
            c.scale.y.abs().max(1e-5),
            c.scale.z.abs().max(1e-5),
        );
        match &c.shape {
            ColliderShape::Sphere { radius } => {
                let r = radius.abs() * scale.x.max(scale.y).max(scale.z);
                single_sphere[body] = Some(r.max(1e-4));
            }
            ColliderShape::Box { size } => {
                let half = Vec3::new(
                    size.x.abs() * scale.x * 0.5,
                    size.y.abs() * scale.y * 0.5,
                    size.z.abs() * scale.z * 0.5,
                );
                let center = c.local_center.scale(scale);
                let (min, max) = (center - half, center + half);
                bounds[body] = Some(match bounds[body] {
                    Some((lo, hi)) => (lo.min(min), hi.max(max)),
                    None => (min, max),
                });
            }
            ColliderShape::Capsule { radius, height } => {
                let r = (radius.abs() * scale.x.max(scale.z)).max(1e-4);
                let total = (height.abs() * scale.y).max(r * 2.0);
                let half = Vec3::new(r, total * 0.5, r);
                let center = c.local_center.scale(scale);
                let (min, max) = (center - half, center + half);
                bounds[body] = Some(match bounds[body] {
                    Some((lo, hi)) => (lo.min(min), hi.max(max)),
                    None => (min, max),
                });
            }
            ColliderShape::Mesh { .. } => {
                let (bc, bh) = c.shape.local_bounds();
                let half = Vec3::new(
                    (bh.x * scale.x).max(1e-4),
                    (bh.y * scale.y).max(1e-4),
                    (bh.z * scale.z).max(1e-4),
                );
                let center = (c.local_center + bc).scale(scale);
                let (min, max) = (center - half, center + half);
                bounds[body] = Some(match bounds[body] {
                    Some((lo, hi)) => (lo.min(min), hi.max(max)),
                    None => (min, max),
                });
            }
            ColliderShape::Plane => {}
        }
        if c.local_center != Vec3::ZERO {
            single_sphere[body] = None;
        }
    }
    for (i, b) in bodies.iter_mut().enumerate() {
        if b.inv_mass <= 0.0 || !b.inv_mass.is_finite() {
            b.local_inv_inertia = Vec3::ZERO;
            continue;
        }
        let mass = 1.0 / b.inv_mass;
        let inertia = if shape_counts[i] == 1 {
            if let Some(r) = single_sphere[i] {
                // Solid sphere: I = 2/5 m r^2, identical on all axes.
                let i = 0.4 * mass * r * r;
                Vec3::splat(i)
            } else {
                box_inertia_from_bounds(mass, bounds[i])
            }
        } else if shape_counts[i] == 0 {
            box_inertia_from_bounds(mass, None)
        } else {
            box_inertia_from_bounds(mass, bounds[i])
        };
        let inv = Vec3::new(
            if inertia.x > 1e-12 {
                1.0 / inertia.x
            } else {
                0.0
            },
            if inertia.y > 1e-12 {
                1.0 / inertia.y
            } else {
                0.0
            },
            if inertia.z > 1e-12 {
                1.0 / inertia.z
            } else {
                0.0
            },
        );
        b.local_inv_inertia = if inv.is_finite() { inv } else { Vec3::ZERO };
    }
}

fn box_inertia_from_bounds(mass: f32, bounds: Option<(Vec3, Vec3)>) -> Vec3 {
    let half = match bounds {
        Some((min, max)) => ((max - min) * 0.5).max(Vec3::splat(1e-3)),
        None => Vec3::splat(0.5),
    };
    let dx = half.x * 2.0;
    let dy = half.y * 2.0;
    let dz = half.z * 2.0;
    Vec3::new(
        mass * (dy * dy + dz * dz) / 12.0,
        mass * (dx * dx + dz * dz) / 12.0,
        mass * (dx * dx + dy * dy) / 12.0,
    )
}

fn pair_key(a: Entity, b: Entity) -> (Entity, Entity) {
    if a <= b {
        (a, b)
    } else {
        (b, a)
    }
}

fn body_is_moving(b: &SimBody, threshold: f32) -> bool {
    (b.is_kinematic && b.velocity.magnitude() > 1e-6)
        || b.velocity.magnitude() > threshold
        || b.angular_velocity_rad().magnitude() > threshold
}

fn wake_body(bodies: &mut [SimBody], runtime: &mut PhysicsRuntime, idx: usize) {
    if let Some(b) = bodies.get_mut(idx) {
        if b.sleeping {
            b.sleeping = false;
            b.sleep_timer = 0.0;
            runtime.sleeping.remove(&b.entity);
            runtime.sleep_timers.remove(&b.entity);
        }
    }
}

fn remove_broken_joints(scene: &mut Scene, joints: &[JointData], broken: &BTreeSet<usize>) {
    if broken.is_empty() {
        return;
    }
    let mut by_owner: HashMap<Entity, BTreeSet<usize>> = HashMap::new();
    for &index in broken {
        if let Some(j) = joints.get(index) {
            by_owner.entry(j.owner).or_default().insert(j.slot);
        }
    }
    for (owner, slots) in by_owner {
        let Some(obj) = scene.get_mut(owner) else {
            continue;
        };
        let components = obj.remove_all::<Joint>();
        for (slot, joint) in components.into_iter().enumerate() {
            if !slots.contains(&slot) {
                obj.add(joint);
            }
        }
    }
}

fn zero_frozen_velocity(v: &mut Vec3, c: &RigidbodyConstraints) {
    if c.freeze_position_x {
        v.x = 0.0;
    }
    if c.freeze_position_y {
        v.y = 0.0;
    }
    if c.freeze_position_z {
        v.z = 0.0;
    }
}

fn zero_frozen_angular(v: &mut Vec3, c: &RigidbodyConstraints) {
    if c.freeze_rotation_x {
        v.x = 0.0;
    }
    if c.freeze_rotation_y {
        v.y = 0.0;
    }
    if c.freeze_rotation_z {
        v.z = 0.0;
    }
}

/// Advances the 3D simulation by `dt` seconds and writes transforms back to the scene.
/// Non-positive or non-finite `dt` is treated as zero (collisions and triggers are still
/// reported for the current configuration).
pub fn step_physics(
    scene: &mut Scene,
    settings: &PhysicsSettings,
    runtime: &mut PhysicsRuntime,
    dt: f32,
) -> PhysicsEvents {
    let dt = if dt.is_finite() && dt > 0.0 {
        dt.min(0.1)
    } else {
        0.0
    };
    let mut bodies: Vec<SimBody> = Vec::new();
    let mut body_index: HashMap<Entity, usize> = HashMap::new();
    let mut colliders: Vec<ColliderEntry> = Vec::new();

    // Gather rigid bodies.
    scene.walk(|entity, obj| {
        if !scene.is_active(entity) {
            return;
        }
        let Some(rb) = obj.get::<Rigidbody>() else {
            return;
        };
        let idx = bodies.len();
        body_index.insert(entity, idx);
        let position = scene.position(entity);
        let in_runtime = runtime.sleeping.contains(&entity);
        let last_pos = runtime.sleep_positions.get(&entity).copied();
        let threshold = settings.sleep_threshold.max(0.0);
        let velocity_active = rb.velocity.is_finite() && rb.velocity.magnitude() > threshold
            || rb.angular_velocity.is_finite()
                && rb.angular_velocity.magnitude() * DEG2RAD > threshold;
        let moved = last_pos
            .map(|p| (p - position).magnitude() > 1e-4)
            .unwrap_or(false);
        let sleeping = if rb.is_sleeping || in_runtime {
            rb.is_sleeping && !(velocity_active || moved)
        } else {
            false
        };
        if sleeping {
            runtime.sleeping.insert(entity);
        } else {
            runtime.sleeping.remove(&entity);
            // Preserve the accumulated low-energy timer across awake frames; reset it only
            // when the body is explicitly woken, moved or given a noticeable velocity.
            if velocity_active || moved || (in_runtime && !rb.is_sleeping) {
                runtime.sleep_timers.remove(&entity);
            }
        }
        let sleep_timer = runtime.sleep_timers.get(&entity).copied().unwrap_or(0.0);
        bodies.push(SimBody {
            entity,
            inv_mass: rb.inverse_mass(),
            position,
            rotation: scene.rotation(entity),
            velocity: if sleeping {
                Vec3::ZERO
            } else if rb.velocity.is_finite() {
                rb.velocity
            } else {
                Vec3::ZERO
            },
            angular_velocity: if sleeping {
                Vec3::ZERO
            } else if rb.angular_velocity.is_finite() {
                rb.angular_velocity
            } else {
                Vec3::ZERO
            },
            is_kinematic: rb.is_kinematic,
            use_gravity: rb.use_gravity,
            drag: rb.drag.max(0.0),
            angular_drag: rb.angular_drag.max(0.0),
            constraints: rb.constraints,
            supported: false,
            local_inv_inertia: Vec3::ZERO,
            sleeping,
            sleep_timer,
        });
    });

    // Gather colliders.
    scene.walk(|entity, obj| {
        if !scene.is_active(entity) {
            return;
        }
        let body = body_index.get(&entity).copied();
        let position = scene.position(entity);
        let rotation = scene.rotation(entity);
        let scale = scene.lossy_scale(entity);
        for collider in obj.all::<Collider>() {
            if !collider.enabled {
                continue;
            }
            colliders.push(ColliderEntry {
                entity,
                body,
                shape: collider.shape.clone(),
                local_center: collider.center,
                position,
                rotation,
                scale,
                is_trigger: collider.is_trigger,
                bounciness: collider.bounciness.clamp(0.0, 1.0),
                friction: collider.friction.max(0.0),
            });
        }
    });

    compute_inertias(&mut bodies, &colliders);

    // Gather joints before integration.
    let mut joints: Vec<JointData> = Vec::new();
    let mut joint_collision_modes: HashMap<(Entity, Entity), bool> = HashMap::new();
    scene.walk(|entity, obj| {
        if !scene.is_active(entity) {
            return;
        }
        let Some(a) = body_index.get(&entity).copied() else {
            return;
        };
        for (slot, joint) in obj.all::<Joint>().enumerate() {
            let Some(b) = body_index.get(&joint.connected_entity).copied() else {
                continue;
            };
            if a == b {
                continue;
            }
            let key = pair_key(entity, joint.connected_entity);
            let mode = joint_collision_modes.entry(key).or_insert(false);
            *mode |= joint.enable_collision;
            joints.push(JointData {
                a,
                b,
                owner: entity,
                slot,
                kind: joint.kind.clone(),
                anchor_a: joint.anchor,
                anchor_b: joint.connected_anchor,
                rest_length: joint.rest_length,
                break_force: joint.break_force,
            });
        }
    });

    // Gravity, damping, spring forces.
    for b in &mut bodies {
        if b.sleeping {
            continue;
        }
        let mut v = b.velocity;
        let mut w = b.angular_velocity;
        zero_frozen_velocity(&mut v, &b.constraints);
        zero_frozen_angular(&mut w, &b.constraints);
        if b.inv_mass > 0.0 && b.use_gravity {
            v += settings.gravity * dt;
        }
        if b.drag > 0.0 {
            v = v / (1.0 + b.drag * dt);
        }
        if b.angular_drag > 0.0 {
            w = w / (1.0 + b.angular_drag * dt);
        }
        b.velocity = v;
        b.angular_velocity = w;
    }
    // Wake a sleeping joint partner when the other connected body is moving.
    let joint_wake_threshold = settings.sleep_threshold.max(0.0);
    for j in &joints {
        let a_moving = bodies
            .get(j.a)
            .map(|b| body_is_moving(b, joint_wake_threshold))
            .unwrap_or(false);
        let b_moving = bodies
            .get(j.b)
            .map(|b| body_is_moving(b, joint_wake_threshold))
            .unwrap_or(false);
        if a_moving {
            wake_body(&mut bodies, runtime, j.b);
        }
        if b_moving {
            wake_body(&mut bodies, runtime, j.a);
        }
    }

    let mut broken_joints: BTreeSet<usize> = BTreeSet::new();
    if !joints.is_empty() {
        broken_joints.extend(apply_spring_forces(&mut bodies, &joints, dt));
    }

    // Integrate.
    for b in &mut bodies {
        if b.sleeping {
            continue;
        }
        let old_pos = b.position;
        let mut v = b.velocity;
        zero_frozen_velocity(&mut v, &b.constraints);
        b.velocity = v;
        let new_pos = old_pos + v * dt;
        b.position = Vec3::new(
            if b.constraints.freeze_position_x {
                old_pos.x
            } else {
                new_pos.x
            },
            if b.constraints.freeze_position_y {
                old_pos.y
            } else {
                new_pos.y
            },
            if b.constraints.freeze_position_z {
                old_pos.z
            } else {
                new_pos.z
            },
        );
        let mut w = b.angular_velocity;
        zero_frozen_angular(&mut w, &b.constraints);
        b.angular_velocity = w;
        if w != Vec3::ZERO {
            b.rotation = b.rotation.integrate(w, dt).normalized();
        }
    }

    // Narrow phase.
    let mut contacts: Vec<ContactData> = Vec::new();
    let mut contact_info: Vec<(Entity, Entity, Vec3, f32, Vec3)> = Vec::new();
    let mut current_triggers: BTreeSet<(Entity, Entity)> = BTreeSet::new();
    let mut current_collisions: BTreeSet<(Entity, Entity)> = BTreeSet::new();
    let mut next_group: usize = 0;
    let geoms: Vec<ColliderGeom> = colliders.iter().map(|c| c.geom(&bodies)).collect();
    let candidate_pairs = if settings.broad_phase {
        let bounds: Vec<BoundsState<3>> = geoms.iter().map(|g| g.bounds()).collect();
        let has_body: Vec<bool> = colliders.iter().map(|c| c.body.is_some()).collect();
        broadphase::candidate_pairs(&bounds, &has_body)
    } else {
        broadphase::all_pairs(colliders.len())
    };
    for (i, j) in candidate_pairs {
        let ca = &colliders[i];
        let cb = &colliders[j];
        if ca.entity == cb.entity {
            continue;
        }
        if ca.body.is_none() && cb.body.is_none() {
            continue;
        }
        let (lo, hi) = pair_key(ca.entity, cb.entity);
        if joint_collision_modes
            .get(&(lo, hi))
            .map(|enabled| !*enabled)
            .unwrap_or(false)
        {
            continue;
        }
        let is_trigger = ca.is_trigger || cb.is_trigger;
        // Parallel mesh faces get a speculative skin based on relative motion for this step,
        // so a flat mesh cannot skip across a flat mesh floor between frames.
        let relative_velocity = match (ca.body, cb.body) {
            (Some(a), Some(b)) => bodies[b].velocity - bodies[a].velocity,
            (Some(a), None) => -bodies[a].velocity,
            (None, Some(b)) => bodies[b].velocity,
            _ => Vec3::ZERO,
        };
        let skin = if matches!(
            (&geoms[i], &geoms[j]),
            (ColliderGeom::Mesh { .. }, ColliderGeom::Mesh { .. })
        ) {
            (relative_velocity.magnitude() * dt * 1.25 + 1e-3).min(0.5)
        } else {
            0.0
        };
        let relative_motion = relative_velocity * dt;
        let Some(manifold) =
            contact_geoms_manifold_with_skin(&geoms[i], &geoms[j], skin, relative_motion)
        else {
            continue;
        };
        // Orient the contacts from the lower entity id to the higher one.
        let swapped = ca.entity != lo;
        if is_trigger {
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
            let group = next_group;
            next_group += 1;
            for point in manifold.contacts {
                let gc = point.contact;
                let normal = if swapped { -gc.normal } else { gc.normal };
                contacts.push(ContactData {
                    a,
                    b,
                    normal,
                    penetration: gc.penetration,
                    point: gc.point,
                    bounciness: ca.bounciness.max(cb.bounciness),
                    friction: (ca.friction * cb.friction).sqrt().clamp(0.0, 1.0),
                    terrain: false,
                    parallel_crossing: point.parallel_crossing,
                    group,
                });
                contact_info.push((lo, hi, normal, gc.penetration, gc.point));
            }
        }
    }

    // Terrain heightfield ground contacts: sample the terrain below a rotated footprint manifold
    // (box corners, capsule cap bottoms, mesh vertices, sphere bottom) and feed every contact
    // point below the surface into the solver so corner/edge supports carry torque.
    for c in &colliders {
        let Some(body) = c.body else { continue };
        if c.is_trigger || bodies[body].inv_mass <= 0.0 || bodies[body].sleeping {
            continue;
        }
        let geom = c.geom(&bodies);
        for p in terrain_footprint_points(&geom) {
            if !p.is_finite() {
                continue;
            }
            let Some((_, ground_y, normal)) = crate::terrain::terrain_height_at(scene, p.x, p.z)
            else {
                continue;
            };
            if !ground_y.is_finite() || !normal.is_finite() {
                continue;
            }
            let n = if normal.sqr_magnitude() > 1e-10 {
                normal.normalized()
            } else {
                Vec3::UP
            };
            if n.y <= 0.0 {
                continue;
            }
            let penetration = ground_y - p.y;
            if penetration <= 0.0 || !penetration.is_finite() {
                continue;
            }
            contacts.push(ContactData {
                a: Some(body),
                b: None,
                normal: -n,
                penetration,
                point: Vec3::new(p.x, ground_y, p.z),
                bounciness: 0.0,
                friction: c.friction,
                terrain: true,
                parallel_crossing: false,
                group: 0,
            });
        }
    }

    // Wake sleeping bodies when an awake, moving body touches them.
    let wake_threshold = settings.sleep_threshold.max(0.0);
    for c in &contacts {
        let a_moving =
            c.a.map(|i| body_is_moving(&bodies[i], wake_threshold))
                .unwrap_or(false);
        let b_moving =
            c.b.map(|i| body_is_moving(&bodies[i], wake_threshold))
                .unwrap_or(false);
        if let Some(a) = c.a {
            if bodies[a].sleeping && b_moving {
                wake_body(&mut bodies, runtime, a);
            }
        }
        if let Some(b) = c.b {
            if bodies[b].sleeping && a_moving {
                wake_body(&mut bodies, runtime, b);
            }
        }
    }

    // Velocity solve with angular terms at the real contact point.
    let iterations = settings.solver_iterations.clamp(1, 32);
    for _ in 0..iterations {
        for c in &contacts {
            let ia = c.a.map(|i| bodies[i].effective_inv_mass()).unwrap_or(0.0);
            let ib = c.b.map(|i| bodies[i].effective_inv_mass()).unwrap_or(0.0);
            if ia + ib <= 0.0 {
                continue;
            }
            let ra =
                c.a.map(|i| c.point - bodies[i].position)
                    .unwrap_or(Vec3::ZERO);
            let rb =
                c.b.map(|i| c.point - bodies[i].position)
                    .unwrap_or(Vec3::ZERO);
            let ang_a_n =
                c.a.map(|i| {
                    c.normal
                        .dot(bodies[i].angular_response(ra.cross(c.normal)).cross(ra))
                })
                .unwrap_or(0.0);
            let ang_b_n =
                c.b.map(|i| {
                    c.normal
                        .dot(bodies[i].angular_response(rb.cross(c.normal)).cross(rb))
                })
                .unwrap_or(0.0);
            let denom_n = ia + ib + ang_a_n + ang_b_n;
            if !(denom_n.is_finite() && denom_n > 1e-9) {
                continue;
            }
            let va =
                c.a.map(|i| bodies[i].velocity_at(c.point))
                    .unwrap_or(Vec3::ZERO);
            let vb =
                c.b.map(|i| bodies[i].velocity_at(c.point))
                    .unwrap_or(Vec3::ZERO);
            let rv = vb - va;
            let vn = rv.dot(c.normal);
            let mut jn = 0.0;
            if vn < 0.0 {
                let e = if vn < -settings.restitution_threshold {
                    c.bounciness
                } else {
                    0.0
                };
                jn = -(1.0 + e) * vn / denom_n;
                if let Some(a) = c.a {
                    bodies[a].apply_impulse_at_point(-c.normal * jn, c.point);
                }
                if let Some(b) = c.b {
                    bodies[b].apply_impulse_at_point(c.normal * jn, c.point);
                }
            }
            // Friction (uses the updated relative velocity and angular response).
            let va2 =
                c.a.map(|i| bodies[i].velocity_at(c.point))
                    .unwrap_or(Vec3::ZERO);
            let vb2 =
                c.b.map(|i| bodies[i].velocity_at(c.point))
                    .unwrap_or(Vec3::ZERO);
            let rv2 = vb2 - va2;
            let vt = rv2 - c.normal * rv2.dot(c.normal);
            let vt_len = vt.magnitude();
            if vt_len > 1e-6 && jn > 0.0 {
                let t = vt / vt_len;
                let ang_a_t =
                    c.a.map(|i| t.dot(bodies[i].angular_response(ra.cross(t)).cross(ra)))
                        .unwrap_or(0.0);
                let ang_b_t =
                    c.b.map(|i| t.dot(bodies[i].angular_response(rb.cross(t)).cross(rb)))
                        .unwrap_or(0.0);
                let denom_t = ia + ib + ang_a_t + ang_b_t;
                if denom_t.is_finite() && denom_t > 1e-9 {
                    let jt = -(rv2.dot(t)) / denom_t;
                    let max_f = c.friction * jn;
                    let jt = jt.clamp(-max_f, max_f);
                    if let Some(a) = c.a {
                        bodies[a].apply_impulse_at_point(-t * jt, c.point);
                    }
                    if let Some(b) = c.b {
                        bodies[b].apply_impulse_at_point(t * jt, c.point);
                    }
                }
            }
        }
    }

    // Supported flags use every contact point, but skip speculative contacts that already
    // separate so resting damping cannot stop a slow mesh moving away from a floor.
    for c in &contacts {
        let va =
            c.a.map(|i| bodies[i].velocity_at(c.point))
                .unwrap_or(Vec3::ZERO);
        let vb =
            c.b.map(|i| bodies[i].velocity_at(c.point))
                .unwrap_or(Vec3::ZERO);
        if (vb - va).dot(c.normal) > 1e-5 {
            continue;
        }
        if let Some(a) = c.a {
            if -c.normal.y > 0.5 {
                bodies[a].supported = true;
            }
        }
        if let Some(b) = c.b {
            if c.normal.y > 0.5 {
                bodies[b].supported = true;
            }
        }
    }

    // Positional correction. Use only the deepest contact of each narrow-phase manifold so a
    // multi-point contact does not apply the same separation once per contact point.
    let percent = settings.position_correction.clamp(0.0, 1.0);
    let mut deepest: Vec<usize> = Vec::new();
    for (i, c) in contacts.iter().enumerate() {
        if c.terrain {
            continue;
        }
        if let Some(slot) = deepest.iter().position(|&j| contacts[j].group == c.group) {
            if c.penetration > contacts[deepest[slot]].penetration {
                deepest[slot] = i;
            }
        } else {
            deepest.push(i);
        }
    }
    for index in deepest {
        let c = &contacts[index];
        let ia = c.a.map(|i| bodies[i].effective_inv_mass()).unwrap_or(0.0);
        let ib = c.b.map(|i| bodies[i].effective_inv_mass()).unwrap_or(0.0);
        let sum = ia + ib;
        if sum <= 0.0 {
            continue;
        }
        let corr = if c.parallel_crossing {
            if percent <= 0.0 {
                continue;
            }
            // Zero-thickness faces that crossed this step return fully to the side they came
            // from, or tiny penetration can flip the spatial side on the next step.
            (c.penetration.max(0.0) + 1e-4) / sum
        } else {
            let slop = 0.0005;
            if c.penetration <= slop {
                continue;
            }
            (c.penetration - slop) * percent / sum
        };
        if let Some(a) = c.a {
            bodies[a].position -= c.normal * (corr * ia);
        }
        if let Some(b) = c.b {
            bodies[b].position += c.normal * (corr * ib);
        }
    }

    // Rigid joints after contacts.
    if !joints.is_empty() {
        broken_joints.extend(apply_rigid_joints(&mut bodies, &joints, 1.0, dt));
    }

    // Terrain positional correction: lift each body once by its deepest footprint contact so
    // a multi-corner manifold does not over-correct by the number of points.
    let mut terrain_lift: Vec<f32> = vec![0.0; bodies.len()];
    for c in &contacts {
        if !c.terrain {
            continue;
        }
        if let Some(a) = c.a {
            if c.penetration.is_finite() && c.penetration > terrain_lift[a] {
                terrain_lift[a] = c.penetration;
            }
        }
    }
    for (i, b) in bodies.iter_mut().enumerate() {
        if b.inv_mass <= 0.0 || b.sleeping {
            continue;
        }
        let lift = terrain_lift[i];
        if !lift.is_finite() || lift <= 0.0 {
            continue;
        }
        b.position.y += lift * percent.max(0.05);
        b.supported = true;
    }

    // Resting jitter damping.
    let threshold = settings.sleep_threshold.max(0.0);
    for b in &mut bodies {
        if b.inv_mass > 0.0 && b.supported {
            if b.velocity.magnitude() < threshold {
                b.velocity = Vec3::ZERO;
            }
            if b.angular_velocity_rad().magnitude() < threshold {
                b.angular_velocity = Vec3::ZERO;
            }
        }
    }

    // Automatic sleeping: low-energy supported bodies sleep after `sleep_delay` seconds.
    let sleep_delay = settings.sleep_delay;
    let mut alive_entities: BTreeSet<Entity> = BTreeSet::new();
    for b in &mut bodies {
        alive_entities.insert(b.entity);
        if !b.sleeping && b.inv_mass > 0.0 {
            let low = b.velocity.magnitude() <= threshold
                && b.angular_velocity_rad().magnitude() <= threshold;
            if low && b.supported && dt > 0.0 && sleep_delay.is_finite() && sleep_delay > 0.0 {
                b.sleep_timer += dt;
                if b.sleep_timer >= sleep_delay {
                    b.sleeping = true;
                    b.velocity = Vec3::ZERO;
                    b.angular_velocity = Vec3::ZERO;
                }
            } else {
                b.sleep_timer = 0.0;
            }
        }
        runtime.sleep_positions.insert(b.entity, b.position);
        if b.sleeping {
            runtime.sleeping.insert(b.entity);
            runtime.sleep_timers.remove(&b.entity);
        } else {
            runtime.sleeping.remove(&b.entity);
            if b.sleep_timer > 0.0 {
                runtime.sleep_timers.insert(b.entity, b.sleep_timer);
            } else {
                runtime.sleep_timers.remove(&b.entity);
            }
        }
    }
    runtime.sleeping.retain(|e| alive_entities.contains(e));
    runtime
        .sleep_timers
        .retain(|e, _| alive_entities.contains(e));
    runtime
        .sleep_positions
        .retain(|e, _| alive_entities.contains(e));

    // Build events using the real contact points computed by narrow phase.
    let mut events = PhysicsEvents::default();
    let mut contacts_by_pair: HashMap<(Entity, Entity), Vec<super::Contact>> = HashMap::new();
    for (lo, hi, normal, penetration, point) in &contact_info {
        contacts_by_pair
            .entry((*lo, *hi))
            .or_default()
            .push(super::Contact {
                entity_a: *lo,
                entity_b: *hi,
                point: *point,
                normal: *normal,
                penetration: *penetration,
            });
    }
    let make_collision = |lo: Entity, hi: Entity, contacts: Vec<super::Contact>| -> Collision {
        let name_of = |e: Entity| {
            scene
                .get(e)
                .map(|o| o.name.clone())
                .unwrap_or_else(|| format!("Entity {e}"))
        };
        let rel = match (
            bodies.iter().find(|b| b.entity == lo),
            bodies.iter().find(|b| b.entity == hi),
        ) {
            (Some(a), Some(b)) => b.velocity - a.velocity,
            (Some(a), None) => -a.velocity,
            (None, Some(b)) => b.velocity,
            (None, None) => Vec3::ZERO,
        };
        Collision {
            entity: lo,
            entity_name: name_of(lo),
            other: hi,
            other_name: name_of(hi),
            contacts,
            relative_velocity: rel,
        }
    };
    for ((lo, hi), cs) in &contacts_by_pair {
        if !runtime.prev_collisions.contains(&(*lo, *hi)) {
            events
                .collision_enters
                .push(make_collision(*lo, *hi, cs.clone()));
        } else {
            events
                .collision_stays
                .push(make_collision(*lo, *hi, cs.clone()));
        }
    }
    for pair in &runtime.prev_collisions {
        if !current_collisions.contains(pair) {
            events
                .collision_exits
                .push(make_collision(pair.0, pair.1, Vec::new()));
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

    remove_broken_joints(scene, &joints, &broken_joints);

    // Write back transforms, velocities and sleep state.
    for b in &bodies {
        scene.set_position(b.entity, b.position);
        scene.set_rotation(b.entity, b.rotation);
        if let Some(obj) = scene.get_mut(b.entity) {
            if let Some(rb) = obj.get_mut::<Rigidbody>() {
                rb.velocity = b.velocity;
                rb.angular_velocity = b.angular_velocity;
                rb.is_sleeping = b.sleeping;
            }
        }
    }
    events
}
