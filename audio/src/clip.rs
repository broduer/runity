//! In-memory PCM clips and clip handles.

use std::path::Path;
use std::sync::Arc;

use crate::mask::{
    is_valid_channel_mask, speaker_lane_map, DownmixOptions, DownmixProcessor, WideDownmixProcessor,
};
use crate::wav::{self, WavEncoding, WavError};

/// A shared handle to an [`AudioClip`].
///
/// Handles are cheap to clone. An [`AudioSource`](crate::AudioSource) stores an optional handle,
/// so several sources can play the same clip without copying its samples.
#[derive(Clone, Debug)]
pub struct ClipHandle(Arc<AudioClip>);

impl PartialEq for ClipHandle {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl ClipHandle {
    /// Creates a handle that owns `clip`.
    pub fn new(clip: AudioClip) -> Self {
        Self(Arc::new(clip))
    }

    /// Creates a handle from an existing shared clip.
    pub fn from_arc(clip: Arc<AudioClip>) -> Self {
        Self(clip)
    }

    /// Returns the referenced clip.
    pub fn clip(&self) -> &AudioClip {
        &self.0
    }

    /// Returns the number of handles that share this clip, including this one.
    pub fn strong_count(&self) -> usize {
        Arc::strong_count(&self.0)
    }
}

impl From<AudioClip> for ClipHandle {
    fn from(clip: AudioClip) -> Self {
        Self::new(clip)
    }
}

impl From<Arc<AudioClip>> for ClipHandle {
    fn from(clip: Arc<AudioClip>) -> Self {
        Self::from_arc(clip)
    }
}

impl AsRef<AudioClip> for ClipHandle {
    fn as_ref(&self) -> &AudioClip {
        self.clip()
    }
}

/// A PCM clip stored as interleaved 32-bit float samples.
///
/// Samples are stored frame by frame: for stereo clips the order is left, right, left, right.
/// Samples passed to [`AudioClip::new`] are clamped to `-1.0..=1.0` and non-finite values become
/// `0.0`.
#[derive(Clone, Debug, PartialEq)]
pub struct AudioClip {
    /// Interleaved samples in `-1.0..=1.0`.
    pub samples: Vec<f32>,
    /// Sample rate in frames per second (Hz).
    pub sample_rate: u32,
    /// Number of interleaved channels (`1` = mono, `2` = stereo; values above 2 are
    /// multichannel).
    pub channels: u16,
    /// WAVE speaker-position mask, or `0` when the layout is unspecified.
    ///
    /// The bits are the WAVE_FORMAT_EXTENSIBLE speaker positions in ascending channel order:
    /// `0` front left, `1` front right, `2` front center, `3` low frequency, `4` back left,
    /// `5` back right, `6` front left of center, `7` front right of center, `8` back center,
    /// `9` side left, `10` side right, `11` top center, `12` top front left, `13` top front
    /// center, `14` top front right, `15` top back left, `16` top back center and `17` top
    /// back right. Mixer downmixing uses the mask when it is non-zero; [`AudioClip::with_channel_mask`]
    /// keeps only masks with exactly one bit per channel.
    pub channel_mask: u32,
}

impl AudioClip {
    /// Creates a clip from interleaved `samples`.
    ///
    /// A zero channel count is treated as mono. A trailing partial frame is truncated, and each
    /// sample is clamped to `-1.0..=1.0`; non-finite samples become `0.0`.
    pub fn new(mut samples: Vec<f32>, sample_rate: u32, channels: u16) -> Self {
        let channels = channels.max(1);
        let channel_count = channels as usize;
        let complete = samples.len() - samples.len() % channel_count;
        samples.truncate(complete);
        for sample in &mut samples {
            *sample = sanitize_sample(*sample);
        }
        Self {
            samples,
            sample_rate,
            channels,
            channel_mask: 0,
        }
    }

