use serde::{Deserialize, Serialize};

use crate::animation::clip::AnimationClip;

use super::parameters::{AnimatorCondition, AnimatorParameter, AnimatorParameterValue};

/// Transition to another state when all conditions pass and exit time (if any) is reached.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AnimatorTransition {
    /// Name of the state to enter when the transition fires.
    pub destination: String,
    /// Conditions that must all pass; an empty list always passes.
    pub conditions: Vec<AnimatorCondition>,
    /// Normalized exit time in 0..=1. Zero means "no exit time requirement".
    pub exit_time: f32,
    /// Crossfade duration in seconds. Zero means instant.
    pub duration: f32,
}

impl AnimatorTransition {
    /// Creates a transition to `destination` with no conditions, no exit-time requirement and an
    /// instant crossfade.
    pub fn new(destination: impl Into<String>) -> Self {
        Self {
            destination: destination.into(),
            conditions: Vec::new(),
            exit_time: 0.0,
            duration: 0.0,
        }
    }

    /// Adds a condition that must pass before the transition can fire.
    pub fn with_condition(mut self, condition: AnimatorCondition) -> Self {
        self.conditions.push(condition);
        self
    }

    /// Sets the normalized exit time (clamped to `0..=1`); non-finite values clear the
    /// requirement. Zero disables the exit-time requirement.
    pub fn with_exit_time(mut self, exit_time: f32) -> Self {
        self.exit_time = if exit_time.is_finite() {
            exit_time.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self
    }

    /// Sets the crossfade duration in seconds. Non-finite or non-positive values become `0.0`
    /// (instant).
    pub fn with_duration(mut self, duration: f32) -> Self {
        self.duration = if duration.is_finite() && duration > 0.0 {
            duration
        } else {
            0.0
        };
        self
    }
}

/// A state holds one optional clip and the transitions leaving it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AnimatorState {
    /// State name, unique within its controller.
    pub name: String,
    /// Clip evaluated while the state is active, or `None` for an empty state.
    pub clip: Option<AnimationClip>,
    /// Playback speed multiplier for this state's clip.
    pub speed: f32,
    /// Transitions checked against the state's clip while it is active.
    pub transitions: Vec<AnimatorTransition>,
}

impl AnimatorState {
    /// Creates a state with an optional clip, speed `1.0` and no transitions.
    pub fn new(name: impl Into<String>, clip: Option<AnimationClip>) -> Self {
        Self {
            name: name.into(),
            clip,
            speed: 1.0,
            transitions: Vec::new(),
        }
    }

    /// Sets the state playback speed; non-finite values fall back to `1.0`.
    pub fn with_speed(mut self, speed: f32) -> Self {
        self.speed = if speed.is_finite() { speed } else { 1.0 };
        self
    }

    /// Adds a transition leaving this state and returns `&mut Self` for chaining.
    pub fn add_transition(&mut self, transition: AnimatorTransition) -> &mut Self {
        self.transitions.push(transition);
        self
    }
}

/// A reusable animator state machine.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AnimatorController {
    /// Display name of the controller.
    pub name: String,
    /// Declared parameters, including their default values.
    pub parameters: Vec<AnimatorParameter>,
    /// States in insertion order. The first state is used when `default_state` is empty or
    /// missing.
    pub states: Vec<AnimatorState>,
    /// Name of the state entered first. Empty falls back to the first state.
    pub default_state: String,
}

impl AnimatorController {
    /// Creates an empty controller with the given name.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            parameters: Vec::new(),
            states: Vec::new(),
            default_state: String::new(),
        }
    }

    /// Adds or replaces a parameter by name and returns `&mut Self` for chaining.
    pub fn add_parameter(&mut self, parameter: AnimatorParameter) -> &mut Self {
        if let Some(existing) = self
            .parameters
            .iter_mut()
            .find(|p| p.name == parameter.name)
        {
            *existing = parameter;
        } else {
            self.parameters.push(parameter);
        }
        self
    }

    /// Adds or replaces a state by name and returns `&mut Self` for chaining. If `default_state`
    /// is empty, it is set to the first added state's name.
    pub fn add_state(&mut self, state: AnimatorState) -> &mut Self {
        if self.default_state.is_empty() {
            self.default_state = state.name.clone();
        }
        if let Some(existing) = self.states.iter_mut().find(|s| s.name == state.name) {
            *existing = state;
        } else {
            self.states.push(state);
        }
        self
    }

    /// Borrows the state named `name`, or `None` when it does not exist.
    pub fn state(&self, name: &str) -> Option<&AnimatorState> {
        self.states.iter().find(|s| s.name == name)
    }

    /// Mutably borrows the state named `name`, or `None` when it does not exist.
    pub fn state_mut(&mut self, name: &str) -> Option<&mut AnimatorState> {
        self.states.iter_mut().find(|s| s.name == name)
    }

    /// Adds a transition leaving state `from`.
    pub fn add_transition(&mut self, from: &str, transition: AnimatorTransition) -> bool {
        match self.state_mut(from) {
            Some(s) => {
                s.transitions.push(transition);
                true
            }
            None => false,
        }
    }

    pub(super) fn default_state_name(&self) -> Option<&str> {
        if !self.default_state.is_empty() && self.state(&self.default_state).is_some() {
            Some(self.default_state.as_str())
        } else {
            self.states.first().map(|s| s.name.as_str())
        }
    }

    pub(super) fn is_trigger_parameter(&self, name: &str) -> bool {
        self.parameters
            .iter()
            .any(|p| p.name == name && p.default_value == AnimatorParameterValue::Trigger)
    }
}
