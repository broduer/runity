use serde::{Deserialize, Serialize};

use super::track::TimelineTrack;

/// A playable sequence of tracks.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TimelineAsset {
    /// Name of the timeline asset.
    pub name: String,
    /// Total length in seconds. Zero derives the length from the tracks.
    pub duration: f32,
    /// Tracks evaluated in order during playback.
    pub tracks: Vec<TimelineTrack>,
}

impl Default for TimelineAsset {
    fn default() -> Self {
        Self::new("Timeline", 0.0)
    }
}

impl TimelineAsset {
    /// Creates an empty timeline. Non-finite or non-positive `duration` values become
    /// `0.0`, which derives the length from the tracks.
    pub fn new(name: impl Into<String>, duration: f32) -> Self {
        Self {
            name: name.into(),
            duration: if duration.is_finite() && duration > 0.0 {
                duration
            } else {
                0.0
            },
            tracks: Vec::new(),
        }
    }

    /// Adds a track and returns `self` for chaining.
    pub fn add_track(&mut self, track: TimelineTrack) -> &mut Self {
        self.tracks.push(track);
        self
    }

    /// Builder-style version of [`TimelineAsset::add_track`].
    pub fn with_track(mut self, track: TimelineTrack) -> Self {
        self.tracks.push(track);
        self
    }

    /// Total length: the explicit duration when positive, otherwise the latest track end.
    pub fn effective_duration(&self) -> f32 {
        if self.duration.is_finite() && self.duration > 0.0 {
            return self.duration;
        }
        self.tracks
            .iter()
            .map(|t| t.end_time())
            .filter(|t| t.is_finite())
            .fold(0.0_f32, f32::max)
    }

    /// Returns a cleaned copy with finite, non-negative times and sanitized clips.
    pub fn sanitized(&self) -> Self {
        Self {
            name: self.name.clone(),
            duration: if self.duration.is_finite() && self.duration > 0.0 {
                self.duration
            } else {
                0.0
            },
            tracks: self.tracks.iter().map(|t| t.sanitize()).collect(),
        }
    }
}
