//! Per-frame particle simulation and billboard collection.

use crate::core::{Entity, GameObject, Scene};
use crate::math::{Quat, Vec3};

use super::config::ParticleSimulationSpace;
use super::system::{ParticleBillboard, ParticleEvent, ParticleSystem};
use super::{finite_or, sanitize_color};

fn step_one(
    ps: &mut ParticleSystem,
    entity: Entity,
    origin: Vec3,
    rotation: Quat,
    scale: Vec3,
    dt: f32,
    events: &mut Vec<ParticleEvent>,
) {
    ps.ensure_runtime();
    if !ps.started {
        ps.started = true;
        if ps.play_on_awake && ps.playing {
            ps.reset_play_state();
        }
    }

    if ps.paused {
        return;
    }

    let duration = if ps.duration.is_finite() && ps.duration > 0.0 {
        ps.duration
    } else {
        0.0
    };

    // Emission timeline: segment the frame at loop boundaries so bursts and continuous
    // emission stay accurate even when dt spans a wrap.
    if ps.playing && duration > 0.0 {
        let mut left = dt;
        let mut guard = 0;
        while left > 1e-6 && guard < 64 && ps.playing {
            guard += 1;
            let until = (duration - ps.elapsed).max(0.0);
            let step = left.min(until);
            if step > 0.0 {
                let old = ps.elapsed;
                let new = (old + step).min(duration);
                ps.advance_emission(old, new, step, origin, rotation, scale, entity, events);
                ps.elapsed = new;
                left -= step;
            } else if ps.elapsed < duration - 1e-6 {
                break;
            }
            let at_end = ps.elapsed >= duration - 1e-6;
            if at_end {
                if ps.looping {
                    ps.elapsed = 0.0;
                    for flag in ps.burst_flags.iter_mut() {
                        *flag = false;
                    }
                    events.push(ParticleEvent::LoopRestart { entity });
                    if step <= 1e-7 && left > 1e-6 {
                        // Duration is below float precision relative to the step; stop emitting
                        // this frame instead of spinning.
                        break;
                    }
                } else {
                    ps.playing = false;
                    events.push(ParticleEvent::Finished { entity });
                    break;
                }
            } else {
                break;
            }
        }
    }

    // Simulate live particles for the full frame, even after emission has stopped.
    if dt <= 0.0 {
        return;
    }
    let gm = finite_or(ps.gravity_modifier, 0.0);
    let gravity_world = Vec3::new(0.0, -9.81 * gm, 0.0);
    let gravity = match ps.simulation_space {
        ParticleSimulationSpace::World => gravity_world,
        ParticleSimulationSpace::Local => rotation.inverse() * gravity_world,
    };
    let size_curve = &ps.size_over_lifetime;
    let color_gradient = &ps.color_over_lifetime;
    let mut died = 0usize;
    ps.particles.retain_mut(|p| {
        p.age += dt;
        if !p.age.is_finite() || p.age >= p.lifetime {
            died += 1;
            return false;
        }
        p.velocity += gravity * dt;
        p.position += p.velocity * dt;
        p.rotation += p.angular_velocity * dt;
        if !p.position.is_finite() || !p.velocity.is_finite() {
            died += 1;
            return false;
        }
        let t = (p.age / p.lifetime).clamp(0.0, 1.0);
        p.size = (p.start_size * size_curve.evaluate(t)).max(0.0);
        if !p.size.is_finite() {
            p.size = 0.0;
        }
        p.color = sanitize_color(p.start_color.multiply(color_gradient.evaluate(t)));
        true
    });
    if died > 0 {
        events.push(ParticleEvent::ParticleDied {
            entity,
            count: died,
        });
    }
}

/// Advances every active [`ParticleSystem`] in the scene by `dt` seconds and returns the
/// events produced. Non-positive or non-finite `dt` is ignored.
pub fn step_particles(scene: &mut Scene, dt: f32) -> Vec<ParticleEvent> {
    let mut events = Vec::new();
    if !dt.is_finite() || dt <= 0.0 {
        return events;
    }
    let mut entities: Vec<Entity> = Vec::new();
    scene.walk(|entity, obj: &GameObject| {
        if obj.has::<ParticleSystem>() && scene.is_active(entity) {
            entities.push(entity);
        }
    });
    for entity in entities {
        let origin = scene.position(entity);
        let rotation = scene.rotation(entity);
        let scale = scene.lossy_scale(entity);
        let Some(obj) = scene.get_mut(entity) else {
            continue;
        };
        let Some(ps) = obj.get_mut::<ParticleSystem>() else {
            continue;
        };
        step_one(ps, entity, origin, rotation, scale, dt, &mut events);
    }
    events
}

/// Collects world-space billboards for every active particle system in the scene.
///
/// Billboards are sized in world units and use the particle's current (lifetime-adjusted)
/// size and color. Invisible particles (dead, zero size, zero alpha, or non-finite position)
/// are omitted. Local-space systems are transformed by their emitter's world matrix, and
/// their billboard size is scaled by the emitter's average absolute scale.
pub fn collect_billboards(scene: &Scene) -> Vec<ParticleBillboard> {
    let mut out = Vec::new();
    scene.walk(|entity, obj: &GameObject| {
        if !scene.is_active(entity) {
            return;
        }
        let Some(ps) = obj.get::<ParticleSystem>() else {
            return;
        };
        if ps.particles.is_empty() {
            return;
        }
        let local = ps.simulation_space == ParticleSimulationSpace::Local;
        let matrix = if local {
            Some(scene.world_matrix(entity))
        } else {
            None
        };
        let size_scale = if local {
            let s = scene.lossy_scale(entity);
            let avg = (s.x.abs() + s.y.abs() + s.z.abs()) / 3.0;
            if avg.is_finite() {
                avg
            } else {
                1.0
            }
        } else {
            1.0
        };
        for p in &ps.particles {
            if !p.age.is_finite() || !(p.age < p.lifetime) {
                continue;
            }
            let position = match matrix {
                Some(m) => m.transform_point(p.position),
                None => p.position,
            };
            let size = p.size * size_scale;
            if !position.is_finite() || !size.is_finite() || size <= 0.0 {
                continue;
            }
            if !p.color.a.is_finite() || p.color.a <= 0.0 {
                continue;
            }
            out.push(ParticleBillboard {
                position,
                size,
                color: sanitize_color(p.color),
            });
        }
    });
    out
}
