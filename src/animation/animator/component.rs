use std::collections::{BTreeSet, HashMap};

use serde::{Deserialize, Serialize};

use super::controller::AnimatorController;
use super::parameters::{AnimatorCondition, AnimatorParameterValue, ConditionMode};
use super::pose::Crossfade;

/// Animator component with runtime state. Put it on the root of the animated hierarchy.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Animator {
    /// State machine asset that defines parameters, states and transitions.
    pub controller: AnimatorController,
    /// When `false`, [`step_animator`](crate::animation::animator::step_animator) does not advance this animator.
    pub enabled: bool,
    /// Playback speed multiplier applied to all states. Finite values are clamped to `>= 0`;
    /// non-finite values pause playback.
    pub speed: f32,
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
}

impl Animator {
    /// Creates an animator for `controller`, copies parameter defaults and enters the default
    /// state.
    pub fn new(controller: AnimatorController) -> Self {
        let mut animator = Self {
            controller,
            enabled: true,
            speed: 1.0,
            params: HashMap::new(),
            triggers: BTreeSet::new(),
            current_state: String::new(),
            current_time: 0.0,
            prev_time: 0.0,
            crossfade: None,
            initialized: false,
        };
        animator.ensure_initialized();
        animator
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

crate::impl_component!(Animator, "Animator");