    /// Sets the WAVE speaker-position mask and returns the clip.
    ///
    /// `mask == 0` clears the mask. A non-zero mask is kept only when it sets exactly one of
    /// the 18 defined speaker bits per channel; any other mask clears it to `0` (unspecified)
    /// so the mixer falls back to positional channel averaging. See [`AudioClip::channel_mask`]
    /// for the bit meanings.
    pub fn with_channel_mask(mut self, mask: u32) -> Self {
        self.channel_mask = if crate::mask::is_valid_channel_mask(mask, self.channels) {
            mask
        } else {
            0
        };
        self
    }

    /// Returns the WAVE speaker-position mask, or `None` when the layout is unspecified.
    pub fn channel_mask(&self) -> Option<u32> {
        (self.channel_mask != 0).then_some(self.channel_mask)
    }

    /// Creates a mono clip from interleaved single-channel samples.
    pub fn mono(samples: Vec<f32>, sample_rate: u32) -> Self {
        Self::new(samples, sample_rate, 1)
    }

    /// Creates a stereo clip from interleaved left/right samples.
    pub fn stereo(samples: Vec<f32>, sample_rate: u32) -> Self {
        Self::new(samples, sample_rate, 2)
    }

    /// Creates a silent clip with `frames` frames at `sample_rate`.
    pub fn silence(frames: usize, sample_rate: u32, channels: u16) -> Self {
        let channels = channels.max(1);
        Self {
            samples: vec![0.0; frames.saturating_mul(channels as usize)],
            sample_rate,
            channels,
            channel_mask: 0,
        }
    }

    /// Alias for [`AudioClip::new`] that emphasizes construction from a sample buffer.
    pub fn from_samples(samples: Vec<f32>, sample_rate: u32, channels: u16) -> Self {
        Self::new(samples, sample_rate, channels)
    }

    /// Number of audio frames (one sample per channel).
    pub fn frames(&self) -> usize {
        if self.channels == 0 {
            0
        } else {
            self.samples.len() / self.channels as usize
        }
    }

    /// Duration in seconds. Returns `0.0` when the clip is empty or its sample rate is zero.
    pub fn duration(&self) -> f32 {
        if self.sample_rate == 0 {
            0.0
        } else {
            self.frames() as f32 / self.sample_rate as f32
        }
    }

    /// Returns `true` when the clip has no frames or a zero sample rate.
    pub fn is_empty(&self) -> bool {
        self.frames() == 0 || self.sample_rate == 0
    }

    /// Returns the sample at `(frame, channel)`, or `0.0` when the index is out of range.
    pub fn sample(&self, frame: usize, channel: usize) -> f32 {
        let channels = self.channels.max(1) as usize;
        if channel >= channels || frame >= self.frames() {
            return 0.0;
        }
        self.samples[frame * channels + channel]
    }

    /// Converts this clip into a shared [`ClipHandle`].
    pub fn handle(self) -> ClipHandle {
        ClipHandle::new(self)
    }

    /// Decodes a WAV byte buffer into a clip.
    ///
    /// The loader accepts uncompressed PCM (8, 16, 24 or 32-bit), 32-bit or 64-bit IEEE float,
    /// WAVE_FORMAT_EXTENSIBLE PCM/float files, and 1 to 32 channels. Malformed headers and
    /// unsupported formats return a [`WavError`].
    pub fn from_wav_bytes(bytes: &[u8]) -> Result<Self, WavError> {
        wav::decode_wav(bytes)
    }

    /// Loads and decodes a WAV file from `path` using the formats accepted by
    /// [`AudioClip::from_wav_bytes`].
    pub fn load_wav(path: impl AsRef<Path>) -> Result<Self, WavError> {
        wav::load_wav(path)
    }

    /// Encodes this clip as a 16-bit PCM WAV buffer.
    ///
    /// Shorthand for [`AudioClip::to_wav_bytes_with`] with [`WavEncoding::Pcm16`]. Clips with 1
    /// to 32 channels are supported; multichannel clips and clips with a channel mask use
    /// WAVE_FORMAT_EXTENSIBLE.
    pub fn to_wav_bytes(&self) -> Result<Vec<u8>, WavError> {
        wav::encode_wav(self)
    }

