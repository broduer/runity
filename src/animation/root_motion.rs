//! Root-motion deltas extracted from animation clips.

use crate::math::{Quat, Vec3};

/// Position and rotation delta extracted from a clip's root tracks.
///
/// `position` is added to the character position; `rotation` is a local rotation delta composed
/// on the left of the character rotation (`rotation * character_rotation`). Use
/// [`RootMotion::apply_to`] or [`RootMotion::then`] to combine deltas.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct RootMotion {
    /// Translation offset extracted from the root position track.
    pub position: Vec3,
    /// Rotation delta extracted from the root rotation or Euler track.
    pub rotation: Quat,
}

impl Default for RootMotion {
    fn default() -> Self {
        Self {
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
        }
    }
}

impl RootMotion {
    /// Neutral delta: zero translation and identity rotation.
    pub const ZERO: Self = Self {
        position: Vec3::ZERO,
        rotation: Quat::IDENTITY,
    };

    /// Returns true when the translation is zero and the rotation is identity (within tolerance).
    pub fn is_zero(&self) -> bool {
        self.position.magnitude() < 1e-6 && self.rotation.angle(Quat::IDENTITY) < 1e-3
    }

    /// Combines two deltas: `self` is applied first, then `next`.
    pub fn then(self, next: RootMotion) -> RootMotion {
        RootMotion {
            position: self.position + next.position,
            rotation: (next.rotation * self.rotation).normalized(),
        }
    }

    /// Applies this delta to a character's position and rotation.
    pub fn apply_to(&self, position: Vec3, rotation: Quat) -> (Vec3, Quat) {
        (
            position + self.position,
            (self.rotation * rotation).normalized(),
        )
    }
}
