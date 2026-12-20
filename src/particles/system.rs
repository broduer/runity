//! Particle data, the [`ParticleSystem`] component and playback control.

use serde::{Deserialize, Serialize};

use crate::core::Entity;
use crate::math::{Color, Rng, Vec3};

use super::config::{
    ColorGradient, ParticleBurst, ParticleShape, ParticleSimulationSpace, SizeCurve,
};

/// One live particle.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Particle {
    /// Position in world space or emitter local space, depending on simulation space.
    pub position: Vec3,
    /// Velocity in units per second, in world space or emitter local space.
    pub velocity: Vec3,
    /// Seconds elapsed since the particle spawned.
    pub age: f32,
    /// Total lifetime in seconds; the particle dies once `age >= lifetime`.
    pub lifetime: f32,
    /// Billboard size at spawn, in world units, before the size curve is applied.
    pub start_size: f32,
    /// Current billboard size in world units after the size curve is applied.
    pub size: f32,
    /// Color at spawn, before the color gradient is applied.
    pub start_color: Color,
    /// Current color: `start_color` multiplied by the color gradient value.
    pub color: Color,
    /// Visual rotation in degrees.
    pub rotation: f32,
    /// Degrees per second.
    pub angular_velocity: f32,
}

/// A camera-facing particle billboard in world space, ready for the renderer.
#[derive(Clone, Debug, PartialEq)]
pub struct ParticleBillboard {
    /// World-space center of the billboard.
    pub position: Vec3,
    /// Full width/height of the billboard in world units.
    pub size: f32,
    /// Billboard color with channels clamped to `0..=1`; alpha controls visibility.
    pub color: Color,
}

/// Events reported by [`crate::particles::step_particles`].
#[derive(Clone, Debug, PartialEq)]
pub enum ParticleEvent {
    /// Continuous emission produced particles.
    Emitted {
        /// Entity that owns the particle system.
        entity: Entity,
        /// Number of particles emitted in this step.
        count: usize,
    },
    /// A burst produced particles.
    Burst {
        /// Entity that owns the particle system.
        entity: Entity,
        /// Number of particles emitted by the burst in this step.
        count: usize,
    },
    /// Particles reached the end of their lifetime and were removed.
    ParticleDied {
        /// Entity that owns the particle system.
        entity: Entity,
        /// Number of particles removed in this step.
        count: usize,
    },
    /// A looping system wrapped and began a new cycle.
    LoopRestart {
        /// Entity that owns the particle system.
        entity: Entity,
    },
    /// A non-looping system reached the end of its duration.
    Finished {
        /// Entity that owns the particle system.
        entity: Entity,
    },
}

/// Particle emitter and simulator component.
///
/// Steps are deterministic: for the same seed, starting state and `dt` sequence, particles are
/// identical. Runtime state (`particles`, `elapsed`, RNG state, ...) is skipped by serde and
/// recreated safely after loading; a loaded system starts its playback cycle at time zero on
/// the first step when `play_on_awake` is set.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ParticleSystem {
    /// Maximum number of live particles; emission stops when this count is reached.
    pub max_particles: usize,
    /// Whether playback wraps to time zero after `duration` instead of finishing.
    pub looping: bool,
    /// Playback cycle length in seconds.
    pub duration: f32,
    /// Whether the first simulation step resets the playback clock, burst flags and RNG.
    pub play_on_awake: bool,
    /// Continuous emission in particles per second.
    pub emission_rate: f32,
    /// One-shot bursts triggered when the playback clock reaches each burst `time`.
    pub bursts: Vec<ParticleBurst>,
    /// Initial lifetime per particle in seconds; non-finite values use `1.0` and values
    /// `<= 0` use `1e-4`.
    pub start_lifetime: f32,
    /// Initial speed along the shape's emission direction in units per second; negative or
    /// non-finite values are treated as zero.
    pub start_speed: f32,
    /// Initial billboard size in world units; negative or non-finite values are treated as zero.
    pub start_size: f32,
    /// Initial particle color; channels are clamped to `0..=1` at spawn.
    pub start_color: Color,
    /// Multiplier on world gravity (0 = no gravity, 1 = full gravity).
    pub gravity_modifier: f32,
    /// Shape used to sample spawn positions and emission directions.
    pub shape: ParticleShape,
    /// Color gradient multiplied with `start_color` over each particle's normalized lifetime.
    pub color_over_lifetime: ColorGradient,
    /// Size multiplier curve applied to `start_size` over normalized lifetime; results are
    /// clamped to zero or greater.
    pub size_over_lifetime: SizeCurve,
    /// Whether particles simulate in world space or in the emitter's local space.
    pub simulation_space: ParticleSimulationSpace,
    /// Whether the system is currently emitting (and advancing through its cycle).
    pub playing: bool,
    /// Seed for the deterministic particle RNG.
    pub seed: u64,
    /// Live particles. Runtime-only; empty after deserialization.
    #[serde(skip)]
    pub particles: Vec<Particle>,
    /// Current time within the playback cycle in seconds.
    #[serde(skip)]
    pub elapsed: f32,
    #[serde(skip)]
    pub(super) emission_accumulator: f32,
    #[serde(skip)]
    pub(super) burst_flags: Vec<bool>,
    #[serde(skip)]
    pub(super) started: bool,
    #[serde(skip)]
    pub(super) paused: bool,
    #[serde(skip)]
    pub(super) rng: Rng,
    #[serde(skip)]
    pub(super) rng_ready: bool,
}

