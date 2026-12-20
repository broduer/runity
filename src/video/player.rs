use serde::{Deserialize, Serialize};

use crate::core::Scene;
use crate::render::Texture2D;
use crate::ui::RawImage;

use super::clip::VideoClip;

/// Plays a [`VideoClip`] on a `GameObject` and copies the current frame into the
/// [`RawImage`] on the same object.
///
/// Typical use: attach `VideoPlayer` (with a clip) and `RawImage` to one UI object, then call
/// [`step_video`](crate::video::step_video) each frame. `play_on_awake` defaults to `true`, so the clip starts on the
/// first step unless it was explicitly paused. Use [`VideoPlayer::play`],
/// [`VideoPlayer::pause`] and [`VideoPlayer::stop`] (or the playback flags) to control it.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VideoPlayer {
    /// Clip being played, or `None` when no clip is assigned.
    pub clip: Option<VideoClip>,
    /// True while the player is advancing. Cleared by `pause`, `stop` and by reaching the end
    /// of a non-looping clip.
    pub playing: bool,
    /// True after `pause()` until `play()` or `stop()` is called.
    pub paused: bool,
    /// Repeat the clip from the start when it reaches the end.
    pub looped: bool,
    /// Playback rate multiplier (`1.0` = real time). Negative, NaN or infinite values fall
    /// back to `1.0`; values are clamped to `0.0..=64.0`.
    pub playback_speed: f32,
    /// Start playing automatically on the first [`step_video`](crate::video::step_video) call.
    pub play_on_awake: bool,
    /// Current position in seconds within the clip.
    pub time: f32,
    /// Index of the frame currently displayed.
    pub current_frame: usize,
    /// Runtime flag: whether the awake logic has run once. Recreated after deserialization.
    #[serde(skip)]
    pub started: bool,
    /// Runtime flag: true once playback reached the end of a non-looping clip.
    #[serde(skip)]
    pub finished: bool,
}

impl Default for VideoPlayer {
    fn default() -> Self {
        Self {
            clip: None,
            playing: false,
            paused: false,
            looped: true,
            playback_speed: 1.0,
            play_on_awake: true,
            time: 0.0,
            current_frame: 0,
            started: false,
            finished: false,
        }
    }
}

impl VideoPlayer {
    /// Creates a player for `clip`. The initial loop setting comes from `clip.looping`.
    pub fn new(clip: VideoClip) -> Self {
        let looped = clip.looping;
        Self {
            clip: Some(clip),
            looped,
            ..Self::default()
        }
    }

    /// Creates an empty player with no clip.
    pub fn empty() -> Self {
        Self::default()
    }

    /// Sets whether the clip restarts from the start at the end (builder style).
    pub fn with_looping(mut self, looped: bool) -> Self {
        self.looped = looped;
        self
    }

    /// Sets whether the clip starts automatically on the first [`step_video`](crate::video::step_video) call
    /// (builder style).
    pub fn with_play_on_awake(mut self, play_on_awake: bool) -> Self {
        self.play_on_awake = play_on_awake;
        self
    }

    /// Sets the playback speed multiplier (builder style). Non-finite values become `1.0`
    /// and values clamp to `0.0..=64.0`.
    pub fn with_playback_speed(mut self, speed: f32) -> Self {
        self.playback_speed = if speed.is_finite() {
            speed.clamp(0.0, 64.0)
        } else {
            1.0
        };
        self
    }

    /// Replaces the clip and rewinds to the first frame. Copies `clip.looping` to `looped`.
    pub fn set_clip(&mut self, clip: VideoClip) {
        self.looped = clip.looping;
        self.clip = Some(clip);
        self.time = 0.0;
        self.current_frame = 0;
        self.playing = false;
        self.paused = false;
        self.finished = false;
        self.started = false;
    }

    /// Duration of the current clip in seconds.
    pub fn duration(&self) -> f32 {
        self.clip.as_ref().map(|c| c.duration()).unwrap_or(0.0)
    }

    /// Number of frames in the current clip.
    pub fn frame_count(&self) -> usize {
        self.clip.as_ref().map(|c| c.frames.len()).unwrap_or(0)
    }

    /// True when a non-empty clip is loaded and advancing (not paused or stopped).
    pub fn is_playing(&self) -> bool {
        self.playing && !self.paused && self.clip.as_ref().map(|c| !c.is_empty()).unwrap_or(false)
    }

    /// Current frame texture, if any.
    pub fn current_texture(&self) -> Option<&Texture2D> {
        let clip = self.clip.as_ref()?;
        clip.frames.get(self.current_frame)
    }

