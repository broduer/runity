//! Behavior trees, blackboards, steering helpers and perception queries.

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::core::{Entity, Scene};
use crate::math::{Quat, Vec3};

/// Result of ticking a behavior tree node.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BehaviorStatus {
    /// The node completed its goal successfully.
    Success,
    /// The node could not complete its goal.
    Failure,
    /// The node needs more ticks to finish.
    Running,
}

/// A dynamically typed value stored in a [`Blackboard`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum AiValue {
    /// Boolean value.
    Bool(bool),
    /// Signed 64-bit integer value.
    Int(i64),
    /// Single-precision floating-point value.
    Float(f32),
    /// UTF-8 text value.
    Text(String),
    /// Three-dimensional vector value.
    Vec3(Vec3),
}

impl AiValue {
    /// Truthiness: nonzero numbers, non-empty text, non-zero vectors and `true` are truthy.
    pub fn as_bool(&self) -> bool {
        match self {
            AiValue::Bool(b) => *b,
            AiValue::Int(i) => *i != 0,
            AiValue::Float(f) => f.is_finite() && *f != 0.0,
            AiValue::Text(s) => !s.is_empty(),
            AiValue::Vec3(v) => v.is_finite() && v.sqr_magnitude() > 0.0,
        }
    }

    /// Numeric view: bool becomes 0/1, ints and floats convert, other variants give 0.
    pub fn as_f32(&self) -> f32 {
        match self {
            AiValue::Bool(b) => {
                if *b {
                    1.0
                } else {
                    0.0
                }
            }
            AiValue::Int(i) => *i as f32,
            AiValue::Float(f) => *f,
            _ => 0.0,
        }
    }

    /// Integer view: floats truncate, bool becomes 0/1, other variants give 0.
    pub fn as_i64(&self) -> i64 {
        match self {
            AiValue::Bool(b) => {
                if *b {
                    1
                } else {
                    0
                }
            }
            AiValue::Int(i) => *i,
            AiValue::Float(f) => {
                if f.is_finite() {
                    *f as i64
                } else {
                    0
                }
            }
            _ => 0,
        }
    }

    /// Text view, or `None` for non-text values.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            AiValue::Text(s) => Some(s.as_str()),
            _ => None,
        }
    }
}

impl From<bool> for AiValue {
    fn from(v: bool) -> Self {
        AiValue::Bool(v)
    }
}
impl From<i64> for AiValue {
    fn from(v: i64) -> Self {
        AiValue::Int(v)
    }
}
impl From<i32> for AiValue {
    fn from(v: i32) -> Self {
        AiValue::Int(v as i64)
    }
}
impl From<f32> for AiValue {
    fn from(v: f32) -> Self {
        AiValue::Float(v)
    }
}
impl From<String> for AiValue {
    fn from(v: String) -> Self {
        AiValue::Text(v)
    }
}
impl From<&str> for AiValue {
    fn from(v: &str) -> Self {
        AiValue::Text(v.to_string())
    }
}
impl From<Vec3> for AiValue {
    fn from(v: Vec3) -> Self {
        AiValue::Vec3(v)
    }
}

/// Shared key/value memory for behavior trees and agents.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Blackboard {
    entries: BTreeMap<String, AiValue>,
}

impl Blackboard {
    /// Creates an empty blackboard.
    pub fn new() -> Self {
        Self::default()
    }

    /// Stores `value` under `key`, replacing any previous value.
    pub fn set(&mut self, key: impl Into<String>, value: impl Into<AiValue>) {
        self.entries.insert(key.into(), value.into());
    }

    /// Returns the value stored under `key`, or `None` when the key is absent.
    pub fn get(&self, key: &str) -> Option<&AiValue> {
        self.entries.get(key)
    }

    /// Truthiness of the value stored under `key` (see [`AiValue::as_bool`]); `false` when absent.
    pub fn get_bool(&self, key: &str) -> bool {
        self.get(key).map(|v| v.as_bool()).unwrap_or(false)
    }

