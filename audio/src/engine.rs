//! Audio engine abstraction and a device-free null implementation.

use crate::source::AudioSource;

/// An engine backend that controls playback state and settings on [`AudioSource`] components.
///
/// Implementations may send commands to an audio device or keep everything in memory. The
/// methods update the supplied source so callers can inspect the resulting state in headless
/// tests.
pub trait AudioEngine {
    /// Starts or resumes `source`.
    fn play(&mut self, source: &mut AudioSource);

    /// Pauses `source`, keeping its playback cursor.
    fn pause(&mut self, source: &mut AudioSource);

    /// Stops `source` and resets its playback cursor.
    fn stop(&mut self, source: &mut AudioSource);

    /// Sets the linear volume of `source`.
    fn set_volume(&mut self, source: &mut AudioSource, volume: f32);

    /// Sets the pitch multiplier of `source`.
    fn set_pitch(&mut self, source: &mut AudioSource, pitch: f32);

    /// Advances the engine clock by `dt` seconds. Non-positive or non-finite values are treated
    /// as zero.
    fn update(&mut self, dt: f32);
}

/// An [`AudioEngine`] that tracks state in memory with no audio device.
///
/// It applies play, pause, stop, volume, and pitch changes directly to each [`AudioSource`] and
/// records elapsed time and update calls. [`AudioEngine::update`] advances the engine clock
/// only; [`AudioMixer`](crate::AudioMixer) advances playing source cursors and renders output
/// when the host requests samples. It is deterministic and safe for headless tests and CI.
#[derive(Clone, Debug, Default)]
pub struct NullAudioEngine {
    elapsed: f64,
    last_delta: f32,
    updates: u64,
    play_calls: u64,
    pause_calls: u64,
    stop_calls: u64,
}

impl NullAudioEngine {
    /// Creates a null engine at time zero.
    pub fn new() -> Self {
        Self::default()
    }

    /// Total elapsed time in seconds, from all [`AudioEngine::update`] calls.
    pub fn elapsed(&self) -> f64 {
        self.elapsed
    }

    /// The last sanitized delta passed to [`AudioEngine::update`].
    pub fn last_delta(&self) -> f32 {
        self.last_delta
    }

    /// Number of [`AudioEngine::update`] calls processed.
    pub fn updates(&self) -> u64 {
        self.updates
    }

    /// Number of [`AudioEngine::play`] calls processed.
    pub fn play_calls(&self) -> u64 {
        self.play_calls
    }

    /// Number of [`AudioEngine::pause`] calls processed.
    pub fn pause_calls(&self) -> u64 {
        self.pause_calls
    }

    /// Number of [`AudioEngine::stop`] calls processed.
    pub fn stop_calls(&self) -> u64 {
        self.stop_calls
    }

    /// Clears the clock and command counters without touching any source.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

impl AudioEngine for NullAudioEngine {
    fn play(&mut self, source: &mut AudioSource) {
        self.play_calls += 1;
        source.play();
    }

    fn pause(&mut self, source: &mut AudioSource) {
        self.pause_calls += 1;
        source.pause();
    }

    fn stop(&mut self, source: &mut AudioSource) {
        self.stop_calls += 1;
        source.stop();
    }

    fn set_volume(&mut self, source: &mut AudioSource, volume: f32) {
        source.set_volume(volume);
    }

    fn set_pitch(&mut self, source: &mut AudioSource, pitch: f32) {
        source.set_pitch(pitch);
    }

    fn update(&mut self, dt: f32) {
        let dt = if dt.is_finite() && dt > 0.0 { dt } else { 0.0 };
        self.elapsed += dt as f64;
        self.last_delta = dt;
        self.updates += 1;
    }
}
