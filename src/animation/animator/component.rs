use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::{Deserialize, Serialize};

use crate::animation::clip::AnimationClip;

use super::controller::AnimatorController;
use super::parameters::{AnimatorCondition, AnimatorParameterValue, ConditionMode};
use super::pose::{ClipCrossfade, Crossfade};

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

    /// Removes the clip stored under `name` and stops playback if it is the active clip.
    pub fn remove_clip(&mut self, name: &str) -> Option<AnimationClip> {
        let removed = self.clips.remove(name);
        if removed.is_some() && self.current_clip.as_deref() == Some(name) {
            self.current_clip = None;
            self.clip_time = 0.0;
            self.clip_crossfade = None;
            if self.start_clip.as_deref() == Some(name) {
                self.start_clip = None;
            }
        }
        removed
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
        was_active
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