    /// Numeric value stored under `key` (see [`AiValue::as_f32`]); `0.0` when absent.
    pub fn get_f32(&self, key: &str) -> f32 {
        self.get(key).map(|v| v.as_f32()).unwrap_or(0.0)
    }

    /// Integer value stored under `key` (see [`AiValue::as_i64`]); `0` when absent.
    pub fn get_i64(&self, key: &str) -> i64 {
        self.get(key).map(|v| v.as_i64()).unwrap_or(0)
    }

    /// Text stored under `key`, or `None` when absent or not an [`AiValue::Text`].
    pub fn get_text(&self, key: &str) -> Option<&str> {
        self.get(key).and_then(|v| v.as_str())
    }

    /// Removes and returns the value stored under `key`, if any.
    pub fn remove(&mut self, key: &str) -> Option<AiValue> {
        self.entries.remove(key)
    }

    /// True when `key` has a stored value.
    pub fn contains(&self, key: &str) -> bool {
        self.entries.contains_key(key)
    }

    /// Removes all entries.
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// Number of stored entries.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// True when no entries are stored.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Iterates over all keys in sorted order.
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.entries.keys().map(|k| k.as_str())
    }
}

/// Predicate used by [`BehaviorNode::Condition`].
pub trait AiCondition {
    /// Returns `true` when the condition passes for `blackboard`.
    fn check(&self, blackboard: &Blackboard) -> bool;
}

impl<F: Fn(&Blackboard) -> bool> AiCondition for F {
    fn check(&self, blackboard: &Blackboard) -> bool {
        self(blackboard)
    }
}

/// Leaf action used by [`BehaviorNode::Action`].
pub trait AiAction {
    /// Runs one tick of the action with mutable blackboard access and `dt` seconds of
    /// elapsed time (non-negative and finite when called from a behavior tree).
    fn tick(&mut self, blackboard: &mut Blackboard, dt: f32) -> BehaviorStatus;
}

impl<F: FnMut(&mut Blackboard, f32) -> BehaviorStatus> AiAction for F {
    fn tick(&mut self, blackboard: &mut Blackboard, dt: f32) -> BehaviorStatus {
        self(blackboard, dt)
    }
}

/// A behavior tree node. Sequence/Selector nodes keep a running child index, so they
/// resume at the child that returned [`BehaviorStatus::Running`] on the next tick.
pub enum BehaviorNode {
    /// Runs `children` in order until one returns `Running` or `Failure`. On success it
    /// restarts from the first child; on failure it resets to the first child.
    Sequence {
        /// Child nodes evaluated from left to right.
        children: Vec<BehaviorNode>,
        /// Index of the child that is currently running (or the next child to tick).
        index: usize,
    },
    /// Runs `children` in order until one returns `Running` or `Success`. On success or when
    /// all children fail it resets to the first child.
    Selector {
        /// Child nodes evaluated from left to right.
        children: Vec<BehaviorNode>,
        /// Index of the child that is currently running (or the next child to tick).
        index: usize,
    },
    /// Ticks its child and swaps `Success` with `Failure`; `Running` passes through.
    Inverter(Box<BehaviorNode>),
    /// Repeats the child `times` times (`None` = forever). Yields `Running` between
    /// iterations and returns `Failure` immediately when the child fails.
    Repeat {
        /// The child node to repeat.
        child: Box<BehaviorNode>,
        /// Number of successful iterations before the repeat succeeds; `None` repeats forever.
        times: Option<u32>,
        /// Successful iterations completed in the current repeat cycle.
        completed: u32,
    },
    /// Ticks its child and returns `Success` when the child finishes (with `Success` or
    /// `Failure`); `Running` passes through.
    Succeeder(Box<BehaviorNode>),
    /// Ticks its child and returns `Failure` when the child finishes (with `Success` or
    /// `Failure`); `Running` passes through.
    Failer(Box<BehaviorNode>),
    /// Leaf that returns `Success` when `predicate` is true, otherwise `Failure`.
    Condition {
        /// Optional debug name shown by the `Debug` implementation.
        label: Option<String>,
        /// Predicate evaluated on each tick with the tree's blackboard.
        predicate: Box<dyn AiCondition>,
    },
    /// Leaf that delegates each tick to an action.
    Action {
        /// Optional debug name shown by the `Debug` implementation.
        label: Option<String>,
        /// Action invoked on each tick with the blackboard and delta time.
        action: Box<dyn AiAction>,
    },
    /// Returns `Running` until `seconds` of tick time have elapsed, then returns `Success`.
    Wait {
        /// Required wait time in seconds; non-positive or non-finite values succeed immediately.
        seconds: f32,
        /// Time accumulated in the current wait, in seconds.
        elapsed: f32,
    },
}

