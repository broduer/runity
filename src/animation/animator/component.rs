use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::{Deserialize, Serialize};

use crate::animation::clip::AnimationClip;
use crate::animation::layers::AnimationLayer;
use crate::animation::root_motion::RootMotion;

use super::controller::AnimatorController;
use super::parameters::{AnimatorCondition, AnimatorParameterValue, ConditionMode};
use super::pose::{ClipCrossfade, Crossfade};

/// Runtime playback clock for one animation layer, tied to the layer name and clip asset.
#[derive(Clone, Debug, Default)]
pub(super) struct LayerState {
    pub(super) clip: String,
    pub(super) time: f32,
}

/// Animator component with runtime state. Put it on the root of the animated hierarchy.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Animator {
    /// State machine asset that defines parameters, states and transitions.
    pub controller: AnimatorController,
    /// When `false`, [`step_animator`](crate::animation::animator::step_animator) does not advance this animator.
    pub enabled: bool,
    /// Playback speed multiplier applied to controller states and direct clip playback. Finite
    /// values are clamped to `>= 0`; non-finite values pause playback.
    pub speed: f32,
    /// Named animation clips available for direct clip playback.
    ///
    /// The map key is the clip name. [`Animator::add_clip`] and
    /// [`Animator::add_clip_named`] insert clips, and external clip loading adds its clips here.
    #[serde(default)]
    pub clips: BTreeMap<String, AnimationClip>,
    /// Clip name that starts automatically on the first update after creation or JSON loading.
    /// [`Animator::play_clip`] and [`Animator::crossfade_to_clip`] update this field.
    #[serde(default)]
    pub start_clip: Option<String>,
    /// Animation layers applied over the base pose in insertion order.
    #[serde(default)]
    pub layers: Vec<AnimationLayer>,
    /// When true, direct clip playback and controller states extract root motion from the active
    /// base clip and strip tracks that target the root object from the posed transforms. Clip
    /// crossfades and controller state crossfades blend outgoing and incoming motion.
    #[serde(default)]
    pub root_motion_enabled: bool,
    #[serde(skip)]
    pub(super) params: HashMap<String, AnimatorParameterValue>,
    #[serde(skip)]
    pub(super) triggers: BTreeSet<String>,
    #[serde(skip)]
    pub(super) current_state: String,
    #[serde(skip)]
    pub(super) current_time: f32,
    #[serde(skip)]
    pub(super) prev_time: f32,
    #[serde(skip)]
    pub(super) crossfade: Option<Crossfade>,
    #[serde(skip)]
    pub(super) initialized: bool,
    #[serde(skip)]
    pub(super) current_clip: Option<String>,
    #[serde(skip)]
    pub(super) clip_time: f32,
    #[serde(skip)]
    pub(super) clip_crossfade: Option<ClipCrossfade>,
    #[serde(skip)]
    pub(super) clip_started: bool,
    #[serde(skip)]
    pub(super) layer_states: BTreeMap<String, LayerState>,
    /// Library keys loaded or replaced from linked `ExternalAnimationClip` components.
    /// Runtime-only; clears when a linked clip is removed.
    #[serde(skip)]
    pub(super) linked_clips: BTreeSet<String>,
    #[serde(skip)]
    pub(super) root_motion_delta: RootMotion,
    #[serde(skip)]
    pub(super) root_motion_total: RootMotion,
    /// Real (scaled) time represented by `root_motion_total`, used to split pending motion
    /// across fixed steps.
    #[serde(skip)]
    pub(super) root_motion_pending_time: f32,
}

impl Animator {
    /// Creates an animator for `controller`, copies parameter defaults and enters the default
    /// state.
    pub fn new(controller: AnimatorController) -> Self {
        let mut animator = Self {
            controller,
            enabled: true,
            speed: 1.0,
            clips: BTreeMap::new(),
            start_clip: None,
            layers: Vec::new(),
            root_motion_enabled: false,
            params: HashMap::new(),
            triggers: BTreeSet::new(),
            current_state: String::new(),
            current_time: 0.0,
            prev_time: 0.0,
            crossfade: None,
            initialized: false,
            current_clip: None,
            clip_time: 0.0,
            clip_crossfade: None,
            clip_started: false,
            layer_states: BTreeMap::new(),
            linked_clips: BTreeSet::new(),
            root_motion_delta: RootMotion::ZERO,
            root_motion_total: RootMotion::ZERO,
            root_motion_pending_time: 0.0,
        };
        animator.ensure_initialized();
        animator
    }

