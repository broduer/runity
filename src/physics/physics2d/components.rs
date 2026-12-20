//! 2D rigid bodies and colliders.

use serde::{Deserialize, Serialize};

use crate::math::Vec2;

/// How a 2D rigid body is moved by the physics step.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BodyType2D {
    /// Moved by gravity, velocities, collisions and constraints.
    Dynamic,
    /// Moved by its velocity while ignoring gravity, impulses and rotation from the step.
    Kinematic,
    /// Ignores gravity and collision impulses; keep its velocity at zero to hold it in place.
    Static,
}

/// Per-axis motion locks applied to a [`Rigidbody2D`] during the physics step.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RigidbodyConstraints2D {
    /// Freezes translation along world X; integration zeroes X velocity and skips X position
    /// updates.
    pub freeze_position_x: bool,
    /// Freezes translation along world Y; integration zeroes Y velocity and skips Y position
    /// updates.
    pub freeze_position_y: bool,
    /// Freezes rotation around Z; integration zeroes angular velocity and skips angle updates.
    pub freeze_rotation: bool,
}

impl RigidbodyConstraints2D {
    /// Returns constraints with no axes frozen.
    pub fn none() -> Self {
        Self::default()
    }
    /// Returns constraints that freeze translation on both axes and rotation.
    pub fn freeze_all() -> Self {
        Self {
            freeze_position_x: true,
            freeze_position_y: true,
            freeze_rotation: true,
        }
    }
    /// Returns constraints that freeze rotation only.
    pub fn freeze_rotation() -> Self {
        Self {
            freeze_rotation: true,
            ..Self::default()
        }
    }
}

/// 2D rigid body component simulated in the XY plane.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Rigidbody2D {
    /// Mass in kilograms for dynamic bodies; non-positive or non-finite values give zero inverse
    /// mass.
    pub mass: f32,
    /// Linear drag coefficient; larger values slow the body faster (`0.0` disables drag).
    pub drag: f32,
    /// Angular drag coefficient around Z (`0.05` by default; `0.0` disables angular drag).
    pub angular_drag: f32,
    /// Multiplier on [`Physics2DSettings::gravity`](crate::physics::Physics2DSettings::gravity) for
    /// dynamic bodies (`1.0` = full gravity).
    pub gravity_scale: f32,
    /// How the body is moved and whether it responds to forces and impulses.
    pub body_type: BodyType2D,
    /// Linear velocity in world units per second.
    pub velocity: Vec2,
    /// Degrees per second around +Z.
    pub angular_velocity: f32,
    /// Per-axis motion locks applied during integration.
    pub constraints: RigidbodyConstraints2D,
}

impl Default for Rigidbody2D {
    fn default() -> Self {
        Self {
            mass: 1.0,
            drag: 0.0,
            angular_drag: 0.05,
            gravity_scale: 1.0,
            body_type: BodyType2D::Dynamic,
            velocity: Vec2::ZERO,
            angular_velocity: 0.0,
            constraints: RigidbodyConstraints2D::default(),
        }
    }
}

impl Rigidbody2D {
    /// Creates a dynamic body with the given mass and otherwise default settings.
    pub fn dynamic(mass: f32) -> Self {
        Self {
            mass,
            ..Self::default()
        }
    }

    /// Creates a kinematic body with default settings.
    pub fn kinematic() -> Self {
        Self {
            body_type: BodyType2D::Kinematic,
            ..Self::default()
        }
    }

    /// Sets the linear velocity and returns the body.
    pub fn with_velocity(mut self, velocity: Vec2) -> Self {
        self.velocity = velocity;
        self
    }

    /// Returns `1.0 / mass` for dynamic bodies with positive finite mass, and `0.0` otherwise.
    pub fn inverse_mass(&self) -> f32 {
        if self.body_type == BodyType2D::Dynamic && self.mass > 0.0 && self.mass.is_finite() {
            1.0 / self.mass
        } else {
            0.0
        }
    }
}

crate::impl_component!(Rigidbody2D, "Rigidbody2D");

/// Shape of a 2D collider in local space, before the owning object's transform and collider
/// offset.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Collider2DShape {
    /// Circle with the given radius in local units.
    Circle {
        /// Radius in local units.
        radius: f32,
    },
    /// Rectangle before rotation, defined by its full width and height.
    Box {
        /// Full width (X) and height (Y) in local units.
        size: Vec2,
    },
}

impl Collider2DShape {
    /// Creates a circle shape. The radius uses its absolute value and is clamped to at least
    /// `1e-4`.
    pub fn circle(radius: f32) -> Self {
        Collider2DShape::Circle {
            radius: radius.abs().max(1e-4),
        }
    }

    /// Creates a box shape. Each size component uses its absolute value and is clamped to at
    /// least `1e-4`.
    pub fn box_shape(size: Vec2) -> Self {
        Collider2DShape::Box {
            size: Vec2::new(size.x.abs().max(1e-4), size.y.abs().max(1e-4)),
        }
    }
}

/// 2D collider component attached to a GameObject in the XY plane.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Collider2D {
    /// Geometry tested against other colliders.
    pub shape: Collider2DShape,
    /// Local offset of the shape from the object's origin.
    pub offset: Vec2,
    /// When `true`, overlaps produce trigger events but no collision response.
    pub is_trigger: bool,
    /// When `false`, the collider is ignored by the physics step and queries.
    pub enabled: bool,
    /// Restitution in `0.0..=1.0` (`0` = no bounce, `1` = perfectly elastic); the higher value of
    /// the two colliders is used.
    pub bounciness: f32,
    /// Surface friction coefficient; the contact solver uses the geometric mean of both
    /// colliders, clamped to `1.0`.
    pub friction: f32,
}

impl Default for Collider2D {
    fn default() -> Self {
        Self {
            shape: Collider2DShape::Box { size: Vec2::ONE },
            offset: Vec2::ZERO,
            is_trigger: false,
            enabled: true,
            bounciness: 0.0,
            friction: 0.4,
        }
    }
}

impl Collider2D {
    /// Creates a collider with a [`Collider2DShape::circle`] shape and default settings.
    pub fn circle(radius: f32) -> Self {
        Self {
            shape: Collider2DShape::circle(radius),
            ..Self::default()
        }
    }

    /// Creates a collider with a [`Collider2DShape::box_shape`] shape and default settings.
    pub fn box_collider(size: Vec2) -> Self {
        Self {
            shape: Collider2DShape::box_shape(size),
            ..Self::default()
        }
    }

    /// Marks the collider as a trigger and returns it.
    pub fn trigger(mut self) -> Self {
        self.is_trigger = true;
        self
    }

    /// Sets the local shape offset and returns the collider.
    pub fn with_offset(mut self, offset: Vec2) -> Self {
        self.offset = offset;
        self
    }

    /// Sets restitution, clamped to `0.0..=1.0`, and returns the collider.
    pub fn with_bounciness(mut self, bounciness: f32) -> Self {
        self.bounciness = bounciness.clamp(0.0, 1.0);
        self
    }

    /// Sets friction, clamping negative values to `0.0`, and returns the collider.
    pub fn with_friction(mut self, friction: f32) -> Self {
        self.friction = friction.max(0.0);
        self
    }
}

crate::impl_component!(Collider2D, "Collider2D");
