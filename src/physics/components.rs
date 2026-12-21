//! Physics component data.

use std::any::Any;
use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::core::{Component, Entity};
use crate::math::Vec3;

/// Per-axis flags that freeze position or rotation of a [`Rigidbody`].
///
/// Frozen position axes have their velocity zeroed and keep their old coordinate during
/// integration; frozen rotation axes have their angular velocity zeroed before integration.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RigidbodyConstraints {
    /// Holds the X position and zeroes linear velocity along X when `true`.
    pub freeze_position_x: bool,
    /// Holds the Y position and zeroes linear velocity along Y when `true`.
    pub freeze_position_y: bool,
    /// Holds the Z position and zeroes linear velocity along Z when `true`.
    pub freeze_position_z: bool,
    /// Stops rotation about the X axis when `true`.
    pub freeze_rotation_x: bool,
    /// Stops rotation about the Y axis when `true`.
    pub freeze_rotation_y: bool,
    /// Stops rotation about the Z axis when `true`.
    pub freeze_rotation_z: bool,
}

impl RigidbodyConstraints {
    /// Returns constraints with no axes frozen.
    pub fn none() -> Self {
        Self::default()
    }

    /// Returns constraints that freeze position on all three axes (rotation stays free).
    pub fn freeze_position() -> Self {
        Self {
            freeze_position_x: true,
            freeze_position_y: true,
            freeze_position_z: true,
            ..Self::default()
        }
    }

    /// Returns constraints that freeze rotation on all three axes (position stays free).
    pub fn freeze_rotation() -> Self {
        Self {
            freeze_rotation_x: true,
            freeze_rotation_y: true,
            freeze_rotation_z: true,
            ..Self::default()
        }
    }

    /// Returns constraints that freeze both position and rotation on all axes.
    pub fn freeze_all() -> Self {
        Self {
            freeze_position_x: true,
            freeze_position_y: true,
            freeze_position_z: true,
            freeze_rotation_x: true,
            freeze_rotation_y: true,
            freeze_rotation_z: true,
        }
    }

    /// Returns constraints that freeze position on the X and Y axes.
    pub fn freeze_position_xy() -> Self {
        Self {
            freeze_position_x: true,
            freeze_position_y: true,
            ..Self::default()
        }
    }

    /// Returns constraints that freeze position on the X and Z axes.
    pub fn freeze_position_xz() -> Self {
        Self {
            freeze_position_x: true,
            freeze_position_z: true,
            ..Self::default()
        }
    }
}

/// Rigidbody component that makes an object participate in 3D physics simulation.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Rigidbody {
    /// Mass in kilograms. Non-positive masses behave as infinite mass.
    pub mass: f32,
    /// Linear damping (0 = none).
    pub drag: f32,
    /// Angular damping (0 = none).
    pub angular_drag: f32,
    /// Whether `PhysicsSettings::gravity` accelerates this body; only applies to bodies with
    /// positive inverse mass.
    pub use_gravity: bool,
    /// Kinematic bodies have zero inverse mass: gravity, contacts and joints do not push them,
    /// but their own velocity still integrates. Use this for script-driven movers.
    pub is_kinematic: bool,
    /// World-space linear velocity in units per second.
    pub velocity: Vec3,
    /// World-space angular velocity in degrees per second.
    pub angular_velocity: Vec3,
    /// Per-axis freeze flags applied to velocity and integration.
    pub constraints: RigidbodyConstraints,
    /// True while the body is asleep. Sleeping bodies keep their pose and ignore forces until
    /// an impact, a velocity change or a position change wakes them. Defaults to `false`.
    #[serde(default)]
    pub is_sleeping: bool,
}

impl Default for Rigidbody {
    fn default() -> Self {
        Self {
            mass: 1.0,
            drag: 0.0,
            angular_drag: 0.05,
            use_gravity: true,
            is_kinematic: false,
            velocity: Vec3::ZERO,
            angular_velocity: Vec3::ZERO,
            constraints: RigidbodyConstraints::default(),
            is_sleeping: false,
        }
    }
}

