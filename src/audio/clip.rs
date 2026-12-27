//! Audio clips: PCM storage, synthesis, envelopes, mixing and WAV encoding/decoding.

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::math::Rng;

/// A block of interleaved 32-bit float PCM samples plus its format.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AudioClip {
    /// Clip name used for display and diagnostics.
    pub name: String,
    /// Sample rate in frames per second (Hz).
    pub sample_rate: u32,
    /// Number of interleaved channels (1 = mono, 2 = stereo).
    pub channels: u16,
    /// Interleaved samples in `-1.0..=1.0` (frames of `channels` values).
    pub samples: Vec<f32>,
    /// WAVE speaker-position mask, or `0` when the layout is unspecified. The bits match
    /// [`::audio::AudioClip::channel_mask`]; old scenes without this field load as `0`.
    #[serde(default)]
    pub channel_mask: u32,
}

/// Basic oscillator shapes used by [`AudioClip::tone`].
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Waveform {
    /// Sine wave.
    Sine,
    /// Square wave with a 50% duty cycle.
    Square,
    /// Rising sawtooth wave.
    Saw,
    /// Triangle wave.
    Triangle,
}

impl AudioClip {
    /// Creates a clip. A zero channel count is treated as mono and sample data is truncated
    /// to a whole number of frames.
    pub fn new(
        name: impl Into<String>,
        sample_rate: u32,
        channels: u16,
        mut samples: Vec<f32>,
    ) -> Self {
        let channels = channels.max(1);
        let ch = channels as usize;
        if samples.len() % ch != 0 {
            samples.truncate(samples.len() - samples.len() % ch);
        }
        for s in &mut samples {
            if !s.is_finite() {
                *s = 0.0;
            } else {
                *s = s.clamp(-1.0, 1.0);
            }
        }
        Self {
            name: name.into(),
            sample_rate,
            channels,
            samples,
            channel_mask: 0,
        }
    }

    /// Sets the WAVE speaker-position mask and returns the clip.
    ///
    /// `mask == 0` clears the mask. A non-zero mask is kept only when it sets exactly one of
    /// the 18 defined speaker bits per channel; any other mask clears it to `0`. See
    /// [`::audio::AudioClip::channel_mask`] for the bit meanings.
    pub fn with_channel_mask(mut self, mask: u32) -> Self {
        self.channel_mask = if ::audio::is_valid_channel_mask(mask, self.channels) {
            mask
        } else {
            0
        };
        self
    }

    /// Creates a silent mono clip.
    pub fn silence(name: impl Into<String>, duration: f32, sample_rate: u32) -> Self {
        let frames = duration_frames(duration, sample_rate);
        Self {
            name: name.into(),
            sample_rate,
            channels: 1,
            samples: vec![0.0; frames],
            channel_mask: 0,
        }
    }

    /// Creates a mono clip from float samples.
    pub fn from_mono(name: impl Into<String>, sample_rate: u32, samples: Vec<f32>) -> Self {
        Self::new(name, sample_rate, 1, samples)
    }

    /// Number of audio frames (samples per channel).
    pub fn frames(&self) -> usize {
        if self.channels == 0 {
            0
        } else {
            self.samples.len() / self.channels as usize
        }
    }

    /// Duration in seconds. Zero for an empty clip or a zero sample rate.
    pub fn duration(&self) -> f32 {
        if self.sample_rate == 0 {
            0.0
        } else {
            self.frames() as f32 / self.sample_rate as f32
        }
    }

    /// True when the clip has no frames or a zero sample rate.
    pub fn is_empty(&self) -> bool {
        self.frames() == 0 || self.sample_rate == 0
    }

    /// Raw sample at `(frame, channel)`, or `0.0` when out of range.
    pub fn sample(&self, frame: usize, channel: usize) -> f32 {
        let channels = self.channels.max(1) as usize;
        if channel >= channels || frame >= self.frames() {
            return 0.0;
        }
        self.samples[frame * channels + channel]
    }