    /// Starts or resumes playback. Calling `play()` after a non-looping clip finished rewinds
    /// to the start. It has no effect on an empty or missing clip.
    pub fn play(&mut self) {
        let empty = self
            .clip
            .as_ref()
            .map(|c| c.frames.is_empty())
            .unwrap_or(true);
        if empty {
            self.playing = false;
            self.paused = false;
            return;
        }
        if self.paused {
            self.paused = false;
            self.playing = true;
            return;
        }
        if !self.playing && self.finished {
            self.time = 0.0;
            self.current_frame = 0;
            self.finished = false;
        }
        self.playing = true;
    }

    /// Pauses playback, keeping `time` and `current_frame`. Resume with [`play`](Self::play).
    pub fn pause(&mut self) {
        if self.clip.as_ref().map(|c| !c.is_empty()).unwrap_or(false) {
            self.playing = false;
            self.paused = true;
        }
    }

    /// Stops playback and rewinds to frame 0.
    pub fn stop(&mut self) {
        self.playing = false;
        self.paused = false;
        self.finished = false;
        self.time = 0.0;
        self.current_frame = 0;
    }

    /// Jumps to `time` seconds (clamped to the clip range). Keeps playing/paused state.
    pub fn seek(&mut self, time: f32) {
        let Some(clip) = &self.clip else { return };
        if clip.frames.is_empty() {
            self.time = 0.0;
            self.current_frame = 0;
            return;
        }
        let fps = clip.sanitized_fps();
        let dur = clip.duration();
        let t = if time.is_finite() {
            time.clamp(0.0, dur)
        } else {
            0.0
        };
        self.time = t;
        let frame = ((t * fps).floor().max(0.0) as usize).min(clip.frames.len() - 1);
        self.current_frame = frame;
        self.finished = false;
    }

    /// Advances playback by `dt` seconds without touching any scene. Returns the resulting
    /// frame index when a non-empty clip is loaded. Non-finite and non-positive `dt` values
    /// do not advance time (the awake logic still runs once). This is the core of
    /// [`step_video`](crate::video::step_video); the first call runs the `play_on_awake` behavior.
    pub fn step(&mut self, dt: f32) -> Option<usize> {
        let (len, fps, dur) = match &self.clip {
            None => {
                self.playing = false;
                self.paused = false;
                self.current_frame = 0;
                return None;
            }
            Some(clip) => {
                if clip.frames.is_empty() {
                    self.playing = false;
                    self.paused = false;
                    self.time = 0.0;
                    self.current_frame = 0;
                    return None;
                }
                let fps = clip.sanitized_fps();
                (clip.frames.len(), fps, clip.frames.len() as f32 / fps)
            }
        };

        if !self.started {
            self.started = true;
            if self.play_on_awake && !self.playing && !self.paused {
                self.play();
            }
        }
        if self.current_frame >= len {
            self.current_frame = len - 1;
        }

        if self.playing && !self.paused {
            let dt = if dt.is_finite() && dt > 0.0 { dt } else { 0.0 };
            let speed = if self.playback_speed.is_finite() {
                self.playback_speed.clamp(0.0, 64.0)
            } else {
                1.0
            };
            let mut t = self.time + dt * speed;
            if !t.is_finite() {
                t = if self.looped { 0.0 } else { dur };
            }
            if self.looped {
                if dur > 0.0 {
                    t = t.rem_euclid(dur);
                } else {
                    t = 0.0;
                }
                self.time = t;
                let frame = if t.is_finite() {
                    (t * fps).floor().max(0.0) as usize
                } else {
                    0
                };
                self.current_frame = frame.min(len - 1);
                self.finished = false;
            } else if t >= dur {
                self.time = dur;
                self.current_frame = len - 1;
                self.playing = false;
                self.paused = false;
                self.finished = true;
            } else {
                self.time = t.max(0.0);
                let frame = if self.time.is_finite() {
                    (self.time * fps).floor().max(0.0) as usize
                } else {
                    0
                };
                self.current_frame = frame.min(len - 1);
                self.finished = false;
            }
        }
        Some(self.current_frame)
    }

    /// Copies the current frame texture to the [`RawImage`] on the same object.
    pub(super) fn write_frame_to_raw_image(&self, scene: &mut Scene, entity: crate::core::Entity) {
        let frame = match self.current_texture() {
            Some(t) => t.clone(),
            None => return,
        };
        if let Some(obj) = scene.get_mut(entity) {
            if let Some(raw) = obj.get_mut::<RawImage>() {
                raw.texture = Some(frame);
            }
        }
    }
}

crate::impl_component!(VideoPlayer, "VideoPlayer");