impl Rigidbody {
    /// Creates a dynamic body with the given mass; non-positive masses behave as infinite mass.
    pub fn dynamic(mass: f32) -> Self {
        Self {
            mass,
            ..Self::default()
        }
    }

    /// Creates a kinematic body with gravity disabled and zero inverse mass.
    pub fn kinematic() -> Self {
        Self {
            is_kinematic: true,
            use_gravity: false,
            ..Self::default()
        }
    }

    /// Sets the initial world-space linear velocity in units per second and returns the body.
    pub fn with_velocity(mut self, velocity: Vec3) -> Self {
        self.velocity = velocity;
        self
    }

    /// Sets the initial world-space angular velocity in degrees per second and returns the body.
    pub fn with_angular_velocity(mut self, angular_velocity: Vec3) -> Self {
        self.angular_velocity = angular_velocity;
        self
    }

    /// Sets the freeze constraints and returns the body.
    pub fn with_constraints(mut self, constraints: RigidbodyConstraints) -> Self {
        self.constraints = constraints;
        self
    }

    /// Returns `1 / mass` for a non-kinematic body with finite positive mass, otherwise `0.0`
    /// (infinite mass).
    pub fn inverse_mass(&self) -> f32 {
        if self.is_kinematic || self.mass <= 0.0 || !self.mass.is_finite() {
            0.0
        } else {
            1.0 / self.mass
        }
    }
}

crate::impl_component!(Rigidbody, "Rigidbody");

/// Shape of a 3D collider in local space, used for contacts, overlaps and raycasts.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum ColliderShape {
    /// Sphere centered on the collider center.
    Sphere {
        /// Local radius, scaled by the largest absolute axis scale of the object.
        radius: f32,
    },
    /// Axis-aligned box in local space, rotated and scaled by the object transform.
    Box {
        /// Full extents `(x, y, z)` in local units.
        size: Vec3,
    },
    /// Capsule aligned with local Y, with hemispherical caps.
    ///
    /// `height` is the total height including both caps.
    Capsule {
        /// Radius of the cylindrical body and caps in local units, scaled by the larger of the
        /// X and Z scales.
        radius: f32,
        /// Total height including both hemispherical caps, along local Y.
        height: f32,
    },
    /// Infinite plane at the collider center with normal along the object's local +Y.
    Plane,
    /// Triangle mesh in local space. Raycasts test the exact triangles. Contacts use exact
    /// triangles against spheres, capsules, planes and boxes; mesh-versus-mesh contacts test
    /// triangle-triangle intersections and build a small up-to-four-point manifold from
    /// projected overlap boundary points or intersection segment endpoints.
    Mesh {
        /// Local-space triangle vertices.
        vertices: Vec<Vec3>,
        /// Triangle indices into `vertices`; each group of three is one triangle.
        indices: Vec<u32>,
    },
}

impl ColliderShape {
    /// Creates a sphere shape with the absolute radius clamped to at least `1e-4`.
    pub fn sphere(radius: f32) -> Self {
        ColliderShape::Sphere {
            radius: radius.abs().max(1e-4),
        }
    }

    /// Creates a box shape with each absolute extent clamped to at least `1e-4`.
    pub fn box_shape(size: Vec3) -> Self {
        ColliderShape::Box {
            size: Vec3::new(
                size.x.abs().max(1e-4),
                size.y.abs().max(1e-4),
                size.z.abs().max(1e-4),
            ),
        }
    }

    /// Creates a capsule shape along local Y; radius is clamped to at least `1e-4` and height
    /// to at least twice the radius.
    pub fn capsule(radius: f32, height: f32) -> Self {
        let r = radius.abs().max(1e-4);
        ColliderShape::Capsule {
            radius: r,
            height: height.abs().max(r * 2.0),
        }
    }

