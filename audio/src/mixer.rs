//! Offline mixer that sums playing sources into one clipped buffer, with optional spatial
//! attenuation and stereo panning.

use crate::clip::AudioClip;
use crate::source::{AudioSource, PlayState};
use crate::spatial::{spatial_gains, SpatialListener};

/// Offline mixer for a fixed output sample rate and channel count.
///
/// [`AudioMixer::mix`] renders interleaved f32 samples for all sources in
/// [`PlayState::Playing`]. Each playing source is advanced by a pitch-based step in clip frames,
/// scaled by its volume, and summed into the output. Looping sources wrap at the clip end;
/// non-looping sources stop when they reach the end. The final output is clamped to
/// `-1.0..=1.0` and non-finite values become `0.0`.
///
/// Output has mono or stereo channels. Mono clips are copied to both stereo channels, and
/// stereo clips are averaged when mixed to mono.
///
/// [`AudioMixer::mix_with_listener`] adds spatial attenuation and stereo panning for sources
/// with a position and a non-zero `spatial_blend`: attenuation falls linearly from full volume
/// at `min_distance` to silence at `max_distance`, stereo panning moves gain toward the side
/// of the listener's right axis where the source lies, and `spatial_blend` mixes the 2D and
/// spatial results. Mono output applies attenuation without panning. [`AudioMixer::mix`]
/// mixes without a listener, so every source keeps full volume and center pan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioMixer {
    /// Output sample rate in frames per second (Hz).
    pub sample_rate: u32,
    /// Output channel count (`1` = mono, `2` = stereo).
    pub channels: u16,
}

impl Default for AudioMixer {
    fn default() -> Self {
        Self::new(44_100, 2)
    }
}

impl AudioMixer {
    /// Creates a mixer with output `sample_rate` and `channels`.
    ///
    /// A zero sample rate becomes `1`, and channels are clamped to mono or stereo (`1..=2`).
    pub fn new(sample_rate: u32, channels: u16) -> Self {
        Self {
            sample_rate: sample_rate.max(1),
            channels: channels.clamp(1, 2),
        }
    }

    /// Renders `frames` output frames and returns an interleaved buffer of
    /// `frames * channels` samples.
    ///
    /// Mixes without a listener, so spatial attenuation and panning do not apply.
    pub fn mix(&mut self, sources: &mut [AudioSource], frames: usize) -> Vec<f32> {
        self.mix_with_listener(sources, frames, None)
    }

    /// Renders `frames` output frames with an optional spatial listener and returns an
    /// interleaved buffer of `frames * channels` samples.
    ///
    /// With `Some(listener)`, sources that have a position and a non-zero `spatial_blend` are
    /// attenuated by distance and panned against the listener's right direction. `None` is
    /// equivalent to [`AudioMixer::mix`].
    pub fn mix_with_listener(
        &mut self,
        sources: &mut [AudioSource],
        frames: usize,
        listener: Option<SpatialListener>,
    ) -> Vec<f32> {
        let channels = self.channels as usize;
        let Some(total) = frames.checked_mul(channels) else {
            return Vec::new();
        };
        let mut output = Vec::new();
        if output.try_reserve_exact(total).is_err() {
            return Vec::new();
        }
        output.resize(total, 0.0);
        self.mix_into_with_listener(sources, &mut output, listener);
        output
    }

    /// Renders `seconds` of audio into a new interleaved buffer.
    ///
    /// The frame count is rounded from `seconds * sample_rate`; non-positive or non-finite
    /// durations, and durations whose frame count overflows, produce an empty buffer.
    pub fn mix_for(&mut self, sources: &mut [AudioSource], seconds: f32) -> Vec<f32> {
        self.mix_for_with_listener(sources, seconds, None)
    }

    /// Renders `seconds` of audio with an optional spatial listener into a new interleaved
    /// buffer.
    ///
    /// The frame count is rounded from `seconds * sample_rate`; non-positive or non-finite
    /// durations, and durations whose frame count overflows, produce an empty buffer.
    pub fn mix_for_with_listener(
        &mut self,
        sources: &mut [AudioSource],
        seconds: f32,
        listener: Option<SpatialListener>,
    ) -> Vec<f32> {
        if !seconds.is_finite() || seconds <= 0.0 {
            return Vec::new();
        }
        let frames_f = seconds as f64 * self.sample_rate as f64;
        if !frames_f.is_finite() || frames_f <= 0.0 || frames_f > usize::MAX as f64 {
            return Vec::new();
        }
        let frames = frames_f.round() as usize;
        self.mix_with_listener(sources, frames, listener)
    }

