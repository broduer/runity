//! Particle configuration types: shapes, bursts, color gradients and size curves.

use serde::{Deserialize, Serialize};

use crate::math::{Color, Vec3};

use super::sanitize_color;

/// Where particles are simulated.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ParticleSimulationSpace {
    /// Particles live in world space and ignore emitter motion after they spawn.
    #[default]
    World,
    /// Particles live in the emitter's local space and follow its transform.
    Local,
}

/// Shape used to sample spawn positions and initial directions.
///
/// All shapes are defined in the emitter's local space (X right, Y up, Z forward):
/// - `Sphere` / `Hemisphere`: spawn inside the volume and emit radially outward.
/// - `Cone`: spawn inside the base disc (`radius`, in the XY plane) and emit within
///   `angle` degrees of local +Z.
/// - `Box`: spawn inside the box of half-extents `extents` and emit along local +Z.
/// - `Circle`: spawn inside a disc of `radius` in the XY plane and emit along local +Z.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ParticleShape {
    /// Spawns inside a sphere and emits radially outward from the center.
    Sphere {
        /// Sphere radius in emitter-local units.
        radius: f32,
    },
    /// Spawns inside the upper half (`y >= 0`) of a sphere and emits outward and upward.
    Hemisphere {
        /// Hemisphere radius in emitter-local units.
        radius: f32,
    },
    /// Spawns inside a base disc in the XY plane and emits inside a cone around local +Z.
    Cone {
        /// Cone half-angle in degrees, clamped to `0..=90` when sampled.
        angle: f32,
        /// Radius of the base spawn disc in emitter-local units.
        radius: f32,
    },
    /// Spawns inside a box and emits along local +Z.
    Box {
        /// Half-extents of the spawn box on each axis.
        extents: Vec3,
    },
    /// Spawns inside a disc in the XY plane and emits along local +Z.
    Circle {
        /// Disc radius in emitter-local units.
        radius: f32,
    },
}

impl Default for ParticleShape {
    fn default() -> Self {
        ParticleShape::Sphere { radius: 0.1 }
    }
}

impl ParticleShape {
    /// Creates a [`ParticleShape::Sphere`] with the given radius.
    pub fn sphere(radius: f32) -> Self {
        ParticleShape::Sphere { radius }
    }

    /// Creates a [`ParticleShape::Hemisphere`] with the given radius.
    pub fn hemisphere(radius: f32) -> Self {
        ParticleShape::Hemisphere { radius }
    }

    /// `angle` is the cone half-angle in degrees; `radius` is the base disc radius.
    pub fn cone(angle: f32, radius: f32) -> Self {
        ParticleShape::Cone { angle, radius }
    }

    /// Creates a [`ParticleShape::Box`] with the given half-extents (named `box_shape`
    /// because `box` is a keyword).
    pub fn box_shape(extents: Vec3) -> Self {
        ParticleShape::Box { extents }
    }

    /// Creates a [`ParticleShape::Circle`] with the given radius.
    pub fn circle(radius: f32) -> Self {
        ParticleShape::Circle { radius }
    }
}

/// A one-shot burst emitted when the system's local time reaches `time`.
#[derive(Copy, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ParticleBurst {
    /// Time in seconds from the start of a playback cycle.
    pub time: f32,
    /// Number of particles to emit when the burst fires.
    pub count: usize,
}

impl ParticleBurst {
    /// Creates a burst at `time` seconds that emits `count` particles.
    pub fn new(time: f32, count: usize) -> Self {
        Self { time, count }
    }
}

/// A color key for [`ColorGradient`].
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ColorStop {
    /// Normalized lifetime (`0.0` to `1.0`) where this color applies.
    pub time: f32,
    /// Color at `time`; channels are clamped to `0..=1` when evaluated.
    pub color: Color,
}

/// Piecewise-linear color ramp evaluated over normalized particle lifetime (0..=1).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ColorGradient {
    /// Stops sorted by ascending `time`. Out-of-order or non-finite stops are tolerated by
    /// [`ColorGradient::evaluate`] (it sorts valid stops).
    pub stops: Vec<ColorStop>,
}