    /// Sample at time `seconds` on `channel`, clamped at the clip edges.
    pub fn sample_at_time(&self, seconds: f32, channel: usize) -> f32 {
        if self.sample_rate == 0 || !seconds.is_finite() {
            return 0.0;
        }
        let frame = (seconds * self.sample_rate as f32).floor().max(0.0) as usize;
        self.sample(frame, channel)
    }

    /// Linear-interpolated sample at a fractional frame index for a clip channel.
    pub(crate) fn sample_linear_at_frame(&self, frame_pos: f32, channel: usize) -> f32 {
        let channels = self.channels.max(1) as usize;
        if self.frames() == 0 || frame_pos < 0.0 || !frame_pos.is_finite() {
            return 0.0;
        }
        let i0 = frame_pos.floor() as usize;
        if i0 >= self.frames() {
            return 0.0;
        }
        let frac = frame_pos - i0 as f32;
        let ch = channel.min(channels - 1);
        let a = self.sample(i0, ch);
        let b = if i0 + 1 < self.frames() {
            self.sample(i0 + 1, ch)
        } else {
            0.0
        };
        a + (b - a) * frac
    }

    /// Generates a tone with the given waveform, frequency in Hz, duration in seconds and
    /// linear amplitude (`0..=1`). Invalid values produce silence.
    pub fn tone(
        name: impl Into<String>,
        frequency: f32,
        duration: f32,
        sample_rate: u32,
        waveform: Waveform,
        amplitude: f32,
    ) -> Self {
        let frames = duration_frames(duration, sample_rate);
        let amp = if amplitude.is_finite() {
            amplitude.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let freq = if frequency.is_finite() && frequency > 0.0 {
            frequency
        } else {
            0.0
        };
        let mut samples = Vec::with_capacity(frames);
        for i in 0..frames {
            let t = i as f32 / sample_rate.max(1) as f32;
            let phase = (freq * t).rem_euclid(1.0);
            let v = match waveform {
                Waveform::Sine => (std::f32::consts::TAU * phase).sin(),
                Waveform::Square => {
                    if phase < 0.5 {
                        1.0
                    } else {
                        -1.0
                    }
                }
                Waveform::Saw => 2.0 * phase - 1.0,
                Waveform::Triangle => {
                    if phase < 0.25 {
                        phase * 4.0
                    } else if phase < 0.75 {
                        2.0 - phase * 4.0
                    } else {
                        phase * 4.0 - 4.0
                    }
                }
            };
            samples.push(v * amp);
        }
        Self {
            name: name.into(),
            sample_rate,
            channels: 1,
            samples,
            channel_mask: 0,
        }
    }

    /// Creates a mono sine-wave clip. Shorthand for [`AudioClip::tone`] with
    /// [`Waveform::Sine`]; a non-positive or non-finite frequency produces silence and
    /// amplitude is clamped to `0..=1`.
    pub fn sine(
        name: impl Into<String>,
        frequency: f32,
        duration: f32,
        sample_rate: u32,
        amplitude: f32,
    ) -> Self {
        Self::tone(
            name,
            frequency,
            duration,
            sample_rate,
            Waveform::Sine,
            amplitude,
        )
    }

    /// Creates a mono square-wave clip. Shorthand for [`AudioClip::tone`] with
    /// [`Waveform::Square`]; a non-positive or non-finite frequency produces silence and
    /// amplitude is clamped to `0..=1`.
    pub fn square(
        name: impl Into<String>,
        frequency: f32,
        duration: f32,
        sample_rate: u32,
        amplitude: f32,
    ) -> Self {
        Self::tone(
            name,
            frequency,
            duration,
            sample_rate,
            Waveform::Square,
            amplitude,
        )
    }

    /// Creates a mono sawtooth clip. Shorthand for [`AudioClip::tone`] with
    /// [`Waveform::Saw`]; a non-positive or non-finite frequency produces silence and
    /// amplitude is clamped to `0..=1`.
    pub fn saw(
        name: impl Into<String>,
        frequency: f32,
        duration: f32,
        sample_rate: u32,
        amplitude: f32,
    ) -> Self {
        Self::tone(
            name,
            frequency,
            duration,
            sample_rate,
            Waveform::Saw,
            amplitude,
        )
    }

    /// Creates a mono triangle-wave clip. Shorthand for [`AudioClip::tone`] with
    /// [`Waveform::Triangle`]; a non-positive or non-finite frequency produces silence and
    /// amplitude is clamped to `0..=1`.
    pub fn triangle(
        name: impl Into<String>,
        frequency: f32,
        duration: f32,
        sample_rate: u32,
        amplitude: f32,
    ) -> Self {
        Self::tone(
            name,
            frequency,
            duration,
            sample_rate,
            Waveform::Triangle,
            amplitude,
        )
    }

    /// Deterministic white noise in `-amplitude..=amplitude`.
    pub fn noise(
        name: impl Into<String>,
        duration: f32,
        sample_rate: u32,
        amplitude: f32,
        seed: u64,
    ) -> Self {
        let frames = duration_frames(duration, sample_rate);
        let amp = if amplitude.is_finite() {
            amplitude.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let mut rng = Rng::new(seed);
        let mut samples = Vec::with_capacity(frames);
        for _ in 0..frames {
            samples.push((rng.next_f32() * 2.0 - 1.0) * amp);
        }
        Self {
            name: name.into(),
            sample_rate,
            channels: 1,
            samples,
            channel_mask: 0,
        }
    }

    /// Applies an ADSR amplitude envelope to the whole clip. Release is measured from the
    /// end of the clip. Invalid values are clamped; times are in seconds.
    pub fn with_adsr(&self, attack: f32, decay: f32, sustain: f32, release: f32) -> Self {
        let frames = self.frames();
        let channels = self.channels.max(1) as usize;
        let sr = self.sample_rate.max(1) as f32;
        let duration = frames as f32 / sr;
        let mut out = self.clone();
        for frame in 0..frames {
            let t = frame as f32 / sr;
            let env = adsr_envelope(t, duration, attack, decay, sustain, release);
            for ch in 0..channels {
                let idx = frame * channels + ch;
                out.samples[idx] = (out.samples[idx] * env).clamp(-1.0, 1.0);
            }
        }
        out
    }

    /// Mixes two clips by summing samples in time with default downmix options. The result uses
    /// the higher sample rate and channel count; each input is resampled with linear
    /// interpolation.
    pub fn mix(&self, other: &AudioClip) -> AudioClip {
        mix_clips(&[self.clone(), other.clone()])
    }

    /// Renders this clip into an explicit target channel layout with default downmix options.
    ///
    /// The clip name is kept. Mono and stereo targets fold through the shared core
    /// `DownmixPlan`; wider targets map speaker bits when both masks are valid or copy channels
    /// by index, as described by `::audio::AudioClip::downmix_to`.
    pub fn downmix_to(&self, channels: u16, channel_mask: u32) -> AudioClip {
        self.downmix_to_with_options(channels, channel_mask, ::audio::DownmixOptions::default())
    }

    /// Renders this clip into an explicit target channel layout with per-speaker gains and
    /// low-frequency mix-in options for masked mono and stereo folds.
    pub fn downmix_to_with_options(
        &self,
        channels: u16,
        channel_mask: u32,
        options: ::audio::DownmixOptions,
    ) -> AudioClip {
        let folded = self
            .to_core()
            .downmix_to_with_options(channels, channel_mask, options);
        Self::from_core(self.name.clone(), &folded)
    }

    /// Renders this clip to mono with the front-center mask (`0x4`) and default downmix
    /// options. Shorthand for `downmix_to(1, 0x4)`.
    pub fn to_mono(&self) -> AudioClip {
        self.downmix_to(1, 0x4)
    }

    /// Renders this clip to mono with the front-center mask (`0x4`) and explicit downmix
    /// options. Shorthand for `downmix_to_with_options(1, 0x4, options)`.
    pub fn to_mono_with_options(&self, options: ::audio::DownmixOptions) -> AudioClip {
        self.downmix_to_with_options(1, 0x4, options)
    }

    /// Renders this clip to stereo with the front-left/front-right mask (`0x3`) and default
    /// downmix options. Shorthand for `downmix_to(2, 0x3)`.
    pub fn to_stereo(&self) -> AudioClip {
        self.downmix_to(2, 0x3)
    }

    /// Renders this clip to stereo with the front-left/front-right mask (`0x3`) and explicit
    /// downmix options. Shorthand for `downmix_to_with_options(2, 0x3, options)`.
    pub fn to_stereo_with_options(&self, options: ::audio::DownmixOptions) -> AudioClip {
        self.downmix_to_with_options(2, 0x3, options)
    }

    /// Encodes the clip as a 16-bit PCM WAV file. Shorthand for
    /// [`AudioClip::to_wav_bytes_with`] with `WavEncoding::Pcm16`.
    pub fn to_wav_bytes(&self) -> Result<Vec<u8>, String> {
        self.to_wav_bytes_with(::audio::WavEncoding::Pcm16)
    }

    /// Encodes the clip with the requested core WAV encoding.
    ///
    /// Supports 8-bit, 16-bit, 24-bit and 32-bit PCM and 32-bit IEEE float, 1 to 32 channels,
    /// and WAVE_FORMAT_EXTENSIBLE output carrying this clip's channel mask for multichannel
    /// clips or clips with a channel mask. Invalid sample rates, channel counts or masks
    /// return an error.
    pub fn to_wav_bytes_with(&self, encoding: ::audio::WavEncoding) -> Result<Vec<u8>, String> {
        if self.channels == 0 {
            return Err("unsupported WAV channel count: 0".to_string());
        }
        self.to_core()
            .to_wav_bytes_with(encoding)
            .map_err(|error| error.to_string())
    }

    /// Writes the clip to `path` as a 16-bit PCM WAV file. Shorthand for
    /// [`AudioClip::save_wav_with`] with `WavEncoding::Pcm16`.
    pub fn save_wav(&self, path: impl AsRef<Path>) -> Result<(), String> {
        self.save_wav_with(::audio::WavEncoding::Pcm16, path)
    }

    /// Encodes the clip with the requested core WAV encoding and writes it to `path`.
    pub fn save_wav_with(
        &self,
        encoding: ::audio::WavEncoding,
        path: impl AsRef<Path>,
    ) -> Result<(), String> {
        let bytes = self.to_wav_bytes_with(encoding)?;
        fs::write(path.as_ref(), bytes).map_err(|e| format!("failed to write WAV: {e}"))
    }

    /// Decodes a WAV file from bytes. Supports uncompressed PCM (8/16/24/32-bit) and 32-bit
    /// or 64-bit IEEE float, mono or multi-channel, including WAVE_FORMAT_EXTENSIBLE headers
    /// with speaker masks. Malformed or truncated files return errors.
    pub fn from_wav_bytes(bytes: &[u8]) -> Result<AudioClip, String> {
        if bytes.len() < 12 {
            return Err("WAV data is too short".to_string());
        }
        if &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
            return Err("not a RIFF/WAVE file".to_string());
        }
        let riff_size = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
        if riff_size < 4 {
            return Err("invalid RIFF chunk size".to_string());
        }
        if riff_size.saturating_add(8) > bytes.len() {
            return Err("truncated RIFF chunk".to_string());
        }
        let limit = riff_size + 8;
        let mut pos = 12usize;
        let mut fmt: Option<(u16, u16, u32, u16, u16, u32)> = None;
        let mut data: Option<&[u8]> = None;
        while pos + 8 <= limit {
            let id = &bytes[pos..pos + 4];
            let size = u32::from_le_bytes([
                bytes[pos + 4],
                bytes[pos + 5],
                bytes[pos + 6],
                bytes[pos + 7],
            ]) as usize;
            pos += 8;
            let end = pos
                .checked_add(size)
                .ok_or_else(|| "WAV chunk size overflow".to_string())?;
            if end > limit {
                return Err(format!(
                    "truncated WAV chunk '{}'",
                    String::from_utf8_lossy(id)
                ));
            }
            let chunk = &bytes[pos..end];
            if id == b"fmt " {
                if chunk.len() < 16 {
                    return Err("fmt chunk is too short".to_string());
                }
                let mut format = u16::from_le_bytes([chunk[0], chunk[1]]);
                let channels = u16::from_le_bytes([chunk[2], chunk[3]]);
                let sample_rate = u32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
                let block_align = u16::from_le_bytes([chunk[12], chunk[13]]);
                let bits = u16::from_le_bytes([chunk[14], chunk[15]]);
                let mut channel_mask = 0u32;
                if format == 0xFFFE && chunk.len() >= 26 {
                    // WAVE_FORMAT_EXTENSIBLE: the real format tag is the first two bytes of the subformat GUID.
                    format = u16::from_le_bytes([chunk[24], chunk[25]]);
                    let mask = u32::from_le_bytes([chunk[20], chunk[21], chunk[22], chunk[23]]);
                    if ::audio::is_valid_channel_mask(mask, channels) {
                        channel_mask = mask;
                    }
                }
                fmt = Some((
                    format,
                    channels,
                    sample_rate,
                    bits,
                    block_align,
                    channel_mask,
                ));
            } else if id == b"data" {
                data = Some(chunk);
            }
            pos = end + (size & 1);
            if pos > limit && pos == limit + 1 {
                pos = limit; // odd final chunk without a pad byte
            }
        }
        let (format, channels, sample_rate, bits, block_align, channel_mask) =
            fmt.ok_or_else(|| "WAV file has no fmt chunk".to_string())?;
        let data = data.ok_or_else(|| "WAV file has no data chunk".to_string())?;
        if channels == 0 || channels > 32 {
            return Err(format!("unsupported WAV channel count: {channels}"));
        }
        if sample_rate == 0 || sample_rate > 1_536_000 {
            return Err(format!("invalid WAV sample rate: {sample_rate}"));
        }
        let bytes_per_sample = match (format, bits) {
            (1, 8) => 1usize,
            (1, 16) => 2,
            (1, 24) => 3,
            (1, 32) => 4,
            (3, 32) => 4,
            (3, 64) => 8,
            _ => {
                return Err(format!(
                    "unsupported WAV encoding (format {format}, {bits}-bit)"
                ))
            }
        };
        let expected_align = channels as usize * bytes_per_sample;
        if block_align as usize != expected_align {
            return Err(format!(
                "invalid WAV block alignment: {block_align} (expected {expected_align})"
            ));
        }
        if data.len() % expected_align != 0 {
            return Err("WAV data chunk is not a whole number of frames".to_string());
        }
        let frames = data.len() / expected_align;
        let mut samples = Vec::with_capacity(frames * channels as usize);
        for frame in data.chunks_exact(expected_align) {
            for ch in 0..channels as usize {
                let b = &frame[ch * bytes_per_sample..(ch + 1) * bytes_per_sample];
                let s = match (format, bits) {
                    (1, 8) => (b[0] as f32 - 128.0) / 128.0,
                    (1, 16) => i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0,
                    (1, 24) => {
                        let v = (b[0] as i32) | ((b[1] as i32) << 8) | ((b[2] as i32) << 16);
                        let v = if v & 0x80_0000 != 0 {
                            v - 0x100_0000
                        } else {
                            v
                        };
                        v as f32 / 8_388_608.0
                    }
                    (1, 32) => {
                        i32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f32 / 2_147_483_648.0
                    }
                    (3, 32) => {
                        let v = f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
                        if v.is_finite() {
                            v.clamp(-1.0, 1.0)
                        } else {
                            0.0
                        }
                    }
                    (3, 64) => {
                        let v =
                            f64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]);
                        if v.is_finite() {
                            v.clamp(-1.0, 1.0) as f32
                        } else {
                            0.0
                        }
                    }
                    _ => 0.0,
                };
                samples.push(s.clamp(-1.0, 1.0));
            }
        }
        Ok(AudioClip {
            name: "WavClip".to_string(),
            sample_rate,
            channels,
            samples,
            channel_mask,
        })
    }

    /// Loads a WAV file from disk.
    pub fn load_wav(path: impl AsRef<Path>) -> Result<AudioClip, String> {
        let bytes = fs::read(path.as_ref()).map_err(|e| format!("failed to read WAV: {e}"))?;
        let mut clip = AudioClip::from_wav_bytes(&bytes)?;
        if let Some(stem) = path.as_ref().file_stem().and_then(|s| s.to_str()) {
            clip.name = stem.to_string();
        }
        Ok(clip)
    }

    /// Converts this clip into a clip of the standalone `audio` core crate.
    ///
    /// Samples are copied and sanitized as in [`AudioClip::new`]. The core clip has no display
    /// name.
    pub fn to_core(&self) -> ::audio::AudioClip {
        ::audio::AudioClip::new(self.samples.clone(), self.sample_rate, self.channels)
            .with_channel_mask(self.channel_mask)
    }

    /// Creates a Runity clip from a clip of the standalone `audio` core crate.
    ///
    /// Samples are copied and sanitized as in [`AudioClip::new`].
    pub fn from_core(name: impl Into<String>, clip: &::audio::AudioClip) -> Self {
        Self::new(name, clip.sample_rate, clip.channels, clip.samples.clone())
            .with_channel_mask(clip.channel_mask)
    }
}

