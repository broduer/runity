//! Animation clips: keyed tracks that target objects by hierarchy path.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::core::{Entity, Scene};
use crate::math::{Mathf, Quat, Vec3};

use super::curve::TangentMode;
use super::root_motion::RootMotion;

/// Resolves a path relative to `root` inside a scene.
///
/// An empty path, `"."`, or `"/"` resolve to `root`. Segments are separated by `/`;
/// `".."` walks to the parent. The root object's own name may be used as the first
/// segment. Missing segments return `None`.
pub fn resolve_entity_path(scene: &Scene, root: Entity, path: &str) -> Option<Entity> {
    if !scene.contains(root) {
        return None;
    }
    let trimmed = path.trim();
    if trimmed.is_empty() || trimmed == "." || trimmed == "/" {
        return Some(root);
    }
    let root_name = scene.get(root).map(|o| o.name.as_str()).unwrap_or("");
    let mut segments: Vec<&str> = trimmed
        .split('/')
        .filter(|s| !s.is_empty() && *s != ".")
        .collect();
    if let Some((first, rest)) = segments.split_first() {
        if *first == root_name {
            segments = rest.to_vec();
        }
    }
    let mut current = root;
    for seg in segments {
        if seg == ".." {
            current = scene.parent(current)?;
            continue;
        }
        let mut found = None;
        for &c in scene.children(current) {
            if scene.get(c).map(|o| o.name == seg).unwrap_or(false) {
                found = Some(c);
                break;
            }
        }
        current = found?;
    }
    Some(current)
}

fn smooth_factor(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn lerp_vec3_mode(a: Vec3, b: Vec3, t: f32, mode: TangentMode) -> Vec3 {
    match mode {
        TangentMode::Constant => a,
        TangentMode::Linear => Vec3::lerp(a, b, t),
        TangentMode::Smooth => Vec3::lerp(a, b, smooth_factor(t)),
    }
}

fn lerp_quat_mode(a: Quat, b: Quat, t: f32, mode: TangentMode) -> Quat {
    match mode {
        TangentMode::Constant => a.normalized(),
        TangentMode::Linear => Quat::slerp(a, b, t),
        TangentMode::Smooth => Quat::slerp(a, b, smooth_factor(t)),
    }
}

/// A keyed vector value (position, scale, or Euler rotation).
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Vec3Key {
    /// Key time in seconds from the start of the clip.
    pub time: f32,
    /// Vector value at `time`.
    pub value: Vec3,
    /// Interpolation mode from this key to the next one.
    pub tangent_mode: TangentMode,
}

impl Vec3Key {
    /// Creates a key at `time` with `value` and the given `tangent_mode`.
    pub fn new(time: f32, value: Vec3, tangent_mode: TangentMode) -> Self {
        Self {
            time,
            value,
            tangent_mode,
        }
    }
    /// Creates a linearly interpolated key ([`TangentMode::Linear`]).
    pub fn linear(time: f32, value: Vec3) -> Self {
        Self::new(time, value, TangentMode::Linear)
    }
    /// Creates a smoothstep-interpolated key ([`TangentMode::Smooth`]).
    pub fn smooth(time: f32, value: Vec3) -> Self {
        Self::new(time, value, TangentMode::Smooth)
    }
    /// Creates a constant (step) key ([`TangentMode::Constant`]) that holds its value until the
    /// next key.
    pub fn constant(time: f32, value: Vec3) -> Self {
        Self::new(time, value, TangentMode::Constant)
    }
}

/// A keyed quaternion rotation.
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct QuatKey {
    /// Key time in seconds from the start of the clip.
    pub time: f32,
    /// Quaternion rotation at `time`; it is normalized when sampled.
    pub value: Quat,
    /// Interpolation mode from this key to the next one.
    pub tangent_mode: TangentMode,
}

impl QuatKey {
    /// Creates a key at `time` with `value` and the given `tangent_mode`.
    pub fn new(time: f32, value: Quat, tangent_mode: TangentMode) -> Self {
        Self {
            time,
            value,
            tangent_mode,
        }
    }
    /// Creates a linearly interpolated (slerp) key ([`TangentMode::Linear`]).
    pub fn linear(time: f32, value: Quat) -> Self {
        Self::new(time, value, TangentMode::Linear)
    }
    /// Creates a smoothstep-interpolated (slerp) key ([`TangentMode::Smooth`]).
    pub fn smooth(time: f32, value: Quat) -> Self {
        Self::new(time, value, TangentMode::Smooth)
    }
    /// Creates a constant (step) key ([`TangentMode::Constant`]) that holds its value until the
    /// next key.
    pub fn constant(time: f32, value: Quat) -> Self {
        Self::new(time, value, TangentMode::Constant)
    }
}

/// Which transform channel an animation track drives.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TrackKind {
    /// Drives local position with [`Vec3Key`] values.
    Position,
    /// Drives local rotation with [`QuatKey`] values.
    Rotation,
    /// Drives local scale with [`Vec3Key`] values.
    Scale,
    /// Drives local rotation from Euler angles in degrees with [`Vec3Key`] values.
    Euler,
}