    /// Renders into an existing interleaved buffer.
    ///
    /// The buffer length is rounded down to complete frames; any trailing partial-frame samples
    /// are set to zero. Existing contents are overwritten.
    pub fn mix_into(&mut self, sources: &mut [AudioSource], output: &mut [f32]) {
        self.mix_into_with_listener(sources, output, None);
    }

    /// Renders into an existing interleaved buffer with an optional spatial listener.
    ///
    /// The buffer length is rounded down to complete frames; any trailing partial-frame samples
    /// are set to zero. Existing contents are overwritten.
    pub fn mix_into_with_listener(
        &mut self,
        sources: &mut [AudioSource],
        output: &mut [f32],
        listener: Option<SpatialListener>,
    ) {
        let channels = self.channels as usize;
        let frames = output.len() / channels;
        output.fill(0.0);
        for source in sources.iter_mut() {
            if source.play_state != PlayState::Playing {
                continue;
            }
            let Some(handle) = source.clip.clone() else {
                continue;
            };
            let clip = handle.clip();
            mix_source(
                source,
                clip,
                output,
                frames,
                channels,
                self.sample_rate,
                listener,
            );
        }
        for sample in output.iter_mut() {
            *sample = if sample.is_finite() {
                sample.clamp(-1.0, 1.0)
            } else {
                0.0
            };
        }
    }
}

/// Convenience function that creates an [`AudioMixer`] and renders `frames` frames.
pub fn mix_sources(
    sources: &mut [AudioSource],
    sample_rate: u32,
    channels: u16,
    frames: usize,
) -> Vec<f32> {
    AudioMixer::new(sample_rate, channels).mix(sources, frames)
}

fn mix_source(
    source: &mut AudioSource,
    clip: &AudioClip,
    output: &mut [f32],
    output_frames: usize,
    output_channels: usize,
    output_rate: u32,
    listener: Option<SpatialListener>,
) {
    let clip_frames = clip.frames();
    if clip_frames == 0 || clip.sample_rate == 0 {
        source.stop();
        return;
    }
    let (left_gain, right_gain, center_gain) = spatial_gains(
        source.volume,
        source.position,
        source.spatial_blend,
        source.min_distance,
        source.max_distance,
        listener,
        output_channels,
    );
    let pitch = source.effective_pitch();
    let step = pitch as f64 * clip.sample_rate as f64 / output_rate.max(1) as f64;
    let clip_frames_f = clip_frames as f64;
    let clip_channels = clip.channels.max(1) as usize;
    let mut cursor = source.cursor_frames();
    if !cursor.is_finite() || cursor < 0.0 {
        cursor = 0.0;
    }
    if source.looping {
        cursor = cursor.rem_euclid(clip_frames_f);
    }

    for output_frame in 0..output_frames {
        if source.looping {
            cursor = cursor.rem_euclid(clip_frames_f);
        } else if cursor >= clip_frames_f {
            source.stop();
            return;
        }
        let base = cursor.floor();
        let frame0 = base as usize;
        let frame1 = if source.looping {
            (frame0 + 1) % clip_frames
        } else {
            (frame0 + 1).min(clip_frames - 1)
        };
        let fraction = (cursor - base) as f32;
        for channel in 0..output_channels {
            let sample = if clip_channels == output_channels {
                interpolate_sample(clip, frame0, frame1, channel, fraction)
            } else if clip_channels == 1 {
                interpolate_sample(clip, frame0, frame1, 0, fraction)
            } else if output_channels == 1 && clip_channels == 2 {
                0.5 * (interpolate_sample(clip, frame0, frame1, 0, fraction)
                    + interpolate_sample(clip, frame0, frame1, 1, fraction))
            } else {
                interpolate_sample(
                    clip,
                    frame0,
                    frame1,
                    channel.min(clip_channels - 1),
                    fraction,
                )
            };
            let sample = if sample.is_finite() { sample } else { 0.0 };
            let gain = if output_channels >= 2 {
                match channel {
                    0 => left_gain,
                    1 => right_gain,
                    _ => center_gain,
                }
            } else {
                center_gain
            };
            output[output_frame * output_channels + channel] += sample * gain;
        }
        cursor += step;
        if source.looping {
            cursor = cursor.rem_euclid(clip_frames_f);
            source.set_cursor_frames(cursor);
        } else if cursor >= clip_frames_f {
            source.stop();
            return;
        } else {
            source.set_cursor_frames(cursor);
        }
    }
    source.set_cursor_frames(cursor);
}

fn interpolate_sample(
    clip: &AudioClip,
    frame0: usize,
    frame1: usize,
    channel: usize,
    fraction: f32,
) -> f32 {
    let a = clip.sample(frame0, channel);
    let b = clip.sample(frame1, channel);
    a + (b - a) * fraction
}
