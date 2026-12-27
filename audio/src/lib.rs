//! Deterministic, headless audio core for Runity.
//!
//! The crate provides an in-memory PCM clip buffer with WAV loading and optional WAVE
//! speaker-mask metadata, a progressive [`WavStream`] WAV handle that decodes frames on
//! demand, an [`AudioSource`] component, an
//! [`AudioEngine`] trait with a device-free [`NullAudioEngine`], and an offline [`AudioMixer`]
//! that sums playing sources into one clipped output buffer for mono, stereo and wide masked
//! output up to 32 channels (5.1 and 7.1 defaults), including spatial attenuation and
//! lane-aware panning against an optional
//! [`SpatialListener`].
//!
//! ```
//! use audio::{AudioClip, AudioEngine, AudioMixer, AudioSource, NullAudioEngine};
//!
//! let clip = AudioClip::mono(vec![0.0, 0.25, 0.5, 0.25], 8_000);
//! let mut source = AudioSource::new(clip).with_looping(true);
//! let mut engine = NullAudioEngine::new();
//! engine.play(&mut source);
//!
//! let mut mixer = AudioMixer::new(8_000, 1);
//! let output = mixer.mix(std::slice::from_mut(&mut source), 6);
//! assert_eq!(output, vec![0.0, 0.25, 0.5, 0.25, 0.0, 0.25]);
//! ```

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod clip;
mod engine;
mod mask;
mod mixer;
mod preset;
mod source;
mod spatial;
mod stream;
mod wav;

pub use clip::{AudioClip, ClipHandle};
pub use engine::{AudioEngine, NullAudioEngine};
pub use mask::{
    effective_channel_mask, is_valid_channel_mask, speaker_lane_map, ChannelMatrix,
    CrossoverFilter, DownmixOptions, DownmixPlan, DownmixProcessor, WideDownmixProcessor,
    CHANNEL_MATRIX_SIZE,
};
pub use mixer::{mix_sources, AudioMixer};
pub use preset::{DownmixPreset, DownmixPresetLibrary, DOWNMIX_PRESET_VERSION};
pub use source::{AudioSource, PlayState};
pub use spatial::{spatial_gains, spatial_lane_gains, SpatialListener};
pub use stream::WavStream;
pub use wav::{
    decode_wav, encode_wav, encode_wav_with, load_wav, write_wav, write_wav_with, WavEncoding,
    WavError,
};