/// A sampled track value.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum TrackValue {
    /// Sampled vector from a position, scale, or Euler track.
    Vector3(Vec3),
    /// Sampled quaternion from a rotation track.
    Rotation(Quat),
}

fn sample_vec3(keys: &[Vec3Key], time: f32) -> Option<Vec3> {
    if keys.is_empty() || !time.is_finite() {
        return keys.first().map(|k| k.value);
    }
    if time <= keys[0].time {
        return Some(keys[0].value);
    }
    let last = keys[keys.len() - 1];
    if time >= last.time {
        return Some(last.value);
    }
    for pair in keys.windows(2) {
        let a = pair[0];
        let b = pair[1];
        if time >= a.time && time <= b.time {
            let span = b.time - a.time;
            if span <= 1e-9 {
                return Some(b.value);
            }
            let t = (time - a.time) / span;
            return Some(lerp_vec3_mode(a.value, b.value, t, a.tangent_mode));
        }
    }
    Some(last.value)
}

fn sample_quat(keys: &[QuatKey], time: f32) -> Option<Quat> {
    if keys.is_empty() || !time.is_finite() {
        return keys.first().map(|k| k.value.normalized());
    }
    if time <= keys[0].time {
        return Some(keys[0].value.normalized());
    }
    let last = keys[keys.len() - 1];
    if time >= last.time {
        return Some(last.value.normalized());
    }
    for pair in keys.windows(2) {
        let a = pair[0];
        let b = pair[1];
        if time >= a.time && time <= b.time {
            let span = b.time - a.time;
            if span <= 1e-9 {
                return Some(b.value.normalized());
            }
            let t = (time - a.time) / span;
            return Some(lerp_quat_mode(a.value, b.value, t, a.tangent_mode));
        }
    }
    Some(last.value.normalized())
}

/// One animated channel bound to an object path relative to the clip root.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AnimationTrack {
    /// Hierarchy path relative to the root object (empty = the root itself).
    pub path: String,
    /// Transform channel this track drives; selects which key list is sampled.
    pub kind: TrackKind,
    /// Keys for [`TrackKind::Position`], [`TrackKind::Scale`] and [`TrackKind::Euler`], sorted by
    /// time.
    pub vec3_keys: Vec<Vec3Key>,
    /// Keys for [`TrackKind::Rotation`], sorted by time.
    pub quat_keys: Vec<QuatKey>,
}

