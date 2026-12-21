//! Animation layers applied on top of a base animation with path masks and weights.

use serde::{Deserialize, Serialize};

fn default_weight() -> f32 {
    1.0
}

fn default_speed() -> f32 {
    1.0
}

fn default_enabled() -> bool {
    true
}

fn normalize_weight(weight: f32) -> f32 {
    if weight.is_finite() {
        weight.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn normalize_speed(speed: f32) -> f32 {
    if speed.is_finite() {
        speed.max(0.0)
    } else {
        0.0
    }
}

/// One animation layer applied over an animator's base pose.
///
/// Layers play a named clip from [`Animator::clips`](crate::animation::Animator::clips) and blend
/// it over the pose produced by lower layers and the base animation. `weight` selects the blend
/// amount (`0.0` leaves the lower pose unchanged, `1.0` fully replaces the channels the layer
/// clip drives). When `mask` is empty the layer may drive every path in its clip; otherwise only
/// paths listed in `mask` (resolved relative to the animator root) are driven. Mask paths that
/// do not resolve are ignored. Layers are applied in insertion order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AnimationLayer {
    /// Unique layer name used by animator methods and ECS commands.
    pub name: String,
    /// Name of the clip in the animator's clip library that this layer plays.
    pub clip: String,
    /// Blend weight in `0.0..=1.0`; values outside the range are clamped when applied.
    #[serde(default = "default_weight")]
    pub weight: f32,
    /// Hierarchy paths (relative to the animator root) this layer may drive. An empty list
    /// allows all paths in the layer clip.
    #[serde(default)]
    pub mask: Vec<String>,
    /// Playback speed multiplier for this layer's clip. Finite values are clamped to `>= 0`;
    /// non-finite values pause the layer.
    #[serde(default = "default_speed")]
    pub speed: f32,
    /// Disabled layers do not advance time or change the pose.
    #[serde(default = "default_enabled")]
    pub enabled: bool,
}

impl AnimationLayer {
    /// Creates an enabled layer with weight `1.0`, speed `1.0`, and an empty mask (all paths).
    pub fn new(name: impl Into<String>, clip: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            clip: clip.into(),
            weight: 1.0,
            mask: Vec::new(),
            speed: 1.0,
            enabled: true,
        }
    }

    /// Sets the blend weight, clamped to `0.0..=1.0` (non-finite values become `0.0`).
    pub fn with_weight(mut self, weight: f32) -> Self {
        self.set_weight(weight);
        self
    }

    /// Sets the blend weight, clamped to `0.0..=1.0` (non-finite values become `0.0`).
    pub fn set_weight(&mut self, weight: f32) {
        self.weight = normalize_weight(weight);
    }

    /// Restricts this layer to the given hierarchy paths relative to the animator root.
    pub fn with_mask<I, S>(mut self, paths: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.mask = paths.into_iter().map(Into::into).collect();
        self
    }

    /// Sets the layer playback speed, clamped to `>= 0` (non-finite values become `0.0`).
    pub fn with_speed(mut self, speed: f32) -> Self {
        self.set_speed(speed);
        self
    }

    /// Sets the layer playback speed, clamped to `>= 0` (non-finite values become `0.0`).
    pub fn set_speed(&mut self, speed: f32) {
        self.speed = normalize_speed(speed);
    }

    /// Enables or disables the layer.
    pub fn with_enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub(crate) fn normalized_weight(&self) -> f32 {
        normalize_weight(self.weight)
    }

    pub(crate) fn normalized_speed(&self) -> f32 {
        normalize_speed(self.speed)
    }
}