    /// Creates a clip-playing animator with an empty controller and starts `clip` immediately.
    ///
    /// The clip is stored under its name (or `"Clip"` when the name is empty) and becomes
    /// [`Animator::start_clip`], so a saved and reloaded scene resumes the animation.
    pub fn from_clip(clip: AnimationClip) -> Self {
        let mut animator = Self::new(AnimatorController::new("Clips"));
        let name = clip_key(&clip);
        animator.add_clip_named(name.clone(), clip);
        animator.play_clip(&name);
        animator
    }

    /// Creates a clip-playing animator from `clips` and starts the first clip.
    ///
    /// Duplicate names replace earlier clips. An empty iterator leaves no active clip.
    pub fn from_clips(clips: impl IntoIterator<Item = AnimationClip>) -> Self {
        let mut animator = Self::new(AnimatorController::new("Clips"));
        let mut first = None;
        for clip in clips {
            let name = clip_key(&clip);
            if first.is_none() {
                first = Some(name.clone());
            }
            animator.add_clip_named(name, clip);
        }
        if let Some(name) = first {
            animator.play_clip(&name);
        }
        animator
    }

    /// Adds or replaces a clip in the clip library using the clip's name.
    ///
    /// An empty clip name becomes `"Clip"`. The stored clip's `name` matches the library key.
    pub fn add_clip(&mut self, clip: AnimationClip) -> &mut Self {
        let name = clip_key(&clip);
        self.add_clip_named(name, clip)
    }

    /// Adds or replaces a clip stored under `name` and returns `&mut Self` for chaining.
    ///
    /// An empty name becomes `"Clip"`. The stored clip's `name` is set to the library key.
    pub fn add_clip_named(
        &mut self,
        name: impl Into<String>,
        mut clip: AnimationClip,
    ) -> &mut Self {
        let raw: String = name.into();
        let trimmed = raw.trim();
        let key = if trimmed.is_empty() { "Clip" } else { trimmed };
        clip.name = key.to_string();
        self.clips.insert(key.to_string(), clip);
        self
    }

    /// Marks `key` as a clip loaded from a linked file reference.
    pub(crate) fn mark_linked_clip(&mut self, key: &str) {
        self.linked_clips.insert(key.to_string());
    }

    /// Returns the library keys currently tracked as linked clip references.
    pub(crate) fn linked_clip_keys(&self) -> BTreeSet<String> {
        self.linked_clips.clone()
    }

    /// Replaces a linked clip under `new_key` without changing active playback state, cursor,
    /// layers or crossfades. Call [`Animator::remap_clip_keys`] after a batch of replacements
    /// to move references when linked clip keys change or are renamed.
    pub(crate) fn replace_linked_clip(&mut self, new_key: &str, mut clip: AnimationClip) {
        let raw: String = new_key.into();
        let trimmed = raw.trim();
        let key = if trimmed.is_empty() { "Clip" } else { trimmed };
        clip.name = key.to_string();
        self.clips.insert(key.to_string(), clip);
        self.linked_clips.insert(key.to_string());
    }

    /// Moves active clip, start clip, crossfade, layer and linked-key references through
    /// `mapping` in one step, using the pre-remap reference values so shared or swapped old
    /// keys stay deterministic.
    pub(crate) fn remap_clip_keys(&mut self, mapping: &BTreeMap<String, String>) {
        if mapping.is_empty() {
            return;
        }
        let remap = |key: &str| mapping.get(key).cloned().unwrap_or_else(|| key.to_string());
        if let Some(current) = self.current_clip.clone() {
            self.current_clip = Some(remap(&current));
        }
        if let Some(start) = self.start_clip.clone() {
            self.start_clip = Some(remap(&start));
        }
        if let Some(crossfade) = self.clip_crossfade.as_mut() {
            crossfade.from_clip = remap(&crossfade.from_clip);
        }
        for layer in &mut self.layers {
            layer.clip = remap(&layer.clip);
        }
        for state in self.layer_states.values_mut() {
            state.clip = remap(&state.clip);
        }
        let old_links: Vec<String> = self.linked_clips.iter().cloned().collect();
        self.linked_clips = old_links.iter().map(|key| remap(key)).collect();
    }

    /// Removes the clip stored under `name` and stops playback if it is the active clip.
    pub fn remove_clip(&mut self, name: &str) -> Option<AnimationClip> {
        self.linked_clips.remove(name);
        let removed = self.clips.remove(name);
        if removed.is_some() && self.current_clip.as_deref() == Some(name) {
            self.current_clip = None;
            self.clip_time = 0.0;
            self.clip_crossfade = None;
            self.clear_root_motion();
            if self.start_clip.as_deref() == Some(name) {
                self.start_clip = None;
            }
        }
        removed
    }

