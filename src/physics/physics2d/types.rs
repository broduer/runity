//! 2D physics settings, collision events and per-step runtime state.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::core::Entity;
use crate::math::Vec2;

use crate::physics::world::ColliderPair;

/// Global settings for [`step_physics2d`](crate::physics::step_physics2d).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Physics2DSettings {
    /// Acceleration applied to dynamic bodies in world units per second squared (default
    /// `(0.0, -9.81)`).
    pub gravity: Vec2,
    /// Number of impulse solver iterations per step, clamped to `1..=32` when stepping.
    pub solver_iterations: u32,
    /// Fraction of penetration resolved per step, clamped to `0.0..=1.0` (default `0.8`).
    pub position_correction: f32,
    /// Minimum closing speed along the contact normal needed to apply restitution; slower
    /// impacts do not bounce.
    pub restitution_threshold: f32,
    /// Use the deterministic sweep-and-prune broad phase before exact narrowing tests
    /// (default `true`). Set to `false` to test every collider pair, which gives identical
    /// contacts but is much slower on large levels.
    #[serde(default = "default_broad_phase")]
    pub broad_phase: bool,
}

fn default_broad_phase() -> bool {
    true
}

impl Default for Physics2DSettings {
    fn default() -> Self {
        Self {
            gravity: Vec2::new(0.0, -9.81),
            solver_iterations: 8,
            position_correction: 0.8,
            restitution_threshold: 1.0,
            broad_phase: true,
        }
    }
}

/// Contact data for a collision between two 2D colliders in a physics step.
#[derive(Clone, Debug, PartialEq)]
pub struct Collision2D {
    /// Entity that receives the event. Solver events use the lower entity id of the pair;
    /// [`Collision2D::for_entity`] returns a view with the requested entity here.
    pub entity: Entity,
    /// Display name captured for `entity`, or `Entity <id>` when that entity no longer exists.
    pub entity_name: String,
    /// The other entity in the pair (the higher entity id in solver events).
    pub other: Entity,
    /// Display name captured for `other`, or `Entity <id>` when that entity no longer exists.
    pub other_name: String,
    /// Contact normal pointing from `entity` toward `other`.
    pub normal: Vec2,
    /// World-space XY contact point (zero for exit events).
    pub point: Vec2,
    /// Overlap depth along `normal` in world units (zero for exit events).
    pub penetration: f32,
    /// Velocity of `other` minus velocity of `entity`.
    pub relative_velocity: Vec2,
}

impl Collision2D {
    /// Returns the contact oriented for `entity`. If `entity` matches [`Collision2D::entity`],
    /// this returns a clone; otherwise the sides and their names swap (the requested entity is
    /// stored in `entity`, the old `entity` in `other`), and `normal` and `relative_velocity`
    /// are negated.
    pub fn for_entity(&self, entity: Entity) -> Collision2D {
        if entity == self.entity {
            self.clone()
        } else {
            Collision2D {
                entity,
                entity_name: self.other_name.clone(),
                other: self.entity,
                other_name: self.entity_name.clone(),
                normal: -self.normal,
                point: self.point,
                penetration: self.penetration,
                relative_velocity: -self.relative_velocity,
            }
        }
    }
}

/// Collision and trigger events produced by one [`step_physics2d`](crate::physics::step_physics2d) call.
#[derive(Clone, Debug, Default)]
pub struct Physics2DEvents {
    /// Contacts that began in this step.
    pub collision_enters: Vec<Collision2D>,
    /// Contacts that persisted from the previous step.
    pub collision_stays: Vec<Collision2D>,
    /// Contacts from the previous step that ended; `normal` is `Vec2::UP`, `point` is
    /// `Vec2::ZERO`, and `penetration` is `0.0`.
    pub collision_exits: Vec<Collision2D>,
    /// Trigger overlaps that began in this step, stored as ordered entity pairs.
    pub trigger_enters: Vec<ColliderPair>,
    /// Trigger overlaps that persisted from the previous step.
    pub trigger_stays: Vec<ColliderPair>,
    /// Trigger overlaps that ended since the previous step.
    pub trigger_exits: Vec<ColliderPair>,
}

impl Physics2DEvents {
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

/// Per-step persistent state for [`step_physics2d`](crate::physics::step_physics2d), used to detect enter, stay and exit events.
#[derive(Clone, Debug, Default)]
pub struct Physics2DRuntime {
    /// Entity pairs (ordered by entity id) that were in contact during the previous step.
    pub prev_collisions: BTreeSet<(Entity, Entity)>,
    /// Entity pairs (ordered by entity id) whose triggers overlapped during the previous step.
    pub prev_triggers: BTreeSet<(Entity, Entity)>,
}
