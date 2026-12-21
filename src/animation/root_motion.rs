//! Root-motion deltas extracted from animation clips.

use crate::math::{Mathf, Quat, Vec3};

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

    /// Returns true when the delta is not the exact neutral value (zero translation and identity
    /// rotation, including the negated identity quaternion).
    pub(crate) fn has_motion(self) -> bool {
        self.position.x != 0.0
            || self.position.y != 0.0
            || self.position.z != 0.0
            || self.rotation.x != 0.0
            || self.rotation.y != 0.0
            || self.rotation.z != 0.0
            || (self.rotation.w != 1.0 && self.rotation.w != -1.0)
    }

    /// Blends two deltas: `from` at `alpha = 0` to `to` at `alpha = 1`.
    ///
    /// Non-finite alpha values behave like `0.0`.
    pub fn blend(from: RootMotion, to: RootMotion, alpha: f32) -> RootMotion {
        let a = if alpha.is_finite() {
            alpha.clamp(0.0, 1.0)
        } else {
            0.0
        };
        RootMotion {
            position: Vec3::lerp(from.position, to.position, a),
            rotation: Quat::slerp(from.rotation, to.rotation, a),
        }
    }

    /// Returns this delta scaled by `factor`: translation is multiplied by `factor` and the
    /// rotation is raised to `factor`, so fractional factors rotate by that fraction of the
    /// angle and factors above `1.0` extrapolate it. Negative factors reverse the translation
    /// and rotate by the negative fraction of the angle. Non-finite factors return
    /// [`RootMotion::ZERO`].
    pub fn scaled(self, factor: f32) -> RootMotion {
        let factor = if factor.is_finite() { factor } else { 0.0 };
        RootMotion {
            position: self.position * factor,
            rotation: quat_power(self.rotation, factor),
        }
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

pub(crate) fn quat_power(q: Quat, power: f32) -> Quat {
    if !power.is_finite() || power == 0.0 {
        return Quat::IDENTITY;
    }
    let q = q.normalized();
    let w = q.w.clamp(-1.0, 1.0);
    let sin_half = (1.0 - w * w).max(0.0).sqrt();
    if sin_half < 1e-6 {
        return Quat::IDENTITY;
    }
    let axis = Vec3::new(q.x / sin_half, q.y / sin_half, q.z / sin_half);
    let angle_deg = (2.0 * w.acos() * Mathf::RAD2DEG * power) % 360.0;
    Quat::from_axis_angle(axis, angle_deg)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scaled_splits_translation_and_rotation() {
        let total = RootMotion {
            position: Vec3::new(10.0, 0.0, 0.0),
            rotation: Quat::from_euler(Vec3::new(0.0, 90.0, 0.0)),
        };
        let quarter = total.scaled(0.25);
        assert!((quarter.position.x - 2.5).abs() < 1e-4);
        assert!((quarter.rotation.angle(Quat::IDENTITY) - 22.5).abs() < 1e-2);

        let rest = RootMotion {
            position: total.position - quarter.position,
            rotation: (total.rotation * quarter.rotation.inverse()).normalized(),
        };
        assert!((rest.position.x - 7.5).abs() < 1e-4);
        assert!((rest.rotation.angle(Quat::IDENTITY) - 67.5).abs() < 1e-2);

        let combined = quarter.then(rest);
        assert!((combined.position.x - 10.0).abs() < 1e-4);
        assert!((combined.rotation.angle(Quat::IDENTITY) - 90.0).abs() < 1e-2);

        let doubled = total.scaled(2.0);
        assert!((doubled.position.x - 20.0).abs() < 1e-4);
        assert!((doubled.rotation.angle(Quat::IDENTITY) - 180.0).abs() < 1e-2);
        let reversed = total.scaled(-0.5);
        assert!((reversed.position.x + 5.0).abs() < 1e-4);
        assert!((reversed.rotation.angle(Quat::IDENTITY) - 45.0).abs() < 1e-2);
        assert!(total.scaled(f32::NAN).is_zero());
        assert!(!RootMotion::ZERO.has_motion());
        assert!(
            RootMotion {
                rotation: Quat::new(0.0, 0.0, 0.0, -1.0),
                ..RootMotion::ZERO
            }
            .has_motion()
                == false
        );
    }
}