impl AnimationTrack {
    fn sorted_vec3(mut keys: Vec<Vec3Key>) -> Vec<Vec3Key> {
        keys.retain(|k| k.time.is_finite() && k.value.is_finite());
        keys.sort_by(|a, b| {
            a.time
                .partial_cmp(&b.time)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        keys
    }

    fn sorted_quat(mut keys: Vec<QuatKey>) -> Vec<QuatKey> {
        keys.retain(|k| k.time.is_finite() && k.value.is_finite());
        keys.sort_by(|a, b| {
            a.time
                .partial_cmp(&b.time)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        keys
    }

    /// Creates a position track for `path`. Drops keys with non-finite time or value and sorts the
    /// rest by time.
    pub fn position(path: impl Into<String>, keys: Vec<Vec3Key>) -> Self {
        Self {
            path: path.into(),
            kind: TrackKind::Position,
            vec3_keys: Self::sorted_vec3(keys),
            quat_keys: Vec::new(),
        }
    }

    /// Creates a scale track for `path`. Drops keys with non-finite time or value and sorts the
    /// rest by time.
    pub fn scale(path: impl Into<String>, keys: Vec<Vec3Key>) -> Self {
        Self {
            path: path.into(),
            kind: TrackKind::Scale,
            vec3_keys: Self::sorted_vec3(keys),
            quat_keys: Vec::new(),
        }
    }

    /// Creates an Euler-angle (degrees) track for `path`. Drops keys with non-finite time or value
    /// and sorts the rest by time.
    pub fn euler(path: impl Into<String>, keys: Vec<Vec3Key>) -> Self {
        Self {
            path: path.into(),
            kind: TrackKind::Euler,
            vec3_keys: Self::sorted_vec3(keys),
            quat_keys: Vec::new(),
        }
    }

    /// Creates a rotation track for `path`. Drops keys with non-finite time or value and sorts the
    /// rest by time.
    pub fn rotation(path: impl Into<String>, keys: Vec<QuatKey>) -> Self {
        Self {
            path: path.into(),
            kind: TrackKind::Rotation,
            vec3_keys: Vec::new(),
            quat_keys: Self::sorted_quat(keys),
        }
    }

    /// Evaluates this track at `time`.
    pub fn evaluate(&self, time: f32) -> Option<TrackValue> {
        match self.kind {
            TrackKind::Position | TrackKind::Scale | TrackKind::Euler => {
                sample_vec3(&self.vec3_keys, time).map(TrackValue::Vector3)
            }
            TrackKind::Rotation => sample_quat(&self.quat_keys, time).map(TrackValue::Rotation),
        }
    }

    /// Time of the last key on this track.
    pub fn end_time(&self) -> f32 {
        let v = self.vec3_keys.last().map(|k| k.time);
        let q = self.quat_keys.last().map(|k| k.time);
        v.unwrap_or(0.0).max(q.unwrap_or(0.0)).max(0.0)
    }

    fn apply(&self, value: TrackValue, scene: &mut Scene, target: Entity) {
        match (self.kind, value) {
            (TrackKind::Position, TrackValue::Vector3(v)) => {
                let _ = scene.set_local_position(target, v);
            }
            (TrackKind::Scale, TrackValue::Vector3(v)) => {
                let _ = scene.set_local_scale(target, v);
            }
            (TrackKind::Euler, TrackValue::Vector3(v)) => {
                let _ = scene.set_local_euler_angles(target, v);
            }
            (TrackKind::Rotation, TrackValue::Rotation(q)) => {
                let _ = scene.set_local_rotation(target, q);
            }
            _ => {}
        }
    }
}

/// A callback marker placed on a clip timeline.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AnimationEvent {
    /// Time in seconds from the start of the clip.
    pub time: f32,
    /// Name of the behaviour callback or message.
    pub function: String,
    /// String payload.
    pub parameter: String,
    /// Float payload.
    pub float_parameter: f32,
    /// Integer payload.
    pub int_parameter: i32,
}

impl AnimationEvent {
    /// Creates an event at `time` that triggers `function`, with an empty string payload and zero
    /// float and integer payloads.
    pub fn new(time: f32, function: impl Into<String>) -> Self {
        Self {
            time,
            function: function.into(),
            parameter: String::new(),
            float_parameter: 0.0,
            int_parameter: 0,
        }
    }

    /// Sets the string payload (`parameter`).
    pub fn with_parameter(mut self, parameter: impl Into<String>) -> Self {
        self.parameter = parameter.into();
        self
    }

    /// Sets the float payload (`float_parameter`).
    pub fn with_float(mut self, value: f32) -> Self {
        self.float_parameter = value;
        self
    }

    /// Sets the integer payload (`int_parameter`).
    pub fn with_int(mut self, value: i32) -> Self {
        self.int_parameter = value;
        self
    }
}

/// A sequence of tracks and events that can be sampled on a scene hierarchy.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AnimationClip {
    /// Clip name used for identification and diagnostics.
    pub name: String,
    /// Tracks sampled in order when the clip is evaluated.
    pub tracks: Vec<AnimationTrack>,
    /// Callback markers, normally stored in ascending time order (see [`Self::add_event`]).
    pub events: Vec<AnimationEvent>,
    /// When true, sampling wraps around the duration.
    pub looped: bool,
    /// Explicit duration in seconds. Zero means "derive from tracks and events".
    pub length: f32,
}

impl AnimationClip {
    /// Creates an empty, non-looping clip with no explicit duration (`length = 0`).
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            tracks: Vec::new(),
            events: Vec::new(),
            looped: false,
            length: 0.0,
        }
    }