impl Default for ParticleSystem {
    fn default() -> Self {
        Self {
            max_particles: 1000,
            looping: true,
            duration: 5.0,
            play_on_awake: true,
            emission_rate: 10.0,
            bursts: Vec::new(),
            start_lifetime: 2.0,
            start_speed: 1.0,
            start_size: 0.25,
            start_color: Color::WHITE,
            gravity_modifier: 0.0,
            shape: ParticleShape::default(),
            color_over_lifetime: ColorGradient::default(),
            size_over_lifetime: SizeCurve::default(),
            simulation_space: ParticleSimulationSpace::World,
            playing: true,
            seed: 0x9E37_79B9_7F4A_7C15,
            particles: Vec::new(),
            elapsed: 0.0,
            emission_accumulator: 0.0,
            burst_flags: Vec::new(),
            started: false,
            paused: false,
            rng: Rng::default(),
            rng_ready: false,
        }
    }
}

crate::impl_component!(ParticleSystem, "ParticleSystem");

impl ParticleSystem {
    /// Creates a system with default settings: looping, 5-second cycles, 10 particles per
    /// second and at most 1000 live particles.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the spawn shape and returns the updated system.
    pub fn with_shape(mut self, shape: ParticleShape) -> Self {
        self.shape = shape;
        self
    }

    /// Sets continuous emission in particles per second and returns the updated system.
    pub fn with_emission_rate(mut self, rate: f32) -> Self {
        self.emission_rate = rate;
        self
    }

    /// Sets the configured bursts and clears their trigger flags, returning the updated system.
    pub fn with_bursts(mut self, bursts: Vec<ParticleBurst>) -> Self {
        self.bursts = bursts;
        self.burst_flags = vec![false; self.bursts.len()];
        self
    }

    /// Sets the playback cycle length in seconds and returns the updated system.
    pub fn with_duration(mut self, duration: f32) -> Self {
        self.duration = duration;
        self
    }

    /// Sets whether playback loops after `duration` and returns the updated system.
    pub fn with_looping(mut self, looping: bool) -> Self {
        self.looping = looping;
        self
    }

    /// Sets the maximum number of live particles and returns the updated system.
    pub fn with_max_particles(mut self, max_particles: usize) -> Self {
        self.max_particles = max_particles;
        self
    }

    /// Sets the deterministic RNG seed, resets the system RNG immediately and returns the
    /// updated system.
    pub fn with_seed(mut self, seed: u64) -> Self {
        self.seed = seed;
        self.rng = Rng::new(seed);
        self.rng_ready = true;
        self
    }

    /// Sets whether particles simulate in world or emitter-local space and returns the updated
    /// system.
    pub fn with_simulation_space(mut self, space: ParticleSimulationSpace) -> Self {
        self.simulation_space = space;
        self
    }

    /// Sets the gravity multiplier (`0.0` disables gravity, `1.0` applies world gravity) and
    /// returns the updated system.
    pub fn with_gravity_modifier(mut self, gravity_modifier: f32) -> Self {
        self.gravity_modifier = gravity_modifier;
        self
    }

    /// Sets the color gradient over lifetime and returns the updated system.
    pub fn with_color_over_lifetime(mut self, gradient: ColorGradient) -> Self {
        self.color_over_lifetime = gradient;
        self
    }

    /// Sets the size multiplier curve over lifetime and returns the updated system.
    pub fn with_size_over_lifetime(mut self, curve: SizeCurve) -> Self {
        self.size_over_lifetime = curve;
        self
    }

    /// Starts (or restarts) emission from time zero. Existing particles remain until they die;
    /// call [`ParticleSystem::clear`] or [`ParticleSystem::restart`] to remove them.
    pub fn play(&mut self) {
        self.started = true;
        self.playing = true;
        self.paused = false;
        self.reset_play_state();
    }

    /// Clears all particles and starts emission from time zero.
    pub fn restart(&mut self) {
        self.clear();
        self.play();
    }

    /// Stops emitting. Existing particles keep simulating until they expire.
    pub fn stop(&mut self) {
        self.playing = false;
        self.paused = false;
    }

    /// Freezes emission and particle simulation until [`ParticleSystem::resume`] is called.
    pub fn pause(&mut self) {
        self.paused = true;
    }

    /// Resumes emission and simulation after [`ParticleSystem::pause`].
    pub fn resume(&mut self) {
        self.paused = false;
    }

    /// Removes all live particles without changing playback time or emission state.
    pub fn clear(&mut self) {
        self.particles.clear();
    }

    /// Returns `true` when the system is emitting and not paused.
    pub fn is_playing(&self) -> bool {
        self.playing && !self.paused
    }

    /// Returns `true` when simulation is paused.
    pub fn is_paused(&self) -> bool {
        self.paused
    }

    /// Returns the number of live particles.
    pub fn particle_count(&self) -> usize {
        self.particles.len()
    }
}

impl ParticleSystem {
    pub(super) fn reset_play_state(&mut self) {
        self.elapsed = 0.0;
        self.emission_accumulator = 0.0;
        self.burst_flags = vec![false; self.bursts.len()];
        self.rng = Rng::new(self.seed);
        self.rng_ready = true;
    }

    pub(super) fn ensure_rng(&mut self) {
        if !self.rng_ready {
            self.rng = Rng::new(self.seed);
            self.rng_ready = true;
        }
    }

    pub(super) fn ensure_runtime(&mut self) {
        if self.burst_flags.len() < self.bursts.len() {
            self.burst_flags.resize(self.bursts.len(), false);
        } else {
            self.burst_flags.truncate(self.bursts.len());
        }
        self.ensure_rng();
        if !self.elapsed.is_finite() {
            self.elapsed = 0.0;
        }
        if !self.emission_accumulator.is_finite() {
            self.emission_accumulator = 0.0;
        }
    }
}