    /// Creates a triangle-mesh shape from local-space vertices and triangle index triples.
    pub fn mesh(vertices: Vec<Vec3>, indices: Vec<u32>) -> Self {
        ColliderShape::Mesh { vertices, indices }
    }

    /// Local-space axis-aligned bounds (center, half extents) for each shape.
    pub fn local_bounds(&self) -> (Vec3, Vec3) {
        match self {
            ColliderShape::Sphere { radius } => (Vec3::ZERO, Vec3::splat(*radius)),
            ColliderShape::Box { size } => (Vec3::ZERO, *size * 0.5),
            ColliderShape::Capsule { radius, height } => {
                (Vec3::ZERO, Vec3::new(*radius, height * 0.5, *radius))
            }
            ColliderShape::Plane => (Vec3::ZERO, Vec3::new(f32::INFINITY, 0.0, f32::INFINITY)),
            ColliderShape::Mesh { vertices, .. } => {
                if vertices.is_empty() {
                    return (Vec3::ZERO, Vec3::ZERO);
                }
                let mut min = Vec3::splat(f32::INFINITY);
                let mut max = Vec3::splat(f32::NEG_INFINITY);
                for v in vertices {
                    if v.is_finite() {
                        min = min.min(*v);
                        max = max.max(*v);
                    }
                }
                if !min.is_finite() || !max.is_finite() {
                    (Vec3::ZERO, Vec3::ZERO)
                } else {
                    ((min + max) * 0.5, (max - min) * 0.5)
                }
            }
        }
    }
}

/// Collider component that gives an object a physical shape for contacts, triggers and queries.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Collider {
    /// Shape and local size of the collider.
    pub shape: ColliderShape,
    /// Local-space offset from the object's transform origin.
    pub center: Vec3,
    /// When `true`, overlaps only raise trigger events and produce no physical contact.
    pub is_trigger: bool,
    /// Disabled colliders are skipped by the simulation and by scene queries.
    pub enabled: bool,
    /// Restitution in 0..=1.
    pub bounciness: f32,
    /// Coulomb friction coefficient (0..=1 typical).
    pub friction: f32,
}

impl Default for Collider {
    fn default() -> Self {
        Self {
            shape: ColliderShape::Box { size: Vec3::ONE },
            center: Vec3::ZERO,
            is_trigger: false,
            enabled: true,
            bounciness: 0.0,
            friction: 0.4,
        }
    }
}

impl Collider {
    /// Creates an enabled, non-trigger collider with the given shape, zero center, zero
    /// bounciness and friction 0.4.
    pub fn new(shape: ColliderShape) -> Self {
        Self {
            shape,
            ..Self::default()
        }
    }

    /// Creates a spherical collider; see [`ColliderShape::sphere`].
    pub fn sphere(radius: f32) -> Self {
        Self::new(ColliderShape::sphere(radius))
    }

    /// Creates a box collider; see [`ColliderShape::box_shape`].
    pub fn box_collider(size: Vec3) -> Self {
        Self::new(ColliderShape::box_shape(size))
    }

    /// Creates a capsule collider; see [`ColliderShape::capsule`].
    pub fn capsule(radius: f32, height: f32) -> Self {
        Self::new(ColliderShape::capsule(radius, height))
    }

    /// Creates an infinite plane collider at the collider center with normal along local +Y.
    pub fn plane() -> Self {
        Self::new(ColliderShape::Plane)
    }

    /// Creates a triangle-mesh collider; see [`ColliderShape::mesh`].
    pub fn mesh(vertices: Vec<Vec3>, indices: Vec<u32>) -> Self {
        Self::new(ColliderShape::mesh(vertices, indices))
    }

    /// Marks the collider as a trigger and returns it.
    pub fn trigger(mut self) -> Self {
        self.is_trigger = true;
        self
    }

    /// Sets the local-space center offset and returns the collider.
    pub fn with_center(mut self, center: Vec3) -> Self {
        self.center = center;
        self
    }

