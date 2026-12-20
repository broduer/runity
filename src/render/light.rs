//! Light components.

use serde::{Deserialize, Serialize};

use crate::math::Color;

/// Kind of light source emitted by a [`Light`] component.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LightKind {
    /// Parallel light from an infinite distance, like the sun. Its direction is the entity's
    /// forward vector and it has no distance falloff.
    Directional,
    /// Omnidirectional light at the entity's position that fades to zero at `range`.
    Point,
    /// Cone-shaped light at the entity's position, aimed along the entity's forward vector and
    /// fading to zero at `range`.
    Spot,
}

/// Light source component. Position and direction come from the entity's transform.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Light {
    /// Type of light source; determines how direction, range and cone angles are used.
    pub kind: LightKind,
    /// Light color, multiplied by `intensity` and converted to linear space for shading.
    pub color: Color,
    /// Brightness multiplier for the light. Lights with zero or negative intensity are skipped.
    pub intensity: f32,
    /// Range for Point and Spot lights.
    pub range: f32,
    /// Outer cone angle in degrees for Spot lights.
    pub spot_angle: f32,
    /// Inner cone angle in degrees for Spot lights.
    pub inner_spot_angle: f32,
    /// Enables shadow casting. Only directional lights build a shadow map, and only the first
    /// enabled directional light with shadows in the scene is used.
    pub shadows: bool,
    /// Darkening strength for shadows, from `0.0` (no shadows) to `1.0` (full shadow). Values
    /// are clamped to that range. Default `0.7`.
    pub shadow_strength: f32,
    /// Whether the light contributes to rendering. Disabled lights are skipped.
    pub enabled: bool,
}

impl Default for Light {
    fn default() -> Self {
        Self {
            kind: LightKind::Directional,
            color: Color::WHITE,
            intensity: 1.0,
            range: 10.0,
            spot_angle: 45.0,
            inner_spot_angle: 20.0,
            shadows: false,
            shadow_strength: 0.7,
            enabled: true,
        }
    }
}

crate::impl_component!(Light, "Light");

impl Light {
    /// Creates a directional light with the given color and intensity.
    pub fn directional(color: Color, intensity: f32) -> Self {
        Self {
            kind: LightKind::Directional,
            color,
            intensity,
            ..Self::default()
        }
    }

    /// Creates a point light with the given color, intensity and range; `range` is clamped to at
    /// least `0.01`.
    pub fn point(color: Color, intensity: f32, range: f32) -> Self {
        Self {
            kind: LightKind::Point,
            color,
            intensity,
            range: range.max(0.01),
            ..Self::default()
        }
    }

    /// Creates a spot light with the given color, intensity, range and outer cone angle in
    /// degrees. `range` is clamped to at least `0.01`, `spot_angle` is clamped to `[1, 179]`, and
    /// the inner cone defaults to half the outer angle.
    pub fn spot(color: Color, intensity: f32, range: f32, spot_angle: f32) -> Self {
        let a = spot_angle.clamp(1.0, 179.0);
        Self {
            kind: LightKind::Spot,
            color,
            intensity,
            range: range.max(0.01),
            spot_angle: a,
            inner_spot_angle: (a * 0.5).max(1.0),
            ..Self::default()
        }
    }

    /// Sets whether this light casts shadows and returns the updated light. Only directional
    /// lights cast shadows in the current renderer.
    pub fn with_shadows(mut self, shadows: bool) -> Self {
        self.shadows = shadows;
        self
    }
}
