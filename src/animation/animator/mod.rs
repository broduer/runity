//! Animator controller state machines, parameters, transitions and crossfades.

mod component;
mod controller;
mod parameters;
mod pose;
mod step;
#[cfg(test)]
mod tests;

pub use component::Animator;
pub use controller::{AnimatorController, AnimatorState, AnimatorTransition};
pub use parameters::{AnimatorCondition, AnimatorParameter, AnimatorParameterValue, ConditionMode};
pub use step::{step_animator, step_animators};
