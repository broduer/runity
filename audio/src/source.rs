//! Audio source component and play state.

use crate::clip::ClipHandle;

/// Playback state of an [`AudioSource`].
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum PlayState {
    /// The source is producing audio when mixed.
    Playing,
    /// The source keeps its playback position but produces silence.
    Paused,
    /// The source is silent and its playback position is reset to the start.
    #[default]
    Stopped,
}

/// A component that describes a voice and its playback state.
///
/// The source holds a shared clip handle, linear volume, pitch multiplier, loop flag, and
/// [`PlayState`]. The mixer advances its cursor while it is [`PlayState::Playing`]; pausing keeps
/// the cursor, and stopping resets it to frame zero. A source can also carry a world-space
/// position, spatial blend and distance range for spatial mixing against a
/// [`SpatialListener`](crate::SpatialListener).
#[derive(Clone, Debug, PartialEq)]
pub struct AudioSource {
    /// Clip played by this source, or `None` for silence.
    pub clip: Option<ClipHandle>,
    /// Linear volume. Rendering clamps it to `0.0..=8.0`; non-finite values become `0.0`.
    pub volume: f32,
    /// Playback speed multiplier. Rendering clamps it to `0.01..=16.0`; non-positive or
    /// non-finite values become `1.0`.
    pub pitch: f32,
    /// When `true`, playback wraps to frame zero after the clip end.
    pub looping: bool,
    /// World-space position for spatial mixing, or `None` for a non-spatial voice.
    pub position: Option<[f32; 3]>,
    /// Spatial mix amount (`0.0` = 2D, `1.0` = fully spatial). Rendering clamps it to
    /// `0.0..=1.0`; non-finite values become `0.0`.
    pub spatial_blend: f32,
    /// Distance within which spatial attenuation is at full volume, in world units.
    /// Rendering clamps it to non-negative values; non-finite values become `1.0`.
    pub min_distance: f32,
    /// Distance at which spatial attenuation reaches zero, in world units. Rendering raises it
    /// to at least `min_distance + 1e-4`; non-finite values become `500.0`.
    pub max_distance: f32,
    /// Current playback state.
    pub play_state: PlayState,
    cursor_frames: f64,
}

impl Default for AudioSource {
    fn default() -> Self {
        Self {
            clip: None,
            volume: 1.0,
            pitch: 1.0,
            looping: false,
            position: None,
            spatial_blend: 0.0,
            min_distance: 1.0,
            max_distance: 500.0,
            play_state: PlayState::Stopped,
            cursor_frames: 0.0,
        }
    }
}

impl AudioSource {
    /// Creates a stopped source that references `clip`.
    ///
    /// `clip` can be an [`AudioClip`](crate::AudioClip) or a [`ClipHandle`].
    pub fn new(clip: impl Into<ClipHandle>) -> Self {
        Self {
            clip: Some(clip.into()),
            ..Self::default()
        }
    }

    /// Creates a stopped source with no clip.
    pub fn silent() -> Self {
        Self::default()
    }

    /// Replaces the clip and resets playback to the stopped state at frame zero.
    pub fn set_clip(&mut self, clip: Option<ClipHandle>) {
        self.clip = clip;
        self.cursor_frames = 0.0;
        self.play_state = PlayState::Stopped;
    }

    /// Sets the clip and returns the source for chaining.
    pub fn with_clip(mut self, clip: impl Into<ClipHandle>) -> Self {
        self.set_clip(Some(clip.into()));
        self
    }

    /// Sets the linear volume and returns the source for chaining.
    pub fn with_volume(mut self, volume: f32) -> Self {
        self.set_volume(volume);
        self
    }

    /// Sets the playback pitch multiplier and returns the source for chaining.
    pub fn with_pitch(mut self, pitch: f32) -> Self {
        self.set_pitch(pitch);
        self
    }

    /// Sets the loop flag and returns the source for chaining.
    pub fn with_looping(mut self, looping: bool) -> Self {
        self.looping = looping;
        self
    }

    /// Sets the world-space position used for spatial mixing and returns the source for
    /// chaining.
    pub fn with_position(mut self, position: [f32; 3]) -> Self {
        self.set_position(position);
        self
    }

    /// Sets the spatial mix amount, full-volume distance and silent distance, and returns the
    /// source for chaining.
    ///
    /// See [`AudioSource::set_spatial`] for the clamping rules.
    pub fn with_spatial(mut self, blend: f32, min_distance: f32, max_distance: f32) -> Self {
        self.set_spatial(blend, min_distance, max_distance);
        self
    }

    /// Sets the linear volume, clamping finite values to `0.0..=8.0` and mapping non-finite
    /// values to `0.0`.
    pub fn set_volume(&mut self, volume: f32) {
        self.volume = normalize_volume(volume);
    }

