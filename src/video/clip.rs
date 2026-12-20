use serde::{Deserialize, Serialize};

use crate::render::Texture2D;

/// Default frame rate used when a clip's `fps` is zero, negative, NaN or infinite.
pub const DEFAULT_VIDEO_FPS: f32 = 24.0;

/// An ordered sequence of textures played back at `fps`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VideoClip {
    /// Display name of the clip.
    pub name: String,
    /// Playback frame rate. Invalid values are clamped to [`DEFAULT_VIDEO_FPS`] when used.
    pub fps: f32,
    /// Frames in playback order; an empty list is allowed and gives zero duration.
    pub frames: Vec<Texture2D>,
    /// Preferred looping behavior. A [`VideoPlayer`](crate::video::VideoPlayer) created from this clip copies it.
    pub looping: bool,
}

impl Default for VideoClip {
    fn default() -> Self {
        Self {
            name: "Video".to_string(),
            fps: DEFAULT_VIDEO_FPS,
            frames: Vec::new(),
            looping: true,
        }
    }
}

impl VideoClip {
    /// Creates a clip. Invalid frame rates (non-finite, zero or negative) are replaced with
    /// [`DEFAULT_VIDEO_FPS`]. Empty frame lists are allowed.
    pub fn new(name: impl Into<String>, fps: f32, frames: Vec<Texture2D>) -> Self {
        let fps = sanitize_fps(fps);
        Self {
            name: name.into(),
            fps,
            frames,
            looping: true,
        }
    }

    /// Creates a looping clip with the given name, frame rate and frames.
    pub fn from_textures(name: impl Into<String>, fps: f32, frames: Vec<Texture2D>) -> Self {
        Self::new(name, fps, frames)
    }

    /// Creates a single-frame clip.
    pub fn still(name: impl Into<String>, texture: Texture2D) -> Self {
        Self::new(name, 1.0, vec![texture])
    }

    /// Sets the looping hint (used when a [`VideoPlayer`](crate::video::VideoPlayer) is created from this clip).
    pub fn with_looping(mut self, looping: bool) -> Self {
        self.looping = looping;
        self
    }

    /// Returns the effective frame rate: finite, positive and clamped to `0.01..=240.0`.
    pub fn sanitized_fps(&self) -> f32 {
        sanitize_fps(self.fps)
    }

    /// Number of frames in the clip.
    pub fn frame_count(&self) -> usize {
        self.frames.len()
    }

    /// True when the clip has no frames.
    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    /// Duration in seconds (`0.0` for an empty clip).
    pub fn duration(&self) -> f32 {
        if self.frames.is_empty() {
            0.0
        } else {
            self.frames.len() as f32 / self.sanitized_fps()
        }
    }

    /// Index of the frame displayed at `time` seconds, or `None` for an empty clip or a
    /// non-finite time. Looping clips wrap; non-looping clips clamp to the last frame.
    pub fn frame_index_at(&self, time: f32) -> Option<usize> {
        if self.frames.is_empty() || !time.is_finite() {
            return None;
        }
        let fps = self.sanitized_fps();
        let dur = self.frames.len() as f32 / fps;
        let t = if self.looping && dur > 0.0 {
            time.rem_euclid(dur)
        } else {
            time.max(0.0)
        };
        let index = (t * fps).floor();
        if !index.is_finite() {
            return Some(0);
        }
        let index = index.max(0.0) as usize;
        Some(index.min(self.frames.len() - 1))
    }

    /// Texture displayed at `time` seconds.
    pub fn frame_at(&self, time: f32) -> Option<&Texture2D> {
        let index = self.frame_index_at(time)?;
        self.frames.get(index)
    }

    /// First frame, if any.
    pub fn first_frame(&self) -> Option<&Texture2D> {
        self.frames.first()
    }

    /// Last frame, if any.
    pub fn last_frame(&self) -> Option<&Texture2D> {
        self.frames.last()
    }

    /// Checks structural validity. Empty clips are valid. Invalid frame rates or malformed
    /// frame textures return a readable error; [`VideoClip::sanitized`] repairs them.
    pub fn validate(&self) -> Result<(), String> {
        if !self.fps.is_finite() || self.fps <= 0.0 {
            return Err(format!("invalid video fps: {}", self.fps));
        }
        for (i, frame) in self.frames.iter().enumerate() {
            if frame.width == 0 || frame.height == 0 {
                return Err(format!("video frame {i} has zero size"));
            }
            if frame.pixels.len() != frame.width.saturating_mul(frame.height) {
                return Err(format!(
                    "video frame {i} pixel count {} does not match {}x{}",
                    frame.pixels.len(),
                    frame.width,
                    frame.height
                ));
            }
        }
        Ok(())
    }

    /// Returns a repaired copy with a valid frame rate (other data is kept).
    pub fn sanitized(&self) -> Self {
        let mut out = self.clone();
        out.fps = sanitize_fps(self.fps);
        out
    }

    /// Total storage size of all frames in bytes (RGBA8 equivalent, for metrics/tooling).
    pub fn memory_bytes(&self) -> usize {
        self.frames
            .iter()
            .map(|f| f.width.saturating_mul(f.height).saturating_mul(4))
            .sum()
    }
}

fn sanitize_fps(fps: f32) -> f32 {
    if fps.is_finite() && fps > 0.0 {
        fps.clamp(0.01, 240.0)
    } else {
        DEFAULT_VIDEO_FPS
    }
}
