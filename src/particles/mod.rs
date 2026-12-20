//! Particle systems: deterministic CPU particle simulation, bursts, shapes, gradients and
//! billboard collection for the renderer.
//!
//! The main entry points are [`step_particles`] (called once per frame by the engine) and
//! [`collect_billboards`] (called by the renderer to draw emitted particles as camera-facing
//! quads). A [`ParticleSystem`] is a regular serializable component; its runtime particle
//! buffer is skipped during serialization and starts empty after loading.

use crate::math::Color;

mod config;
mod emission;
mod simulation;
mod system;

pub use config::{
    ColorGradient, ColorStop, ParticleBurst, ParticleShape, ParticleSimulationSpace, SizeCurve,
};
pub use simulation::{collect_billboards, step_particles};
pub use system::{Particle, ParticleBillboard, ParticleEvent, ParticleSystem};

/// Upper bound on particles emitted by one call, to keep huge or malicious configs bounded.
const MAX_EMIT_PER_CALL: usize = 65_536;

/// Returns `v` when it is finite, otherwise `default`.
fn finite_or(v: f32, default: f32) -> f32 {
    if v.is_finite() {
        v
    } else {
        default
    }
}

/// Clamps finite color channels to `0..=1` and replaces non-finite channels with `0.0`.
fn sanitize_color(c: Color) -> Color {
    let fix = |v: f32| {
        if v.is_finite() {
            v.clamp(0.0, 1.0)
        } else {
            0.0
        }
    };
    Color::new(fix(c.r), fix(c.g), fix(c.b), fix(c.a))
}

#[cfg(test)]
mod tests;