impl fmt::Debug for BehaviorNode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BehaviorNode::Sequence { children, index } => f
                .debug_struct("Sequence")
                .field("children", &children.len())
                .field("index", index)
                .finish(),
            BehaviorNode::Selector { children, index } => f
                .debug_struct("Selector")
                .field("children", &children.len())
                .field("index", index)
                .finish(),
            BehaviorNode::Inverter(c) => f.debug_tuple("Inverter").field(c).finish(),
            BehaviorNode::Repeat {
                child,
                times,
                completed,
            } => f
                .debug_struct("Repeat")
                .field("child", child)
                .field("times", times)
                .field("completed", completed)
                .finish(),
            BehaviorNode::Succeeder(c) => f.debug_tuple("Succeeder").field(c).finish(),
            BehaviorNode::Failer(c) => f.debug_tuple("Failer").field(c).finish(),
            BehaviorNode::Condition { label, .. } => {
                f.debug_tuple("Condition").field(label).finish()
            }
            BehaviorNode::Action { label, .. } => f.debug_tuple("Action").field(label).finish(),
            BehaviorNode::Wait { seconds, elapsed } => f
                .debug_struct("Wait")
                .field("seconds", seconds)
                .field("elapsed", elapsed)
                .finish(),
        }
    }
}

impl BehaviorNode {
    /// Runs all children in order until one fails or is running.
    pub fn sequence(children: Vec<BehaviorNode>) -> Self {
        BehaviorNode::Sequence { children, index: 0 }
    }

    /// Runs children in order until one succeeds or is running.
    pub fn selector(children: Vec<BehaviorNode>) -> Self {
        BehaviorNode::Selector { children, index: 0 }
    }

    /// Swaps Success and Failure; Running stays Running.
    pub fn inverter(child: BehaviorNode) -> Self {
        BehaviorNode::Inverter(Box::new(child))
    }

    /// Repeats `child` up to `times` successes. `times == 0` repeats forever.
    pub fn repeat(child: BehaviorNode, times: u32) -> Self {
        BehaviorNode::Repeat {
            child: Box::new(child),
            times: if times == 0 { None } else { Some(times) },
            completed: 0,
        }
    }

    /// Repeats `child` forever.
    pub fn repeat_forever(child: BehaviorNode) -> Self {
        BehaviorNode::Repeat {
            child: Box::new(child),
            times: None,
            completed: 0,
        }
    }

    /// Returns Success once the child completes with either Success or Failure.
    pub fn succeeder(child: BehaviorNode) -> Self {
        BehaviorNode::Succeeder(Box::new(child))
    }

    /// Returns Failure once the child completes with either Success or Failure.
    pub fn failer(child: BehaviorNode) -> Self {
        BehaviorNode::Failer(Box::new(child))
    }

    /// Leaf that returns Success when the predicate is true, otherwise Failure.
    pub fn condition(predicate: impl Fn(&Blackboard) -> bool + 'static) -> Self {
        BehaviorNode::Condition {
            label: None,
            predicate: Box::new(predicate),
        }
    }

    /// Named condition for debugging.
    pub fn named_condition(
        label: impl Into<String>,
        predicate: impl Fn(&Blackboard) -> bool + 'static,
    ) -> Self {
        BehaviorNode::Condition {
            label: Some(label.into()),
            predicate: Box::new(predicate),
        }
    }

    /// Leaf that calls an action closure on every tick.
    pub fn action(action: impl FnMut(&mut Blackboard, f32) -> BehaviorStatus + 'static) -> Self {
        BehaviorNode::Action {
            label: None,
            action: Box::new(action),
        }
    }