    /// Encodes this clip as a WAV buffer with the requested sample `encoding`.
    ///
    /// Supports 8-bit, 16-bit, 24-bit and 32-bit PCM and 32-bit IEEE float, 1 to 32 channels,
    /// and WAVE_FORMAT_EXTENSIBLE output with this clip's channel mask for multichannel clips
    /// or clips with a channel mask.
    pub fn to_wav_bytes_with(&self, encoding: WavEncoding) -> Result<Vec<u8>, WavError> {
        wav::encode_wav_with(self, encoding)
    }

    /// Writes this clip to `path` as a 16-bit PCM WAV file.
    ///
    /// Shorthand for [`AudioClip::write_wav_with`] with [`WavEncoding::Pcm16`].
    pub fn write_wav(&self, path: impl AsRef<Path>) -> Result<(), WavError> {
        wav::write_wav(self, path)
    }

    /// Writes this clip to `path` with the requested sample `encoding`.
    pub fn write_wav_with(
        &self,
        encoding: WavEncoding,
        path: impl AsRef<Path>,
    ) -> Result<(), WavError> {
        wav::write_wav_with(self, encoding, path)
    }

    /// Renders this clip into an explicit target channel layout at the same sample rate.
    ///
    /// `channels` clamps to `1..=32` and `channel_mask` is kept only when
    /// [`is_valid_channel_mask`] accepts it for `channels`; an invalid mask becomes `0`.
    /// Mono and stereo targets fold frames through [`DownmixProcessor`] built from the source
    /// mask and sample rate, so wide masked clips render to mono or stereo with speaker routing,
    /// per-speaker delays, bass redirection, crossover shape and low-frequency filter and delay
    /// controls. Wider targets with a valid low-frequency lane (WAVE speaker bit `3`, such as
    /// 5.1 mask `0x3F` or 7.1 mask `0x63F`) and a valid source mask run the same bass
    /// management through [`WideDownmixProcessor`], writing each source speaker to its matching
    /// target lane and the processed low-frequency path to the target low-frequency lane. Other
    /// wider targets map source speakers to target lanes by matching speaker bits when both
    /// masks are valid, dropping source speakers the target layout lacks. Without two valid
    /// masks, wider targets copy channels by index, duplicate a mono source to every channel,
    /// duplicate the last source channel when the target is wider, and drop extra source
    /// channels when the target is narrower. Samples are clamped to `-1.0..=1.0` and non-finite
    /// values become `0.0`. Default [`DownmixOptions`] are used.
    pub fn downmix_to(&self, channels: u16, channel_mask: u32) -> Self {
        self.downmix_to_with_options(channels, channel_mask, DownmixOptions::default())
    }