fn duration_frames(duration: f32, sample_rate: u32) -> usize {
    if !duration.is_finite() || duration <= 0.0 || sample_rate == 0 {
        return 0;
    }
    ((duration as f64 * sample_rate as f64).round() as usize).min(10_000_000)
}

/// Evaluates an ADSR envelope at time `t` within a clip of `duration` seconds.
/// Release starts at `duration - release`.
pub fn adsr_envelope(
    t: f32,
    duration: f32,
    attack: f32,
    decay: f32,
    sustain: f32,
    release: f32,
) -> f32 {
    if !t.is_finite() || !duration.is_finite() || t < 0.0 || duration <= 0.0 {
        return 0.0;
    }
    let attack = if attack.is_finite() {
        attack.max(0.0)
    } else {
        0.0
    };
    let decay = if decay.is_finite() {
        decay.max(0.0)
    } else {
        0.0
    };
    let release = if release.is_finite() {
        release.max(0.0)
    } else {
        0.0
    };
    let sustain = if sustain.is_finite() {
        sustain.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let release_start = (duration - release).max(0.0);
    if t > duration {
        return 0.0;
    }
    if attack > 0.0 && t < attack {
        return (t / attack).clamp(0.0, 1.0);
    }
    if t >= release_start && release > 0.0 {
        let rel = (1.0 - (t - release_start) / release).clamp(0.0, 1.0);
        // Level at release start (decay may still be in progress on very short clips).
        let base = if decay > 0.0 && t < attack + decay && attack + decay > 0.0 {
            let level = 1.0 - (1.0 - sustain) * ((release_start - attack) / decay).clamp(0.0, 1.0);
            sustain.max(level.min(1.0)).min(1.0)
        } else {
            sustain
        };
        return base * rel;
    }
    if decay > 0.0 && t < attack + decay {
        let k = ((t - attack) / decay).clamp(0.0, 1.0);
        return 1.0 - (1.0 - sustain) * k;
    }
    sustain
}

/// Route for one source clip inside [`mix_clips`], [`mix_clips_to`] and their options
/// variants.
#[derive(Clone, Debug)]
enum ClipRoute {
    /// Fold interpolated frames through the shared speaker-mask plan.
    Fold(::audio::DownmixPlan),
    /// Copy the mono frame to every output channel.
    Mono,
    /// Place each source channel into the output lane with the same speaker bit.
    Lanes(Vec<Option<usize>>),
    /// Copy by channel index: duplicate the last channel into extra outputs, or drop extra
    /// source channels.
    Positional,
}

impl ClipRoute {
    fn new(
        clip: &AudioClip,
        src_ch: usize,
        dst_ch: usize,
        dst_mask: u32,
        options: ::audio::DownmixOptions,
    ) -> Self {
        let src_mask = if ::audio::is_valid_channel_mask(clip.channel_mask, clip.channels) {
            clip.channel_mask
        } else {
            0
        };
        if dst_ch <= 2 {
            ClipRoute::Fold(::audio::DownmixPlan::with_options(
                src_mask, src_ch, options,
            ))
        } else if src_mask != 0 && dst_mask != 0 {
            match ::audio::speaker_lane_map(src_mask, dst_mask, clip.channels) {
                Some(lanes) => ClipRoute::Lanes(lanes),
                None => ClipRoute::Positional,
            }
        } else if src_ch == 1 {
            ClipRoute::Mono
        } else {
            ClipRoute::Positional
        }
    }

    fn add_frame(&self, frame: &[f32], dst: &mut [f32]) {
        let dst_ch = dst.len();
        match self {
            ClipRoute::Fold(plan) => {
                for (channel, slot) in dst.iter_mut().enumerate() {
                    *slot += plan.sample(frame, channel, dst_ch);
                }
            }
            ClipRoute::Mono => {
                for slot in dst {
                    *slot += frame[0];
                }
            }
            ClipRoute::Lanes(lanes) => {
                for (source, dest) in lanes.iter().enumerate() {
                    if let Some(dest) = *dest {
                        dst[dest] += frame[source];
                    }
                }
            }
            ClipRoute::Positional => {
                let last = frame.len().saturating_sub(1);
                for (channel, slot) in dst.iter_mut().enumerate() {
                    *slot += frame[channel.min(last)];
                }
            }
        }
    }
}

/// Mixes any number of clips by summing them in time with default downmix options. Output
/// format is the maximum sample rate and channel count among the inputs. Returns an empty
/// clip for an empty list.
///
/// Mono and stereo results fold each clip through the shared
/// [`DownmixPlan`](::audio::DownmixPlan) built from its channel mask, so masked layouts fold
/// like the core mixer and the built-in engine. The result keeps the widest input channel
/// count, so a wider clip is not downmixed to stereo here; use [`mix_clips_to`] or
/// [`AudioClip::to_stereo`] for an explicit target format.
///
/// Wider results map clips into the widest layout: when both the clip and the result carry
/// valid WAVE speaker masks each source speaker lands on the output channel with the same
/// speaker bit and source speakers missing from the result layout are dropped (clips with no
/// shared speakers contribute silence); a mono clip without a matched mask copies to every
/// output channel. Without matching masks, narrower stereo clips clamp extra output channels
/// to the last source channel. Source positions interpolate between neighboring frames and
/// clamp to the last frame at the clip end. The result keeps a channel mask only when every
/// clip with the widest channel count carries the same valid non-zero mask and the layout is
/// unambiguous: stereo keeps only the front-left/front-right mask (`0x3`), and other folded
/// stereo layouts clear the mask to `0`.
pub fn mix_clips(clips: &[AudioClip]) -> AudioClip {
    mix_clips_with_options(clips, ::audio::DownmixOptions::default())
}

/// Mixes clips like [`mix_clips`] with explicit per-speaker gains and low-frequency mix-in
/// level for masked mono and stereo folds.
pub fn mix_clips_with_options(clips: &[AudioClip], options: ::audio::DownmixOptions) -> AudioClip {
    mix_clips_internal(clips, None, options)
}

/// Mixes any number of clips into an explicit target channel layout with default downmix
/// options.
///
/// The result uses the maximum input sample rate and `channels` clamped to `1..=32`.
/// `channel_mask` is kept when [`is_valid_channel_mask`](::audio::is_valid_channel_mask)
/// accepts it for `channels`; an invalid mask becomes `0`. Mono and stereo targets fold every
/// clip through the shared [`DownmixPlan`](::audio::DownmixPlan). Wider targets map speakers
/// between layouts by matching speaker bits when both masks are valid, dropping source
/// speakers the target lacks; otherwise channels copy by index, mono copies to every channel,
/// extra output channels duplicate the last source channel, and extra source channels are
/// dropped. Frames interpolate between neighboring source frames and clamp to the last frame
/// at the clip end. Returns an empty clip in the target format for an empty list.
pub fn mix_clips_to(clips: &[AudioClip], channels: u16, channel_mask: u32) -> AudioClip {
    mix_clips_to_with_options(
        clips,
        channels,
        channel_mask,
        ::audio::DownmixOptions::default(),
    )
}

/// Mixes clips into an explicit target channel layout like [`mix_clips_to`] with explicit
/// per-speaker gains and low-frequency mix-in level for masked mono and stereo folds.
pub fn mix_clips_to_with_options(
    clips: &[AudioClip],
    channels: u16,
    channel_mask: u32,
    options: ::audio::DownmixOptions,
) -> AudioClip {
    let channels = channels.clamp(1, 32);
    let channel_mask = if ::audio::is_valid_channel_mask(channel_mask, channels) {
        channel_mask
    } else {
        0
    };
    mix_clips_internal(clips, Some((channels, channel_mask)), options)
}

fn mix_clips_internal(
    clips: &[AudioClip],
    target: Option<(u16, u32)>,
    options: ::audio::DownmixOptions,
) -> AudioClip {
    let valid: Vec<&AudioClip> = clips.iter().collect();
    let Some(first) = valid.first() else {
        let (channels, channel_mask) = target.unwrap_or((1, 0));
        return AudioClip {
            name: "Mix".to_string(),
            sample_rate: 44_100,
            channels,
            samples: Vec::new(),
            channel_mask,
        };
    };
    let sample_rate = valid
        .iter()
        .map(|c| c.sample_rate)
        .max()
        .unwrap_or(first.sample_rate)
        .max(1);
    let (channels, channel_mask) = match target {
        Some(target) => target,
        None => {
            let widest = valid.iter().map(|c| c.channels.max(1)).max().unwrap_or(1);
            (widest, shared_channel_mask(&valid, widest))
        }
    };
    let duration = valid.iter().map(|c| c.duration()).fold(0.0_f32, f32::max);
    let frames = duration_frames(duration, sample_rate);
    let mut samples = vec![0.0_f32; frames * channels as usize];
    for clip in valid {
        if clip.is_empty() {
            continue;
        }
        let src_frames = clip.frames();
        let src_ch = clip.channels.max(1) as usize;
        let route = ClipRoute::new(clip, src_ch, channels as usize, channel_mask, options);
        let mut frame = Vec::with_capacity(src_ch);
        for frame_index in 0..frames {
            let t = frame_index as f32 / sample_rate as f32;
            let src_pos = t * clip.sample_rate as f32;
            if src_pos >= src_frames as f32 {
                continue;
            }
            let i0 = src_pos.floor() as usize;
            let i1 = (i0 + 1).min(src_frames - 1);
            let frac = src_pos - i0 as f32;
            frame.clear();
            for sc in 0..src_ch {
                let a = clip.samples[i0 * src_ch + sc];
                let b = clip.samples[i1 * src_ch + sc];
                frame.push(a + (b - a) * frac);
            }
            let dst_base = frame_index * channels as usize;
            route.add_frame(&frame, &mut samples[dst_base..dst_base + channels as usize]);
        }
    }
    for s in &mut samples {
        *s = if s.is_finite() {
            s.clamp(-1.0, 1.0)
        } else {
            0.0
        };
    }
    AudioClip {
        name: "Mix".to_string(),
        sample_rate,
        channels,
        samples,
        channel_mask,
    }
}

fn shared_channel_mask(clips: &[&AudioClip], channels: u16) -> u32 {
    let mut mask = 0u32;
    let mut consistent = true;
    for clip in clips.iter().filter(|clip| clip.channels.max(1) == channels) {
        let valid = if ::audio::is_valid_channel_mask(clip.channel_mask, clip.channels) {
            clip.channel_mask
        } else {
            0
        };
        if valid == 0 {
            consistent = false;
        } else if mask == 0 {
            mask = valid;
        } else if mask != valid {
            consistent = false;
        }
    }
    if consistent && !(channels == 2 && mask != 0 && mask != 0x3) {
        mask
    } else {
        0
    }
}

#[allow(dead_code)]
fn sample_at_time_linear(clip: &AudioClip, time: f32, channel: usize) -> f32 {
    let pos = time * clip.sample_rate as f32;
    clip.sample_linear_at_frame(pos, channel)
}