    /// Adds or replaces an animation layer by name and resets its playback time to zero.
    ///
    /// Empty layer names become `"Layer"`. Weight and speed are clamped to their valid ranges.
    /// Layers are applied in insertion order after the base animation.
    pub fn add_layer(&mut self, mut layer: AnimationLayer) -> &mut Self {
        let trimmed = layer.name.trim();
        layer.name = if trimmed.is_empty() {
            "Layer".to_string()
        } else {
            trimmed.to_string()
        };
        layer.clip = layer.clip.trim().to_string();
        layer.weight = layer.normalized_weight();
        layer.speed = layer.normalized_speed();
        let name = layer.name.clone();
        if let Some(existing) = self.layers.iter_mut().find(|l| l.name == name) {
            *existing = layer;
        } else {
            self.layers.push(layer);
        }
        self.layer_states.remove(&name);
        self
    }

    /// Returns the layer named `name`, if present.
    pub fn layer(&self, name: &str) -> Option<&AnimationLayer> {
        self.layers.iter().find(|layer| layer.name == name)
    }

    /// Returns the layer named `name` mutably, if present.
    ///
    /// If this changes the layer's name or clip, the next [`step_animator`] resets that layer's
    /// playback clock to zero and drops the old clock.
    ///
    /// [`step_animator`]: crate::animation::animator::step_animator
    pub fn layer_mut(&mut self, name: &str) -> Option<&mut AnimationLayer> {
        self.layers.iter_mut().find(|layer| layer.name == name)
    }

    /// Removes the layer named `name` and its runtime playback time.
    pub fn remove_layer(&mut self, name: &str) -> Option<AnimationLayer> {
        let index = self.layers.iter().position(|layer| layer.name == name)?;
        let removed = self.layers.remove(index);
        self.layer_states.remove(name);
        Some(removed)
    }

    /// Removes all layers and their runtime playback times.
    pub fn clear_layers(&mut self) {
        self.layers.clear();
        self.layer_states.clear();
    }

    /// Sets the playback speed of the layer named `name` and returns true when it exists.
    ///
    /// Finite speeds are clamped to `>= 0`; non-finite speeds become `0.0` and pause the layer.
    pub fn set_layer_speed(&mut self, name: &str, speed: f32) -> bool {
        let Some(layer) = self.layers.iter_mut().find(|layer| layer.name == name) else {
            return false;
        };
        layer.set_speed(speed);
        true
    }

    /// Sets the blend weight of the layer named `name` and returns true when it exists.
    ///
    /// Finite weights are clamped to `0.0..=1.0`; non-finite weights become `0.0`.
    pub fn set_layer_weight(&mut self, name: &str, weight: f32) -> bool {
        let Some(layer) = self.layers.iter_mut().find(|layer| layer.name == name) else {
            return false;
        };
        layer.set_weight(weight);
        true
    }

    /// Enables or disables the layer named `name` and returns true when it exists.
    pub fn set_layer_enabled(&mut self, name: &str, enabled: bool) -> bool {
        let Some(layer) = self.layers.iter_mut().find(|layer| layer.name == name) else {
            return false;
        };
        layer.enabled = enabled;
        true
    }

    /// Playback time in seconds for the layer named `name`, or `None` when the layer has not
    /// advanced, does not exist, or its clip changed since the last step.
    pub fn layer_time(&self, name: &str) -> Option<f32> {
        let layer = self.layer(name)?;
        let state = self.layer_states.get(name)?;
        if state.clip == layer.clip {
            Some(state.time)
        } else {
            None
        }
    }

    /// Returns the clip stored under `name`, if present.
    pub fn clip(&self, name: &str) -> Option<&AnimationClip> {
        self.clips.get(name)
    }

    /// Starts `name` from time zero and cancels any active clip crossfade.
    ///
    /// Returns `false` when no clip has that name; the current playback state is unchanged.
    pub fn play_clip(&mut self, name: &str) -> bool {
        if !self.clips.contains_key(name) {
            return false;
        }
        self.current_clip = Some(name.to_string());
        self.clip_time = 0.0;
        self.clip_crossfade = None;
        self.clip_started = true;
        self.start_clip = Some(name.to_string());
        // Direct clip playback takes over stepping, so a controller crossfade would only be
        // stale state that `is_crossfading` reports as active.
        self.crossfade = None;
        self.clear_root_motion();
        true
    }