    /// Renders this clip into an explicit target channel layout with the given
    /// [`DownmixOptions`].
    ///
    /// Routing and validation match [`AudioClip::downmix_to`]; the options, including
    /// per-speaker trims, delays, high-pass crossovers, bass redirection, crossover shapes and
    /// the low-frequency crossover and delay, apply to masked mono and stereo folds and to
    /// wider targets with a low-frequency lane. Without a `channel_matrix`, other wider targets
    /// and positional folds ignore the options; a matrix routes every target layout directly and
    /// bypasses automatic routing and bass management.
    pub fn downmix_to_with_options(
        &self,
        channels: u16,
        channel_mask: u32,
        options: DownmixOptions,
    ) -> Self {
        let channels = channels.clamp(1, 32);
        let channel_mask = if is_valid_channel_mask(channel_mask, channels) {
            channel_mask
        } else {
            0
        };
        let src_ch = self.channels.max(1) as usize;
        let dst_ch = channels as usize;
        let src_frames = self.frames();
        let mut samples = vec![0.0f32; src_frames * dst_ch];
        if src_frames == 0 {
            return Self {
                samples,
                sample_rate: self.sample_rate,
                channels,
                channel_mask,
            };
        }
        let src_mask = if is_valid_channel_mask(self.channel_mask, self.channels) {
            self.channel_mask
        } else {
            0
        };
        let (mut fold, mut wide) = if dst_ch <= 2 {
            (
                Some(DownmixProcessor::new(
                    src_mask,
                    src_ch,
                    self.sample_rate,
                    options,
                )),
                None,
            )
        } else {
            (
                None,
                WideDownmixProcessor::new(
                    src_mask,
                    src_ch,
                    channel_mask,
                    dst_ch,
                    self.sample_rate,
                    options,
                ),
            )
        };
        let route = if dst_ch <= 2 || wide.is_some() {
            None
        } else if src_mask != 0 && channel_mask != 0 {
            match speaker_lane_map(src_mask, channel_mask, self.channels) {
                Some(lanes) => Some(DownmixRoute::Lanes(lanes)),
                None => Some(DownmixRoute::Positional),
            }
        } else if src_ch == 1 {
            Some(DownmixRoute::Mono)
        } else {
            Some(DownmixRoute::Positional)
        };
        let mut frame = vec![0.0f32; src_ch];
        let mut wide_frame = vec![0.0f32; dst_ch];
        for frame_index in 0..src_frames {
            let src_base = frame_index * src_ch;
            for (source, slot) in frame.iter_mut().enumerate() {
                *slot = sanitize_sample(self.samples[src_base + source]);
            }
            let dst = &mut samples[frame_index * dst_ch..(frame_index + 1) * dst_ch];
            if let Some(processor) = wide.as_mut() {
                processor.fold_frame(&frame, &mut wide_frame);
                for (slot, sample) in dst.iter_mut().zip(wide_frame.iter()) {
                    *slot = sanitize_sample(*sample);
                }
                continue;
            }
            if let Some(processor) = fold.as_mut() {
                let mut folded = [0.0f32; 2];
                processor.fold_frame(&frame, dst_ch, &mut folded);
                for (channel, slot) in dst.iter_mut().enumerate() {
                    *slot = sanitize_sample(folded[channel.min(1)]);
                }
                continue;
            }
            match route.as_ref() {
                Some(DownmixRoute::Mono) => {
                    for slot in dst.iter_mut() {
                        *slot = frame[0];
                    }
                }
                Some(DownmixRoute::Lanes(lanes)) => {
                    for (source, dest) in lanes.iter().enumerate() {
                        if let Some(dest) = *dest {
                            dst[dest] = frame[source];
                        }
                    }
                }
                _ => {
                    for (channel, slot) in dst.iter_mut().enumerate() {
                        *slot = frame[channel.min(src_ch - 1)];
                    }
                }
            }
        }
        Self {
            samples,
            sample_rate: self.sample_rate,
            channels,
            channel_mask,
        }
    }

    /// Renders this clip to mono with the front-center mask (`0x4`) and default downmix
    /// options. Shorthand for `downmix_to(1, 0x4)`.
    pub fn to_mono(&self) -> Self {
        self.downmix_to(1, 0x4)
    }

    /// Renders this clip to mono with the front-center mask (`0x4`) and explicit downmix
    /// options. Shorthand for `downmix_to_with_options(1, 0x4, options)`.
    pub fn to_mono_with_options(&self, options: DownmixOptions) -> Self {
        self.downmix_to_with_options(1, 0x4, options)
    }

    /// Renders this clip to stereo with the front-left/front-right mask (`0x3`) and default
    /// downmix options. Shorthand for `downmix_to(2, 0x3)`.
    pub fn to_stereo(&self) -> Self {
        self.downmix_to(2, 0x3)
    }

    /// Renders this clip to stereo with the front-left/front-right mask (`0x3`) and explicit
    /// downmix options. Shorthand for `downmix_to_with_options(2, 0x3, options)`.
    pub fn to_stereo_with_options(&self, options: DownmixOptions) -> Self {
        self.downmix_to_with_options(2, 0x3, options)
    }
}

/// Frame routing used by [`AudioClip::downmix_to_with_options`].
enum DownmixRoute {
    Mono,
    Lanes(Vec<Option<usize>>),
    Positional,
}

pub(crate) fn sanitize_sample(sample: f32) -> f32 {
    if sample.is_finite() {
        sample.clamp(-1.0, 1.0)
    } else {
        0.0
    }
}