    /// Sets restitution clamped to `0..=1` and returns the collider.
    pub fn with_bounciness(mut self, bounciness: f32) -> Self {
        self.bounciness = bounciness.clamp(0.0, 1.0);
        self
    }

    /// Sets the friction coefficient clamped to at least `0` and returns the collider.
    pub fn with_friction(mut self, friction: f32) -> Self {
        self.friction = friction.max(0.0);
        self
    }
}

crate::impl_component!(Collider, "Collider");

/// Constraint type that a [`Joint`] applies between two rigid bodies.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum JointKind {
    /// Applies spring/damper force toward `rest_length`, clamped to
    /// `min_distance..=max_distance`.
    Spring {
        /// Spring stiffness (`k`); larger values pull harder toward the rest length.
        spring: f32,
        /// Damping coefficient that resists relative velocity along the spring axis.
        damper: f32,
        /// Lower distance bound in world units; `rest_length` is clamped up to this value.
        min_distance: f32,
        /// Upper distance bound in world units; `rest_length` is clamped down to this value.
        max_distance: f32,
    },
    /// Keeps the anchors at a fixed distance.
    Distance,
    /// Keeps the anchors coincident, aligns relative orientation, and cancels relative linear
    /// and angular velocity.
    Fixed,
    /// Hinge keeping the anchors coincident. Rotation is allowed only around `axis` (in the
    /// owning body's local space); relative angular velocity perpendicular to the axis is
    /// cancelled and orientation error perpendicular to the axis is removed by the solver.
    Hinge {
        /// Hinge axis in the owning body's local space; normalized when the joint is built.
        axis: Vec3,
    },
}

/// Connects the rigid body on this entity to the rigid body on `connected_entity`.
///
/// The joint is active only while both entities exist, are active and have [`Rigidbody`]
/// components.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Joint {
    /// Entity of the other rigid body connected by this joint.
    pub connected_entity: Entity,
    /// Constraint applied between the two bodies.
    pub kind: JointKind,
    /// Local anchor on this object.
    pub anchor: Vec3,
    /// Local anchor on the connected object.
    pub connected_anchor: Vec3,
    /// Natural length for Spring/Distance joints (world units).
    pub rest_length: f32,
    /// Force at which the joint breaks, in newtons. `0` (the default) means unbreakable. When
    /// the solver force exceeds this value, the joint component is removed from its entity.
    pub break_force: f32,
    /// Whether the connected bodies may collide with each other. When `false` the solver skips
    /// solid contacts and trigger events between the two entities.
    pub enable_collision: bool,
}

impl Joint {
    fn base(connected_entity: Entity, kind: JointKind, rest_length: f32) -> Self {
        Self {
            connected_entity,
            kind,
            anchor: Vec3::ZERO,
            connected_anchor: Vec3::ZERO,
            rest_length,
            break_force: 0.0,
            enable_collision: false,
        }
    }

    /// Creates an unlimited spring joint; negative stiffness and damping are clamped to 0.
    pub fn spring(connected_entity: Entity, spring: f32, damper: f32, rest_length: f32) -> Self {
        Self::base(
            connected_entity,
            JointKind::Spring {
                spring: spring.max(0.0),
                damper: damper.max(0.0),
                min_distance: 0.0,
                max_distance: f32::INFINITY,
            },
            rest_length,
        )
    }

    /// Creates a spring joint limited to `min_distance..=max_distance`.
    ///
    /// The bounds are reordered so the smaller value is the minimum, negative stiffness and
    /// damping are clamped to 0, and the solver clamps `rest_length` to the final bounds.
    pub fn spring_limited(
        connected_entity: Entity,
        spring: f32,
        damper: f32,
        rest_length: f32,
        min_distance: f32,
        max_distance: f32,
    ) -> Self {
        Self::base(
            connected_entity,
            JointKind::Spring {
                spring: spring.max(0.0),
                damper: damper.max(0.0),
                min_distance: min_distance.min(max_distance),
                max_distance: max_distance.max(min_distance),
            },
            rest_length,
        )
    }