    /// Starts `name` from time zero while blending out the currently playing clip for
    /// `duration` seconds of scaled playback time.
    ///
    /// Returns `false` when no clip has that name; the current clip, time and crossfade remain
    /// unchanged. With no active clip or a non-positive/non-finite `duration`, this behaves
    /// like [`Animator::play_clip`].
    pub fn crossfade_to_clip(&mut self, name: &str, duration: f32) -> bool {
        if !self.clips.contains_key(name) {
            return false;
        }
        let duration = if duration.is_finite() && duration > 0.0 {
            duration
        } else {
            0.0
        };
        let from = self
            .current_clip
            .clone()
            .filter(|old| self.clips.contains_key(old));
        if duration <= 0.0 || from.is_none() {
            return self.play_clip(name);
        }
        let from_clip = from.unwrap_or_default();
        let from_time = self.clip_time;
        self.current_clip = Some(name.to_string());
        self.clip_time = 0.0;
        self.clip_crossfade = Some(ClipCrossfade {
            from_clip,
            from_time,
            elapsed: 0.0,
            duration,
        });
        self.clip_started = true;
        self.start_clip = Some(name.to_string());
        self.crossfade = None;
        self.clear_root_motion();
        true
    }

    /// Stops direct clip playback and clears [`Animator::start_clip`].
    ///
    /// Returns true when a clip or clip crossfade was active. An attached controller resumes
    /// on the next step if it has states.
    pub fn stop_clip(&mut self) -> bool {
        let was_active = self.current_clip.is_some() || self.clip_crossfade.is_some();
        self.current_clip = None;
        self.clip_time = 0.0;
        self.clip_crossfade = None;
        self.clip_started = true;
        self.start_clip = None;
        self.crossfade = None;
        self.clear_root_motion();
        was_active
    }

    /// Enables or disables root-motion extraction for direct clip playback and controller
    /// states.
    ///
    /// Disabling clears [`Animator::root_motion_delta`] and [`Animator::total_root_motion`].
    pub fn set_root_motion(&mut self, enabled: bool) -> &mut Self {
        self.root_motion_enabled = enabled;
        if !enabled {
            self.clear_root_motion();
        }
        self
    }

    /// True when root-motion extraction is enabled.
    pub fn is_root_motion_enabled(&self) -> bool {
        self.root_motion_enabled
    }

    /// Root-motion delta extracted during the most recent [`step_animator`] call for direct
    /// clip playback or the active controller state.
    ///
    /// A full slice consumption through the engine clears this delta; a partial slice leaves it
    /// unchanged while reducing [`Animator::total_root_motion`].
    ///
    /// [`step_animator`]: crate::animation::animator::step_animator
    pub fn root_motion_delta(&self) -> RootMotion {
        self.root_motion_delta
    }

    /// Accumulated root motion not yet taken or applied by the engine, since creation, the
    /// last clip change, or the last reset.
    ///
    /// `AnimationCommands::apply_root_motion` consumes slices of this total proportional to the
    /// ECS stage delta time, so pending fixed steps apply only their own share.
    pub fn total_root_motion(&self) -> RootMotion {
        self.root_motion_total
    }

    /// Returns all accumulated root motion and clears the accumulated motion, pending slice
    /// time, and per-step delta.
    pub fn take_root_motion(&mut self) -> RootMotion {
        let total = self.root_motion_total;
        self.clear_root_motion();
        total
    }

    /// Clears the per-step delta, accumulated motion, and pending slice time without changing
    /// the enabled flag.
    pub fn reset_root_motion(&mut self) {
        self.clear_root_motion();
    }

    /// Records the delta extracted by one [`step_animator`] call and adds its scaled time `dt`
    /// to the pending root-motion queue. Exact neutral deltas do not extend pending time.
    ///
    /// [`step_animator`]: crate::animation::animator::step_animator
    pub(super) fn record_root_motion(&mut self, delta: RootMotion, dt: f32) {
        if !self.root_motion_enabled {
            return;
        }
        self.root_motion_delta = delta;
        if !delta.has_motion() {
            return;
        }
        self.root_motion_total = self.root_motion_total.then(delta);
        if dt.is_finite() && dt > 0.0 {
            self.root_motion_pending_time += dt;
            if !self.root_motion_pending_time.is_finite() {
                self.root_motion_pending_time = 0.0;
            }
        }
    }