    /// Sets the pitch multiplier, clamping finite positive values to `0.01..=16.0` and mapping
    /// non-positive or non-finite values to `1.0`.
    pub fn set_pitch(&mut self, pitch: f32) {
        self.pitch = normalize_pitch(pitch);
    }

    /// Sets whether playback loops.
    pub fn set_looping(&mut self, looping: bool) {
        self.looping = looping;
    }

    /// Sets the world-space position used for spatial mixing.
    pub fn set_position(&mut self, position: [f32; 3]) {
        self.position = Some(position);
    }

    /// Clears the world-space position so the source mixes as a non-spatial voice.
    pub fn clear_position(&mut self) {
        self.position = None;
    }

    /// Sets the spatial mix amount, full-volume distance and silent distance.
    ///
    /// Finite `blend` clamps to `0.0..=1.0` and non-finite `blend` becomes `0.0`. Finite
    /// `min_distance` clamps to non-negative values and non-finite `min_distance` becomes
    /// `1.0`. Finite `max_distance` is raised to at least `min_distance + 1e-4`, and
    /// non-finite `max_distance` becomes `500.0` before the same span rule applies.
    pub fn set_spatial(&mut self, blend: f32, min_distance: f32, max_distance: f32) {
        let (blend, min_distance, max_distance) =
            normalize_spatial(blend, min_distance, max_distance);
        self.spatial_blend = blend;
        self.min_distance = min_distance;
        self.max_distance = max_distance;
    }

    /// Starts playback.
    ///
    /// A paused source resumes from its saved cursor. A stopped source starts at frame zero.
    /// A playing source keeps its current cursor.
    pub fn play(&mut self) {
        match self.play_state {
            PlayState::Paused => self.play_state = PlayState::Playing,
            PlayState::Stopped => {
                self.cursor_frames = 0.0;
                self.play_state = PlayState::Playing;
            }
            PlayState::Playing => {}
        }
    }

    /// Pauses a playing source and keeps its cursor. Other states are unchanged.
    pub fn pause(&mut self) {
        if self.play_state == PlayState::Playing {
            self.play_state = PlayState::Paused;
        }
    }

    /// Stops playback and resets the cursor to frame zero.
    pub fn stop(&mut self) {
        self.play_state = PlayState::Stopped;
        self.cursor_frames = 0.0;
    }

    /// Returns the current playback state.
    pub fn state(&self) -> PlayState {
        self.play_state
    }

    /// Returns `true` when the source is playing.
    pub fn is_playing(&self) -> bool {
        self.play_state == PlayState::Playing
    }

    /// Returns `true` when the source is paused.
    pub fn is_paused(&self) -> bool {
        self.play_state == PlayState::Paused
    }

    /// Returns `true` when the source is stopped.
    pub fn is_stopped(&self) -> bool {
        self.play_state == PlayState::Stopped
    }

    /// Returns the playback cursor in clip frames.
    pub fn cursor_frames(&self) -> f64 {
        self.cursor_frames
    }

    /// Returns the playback cursor in seconds at the clip's sample rate.
    ///
    /// Returns `0.0` when no clip is set or the clip sample rate is zero.
    pub fn cursor_seconds(&self) -> f64 {
        match self.clip.as_ref() {
            Some(handle) if handle.clip().sample_rate > 0 => {
                self.cursor_frames / handle.clip().sample_rate as f64
            }
            _ => 0.0,
        }
    }

    /// Moves the cursor to `frames` clip frames.
    ///
    /// Negative or non-finite values become zero. Looping sources wrap inside the mixer.
    pub fn seek_frames(&mut self, frames: f64) {
        self.cursor_frames = sanitize_cursor(frames);
    }

    pub(crate) fn set_cursor_frames(&mut self, frames: f64) {
        self.cursor_frames = frames;
    }

    pub(crate) fn effective_volume(&self) -> f32 {
        normalize_volume(self.volume)
    }

    pub(crate) fn effective_pitch(&self) -> f32 {
        normalize_pitch(self.pitch)
    }
}

fn normalize_volume(volume: f32) -> f32 {
    if volume.is_finite() {
        volume.clamp(0.0, 8.0)
    } else {
        0.0
    }
}

fn normalize_pitch(pitch: f32) -> f32 {
    if pitch.is_finite() && pitch > 0.0 {
        pitch.clamp(0.01, 16.0)
    } else {
        1.0
    }
}

pub(crate) fn normalize_spatial(
    blend: f32,
    min_distance: f32,
    max_distance: f32,
) -> (f32, f32, f32) {
    let blend = if blend.is_finite() {
        blend.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let min_distance = if min_distance.is_finite() {
        min_distance.max(0.0)
    } else {
        1.0
    };
    let max_distance = if max_distance.is_finite() {
        max_distance
    } else {
        500.0
    };
    (blend, min_distance, max_distance.max(min_distance + 1e-4))
}

fn sanitize_cursor(cursor: f64) -> f64 {
    if cursor.is_finite() && cursor > 0.0 {
        cursor
    } else {
        0.0
    }
}
