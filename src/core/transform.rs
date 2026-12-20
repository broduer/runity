//! Local transform data. World-space queries live on `Scene`.

use serde::{Deserialize, Serialize};

use crate::math::{Mat4, Quat, Vec3};

use super::Entity;

/// Local pose of a GameObject and its hierarchy links.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Transform {
    /// Position relative to the parent (or world position for a root object), in world units.
    pub local_position: Vec3,
    /// Rotation relative to the parent as a unit quaternion.
    pub local_rotation: Quat,
    /// Scale relative to the parent, one factor per axis.
    pub local_scale: Vec3,
    /// Parent entity, or `None` for a root object. Maintained by the scene hierarchy operations.
    pub parent: Option<Entity>,
    /// Child entities attached to this transform. Maintained by the scene hierarchy operations.
    pub children: Vec<Entity>,
}

impl Default for Transform {
    fn default() -> Self {
        Self {
            local_position: Vec3::ZERO,
            local_rotation: Quat::IDENTITY,
            local_scale: Vec3::ONE,
            parent: None,
            children: Vec::new(),
        }
    }
}

impl Transform {
    /// Creates an identity transform at the origin with unit scale, no parent and no children.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a transform at `position` with identity rotation, unit scale and no hierarchy links.
    pub fn with_position(position: Vec3) -> Self {
        Self {
            local_position: position,
            ..Self::default()
        }
    }

    /// Creates a transform with the given `position` and `rotation`, unit scale and no hierarchy
    /// links.
    pub fn with_position_rotation(position: Vec3, rotation: Quat) -> Self {
        Self {
            local_position: position,
            local_rotation: rotation,
            ..Self::default()
        }
    }

    /// Local TRS matrix (translation * rotation * scale).
    pub fn local_matrix(&self) -> Mat4 {
        let rotation = if self.local_rotation.is_finite() {
            self.local_rotation.normalized()
        } else {
            Quat::IDENTITY
        };
        let scale = if self.local_scale.is_finite() {
            self.local_scale
        } else {
            Vec3::ONE
        };
        Mat4::trs(self.local_position, rotation, scale)
    }

    /// Returns the local rotation as Euler angles in degrees (ZXY order).
    pub fn euler_angles(&self) -> Vec3 {
        self.local_rotation.euler_angles()
    }

    /// Sets the local rotation from Euler angles in degrees (ZXY order).
    pub fn set_euler_angles(&mut self, euler: Vec3) {
        self.local_rotation = Quat::from_euler(euler);
    }

    /// Returns the local forward (+Z) axis rotated by the local rotation.
    pub fn forward(&self) -> Vec3 {
        self.local_rotation.normalized() * Vec3::FORWARD
    }

    /// Returns the local right (+X) axis rotated by the local rotation.
    pub fn right(&self) -> Vec3 {
        self.local_rotation.normalized() * Vec3::RIGHT
    }

    /// Returns the local up (+Y) axis rotated by the local rotation.
    pub fn up(&self) -> Vec3 {
        self.local_rotation.normalized() * Vec3::UP
    }
}