impl Default for ColorGradient {
    fn default() -> Self {
        ColorGradient::solid(Color::WHITE)
    }
}

impl ColorGradient {
    /// Creates a gradient from `stops`. Stops are sorted by time when evaluated.
    pub fn new(stops: Vec<ColorStop>) -> Self {
        Self { stops }
    }

    /// Constant color for the whole lifetime.
    pub fn solid(color: Color) -> Self {
        Self {
            stops: vec![ColorStop { time: 0.0, color }],
        }
    }

    /// Linear fade from `from` at t = 0 to `to` at t = 1.
    pub fn two(from: Color, to: Color) -> Self {
        Self {
            stops: vec![
                ColorStop {
                    time: 0.0,
                    color: from,
                },
                ColorStop {
                    time: 1.0,
                    color: to,
                },
            ],
        }
    }

    /// Samples the gradient at normalized lifetime `t` (clamped to 0..=1).
    pub fn evaluate(&self, t: f32) -> Color {
        let mut stops: Vec<ColorStop> = self
            .stops
            .iter()
            .copied()
            .filter(|s| s.time.is_finite())
            .collect();
        if stops.is_empty() {
            return Color::WHITE;
        }
        stops.sort_by(|a, b| {
            a.time
                .partial_cmp(&b.time)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let t = if t.is_finite() {
            t.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let first = stops[0];
        let last = stops[stops.len() - 1];
        if t <= first.time {
            return sanitize_color(first.color);
        }
        if t >= last.time {
            return sanitize_color(last.color);
        }
        for pair in stops.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            if t >= a.time && t <= b.time {
                let span = b.time - a.time;
                let k = if span > 1e-8 {
                    (t - a.time) / span
                } else {
                    0.0
                };
                return sanitize_color(Color::lerp(
                    sanitize_color(a.color),
                    sanitize_color(b.color),
                    k,
                ));
            }
        }
        sanitize_color(last.color)
    }
}

/// Piecewise-linear size multiplier curve over normalized lifetime (0..=1).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SizeCurve {
    /// `(time, value)` keys sorted by ascending time.
    pub keys: Vec<(f32, f32)>,
}

impl Default for SizeCurve {
    fn default() -> Self {
        SizeCurve::constant(1.0)
    }
}

impl SizeCurve {
    /// Creates a size curve from `(time, value)` keys. Keys are sorted by time when evaluated.
    pub fn new(keys: Vec<(f32, f32)>) -> Self {
        Self { keys }
    }

    /// Creates a constant curve whose only key is `(0.0, value)`.
    pub fn constant(value: f32) -> Self {
        Self {
            keys: vec![(0.0, value)],
        }
    }

    /// Linear interpolation from `from` at t = 0 to `to` at t = 1.
    pub fn two(from: f32, to: f32) -> Self {
        Self {
            keys: vec![(0.0, from), (1.0, to)],
        }
    }

    /// Evaluates the curve at normalized lifetime `t`, clamped to `t in 0..=1` and value >= 0.
    pub fn evaluate(&self, t: f32) -> f32 {
        let mut keys: Vec<(f32, f32)> = self
            .keys
            .iter()
            .copied()
            .filter(|(k, v)| k.is_finite() && v.is_finite())
            .collect();
        if keys.is_empty() {
            return 1.0;
        }
        keys.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        let t = if t.is_finite() {
            t.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let value = if t <= keys[0].0 {
            keys[0].1
        } else if t >= keys[keys.len() - 1].0 {
            keys[keys.len() - 1].1
        } else {
            let mut result = keys[keys.len() - 1].1;
            for pair in keys.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                if t >= a.0 && t <= b.0 {
                    let span = b.0 - a.0;
                    let k = if span > 1e-8 { (t - a.0) / span } else { 0.0 };
                    result = a.1 + (b.1 - a.1) * k;
                    break;
                }
            }
            result
        };
        value.max(0.0)
    }
}
