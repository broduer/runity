//! Audio: clips and synthesis, WAV I/O, mixer buses/effects, and the offline/streaming audio engine.
//!
//! Runtime playback is an offline mixer: the host calls [`AudioEngine::mix`] each frame and
//! drains interleaved samples with [`AudioEngine::take_buffer`], or bounces deterministically
//! to WAV with [`AudioEngine::render_to_wav`]. No audio device is required.

mod clip;
mod mixer;
mod runtime;

pub use clip::{adsr_envelope, mix_clips, AudioClip, Waveform};
pub use mixer::{
    db_to_linear, linear_to_db, process_bus, AudioMixer, BusEffect, BusState, MixerBus,
    MixerRuntime,
};
pub use runtime::{AudioEngine, AudioListener, AudioSource, OneShot};
