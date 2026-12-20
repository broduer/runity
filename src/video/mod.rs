//! Frame-sequence video playback.
//!
//! Unity's `VideoPlayer` decodes MP4/WebM streams through platform codecs. Runity is a
//! headless, dependency-light engine, so this module is a **provider adapter**: a
//! [`VideoClip`] is an ordered sequence of [`Texture2D`](crate::render::Texture2D) frames
//! with a frame rate, and the [`VideoPlayer`] component advances through those frames over
//! time. The current frame is written to the [`RawImage`](crate::ui::RawImage) component on
//! the same `GameObject`, which the UI renderer then draws. No compressed video codec or
//! audio track is decoded.

mod clip;
mod player;
mod step;
#[cfg(test)]
mod tests;

pub use clip::{VideoClip, DEFAULT_VIDEO_FPS};
pub use player::VideoPlayer;
pub use step::step_video;
