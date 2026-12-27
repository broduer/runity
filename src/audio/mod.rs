//! Audio: clips and synthesis, WAV I/O, mixer buses/effects, the offline/streaming audio engine,
//! and scene playback backed by the standalone `audio` core crate.
//!
//! Runtime playback is an offline mixer: the host calls [`AudioEngine::mix`] each frame and
//! drains interleaved samples with [`AudioEngine::take_buffer`], or bounces deterministically
//! to WAV with [`AudioEngine::render_to_wav`]. No audio device is required. [`SceneAudioEngine`]
//! offers a scene-driven playback path through the `audio` crate's [`CoreAudioSource`],
//! [`CoreAudioEngine`] trait and [`CoreAudioMixer`], including spatial attenuation and
//! lane-aware panning on mono, stereo and wide masked output up to 32 channels (5.1 and 7.1
//! defaults) from the active [`AudioListener`] and scene spatial fields. [`CoreWavStream`]
//! re-exports the core progressive WAV stream handle for direct on-demand playback; scene
//! [`AudioSource`] components with a stream play on demand through [`SceneAudioEngine`].
//! ECS systems control
//! linked scene [`AudioSource`] components through [`AudioCommands`], which
//! [`Engine::update`](crate::engine::Engine::update) routes through the active
//! [`SceneAudioBackend`] after each ECS stage.

mod clip;
pub mod commands;
mod mixer;
mod runtime;
mod scene;

pub use ::audio::{
    effective_channel_mask, spatial_lane_gains, AudioClip as CoreAudioClip,
    AudioEngine as CoreAudioEngine, AudioMixer as CoreAudioMixer, AudioSource as CoreAudioSource,
    ChannelMatrix, ClipHandle, CrossoverFilter, DownmixOptions, DownmixPlan, DownmixPreset,
    DownmixPresetLibrary, DownmixProcessor, NullAudioEngine, PlayState, SpatialListener,
    WavEncoding, WavStream as CoreWavStream, WideDownmixProcessor, CHANNEL_MATRIX_SIZE,
    DOWNMIX_PRESET_VERSION,
};
pub use clip::{
    adsr_envelope, mix_clips, mix_clips_to, mix_clips_to_with_options, mix_clips_with_options,
    AudioClip, Waveform,
};
pub use commands::AudioCommands;
pub use mixer::{
    db_to_linear, linear_to_db, process_bus, AudioMixer, BusEffect, BusState, MixerBus,
    MixerRuntime,
};
pub use runtime::{AudioEngine, AudioListener, AudioSource, OneShot};
pub use scene::{SceneAudioBackend, SceneAudioEngine};
