use serde::{Deserialize, Serialize};

use crate::animation::clip::AnimationClip;

/// The kind of a timeline track.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum TimelineKind {
    /// Sets the target object's active state while the track is inside its time window,
    /// and restores the previous state when the window ends.
    Activation {
        /// Active state applied to the target while the window is active.
        active: bool,
    },
    /// Samples an animation clip on the target object while inside the track window.
    Animation {
        /// Clip sampled while the window is active.
        clip: AnimationClip,
        /// Loops the clip inside the window when true; the clip's own `looped` flag also
        /// enables looping.
        looped: bool,
    },
}

/// One row of a timeline, bound to an object path relative to the director's object.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TimelineTrack {
    /// Display name of the track.
    pub name: String,
    /// Hierarchy path relative to the director's GameObject (empty = the director itself).
    pub path: String,
    /// Start time in seconds on the timeline.
    pub start: f32,
    /// Length in seconds. Zero derives the length from the clip (animation) or is
    /// treated as zero-length (activation).
    pub duration: f32,
    /// What the track does while the playhead is inside its time window.
    pub kind: TimelineKind,
}

impl TimelineTrack {
    pub(super) fn sanitize(&self) -> Self {
        let mut track = self.clone();
        track.start = if track.start.is_finite() {
            track.start.max(0.0)
        } else {
            0.0
        };
        track.duration = if track.duration.is_finite() {
            track.duration.max(0.0)
        } else {
            0.0
        };
        if let TimelineKind::Animation { clip, .. } = &mut track.kind {
            *clip = clip.sanitized();
        }
        track
    }

    /// Length of this track's active window in seconds.
    pub fn effective_duration(&self) -> f32 {
        if self.duration.is_finite() && self.duration > 0.0 {
            return self.duration;
        }
        match &self.kind {
            TimelineKind::Animation { clip, .. } => {
                if clip.duration().is_finite() {
                    clip.duration().max(0.0)
                } else {
                    0.0
                }
            }
            TimelineKind::Activation { .. } => 0.0,
        }
    }

    /// End time on the timeline.
    pub fn end_time(&self) -> f32 {
        let start = if self.start.is_finite() {
            self.start.max(0.0)
        } else {
            0.0
        };
        start + self.effective_duration()
    }

    /// Creates an activation track.
    pub fn activation(
        name: impl Into<String>,
        path: impl Into<String>,
        start: f32,
        duration: f32,
        active: bool,
    ) -> Self {
        Self {
            name: name.into(),
            path: path.into(),
            start: if start.is_finite() {
                start.max(0.0)
            } else {
                0.0
            },
            duration: if duration.is_finite() {
                duration.max(0.0)
            } else {
                0.0
            },
            kind: TimelineKind::Activation { active },
        }
    }

    /// Creates an animation track. A `duration` of zero uses the clip's own duration.
    pub fn animation(
        name: impl Into<String>,
        path: impl Into<String>,
        clip: AnimationClip,
        start: f32,
        duration: f32,
        looped: bool,
    ) -> Self {
        Self {
            name: name.into(),
            path: path.into(),
            start: if start.is_finite() {
                start.max(0.0)
            } else {
                0.0
            },
            duration: if duration.is_finite() {
                duration.max(0.0)
            } else {
                0.0
            },
            kind: TimelineKind::Animation {
                clip: clip.sanitized(),
                looped,
            },
        }
    }
}