    /// Named action for debugging.
    pub fn named_action(
        label: impl Into<String>,
        action: impl FnMut(&mut Blackboard, f32) -> BehaviorStatus + 'static,
    ) -> Self {
        BehaviorNode::Action {
            label: Some(label.into()),
            action: Box::new(action),
        }
    }

    /// Waits for `seconds` of tick time before returning Success.
    pub fn wait(seconds: f32) -> Self {
        BehaviorNode::Wait {
            seconds: if seconds.is_finite() {
                seconds.max(0.0)
            } else {
                0.0
            },
            elapsed: 0.0,
        }
    }

    /// Resets all running state in this subtree so it can be reused from the start.
    pub fn reset(&mut self) {
        match self {
            BehaviorNode::Sequence { children, index }
            | BehaviorNode::Selector { children, index } => {
                *index = 0;
                for c in children {
                    c.reset();
                }
            }
            BehaviorNode::Inverter(c) | BehaviorNode::Succeeder(c) | BehaviorNode::Failer(c) => {
                c.reset()
            }
            BehaviorNode::Repeat {
                child, completed, ..
            } => {
                *completed = 0;
                child.reset();
            }
            BehaviorNode::Condition { .. } | BehaviorNode::Action { .. } => {}
            BehaviorNode::Wait { elapsed, .. } => *elapsed = 0.0,
        }
    }

    /// Ticks this node once.
    pub fn tick(&mut self, blackboard: &mut Blackboard, dt: f32) -> BehaviorStatus {
        let dt = if dt.is_finite() && dt > 0.0 { dt } else { 0.0 };
        match self {
            BehaviorNode::Sequence { children, index } => {
                if children.is_empty() {
                    return BehaviorStatus::Success;
                }
                while *index < children.len() {
                    match children[*index].tick(blackboard, dt) {
                        BehaviorStatus::Running => return BehaviorStatus::Running,
                        BehaviorStatus::Failure => {
                            *index = 0;
                            return BehaviorStatus::Failure;
                        }
                        BehaviorStatus::Success => *index += 1,
                    }
                }
                *index = 0;
                BehaviorStatus::Success
            }
            BehaviorNode::Selector { children, index } => {
                if children.is_empty() {
                    return BehaviorStatus::Failure;
                }
                while *index < children.len() {
                    match children[*index].tick(blackboard, dt) {
                        BehaviorStatus::Running => return BehaviorStatus::Running,
                        BehaviorStatus::Success => {
                            *index = 0;
                            return BehaviorStatus::Success;
                        }
                        BehaviorStatus::Failure => *index += 1,
                    }
                }
                *index = 0;
                BehaviorStatus::Failure
            }
            BehaviorNode::Inverter(child) => match child.tick(blackboard, dt) {
                BehaviorStatus::Success => BehaviorStatus::Failure,
                BehaviorStatus::Failure => BehaviorStatus::Success,
                BehaviorStatus::Running => BehaviorStatus::Running,
            },
            BehaviorNode::Repeat {
                child,
                times,
                completed,
            } => match child.tick(blackboard, dt) {
                BehaviorStatus::Running => BehaviorStatus::Running,
                BehaviorStatus::Failure => {
                    *completed = 0;
                    BehaviorStatus::Failure
                }
                BehaviorStatus::Success => match times {
                    Some(t) => {
                        *completed = completed.saturating_add(1);
                        if *completed >= *t {
                            *completed = 0;
                            BehaviorStatus::Success
                        } else {
                            BehaviorStatus::Running
                        }
                    }
                    None => BehaviorStatus::Running,
                },
            },
            BehaviorNode::Succeeder(child) => match child.tick(blackboard, dt) {
                BehaviorStatus::Running => BehaviorStatus::Running,
                _ => BehaviorStatus::Success,
            },
            BehaviorNode::Failer(child) => match child.tick(blackboard, dt) {
                BehaviorStatus::Running => BehaviorStatus::Running,
                _ => BehaviorStatus::Failure,
            },
            BehaviorNode::Condition { predicate, .. } => {
                if predicate.check(blackboard) {
                    BehaviorStatus::Success
                } else {
                    BehaviorStatus::Failure
                }
            }
            BehaviorNode::Action { action, .. } => action.tick(blackboard, dt),
            BehaviorNode::Wait { seconds, elapsed } => {
                if !seconds.is_finite() || *seconds <= 0.0 {
                    *elapsed = 0.0;
                    return BehaviorStatus::Success;
                }
                *elapsed += dt;
                if *elapsed + 1e-6 >= *seconds {
                    *elapsed = 0.0;
                    BehaviorStatus::Success
                } else {
                    BehaviorStatus::Running
                }
            }
        }
    }
}

