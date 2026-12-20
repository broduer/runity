//! Particle emission from shapes and advancing continuous emission and bursts over time.

use crate::core::Entity;
use crate::math::{Mathf, Quat, Rng, Vec3};

use super::config::{ParticleShape, ParticleSimulationSpace};
use super::system::{Particle, ParticleEvent, ParticleSystem};
use super::{finite_or, sanitize_color, MAX_EMIT_PER_CALL};

impl ParticleSystem {
    /// Emits `count` particles at the local origin with identity rotation and unit scale.
    /// Returns the number actually emitted (capped by `max_particles`).
    pub fn emit(&mut self, count: usize) -> usize {
        self.emit_at(count, Vec3::ZERO, Quat::IDENTITY, Vec3::ONE)
    }

    /// Emits `count` particles using the given emitter transform. World-space simulation
    /// transforms spawn positions/directions by `rotation` and `scale`; local-space simulation
    /// stores positions and velocities in the emitter's local space.
    pub fn emit_at(&mut self, count: usize, position: Vec3, rotation: Quat, scale: Vec3) -> usize {
        self.emit_internal(count, position, rotation, scale)
    }

    fn emit_internal(
        &mut self,
        count: usize,
        position: Vec3,
        rotation: Quat,
        scale: Vec3,
    ) -> usize {
        if count == 0 || self.max_particles == 0 {
            return 0;
        }
        self.ensure_rng();
        let room = self.max_particles.saturating_sub(self.particles.len());
        let n = count.min(room).min(MAX_EMIT_PER_CALL);
        if n == 0 {
            return 0;
        }
        let origin = if position.is_finite() {
            position
        } else {
            Vec3::ZERO
        };
        let scale = Vec3::new(
            finite_or(scale.x, 1.0),
            finite_or(scale.y, 1.0),
            finite_or(scale.z, 1.0),
        );
        let lifetime = {
            let l = finite_or(self.start_lifetime, 1.0);
            if l <= 0.0 {
                1e-4
            } else {
                l
            }
        };
        let speed = finite_or(self.start_speed, 0.0).max(0.0);
        let base_size = finite_or(self.start_size, 0.0).max(0.0);
        let base_color = sanitize_color(self.start_color);
        let space = self.simulation_space;
        let shape = self.shape.clone();
        let mut spawned = 0usize;
        for _ in 0..n {
            if self.particles.len() >= self.max_particles {
                break;
            }
            let (offset, direction) = sample_shape(&shape, &mut self.rng);
            let (pos, dir) = match space {
                ParticleSimulationSpace::World => {
                    let scaled =
                        Vec3::new(offset.x * scale.x, offset.y * scale.y, offset.z * scale.z);
                    let p = origin + rotation * scaled;
                    let d = (rotation * direction).normalized();
                    (p, if d == Vec3::ZERO { Vec3::UP } else { d })
                }
                ParticleSimulationSpace::Local => (offset, direction),
            };
            let rotation_deg = self.rng.range(0.0, 360.0);
            let angular = self.rng.range(-90.0, 90.0);
            let mut color = base_color;
            if !color.r.is_finite()
                || !color.g.is_finite()
                || !color.b.is_finite()
                || !color.a.is_finite()
            {
                color = sanitize_color(color);
            }
            self.particles.push(Particle {
                position: if p_is_finite(pos) { pos } else { Vec3::ZERO },
                velocity: dir * speed,
                age: 0.0,
                lifetime,
                start_size: base_size,
                size: base_size,
                start_color: color,
                color,
                rotation: rotation_deg,
                angular_velocity: angular,
            });
            spawned += 1;
        }
        spawned
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn advance_emission(
        &mut self,
        old_elapsed: f32,
        new_elapsed: f32,
        step: f32,
        origin: Vec3,
        rotation: Quat,
        scale: Vec3,
        entity: Entity,
        events: &mut Vec<ParticleEvent>,
    ) {
        let rate = finite_or(self.emission_rate, 0.0).clamp(0.0, 100_000.0);
        if rate > 0.0 && step > 0.0 {
            let acc = finite_or(self.emission_accumulator, 0.0) + rate * step;
            let mut count_f = acc.floor();
            if !count_f.is_finite() || count_f < 0.0 {
                count_f = 0.0;
            }
            let cap = self.max_particles.min(1_000_000) as f32;
            if count_f > cap {
                count_f = cap;
            }
            let count = count_f as usize;
            self.emission_accumulator = (acc - count as f32).clamp(0.0, 1.0);
            if count > 0 {
                let emitted = self.emit_internal(count, origin, rotation, scale);
                if emitted > 0 {
                    events.push(ParticleEvent::Emitted {
                        entity,
                        count: emitted,
                    });
                }
            }
        }
        let n = self.bursts.len().min(self.burst_flags.len());
        for i in 0..n {
            if self.burst_flags[i] {
                continue;
            }
            let burst = self.bursts[i];
            if !burst.time.is_finite() || burst.time < 0.0 {
                continue;
            }
            if burst.time <= new_elapsed + 1e-6 && burst.time >= old_elapsed - 1e-6 {
                self.burst_flags[i] = true;
                let count = burst.count.min(self.max_particles.min(MAX_EMIT_PER_CALL));
                if count > 0 {
                    let emitted = self.emit_internal(count, origin, rotation, scale);
                    if emitted > 0 {
                        events.push(ParticleEvent::Burst {
                            entity,
                            count: emitted,
                        });
                    }
                }
            }
        }
    }
}

fn p_is_finite(p: Vec3) -> bool {
    p.is_finite()
}

/// Samples a spawn offset and unit direction in emitter-local space.
fn sample_shape(shape: &ParticleShape, rng: &mut Rng) -> (Vec3, Vec3) {
    match shape {
        ParticleShape::Sphere { radius } => {
            let r = finite_or(*radius, 0.0).abs();
            let p = rng.inside_unit_sphere();
            let len = p.magnitude();
            let dir = if len > 1e-5 {
                p / len
            } else {
                let d = rng.on_unit_sphere().normalized();
                if d == Vec3::ZERO {
                    Vec3::UP
                } else {
                    d
                }
            };
            (p * r, dir)
        }
        ParticleShape::Hemisphere { radius } => {
            let r = finite_or(*radius, 0.0).abs();
            let mut p = Vec3::ZERO;
            let mut found = false;
            for _ in 0..32 {
                let candidate = rng.inside_unit_sphere();
                if candidate.y >= 0.0 {
                    p = candidate;
                    found = true;
                    break;
                }
            }
            if !found {
                let mut candidate = rng.inside_unit_sphere();
                candidate.y = candidate.y.abs();
                p = candidate;
            }
            let len = p.magnitude();
            let dir = if len > 1e-5 {
                let d = p / len;
                if d.y < 0.0 {
                    Vec3::new(d.x, -d.y, d.z)
                } else {
                    d
                }
            } else {
                Vec3::UP
            };
            (p * r, dir)
        }
        ParticleShape::Cone { angle, radius } => {
            let half = finite_or(*angle, 0.0).abs().min(90.0).to_radians();
            let cos_max = half.cos();
            let z = rng.range(cos_max, 1.0).clamp(cos_max, 1.0);
            let phi = rng.range(0.0, Mathf::TAU);
            let rxy = (1.0 - z * z).max(0.0).sqrt();
            let d = Vec3::new(rxy * phi.cos(), rxy * phi.sin(), z).normalized();
            let dir = if d == Vec3::ZERO { Vec3::FORWARD } else { d };
            let base_radius = finite_or(*radius, 0.0).abs() * rng.next_f32().sqrt();
            let base_angle = rng.range(0.0, Mathf::TAU);
            let offset = Vec3::new(
                base_radius * base_angle.cos(),
                base_radius * base_angle.sin(),
                0.0,
            );
            (offset, dir)
        }
        ParticleShape::Box { extents } => {
            let e = Vec3::new(
                finite_or(extents.x, 0.0).abs(),
                finite_or(extents.y, 0.0).abs(),
                finite_or(extents.z, 0.0).abs(),
            );
            let offset = Vec3::new(
                rng.range(-e.x, e.x),
                rng.range(-e.y, e.y),
                rng.range(-e.z, e.z),
            );
            (offset, Vec3::FORWARD)
        }
        ParticleShape::Circle { radius } => {
            let r = finite_or(*radius, 0.0).abs();
            let p = rng.inside_unit_circle() * r;
            (Vec3::new(p.x, p.y, 0.0), Vec3::FORWARD)
        }
    }
}