    /// Sets whether sampling wraps around the duration.
    pub fn with_looped(mut self, looped: bool) -> Self {
        self.looped = looped;
        self
    }

    /// Sets an explicit duration in seconds. Non-finite or non-positive values reset it to `0`,
    /// which derives the duration from tracks and events.
    pub fn with_length(mut self, length: f32) -> Self {
        self.length = if length.is_finite() && length > 0.0 {
            length
        } else {
            0.0
        };
        self
    }

    /// Appends a track and returns `&mut self` for chaining.
    pub fn add_track(&mut self, track: AnimationTrack) -> &mut Self {
        self.tracks.push(track);
        self
    }

    /// Adds an event when its time is finite, re-sorts events by time, and returns `&mut self` for
    /// chaining.
    pub fn add_event(&mut self, event: AnimationEvent) -> &mut Self {
        if event.time.is_finite() {
            self.events.push(event);
        }
        self.events.sort_by(|a, b| {
            a.time
                .partial_cmp(&b.time)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        self
    }

    /// Returns a cleaned copy: finite non-negative length and event times, sorted and
    /// filtered keys, and sanitized loop/length flags.
    pub fn sanitized(&self) -> Self {
        let mut clip = self.clone();
        clip.length = if clip.length.is_finite() && clip.length > 0.0 {
            clip.length
        } else {
            0.0
        };
        for track in &mut clip.tracks {
            track.vec3_keys = AnimationTrack::sorted_vec3(std::mem::take(&mut track.vec3_keys));
            track.quat_keys = AnimationTrack::sorted_quat(std::mem::take(&mut track.quat_keys));
        }
        clip.events.retain(|e| e.time.is_finite() && e.time >= 0.0);
        clip.events.sort_by(|a, b| {
            a.time
                .partial_cmp(&b.time)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        clip
    }

    /// Effective duration: explicit length or the latest track/event end time.
    pub fn duration(&self) -> f32 {
        let track_end = self
            .tracks
            .iter()
            .map(|t| t.end_time())
            .fold(0.0_f32, f32::max);
        let event_end = self
            .events
            .iter()
            .filter(|e| e.time.is_finite())
            .map(|e| e.time.max(0.0))
            .fold(0.0_f32, f32::max);
        let derived = track_end.max(event_end);
        if self.length > 0.0 {
            self.length.max(0.0)
        } else {
            derived.max(0.0)
        }
    }

    /// Maps an arbitrary time into the clip's playable range.
    pub fn normalize_time(&self, time: f32) -> f32 {
        let dur = self.duration();
        if dur <= 0.0 {
            return 0.0;
        }
        if !time.is_finite() {
            return 0.0;
        }
        if self.looped {
            time.rem_euclid(dur)
        } else {
            time.clamp(0.0, dur)
        }
    }

    /// Applies the clip to the scene at `time` (looping or clamping as configured).
    pub fn evaluate(&self, scene: &mut Scene, root_entity: Entity, time: f32) {
        let t = self.normalize_time(time);
        self.sample(scene, root_entity, t);
    }

    /// Applies the clip at an exact time without wrapping or clamping.
    pub fn sample(&self, scene: &mut Scene, root_entity: Entity, time: f32) {
        if !scene.contains(root_entity) {
            return;
        }
        for track in &self.tracks {
            let Some(target) = resolve_entity_path(scene, root_entity, &track.path) else {
                continue;
            };
            if let Some(value) = track.evaluate(time) {
                track.apply(value, scene, target);
            }
        }
    }

    /// Samples this clip at the normalized time `time`, applying only tracks whose target is in
    /// `allowed` (when present) and skipping root-motion tracks (root position, rotation and Euler
    /// channels) when `skip_root` is true. Root scale tracks still apply.
    pub(crate) fn evaluate_filtered(
        &self,
        scene: &mut Scene,
        root_entity: Entity,
        time: f32,
        allowed: Option<&BTreeSet<Entity>>,
        skip_root: bool,
    ) {
        if !scene.contains(root_entity) {
            return;
        }
        let t = self.normalize_time(time);
        for track in &self.tracks {
            let Some(target) = resolve_entity_path(scene, root_entity, &track.path) else {
                continue;
            };
            if skip_root
                && target == root_entity
                && matches!(
                    track.kind,
                    TrackKind::Position | TrackKind::Rotation | TrackKind::Euler
                )
            {
                continue;
            }
            if let Some(allowed) = allowed {
                if !allowed.contains(&target) {
                    continue;
                }
            }
            if let Some(value) = track.evaluate(t) {
                track.apply(value, scene, target);
            }
        }
    }

    /// True when the clip has a non-empty position, rotation or Euler track on the root path
    /// (empty, `"."`, or `"/"`).
    ///
    /// Use [`AnimationClip::has_root_track_named`] to also recognize tracks that name the root
    /// object by name.
    pub fn has_root_track(&self) -> bool {
        self.has_root_track_for(None)
    }

    /// True when the clip has a non-empty root position, rotation or Euler track for a root
    /// object named `root_name`.
    ///
    /// In addition to the canonical root paths (`""`, `"."`, `"/"`), a track whose path is the
    /// root object's name resolves to the root in [`resolve_entity_path`]. An empty `root_name`
    /// behaves like [`AnimationClip::has_root_track`].
    pub fn has_root_track_named(&self, root_name: &str) -> bool {
        self.has_root_track_for(root_name_param(root_name))
    }

    fn has_root_track_for(&self, root_name: Option<&str>) -> bool {
        self.tracks.iter().any(|track| {
            if !matches!(
                track.kind,
                TrackKind::Position | TrackKind::Rotation | TrackKind::Euler
            ) || !is_root_track_path(&track.path, root_name)
            {
                return false;
            }
            match track.kind {
                TrackKind::Rotation => !track.quat_keys.is_empty(),
                _ => !track.vec3_keys.is_empty(),
            }
        })
    }

    /// Extracts root motion from the clip's root position and rotation tracks between clip
    /// times `from` and `to`.
    ///
    /// A root track is a position, rotation or Euler track whose path targets the clip root
    /// (`""`, `"."` or `"/"`). Use [`AnimationClip::extract_root_motion_named`] to also recognize
    /// tracks that name the root object by name. The returned translation is the accumulated
    /// root position delta and the returned rotation is the accumulated local rotation delta.
    /// For looping clips the range wraps across loop boundaries and each loop contributes its own
    /// motion without a jump from the clip end back to the clip start. For non-looping clips
    /// times clamp to the clip duration. A clip without root tracks returns [`RootMotion::ZERO`].
    pub fn extract_root_motion(&self, from: f32, to: f32) -> RootMotion {
        self.extract_root_motion_for(from, to, None)
    }

    /// Extracts root motion like [`AnimationClip::extract_root_motion`] and also recognizes
    /// root tracks whose path is `root_name` (the animated root object's name).
    ///
    /// An empty `root_name` behaves like [`AnimationClip::extract_root_motion`].
    pub fn extract_root_motion_named(&self, root_name: &str, from: f32, to: f32) -> RootMotion {
        self.extract_root_motion_for(from, to, root_name_param(root_name))
    }

    fn extract_root_motion_for(&self, from: f32, to: f32, root_name: Option<&str>) -> RootMotion {
        let dur = self.duration();
        let span = to - from;
        if dur <= 0.0
            || !from.is_finite()
            || !to.is_finite()
            || !span.is_finite()
            || span <= 0.0
            || !self.has_root_track_for(root_name)
        {
            return RootMotion::ZERO;
        }
        if !self.looped {
            let start = from.clamp(0.0, dur);
            let end = to.clamp(0.0, dur);
            if end <= start {
                return RootMotion::ZERO;
            }
            return self.root_segment_delta(start, end, root_name);
        }
        let cur = from.rem_euclid(dur);
        let mut remaining = span;
        let mut total = RootMotion::ZERO;
        // Finish the current loop, then apply full loops in one bounded step and one remainder.
        let first = remaining.min(dur - cur);
        if first > 0.0 {
            total = total.then(self.root_segment_delta(cur, cur + first, root_name));
            remaining -= first;
        }
        if remaining > 1e-7 {
            let full_loops = (remaining / dur).floor();
            if full_loops > 0.0 && full_loops.is_finite() {
                let loop_delta = self.root_segment_delta(0.0, dur, root_name);
                total = total.then(RootMotion {
                    position: loop_delta.position * full_loops,
                    rotation: quat_power(loop_delta.rotation, full_loops),
                });
                remaining -= full_loops * dur;
            }
            if remaining > 1e-7 {
                let end = remaining.min(dur);
                total = total.then(self.root_segment_delta(0.0, end, root_name));
            }
        }
        total
    }

    fn root_pose_at(&self, time: f32, root_name: Option<&str>) -> (Option<Vec3>, Option<Quat>) {
        if !time.is_finite() {
            return (None, None);
        }
        let mut position = None;
        let mut rotation = None;
        for track in &self.tracks {
            if !is_root_track_path(&track.path, root_name) {
                continue;
            }
            match track.kind {
                TrackKind::Position => {
                    if let Some(value) = sample_vec3(&track.vec3_keys, time) {
                        if value.is_finite() {
                            position = Some(value);
                        }
                    }
                }
                TrackKind::Rotation => {
                    if let Some(value) = sample_quat(&track.quat_keys, time) {
                        if value.is_finite() {
                            rotation = Some(value);
                        }
                    }
                }
                TrackKind::Euler => {
                    if let Some(value) = sample_vec3(&track.vec3_keys, time) {
                        if value.is_finite() {
                            rotation = Some(Quat::from_euler(value));
                        }
                    }
                }
                TrackKind::Scale => {}
            }
        }
        (position, rotation)
    }

    fn root_segment_delta(&self, from: f32, to: f32, root_name: Option<&str>) -> RootMotion {
        let (from_position, from_rotation) = self.root_pose_at(from, root_name);
        let (to_position, to_rotation) = self.root_pose_at(to, root_name);
        let position = match (from_position, to_position) {
            (Some(from), Some(to)) if from.is_finite() && to.is_finite() => to - from,
            _ => Vec3::ZERO,
        };
        let rotation = match (from_rotation, to_rotation) {
            (Some(from), Some(to)) if from.is_finite() && to.is_finite() => {
                (to * from.inverse()).normalized()
            }
            _ => Quat::IDENTITY,
        };
        RootMotion { position, rotation }
    }

    /// Entities touched by this clip's tracks when rooted at `root_entity`.
    pub fn affected_entities(&self, scene: &Scene, root_entity: Entity) -> Vec<Entity> {
        let mut out = Vec::new();
        for track in &self.tracks {
            if let Some(target) = resolve_entity_path(scene, root_entity, &track.path) {
                if !out.contains(&target) {
                    out.push(target);
                }
            }
        }
        out
    }

    /// Events with `from < time <= to` (no wrapping).
    pub fn events_in_range(&self, from: f32, to: f32) -> Vec<AnimationEvent> {
        if !from.is_finite() || !to.is_finite() || to <= from {
            return Vec::new();
        }
        self.events
            .iter()
            .filter(|e| e.time.is_finite() && e.time > from + 1e-6 && e.time <= to + 1e-6)
            .cloned()
            .collect()
    }
}

fn root_name_param(root_name: &str) -> Option<&str> {
    if root_name.is_empty() {
        None
    } else {
        Some(root_name)
    }
}

fn quat_power(q: Quat, power: f32) -> Quat {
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
    let angle_deg = 2.0 * w.acos() * Mathf::RAD2DEG;
    Quat::from_axis_angle(axis, angle_deg * (power % 360.0))
}

fn is_root_track_path(path: &str, root_name: Option<&str>) -> bool {
    let trimmed = path.trim();
    if trimmed.is_empty() || trimmed == "." || trimmed == "/" {
        return true;
    }
    let mut segments = trimmed.split('/').filter(|s| !s.is_empty() && *s != ".");
    let Some(first) = segments.next() else {
        return true;
    };
    if segments.next().is_some() {
        return false;
    }
    match root_name {
        Some(name) => first == name,
        None => false,
    }
}

/// Events crossed when advancing a clip time from `prev` to `next`, honouring looping.
pub fn collect_events_advanced(clip: &AnimationClip, prev: f32, next: f32) -> Vec<AnimationEvent> {
    let dur = clip.duration();
    if dur <= 0.0 || !prev.is_finite() || !next.is_finite() || next <= prev {
        return Vec::new();
    }
    if !clip.looped {
        return clip.events_in_range(prev, next.min(dur));
    }
    if next <= dur {
        return clip.events_in_range(prev, next);
    }
    let mut events = clip.events_in_range(prev, dur);
    let mut remaining = next - dur;
    let mut guard = 0;
    while remaining > dur && guard < 32 {
        let mut full = clip.events_in_range(0.0, dur);
        events.append(&mut full);
        remaining -= dur;
        guard += 1;
    }
    if remaining > 0.0 {
        events.extend(clip.events_in_range(0.0, remaining));
    }
    events
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_scene() -> (Scene, Entity, Entity) {
        let mut scene = Scene::new("clip");
        let root = scene.create_game_object("Root");
        let child = scene.create_game_object("Child");
        scene.set_parent(child, Some(root), false);
        (scene, root, child)
    }

    #[test]
    fn clip_animates_root_and_child_paths() {
        let (mut scene, root, child) = test_scene();
        let mut clip = AnimationClip::new("Move");
        clip.add_track(AnimationTrack::position(
            "",
            vec![
                Vec3Key::linear(0.0, Vec3::ZERO),
                Vec3Key::linear(2.0, Vec3::new(0.0, 10.0, 0.0)),
            ],
        ));
        clip.add_track(AnimationTrack::position(
            "Child",
            vec![
                Vec3Key::linear(0.0, Vec3::ZERO),
                Vec3Key::linear(1.0, Vec3::new(5.0, 0.0, 0.0)),
            ],
        ));
        assert_eq!(clip.duration(), 2.0);
        clip.evaluate(&mut scene, root, 1.0);
        assert!((scene.local_position(root).y - 5.0).abs() < 1e-4);
        assert!((scene.local_position(child).x - 5.0).abs() < 1e-4);
        // Beyond the end without looping it clamps.
        clip.evaluate(&mut scene, root, 99.0);
        assert!((scene.local_position(root).y - 10.0).abs() < 1e-4);
        // A missing path is ignored without panicking.
        let mut clip2 = AnimationClip::new("Missing");
        clip2.add_track(AnimationTrack::scale(
            "Nope/NotHere",
            vec![Vec3Key::linear(0.0, Vec3::splat(2.0))],
        ));
        clip2.evaluate(&mut scene, root, 0.5);
        assert_eq!(scene.local_scale(child), Vec3::ONE);
    }

    #[test]
    fn resolve_paths_handles_root_name_and_parent() {
        let (mut scene, root, child) = test_scene();
        let grand = scene.create_game_object("Grand");
        scene.set_parent(grand, Some(child), false);
        assert_eq!(resolve_entity_path(&scene, root, ""), Some(root));
        assert_eq!(resolve_entity_path(&scene, root, "Root"), Some(root));
        assert_eq!(
            resolve_entity_path(&scene, root, "Root/Child/Grand"),
            Some(grand)
        );
        assert_eq!(
            resolve_entity_path(&scene, root, "Child/Grand/.."),
            Some(child)
        );
        assert_eq!(resolve_entity_path(&scene, root, "Child/Missing"), None);
        assert_eq!(resolve_entity_path(&scene, 9999, ""), None);
    }

    #[test]
    fn looping_wraps_and_events_fire_in_range() {
        let (mut scene, root, _child) = test_scene();
        let mut clip = AnimationClip::new("Loop").with_looped(true);
        clip.add_track(AnimationTrack::position(
            "",
            vec![
                Vec3Key::linear(0.0, Vec3::ZERO),
                Vec3Key::linear(1.0, Vec3::new(10.0, 0.0, 0.0)),
            ],
        ));
        clip.add_event(AnimationEvent::new(0.5, "Footstep").with_parameter("left"));
        assert_eq!(clip.duration(), 1.0);
        clip.evaluate(&mut scene, root, 2.5);
        assert!(
            (scene.local_position(root).x - 5.0).abs() < 1e-4,
            "wrapped x = {}",
            scene.local_position(root).x
        );
        let ev = clip.events_in_range(0.4, 0.6);
        assert_eq!(ev.len(), 1);
        assert_eq!(ev[0].function, "Footstep");
        assert!(clip.events_in_range(0.5, 0.9).is_empty());
        let advanced = collect_events_advanced(&clip, 0.8, 1.6);
        assert_eq!(
            advanced.len(),
            1,
            "event at 0.5 should fire after wrapping to 0.6"
        );
        let nothing = collect_events_advanced(&clip, 0.8, 1.3);
        assert!(
            nothing.is_empty(),
            "wrapped time 0.3 has not reached the 0.5 event yet"
        );
    }

    #[test]
    fn rotation_track_slerps_and_euler_constant_holds() {
        let (mut scene, root, _child) = test_scene();
        let mut clip = AnimationClip::new("Rotate");
        clip.add_track(AnimationTrack::rotation(
            "",
            vec![
                QuatKey::linear(0.0, Quat::IDENTITY),
                QuatKey::linear(1.0, Quat::from_euler(Vec3::new(0.0, 90.0, 0.0))),
            ],
        ));
        clip.evaluate(&mut scene, root, 0.5);
        let e = scene.local_rotation(root).euler_angles();
        assert!(
            (e.y - 45.0).abs() < 0.5,
            "halfway yaw should be ~45, got {e:?}"
        );
        clip.evaluate(&mut scene, root, 1.0);
        let e = scene.local_rotation(root).euler_angles();
        assert!(
            (e.y - 90.0).abs() < 0.5,
            "full yaw should be ~90, got {e:?}"
        );
        // Constant tangent holds the first key.
        let mut c2 = AnimationClip::new("Euler");
        c2.add_track(AnimationTrack::euler(
            "",
            vec![
                Vec3Key::constant(0.0, Vec3::new(0.0, 10.0, 0.0)),
                Vec3Key::linear(1.0, Vec3::new(0.0, 80.0, 0.0)),
            ],
        ));
        c2.evaluate(&mut scene, root, 0.9);
        let e = scene.local_rotation(root).euler_angles();
        assert!((e.y - 10.0).abs() < 0.5, "constant euler hold, got {e:?}");
    }
}