/// A behavior tree owning its root node and blackboard.
pub struct BehaviorTree {
    /// Root node of the tree.
    pub root: BehaviorNode,
    /// Shared key/value memory passed to nodes on every tick.
    pub blackboard: Blackboard,
}

impl BehaviorTree {
    /// Creates a tree from `root` with an empty blackboard.
    pub fn new(root: BehaviorNode) -> Self {
        Self {
            root,
            blackboard: Blackboard::new(),
        }
    }

    /// Creates a tree from `root` and an existing blackboard.
    pub fn with_blackboard(root: BehaviorNode, blackboard: Blackboard) -> Self {
        Self { root, blackboard }
    }

    /// Ticks the root node with `dt` seconds. Invalid `dt` is treated as zero.
    pub fn tick(&mut self, dt: f32) -> BehaviorStatus {
        self.root.tick(&mut self.blackboard, dt)
    }

    /// Resets the tree state; the blackboard is kept.
    pub fn reset(&mut self) {
        self.root.reset();
    }
}

// ---------------------------------------------------------------------------
// Steering
// ---------------------------------------------------------------------------

fn finite_speed(max_speed: f32) -> f32 {
    if max_speed.is_finite() {
        max_speed.max(0.0)
    } else {
        0.0
    }
}

/// Steering velocity toward `target` at up to `max_speed`.
pub fn seek(position: Vec3, target: Vec3, max_speed: f32) -> Vec3 {
    if !position.is_finite() || !target.is_finite() {
        return Vec3::ZERO;
    }
    let speed = finite_speed(max_speed);
    let delta = target - position;
    let dist = delta.magnitude();
    if dist <= 1e-6 || speed <= 0.0 {
        return Vec3::ZERO;
    }
    delta / dist * speed
}

/// Steering velocity directly away from `target` at up to `max_speed`.
pub fn flee(position: Vec3, target: Vec3, max_speed: f32) -> Vec3 {
    if !position.is_finite() || !target.is_finite() {
        return Vec3::ZERO;
    }
    let speed = finite_speed(max_speed);
    let delta = position - target;
    let dist = delta.magnitude();
    if dist <= 1e-6 || speed <= 0.0 {
        return Vec3::ZERO;
    }
    delta / dist * speed
}

/// Steering velocity toward `target` that slows down linearly inside `slowing_radius`.
pub fn arrive(position: Vec3, target: Vec3, max_speed: f32, slowing_radius: f32) -> Vec3 {
    if !position.is_finite() || !target.is_finite() {
        return Vec3::ZERO;
    }
    let speed = finite_speed(max_speed);
    let radius = if slowing_radius.is_finite() && slowing_radius > 0.0 {
        slowing_radius
    } else {
        0.0
    };
    let delta = target - position;
    let dist = delta.magnitude();
    if dist <= 1e-6 || speed <= 0.0 {
        return Vec3::ZERO;
    }
    let scale = if radius > 0.0 {
        (dist / radius).min(1.0)
    } else {
        1.0
    };
    delta / dist * (speed * scale)
}