    /// Creates a joint that keeps the anchors `distance` apart; negative values are clamped
    /// to 0.
    pub fn distance(connected_entity: Entity, distance: f32) -> Self {
        Self::base(connected_entity, JointKind::Distance, distance.max(0.0))
    }

    /// Creates a joint that keeps the anchors coincident, aligns the connected body's
    /// orientation with this body, and cancels relative linear and angular velocity.
    pub fn fixed(connected_entity: Entity) -> Self {
        Self::base(connected_entity, JointKind::Fixed, 0.0)
    }

    /// Creates a hinge that keeps the anchors coincident, aligns the connected body's
    /// orientation around `axis` (local to the owning body), and allows rotation only around
    /// that axis. A zero or non-finite axis falls back to local +Y.
    pub fn hinge(connected_entity: Entity, axis: Vec3) -> Self {
        let axis = if axis.is_finite() {
            axis.normalized()
        } else {
            Vec3::ZERO
        };
        let axis = if axis == Vec3::ZERO { Vec3::UP } else { axis };
        Self::base(connected_entity, JointKind::Hinge { axis }, 0.0)
    }

    /// Sets the local-space anchors on this object and the connected object and returns the
    /// joint.
    pub fn with_anchors(mut self, anchor: Vec3, connected_anchor: Vec3) -> Self {
        self.anchor = anchor;
        self.connected_anchor = connected_anchor;
        self
    }

    /// Sets the break force in newtons and returns the joint. Negative or non-finite values
    /// become `0`, which means unbreakable.
    pub fn with_break_force(mut self, break_force: f32) -> Self {
        self.break_force = if break_force.is_finite() {
            break_force.max(0.0)
        } else {
            0.0
        };
        self
    }

    /// Enables or disables collisions between the connected bodies and returns the joint.
    pub fn with_collision(mut self, enable_collision: bool) -> Self {
        self.enable_collision = enable_collision;
        self
    }
}

#[typetag::serde(name = "Joint")]
impl Component for Joint {
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
    fn into_any(self: Box<Self>) -> Box<dyn Any> {
        self
    }
    fn clone_box(&self) -> Box<dyn Component> {
        Box::new(self.clone())
    }
    fn type_name(&self) -> &'static str {
        "Joint"
    }
    fn remap_entities(&mut self, map: &HashMap<Entity, Entity>) {
        if let Some(n) = map.get(&self.connected_entity) {
            self.connected_entity = *n;
        }
    }
}

/// Global settings that control the 3D physics step.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PhysicsSettings {
    /// World-space gravitational acceleration in units per second squared (default
    /// `(0.0, -9.81, 0.0)`).
    pub gravity: Vec3,
    /// Number of sequential-impulse solver iterations per step, clamped to `1..=32` when
    /// stepping (default `8`).
    pub solver_iterations: u32,
    /// Fraction of penetration corrected per step, clamped to `0..=1` when stepping (default
    /// `0.8`).
    pub position_correction: f32,
    /// Impacts slower than this do not bounce.
    pub restitution_threshold: f32,
    /// Linear speed threshold in units per second below which a supported body counts as
    /// low-energy and is zeroed to remove jitter.
    pub sleep_threshold: f32,
    /// Seconds a low-energy body must stay below the sleep thresholds before it sleeps.
    /// `0` or a non-finite value disables automatic sleeping.
    pub sleep_delay: f32,
    /// Use the deterministic sweep-and-prune broad phase before exact narrowing tests
    /// (default `true`). Set to `false` to test every collider pair, which gives identical
    /// contacts but is much slower on large levels.
    pub broad_phase: bool,
}

impl Default for PhysicsSettings {
    fn default() -> Self {
        Self {
            gravity: Vec3::new(0.0, -9.81, 0.0),
            solver_iterations: 8,
            position_correction: 0.8,
            restitution_threshold: 1.0,
            sleep_threshold: 0.01,
            sleep_delay: 0.5,
            broad_phase: true,
        }
    }
}
