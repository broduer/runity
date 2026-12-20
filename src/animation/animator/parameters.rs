use serde::{Deserialize, Serialize};

/// Value stored in an animator parameter.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum AnimatorParameterValue {
    /// Floating-point parameter value, usually compared against thresholds.
    Float(f32),
    /// 32-bit integer parameter value.
    Int(i32),
    /// Boolean parameter value.
    Bool(bool),
    /// Trigger parameters are runtime-only: they are set by name and consumed by transitions.
    Trigger,
}

/// Declaration of an animator parameter and its default value.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AnimatorParameter {
    /// Parameter name used by transitions and runtime setters.
    pub name: String,
    /// Value assigned when an [`Animator`](super::Animator) is initialized and no runtime value exists.
    pub default_value: AnimatorParameterValue,
}

impl AnimatorParameter {
    /// Creates a float parameter with the given default value.
    pub fn float(name: impl Into<String>, default: f32) -> Self {
        Self {
            name: name.into(),
            default_value: AnimatorParameterValue::Float(default),
        }
    }
    /// Creates an int parameter with the given default value.
    pub fn int(name: impl Into<String>, default: i32) -> Self {
        Self {
            name: name.into(),
            default_value: AnimatorParameterValue::Int(default),
        }
    }
    /// Creates a bool parameter with the given default value.
    pub fn bool(name: impl Into<String>, default: bool) -> Self {
        Self {
            name: name.into(),
            default_value: AnimatorParameterValue::Bool(default),
        }
    }
    /// Creates a trigger parameter. Triggers have no stored value and are set at runtime with
    /// [`Animator::set_trigger`](crate::animation::animator::Animator::set_trigger).
    pub fn trigger(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            default_value: AnimatorParameterValue::Trigger,
        }
    }
}

/// Comparison used by a transition condition.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConditionMode {
    /// True for a set bool, a positive float, a non-zero integer, or a set trigger.
    #[default]
    If,
    /// True when the [`ConditionMode::If`] test is false.
    IfNot,
    /// Numeric comparison `value > threshold`. Never matches triggers or unset parameters.
    Greater,
    /// Numeric comparison `value < threshold`. Never matches triggers or unset parameters.
    Less,
    /// Numeric comparison within `1e-4` of `threshold`. Never matches triggers or unset parameters.
    Equals,
    /// Numeric comparison at least `1e-4` away from `threshold`. Never matches triggers or unset
    /// parameters.
    NotEqual,
}

/// One predicate on an animator parameter.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AnimatorCondition {
    /// Name of the animator parameter to test.
    pub parameter: String,
    /// Comparison applied to the parameter.
    pub mode: ConditionMode,
    /// Numeric threshold used by comparison modes; ignored by `If` and `IfNot`.
    pub threshold: f32,
}

impl AnimatorCondition {
    /// Creates a condition that passes when `parameter` is truthy (set bool, positive float,
    /// non-zero integer, or set trigger).
    pub fn if_set(parameter: impl Into<String>) -> Self {
        Self {
            parameter: parameter.into(),
            mode: ConditionMode::If,
            threshold: 0.0,
        }
    }
    /// Creates a condition that passes when `parameter` is falsy.
    pub fn if_not_set(parameter: impl Into<String>) -> Self {
        Self {
            parameter: parameter.into(),
            mode: ConditionMode::IfNot,
            threshold: 0.0,
        }
    }
    /// Creates a [`ConditionMode::Greater`] condition with the given threshold.
    pub fn greater(parameter: impl Into<String>, threshold: f32) -> Self {
        Self {
            parameter: parameter.into(),
            mode: ConditionMode::Greater,
            threshold,
        }
    }
    /// Creates a [`ConditionMode::Less`] condition with the given threshold.
    pub fn less(parameter: impl Into<String>, threshold: f32) -> Self {
        Self {
            parameter: parameter.into(),
            mode: ConditionMode::Less,
            threshold,
        }
    }
    /// Creates a [`ConditionMode::Equals`] condition with the given threshold.
    pub fn equals(parameter: impl Into<String>, threshold: f32) -> Self {
        Self {
            parameter: parameter.into(),
            mode: ConditionMode::Equals,
            threshold,
        }
    }
    /// Creates a [`ConditionMode::NotEqual`] condition with the given threshold.
    pub fn not_equal(parameter: impl Into<String>, threshold: f32) -> Self {
        Self {
            parameter: parameter.into(),
            mode: ConditionMode::NotEqual,
            threshold,
        }
    }
}
