//! Offline mixer that sums playing sources into one clipped buffer, with optional spatial
//! attenuation and stereo panning.

use std::collections::{BTreeMap, BTreeSet};

use crate::clip::AudioClip;
use crate::mask::{DownmixOptions, DownmixProcessor};
use crate::source::{AudioSource, PlayState};
use crate::spatial::{spatial_gains, SpatialListener};
use crate::stream::WavStream;

/// Offline mixer for a fixed output sample rate and channel count.
///
/// [`AudioMixer::mix`] renders interleaved f32 samples for all sources in
/// [`PlayState::Playing`]. Each playing source is advanced by a pitch-based step in clip frames,
/// scaled by its volume, and summed into the output. Looping sources wrap at the clip end;
/// non-looping sources stop when they reach the end. The final output is clamped to
/// `-1.0..=1.0` and non-finite values become `0.0`.
///
/// Output has mono or stereo channels. Mono clips are copied to both stereo channels, stereo
/// clips are averaged when mixed to mono, and clips downmix through their channel-mask metadata
/// when it is set: left-position speakers and center speakers feed the left output,
/// right-position speakers and center speakers feed the right output, and low-frequency
/// channels are omitted. Mono output averages all non-low-frequency channels. A side with no
/// speakers falls back to the overall average, and clips without a mask (or with an invalid
/// mask) use positional averaging: all channels for mono output, or even channels for the left
/// output and odd channels for the right output. [`AudioMixer::with_downmix_options`] and
/// [`AudioMixer::set_downmix_options`] adjust per-speaker gains, bit trims, the low-frequency
/// mix-in level, low-frequency low-pass crossover and delay for masked folds. The mixer keeps
/// per-voice low-frequency filter and delay state across calls while the voice key (or slice
/// position when no key is set), media identity, output format, options, playback epoch and
/// expected cursor match. [`AudioSource::with_voice_key`] gives a voice a stable key so state
/// survives reordering or rebuilt source lists; Stopped sources, stops, seeks, media changes
/// and missing tagged voices reset their state. Sources can hold either an in-memory clip or a
/// [`WavStream`]; streaming sources decode only the frames the mixer requests.
///
/// [`AudioMixer::mix_with_listener`] adds spatial attenuation and stereo panning for sources
/// with a position and a non-zero `spatial_blend`: attenuation falls linearly from full volume
/// at `min_distance` to silence at `max_distance`, stereo panning moves gain toward the side
/// of the listener's right axis where the source lies, and `spatial_blend` mixes the 2D and
/// spatial results. Mono output applies attenuation without panning. [`AudioMixer::mix`]
/// mixes without a listener, so every source keeps full volume and center pan.
#[derive(Clone, Debug, PartialEq)]
pub struct AudioMixer {
    /// Output sample rate in frames per second (Hz).
    pub sample_rate: u32,
    /// Output channel count (`1` = mono, `2` = stereo).
    pub channels: u16,
    /// Speaker gains, bit trims and low-frequency handling for masked folds.
    pub downmix: DownmixOptions,
    voice_states: BTreeMap<VoiceKey, VoiceDownmixState>,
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
            downmix: DownmixOptions::default(),
            voice_states: BTreeMap::new(),
        }
    }

    /// Sets the downmix options and returns the mixer.
    ///
    /// The options are sanitized so negative or non-finite gains become `0.0`.
    pub fn with_downmix_options(mut self, options: DownmixOptions) -> Self {
        self.downmix = options.sanitized();
        self
    }

    /// Replaces the downmix options used by later mixes.
    pub fn set_downmix_options(&mut self, options: DownmixOptions) {
        self.downmix = options.sanitized();
    }

    /// Returns the downmix options used by this mixer.
    pub fn downmix_options(&self) -> DownmixOptions {
        self.downmix
    }

    /// Removes stored low-frequency filter and delay state for a stable voice key set with
    /// [`AudioSource::with_voice_key`] or [`AudioSource::set_voice_key`].
    ///
    /// Returns `true` when state existed.
    pub fn clear_voice_state(&mut self, key: u64) -> bool {
        self.voice_states.remove(&VoiceKey::Tag(key)).is_some()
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
        let output_rate = self.sample_rate;
        let options = self.downmix;
        let mut seen_keys = BTreeSet::new();
        for (index, source) in sources.iter_mut().enumerate() {
            let key = source
                .voice_key()
                .map(VoiceKey::Tag)
                .unwrap_or(VoiceKey::Slot(index));
            seen_keys.insert(key);
            if source.play_state == PlayState::Stopped {
                self.voice_states.remove(&key);
                continue;
            }
            if source.play_state != PlayState::Playing {
                continue;
            }
            let mut state = self.voice_states.remove(&key);
            if let Some(handle) = source.clip.clone() {
                let clip = handle.clip();
                mix_source(
                    source,
                    SourceMedia::Clip(clip),
                    output,
                    frames,
                    channels,
                    output_rate,
                    listener,
                    options,
                    &mut state,
                );
            } else if let Some(stream) = source.cloned_stream() {
                mix_source(
                    source,
                    SourceMedia::Stream(&stream),
                    output,
                    frames,
                    channels,
                    output_rate,
                    listener,
                    options,
                    &mut state,
                );
            } else {
                state = None;
            }
            if let Some(state) = state {
                self.voice_states.insert(key, state);
            }
        }
        self.voice_states.retain(|key, _| seen_keys.contains(key));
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

#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum VoiceKey {
    Tag(u64),
    Slot(usize),
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum MediaKey {
    Clip {
        ptr: usize,
        len: usize,
        sample_rate: u32,
        channels: u16,
        channel_mask: u32,
    },
    Stream {
        id: usize,
        sample_rate: u32,
        channels: u16,
        frames: usize,
        channel_mask: u32,
    },
}

#[derive(Clone, Debug, PartialEq)]
struct VoiceDownmixState {
    media: MediaKey,
    output_channels: usize,
    epoch: u64,
    expected_cursor: f64,
    processor: DownmixProcessor,
}

fn cursor_matches(expected: f64, actual: f64) -> bool {
    (expected - actual).abs() <= 1e-5 * (1.0 + expected.abs().max(actual.abs()))
}

enum SourceMedia<'a> {
    Clip(&'a AudioClip),
    Stream(&'a WavStream),
}

impl SourceMedia<'_> {
    fn frames(&self) -> usize {
        match self {
            Self::Clip(clip) => clip.frames(),
            Self::Stream(stream) => stream.frames(),
        }
    }

    fn sample_rate(&self) -> u32 {
        match self {
            Self::Clip(clip) => clip.sample_rate,
            Self::Stream(stream) => stream.sample_rate(),
        }
    }

    fn channels(&self) -> usize {
        match self {
            Self::Clip(clip) => clip.channels.max(1) as usize,
            Self::Stream(stream) => stream.channels().max(1) as usize,
        }
    }

    fn channel_mask(&self) -> u32 {
        match self {
            Self::Clip(clip) => clip.channel_mask,
            Self::Stream(stream) => stream.channel_mask().unwrap_or(0),
        }
    }

    fn identity(&self) -> MediaKey {
        match self {
            Self::Clip(clip) => MediaKey::Clip {
                ptr: clip.samples.as_ptr() as usize,
                len: clip.samples.len(),
                sample_rate: clip.sample_rate,
                channels: clip.channels,
                channel_mask: clip.channel_mask,
            },
            Self::Stream(stream) => MediaKey::Stream {
                id: stream.identity_id(),
                sample_rate: stream.sample_rate(),
                channels: stream.channels(),
                frames: stream.frames(),
                channel_mask: stream.channel_mask().unwrap_or(0),
            },
        }
    }

    fn load_frame(&self, frame: usize, out: &mut Vec<f32>) {
        let channels = self.channels();
        out.clear();
        out.resize(channels, 0.0);
        match self {
            Self::Clip(clip) => {
                for (channel, sample) in out.iter_mut().enumerate() {
                    *sample = clip.sample(frame, channel);
                }
            }
            Self::Stream(stream) => {
                stream.decode_frame_into(frame, out);
            }
        }
    }
}

fn mix_source(
    source: &mut AudioSource,
    media: SourceMedia<'_>,
    output: &mut [f32],
    output_frames: usize,
    output_channels: usize,
    output_rate: u32,
    listener: Option<SpatialListener>,
    options: DownmixOptions,
    state: &mut Option<VoiceDownmixState>,
) {
    let media_frames = media.frames();
    let media_rate = media.sample_rate();
    if media_frames == 0 || media_rate == 0 {
        source.stop();
        *state = None;
        return;
    }
    let media_key = media.identity();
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
    let step = pitch as f64 * media_rate as f64 / output_rate.max(1) as f64;
    let media_frames_f = media_frames as f64;
    let mut cursor = source.cursor_frames();
    if !cursor.is_finite() || cursor < 0.0 {
        cursor = 0.0;
    }
    if source.looping {
        cursor = cursor.rem_euclid(media_frames_f);
    }
    let options = options.sanitized();
    let epoch = source.playback_epoch();
    let mut processor = match state.take() {
        Some(existing)
            if existing.media == media_key
                && existing.output_channels == output_channels
                && existing.epoch == epoch
                && cursor_matches(existing.expected_cursor, cursor)
                && existing.processor.matches(
                    media.channel_mask(),
                    media.channels(),
                    output_rate,
                    options,
                ) =>
        {
            existing.processor
        }
        _ => DownmixProcessor::new(media.channel_mask(), media.channels(), output_rate, options),
    };
    let mut frame_a = Vec::new();
    let mut frame_b = Vec::new();
    let mut folded = [0.0f32; 2];

    for output_frame in 0..output_frames {
        if source.looping {
            cursor = cursor.rem_euclid(media_frames_f);
        } else if cursor >= media_frames_f {
            source.stop();
            *state = None;
            return;
        }
        let base = cursor.floor();
        let frame0 = base as usize;
        let frame1 = if source.looping {
            (frame0 + 1) % media_frames
        } else {
            (frame0 + 1).min(media_frames - 1)
        };
        let fraction = (cursor - base) as f32;
        media.load_frame(frame0, &mut frame_a);
        let needs_next = fraction > 0.0;
        if needs_next {
            media.load_frame(frame1, &mut frame_b);
            for (a, b) in frame_a.iter_mut().zip(frame_b.iter()) {
                *a += (*b - *a) * fraction;
            }
        }
        processor.fold_frame(&frame_a, output_channels, &mut folded);
        for channel in 0..output_channels {
            let sample = folded[channel.min(1)];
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
            cursor = cursor.rem_euclid(media_frames_f);
            source.set_cursor_frames(cursor);
        } else if cursor >= media_frames_f {
            source.stop();
            *state = None;
            return;
        } else {
            source.set_cursor_frames(cursor);
        }
    }
    source.set_cursor_frames(cursor);
    *state = Some(VoiceDownmixState {
        media: media_key,
        output_channels,
        epoch,
        expected_cursor: cursor,
        processor,
    });
}