    /// Removes a slice of accumulated root motion for one application step of duration `dt`.
    ///
    /// The slice covers `min(dt, pending_time) / pending_time` of the accumulated translation
    /// and rotation. A full consumption clears the per-step delta and accumulated motion; a
    /// partial consumption leaves the remainder for later steps. Non-positive or non-finite
    /// `dt` leaves the pending motion unchanged. Pending motion without usable pending time is
    /// consumed as one full slice.
    pub(crate) fn take_root_motion_slice(&mut self, dt: f32) -> RootMotion {
        if !self.root_motion_total.has_motion() {
            self.root_motion_pending_time = 0.0;
            return RootMotion::ZERO;
        }
        if !dt.is_finite() || dt <= 0.0 {
            return RootMotion::ZERO;
        }
        let pending = self.root_motion_pending_time;
        if !pending.is_finite() || pending <= 0.0 {
            let delta = self.root_motion_total;
            self.clear_root_motion();
            return delta;
        }
        let fraction = (dt / pending).clamp(0.0, 1.0);
        if fraction <= 0.0 {
            return RootMotion::ZERO;
        }
        if fraction >= 1.0 - 1e-6 {
            let delta = self.root_motion_total;
            self.clear_root_motion();
            return delta;
        }
        let total = self.root_motion_total;
        let slice = total.scaled(fraction);
        self.root_motion_total = RootMotion {
            position: total.position - slice.position,
            rotation: (total.rotation * slice.rotation.inverse()).normalized(),
        };
        self.root_motion_pending_time = (pending - dt).max(0.0);
        slice
    }

    fn clear_root_motion(&mut self) {
        self.root_motion_delta = RootMotion::ZERO;
        self.root_motion_total = RootMotion::ZERO;
        self.root_motion_pending_time = 0.0;
    }

    /// Name of the clip currently played by direct clip playback, if any.
    pub fn current_clip(&self) -> Option<&str> {
        self.current_clip.as_deref()
    }

    /// Playback time in seconds inside the active direct clip.
    pub fn current_clip_time(&self) -> f32 {
        self.clip_time
    }

    /// True while a direct clip crossfade is in progress.
    pub fn is_clip_crossfading(&self) -> bool {
        self.clip_crossfade.is_some()
    }

    /// True while either a controller state crossfade or a direct clip crossfade is active.
    pub fn is_crossfading(&self) -> bool {
        self.crossfade.is_some() || self.clip_crossfade.is_some()
    }

    /// Sets the playback speed multiplier. [`step_animator`](crate::animation::step_animator)
    /// clamps finite values to `>= 0` and pauses on non-finite values.
    pub fn set_speed(&mut self, speed: f32) -> &mut Self {
        self.speed = speed;
        self
    }

    pub(super) fn ensure_initialized(&mut self) {
        for p in &self.controller.parameters {
            self.params
                .entry(p.name.clone())
                .or_insert_with(|| p.default_value.clone());
        }
        let needs_state =
            self.current_state.is_empty() || self.controller.state(&self.current_state).is_none();
        if !self.initialized || needs_state {
            if let Some(name) = self.controller.default_state_name() {
                self.current_state = name.to_string();
            } else {
                self.current_state.clear();
            }
            self.current_time = 0.0;
            self.prev_time = 0.0;
            self.crossfade = None;
            self.initialized = true;
        }
    }

    /// Name of the active state.
    pub fn current_state(&self) -> &str {
        &self.current_state
    }

    /// Playback time inside the active state's clip.
    pub fn current_time(&self) -> f32 {
        self.current_time
    }

    /// True while a crossfade between states is in progress.
    pub fn is_transitioning(&self) -> bool {
        self.crossfade.is_some()
    }

    /// Returns the current stored value for `name`, or `None` when the parameter is not present.
    /// Runtime trigger marks are reported by [`Self::get_bool`].
    pub fn get_parameter(&self, name: &str) -> Option<&AnimatorParameterValue> {
        self.params.get(name)
    }

    /// Sets a float parameter. Non-finite values are ignored. The parameter is added if it was not
    /// declared in the controller.
    pub fn set_float(&mut self, name: impl Into<String>, value: f32) {
        if value.is_finite() {
            self.params
                .insert(name.into(), AnimatorParameterValue::Float(value));
        }
    }

    /// Sets an int parameter, adding it if it was not declared in the controller.
    pub fn set_int(&mut self, name: impl Into<String>, value: i32) {
        self.params
            .insert(name.into(), AnimatorParameterValue::Int(value));
    }