/// Returns a unit steering direction toward a point on a circle of `radius` projected
/// ahead of `position` along `forward`, rotated by `angle_radians` around the up axis.
/// A zero `forward` returns `Vec3::ZERO`; non-finite inputs are sanitized.
pub fn wander(position: Vec3, forward: Vec3, radius: f32, angle_radians: f32) -> Vec3 {
    if !position.is_finite() || !forward.is_finite() {
        return Vec3::ZERO;
    }
    let fwd = forward.normalized();
    if fwd == Vec3::ZERO {
        return Vec3::ZERO;
    }
    let radius = if radius.is_finite() {
        radius.abs()
    } else {
        0.0
    };
    let angle = if angle_radians.is_finite() {
        angle_radians
    } else {
        0.0
    };
    let right = Vec3::UP.cross(fwd);
    let right = if right == Vec3::ZERO {
        Vec3::RIGHT
    } else {
        right.normalized()
    };
    let up = fwd.cross(right).normalized();
    let offset = right * (angle.cos() * radius) + up * (angle.sin() * radius);
    let dir = (fwd + offset).normalized();
    if dir == Vec3::ZERO || !dir.is_finite() {
        Vec3::ZERO
    } else {
        dir
    }
}

/// Steers away from nearby neighbors. Each neighbor closer than `separation_radius`
/// contributes a weighted repulsion; the result is normalized to at most `max_speed`.
pub fn separate(
    position: Vec3,
    neighbors: &[Vec3],
    separation_radius: f32,
    max_speed: f32,
) -> Vec3 {
    if !position.is_finite() || !separation_radius.is_finite() || separation_radius <= 0.0 {
        return Vec3::ZERO;
    }
    let speed = finite_speed(max_speed);
    if speed <= 0.0 {
        return Vec3::ZERO;
    }
    let mut push = Vec3::ZERO;
    for &n in neighbors {
        if !n.is_finite() {
            continue;
        }
        let away = position - n;
        let dist = away.magnitude();
        if dist >= separation_radius {
            continue;
        }
        let weight = 1.0 - dist / separation_radius;
        if dist > 1e-6 {
            push += away / dist * weight;
        } else {
            push += Vec3::RIGHT * weight;
        }
    }
    if !push.is_finite() || push == Vec3::ZERO {
        return Vec3::ZERO;
    }
    let dir = push.normalized();
    if dir == Vec3::ZERO {
        Vec3::ZERO
    } else {
        dir * speed
    }
}

// ---------------------------------------------------------------------------
// Perception
// ---------------------------------------------------------------------------

/// Returns `true` when `target` is active, within `range`, inside a field-of-view cone of
/// `fov_deg` degrees around `forward`, and not occluded by another collider.
///
/// The target's own colliders are ignored for occlusion. Triggers do not occlude.
pub fn can_see_from(
    scene: &Scene,
    eye: Vec3,
    forward: Vec3,
    target: Entity,
    range: f32,
    fov_deg: f32,
) -> bool {
    if !eye.is_finite() || !range.is_finite() || range < 0.0 || !fov_deg.is_finite() {
        return false;
    }
    let Some(obj) = scene.get(target) else {
        return false;
    };
    if !scene.is_active(target) {
        return false;
    }
    let _ = obj;
    let target_pos = scene.position(target);
    if !target_pos.is_finite() {
        return false;
    }
    let to = target_pos - eye;
    let dist = to.magnitude();
    if !dist.is_finite() || dist > range {
        return false;
    }
    if dist <= 1e-6 {
        return true;
    }
    let dir = to / dist;
    let fov = fov_deg.clamp(0.0, 360.0);
    if fov < 360.0 {
        let fwd = forward.normalized();
        if fwd == Vec3::ZERO {
            return false;
        }
        let cos_half = (fov * 0.5).to_radians().cos();
        if dir.dot(fwd) < cos_half - 1e-5 {
            return false;
        }
    }
    match crate::physics::raycast(scene, eye, dir, dist, u32::MAX, false) {
        None => true,
        Some(hit) => hit.entity == target,
    }
}

/// [`can_see_from`] with the view cone centered on world forward (`+Z`).
pub fn can_see(scene: &Scene, eye: Vec3, target: Entity, range: f32, fov_deg: f32) -> bool {
    can_see_from(scene, eye, Vec3::FORWARD, target, range, fov_deg)
}

#[allow(dead_code)]
fn _assert_quat_available(_q: Quat) {}