    /// Sets a bool parameter, adding it if it was not declared in the controller.
    pub fn set_bool(&mut self, name: impl Into<String>, value: bool) {
        self.params
            .insert(name.into(), AnimatorParameterValue::Bool(value));
    }

    /// Marks the trigger `name` as set. A firing transition clears it when `name` is declared as
    /// a trigger parameter in the controller.
    pub fn set_trigger(&mut self, name: impl Into<String>) {
        self.triggers.insert(name.into());
    }

    /// Clears the trigger mark for `name`.
    pub fn reset_trigger(&mut self, name: &str) {
        self.triggers.remove(name);
    }

    /// Reads `name` as a float: ints and bools convert to numbers; triggers and missing
    /// parameters return `0.0`.
    pub fn get_float(&self, name: &str) -> f32 {
        match self.params.get(name) {
            Some(AnimatorParameterValue::Float(v)) => *v,
            Some(AnimatorParameterValue::Int(v)) => *v as f32,
            Some(AnimatorParameterValue::Bool(v)) => {
                if *v {
                    1.0
                } else {
                    0.0
                }
            }
            _ => 0.0,
        }
    }

    /// Reads `name` as an integer: floats are truncated and bools become `1`/`0`; triggers and
    /// missing parameters return `0`.
    pub fn get_int(&self, name: &str) -> i32 {
        match self.params.get(name) {
            Some(AnimatorParameterValue::Int(v)) => *v,
            Some(AnimatorParameterValue::Float(v)) => *v as i32,
            Some(AnimatorParameterValue::Bool(v)) => {
                if *v {
                    1
                } else {
                    0
                }
            }
            _ => 0,
        }
    }

    /// Reads `name` as a bool: bools keep their value, ints are `!= 0`, floats are `> 0.0`, and
    /// trigger parameters report whether the trigger is set. Missing parameters return `false`.
    pub fn get_bool(&self, name: &str) -> bool {
        match self.params.get(name) {
            Some(AnimatorParameterValue::Bool(v)) => *v,
            Some(AnimatorParameterValue::Int(v)) => *v != 0,
            Some(AnimatorParameterValue::Float(v)) => *v > 0.0,
            Some(AnimatorParameterValue::Trigger) => self.triggers.contains(name),
            None => false,
        }
    }

    pub(super) fn condition_truth(
        &self,
        controller: &AnimatorController,
        cond: &AnimatorCondition,
    ) -> bool {
        let trigger_set = self.triggers.contains(&cond.parameter);
        let value = self.params.get(&cond.parameter);
        let is_trigger = controller.is_trigger_parameter(&cond.parameter)
            || matches!(value, Some(AnimatorParameterValue::Trigger))
            || value.is_none();
        let truthy = match value {
            Some(AnimatorParameterValue::Bool(b)) => *b,
            Some(AnimatorParameterValue::Int(i)) => *i != 0,
            Some(AnimatorParameterValue::Float(f)) => *f > 0.0,
            Some(AnimatorParameterValue::Trigger) | None => trigger_set,
        };
        let number = match value {
            Some(AnimatorParameterValue::Float(f)) => *f as f64,
            Some(AnimatorParameterValue::Int(i)) => *i as f64,
            Some(AnimatorParameterValue::Bool(b)) => {
                if *b {
                    1.0
                } else {
                    0.0
                }
            }
            _ => {
                if trigger_set {
                    1.0
                } else {
                    0.0
                }
            }
        };
        let threshold = cond.threshold as f64;
        match cond.mode {
            ConditionMode::If => truthy,
            ConditionMode::IfNot => !truthy,
            ConditionMode::Greater => !is_trigger && number > threshold,
            ConditionMode::Less => !is_trigger && number < threshold,
            ConditionMode::Equals => !is_trigger && (number - threshold).abs() < 1e-4,
            ConditionMode::NotEqual => !is_trigger && (number - threshold).abs() >= 1e-4,
        }
    }

    pub(super) fn conditions_pass(
        &self,
        controller: &AnimatorController,
        conditions: &[AnimatorCondition],
    ) -> bool {
        conditions
            .iter()
            .all(|c| self.condition_truth(controller, c))
    }
}

fn clip_key(clip: &AnimationClip) -> String {
    let trimmed = clip.name.trim();
    if trimmed.is_empty() {
        "Clip".to_string()
    } else {
        trimmed.to_string()
    }
}

crate::impl_component!(Animator, "Animator");
