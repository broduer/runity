//! Particle aging, lifetime curves and playback control tests.

use crate::core::Scene;
use crate::math::Color;
use crate::particles::{
    collect_billboards, step_particles, ColorGradient, ParticleBurst, ParticleEvent, ParticleShape,
    ParticleSystem, SizeCurve,
};

use super::{add_system, sys};

#[test]
fn particles_age_expire_and_feel_gravity() {
    let mut scene = Scene::new("age");
    let ps = ParticleSystem::new()
        .with_emission_rate(0.0)
        .with_bursts(vec![ParticleBurst::new(0.0, 1)])
        .with_shape(ParticleShape::sphere(0.0))
        .with_seed(9)
        .with_gravity_modifier(1.0);
    let e = add_system(&mut scene, ps);
    scene
        .get_mut(e)
        .unwrap()
        .get_mut::<ParticleSystem>()
        .unwrap()
        .start_lifetime = 1.0;
    scene
        .get_mut(e)
        .unwrap()
        .get_mut::<ParticleSystem>()
        .unwrap()
        .start_speed = 0.0;
    scene
        .get_mut(e)
        .unwrap()
        .get_mut::<ParticleSystem>()
        .unwrap()
        .start_size = 1.0;

    let ev = step_particles(&mut scene, 0.1);
    assert!(ev
        .iter()
        .any(|ev| matches!(ev, ParticleEvent::Burst { count: 1, .. })));
    let p = sys(&scene, e).particles[0].clone();
    assert!(
        (p.velocity.y + 9.81 * 0.1).abs() < 1e-4,
        "gravity velocity {}",
        p.velocity.y
    );
    assert!(
        (p.position.y + 9.81 * 0.01).abs() < 1e-3,
        "gravity displacement {}",
        p.position.y
    );
    assert!((p.age - 0.1).abs() < 1e-5);

    let y_before = p.position.y;
    step_particles(&mut scene, 0.4);
    let p2 = sys(&scene, e).particles[0].clone();
    assert!(p2.position.y < y_before, "particle keeps falling");
    assert!((p2.age - 0.5).abs() < 1e-4);

    let ev = step_particles(&mut scene, 0.6);
    assert!(
        sys(&scene, e).particles.is_empty(),
        "particle lifetime 1.0 expires at age 1.1"
    );
    assert!(ev
        .iter()
        .any(|ev| matches!(ev, ParticleEvent::ParticleDied { count: 1, .. })));
    // No particles left; billboards are empty.
    assert!(collect_billboards(&scene).is_empty());
}

#[test]
fn size_and_color_over_lifetime() {
    let mut scene = Scene::new("curves");
    let mut ps = ParticleSystem::new()
        .with_emission_rate(0.0)
        .with_bursts(vec![ParticleBurst::new(0.0, 1)])
        .with_shape(ParticleShape::sphere(0.0))
        .with_gravity_modifier(0.0)
        .with_size_over_lifetime(SizeCurve::two(1.0, 0.0))
        .with_color_over_lifetime(ColorGradient::two(
            Color::WHITE,
            Color::new(1.0, 1.0, 1.0, 0.0),
        ))
        .with_seed(3);
    ps.start_lifetime = 2.0;
    ps.start_speed = 0.0;
    ps.start_size = 4.0;
    ps.start_color = Color::new(1.0, 0.5, 0.25, 1.0);
    let e = add_system(&mut scene, ps);

    step_particles(&mut scene, 1.0);
    let p = &sys(&scene, e).particles[0];
    let t = p.age / p.lifetime;
    assert!((t - 0.5).abs() < 1e-4, "normalized lifetime {t}");
    assert!(
        (p.size - 2.0).abs() < 0.01,
        "halfway size should be 2, got {}",
        p.size
    );
    assert!((p.color.r - 1.0).abs() < 1e-3);
    assert!((p.color.g - 0.5).abs() < 1e-3);
    assert!(
        (p.color.a - 0.5).abs() < 0.01,
        "alpha should fade to 0.5, got {}",
        p.color.a
    );

    let b = collect_billboards(&scene);
    assert_eq!(b.len(), 1);
    assert!((b[0].size - 2.0).abs() < 0.01);
    assert!((b[0].color.a - 0.5).abs() < 0.01);
}

#[test]
fn looping_and_non_looping_lifecycle() {
    // Non-looping: emits until duration, then reports Finished and stops emitting.
    let mut scene = Scene::new("nonloop");
    let mut ps = ParticleSystem::new()
        .with_emission_rate(20.0)
        .with_duration(0.5)
        .with_looping(false)
        .with_seed(11);
    ps.start_lifetime = 10.0;
    let e = add_system(&mut scene, ps);

    step_particles(&mut scene, 0.2);
    assert_eq!(sys(&scene, e).particle_count(), 4);
    assert!(sys(&scene, e).playing);
    let ev = step_particles(&mut scene, 0.4);
    assert_eq!(
        sys(&scene, e).particle_count(),
        10,
        "emission must stop at duration (20/s * 0.5s)"
    );
    assert!(ev
        .iter()
        .any(|ev| matches!(ev, ParticleEvent::Finished { entity } if *entity == e)));
    assert!(!sys(&scene, e).playing);
    step_particles(&mut scene, 0.2);
    assert_eq!(
        sys(&scene, e).particle_count(),
        10,
        "no emission after finish"
    );
    assert!(!sys(&scene, e).playing);

    // Looping: crossing duration restarts rather than finishing.
    let mut scene2 = Scene::new("loop");
    let ps2 = ParticleSystem::new()
        .with_emission_rate(4.0)
        .with_duration(0.5)
        .with_looping(true)
        .with_seed(12);
    let e2 = add_system(&mut scene2, ps2);
    scene2
        .get_mut(e2)
        .unwrap()
        .get_mut::<ParticleSystem>()
        .unwrap()
        .start_lifetime = 10.0;
    let ev = step_particles(&mut scene2, 0.6);
    assert!(ev
        .iter()
        .any(|ev| matches!(ev, ParticleEvent::LoopRestart { .. })));
    assert!(!ev
        .iter()
        .any(|ev| matches!(ev, ParticleEvent::Finished { .. })));
    assert!(sys(&scene2, e2).playing);
    assert_eq!(
        sys(&scene2, e2).particle_count(),
        2,
        "4/s * 0.6s = 2 emitted"
    );
    let elapsed = sys(&scene2, e2).elapsed;
    assert!(
        (elapsed - 0.1).abs() < 1e-4,
        "elapsed wrapped to 0.1, got {elapsed}"
    );
}

#[test]
fn pause_resume_stop_clear_emit_helpers() {
    let mut scene = Scene::new("controls");
    let mut ps = ParticleSystem::new()
        .with_emission_rate(0.0)
        .with_bursts(vec![ParticleBurst::new(0.0, 1)])
        .with_seed(21);
    ps.start_lifetime = 5.0;
    let e = add_system(&mut scene, ps);
    step_particles(&mut scene, 0.1);
    assert_eq!(sys(&scene, e).particle_count(), 1);

    let before = sys(&scene, e).particles[0].clone();
    scene
        .get_mut(e)
        .unwrap()
        .get_mut::<ParticleSystem>()
        .unwrap()
        .pause();
    let ev = step_particles(&mut scene, 0.5);
    assert!(ev.is_empty());
    assert_eq!(
        sys(&scene, e).particles[0],
        before,
        "paused systems do not simulate"
    );
    scene
        .get_mut(e)
        .unwrap()
        .get_mut::<ParticleSystem>()
        .unwrap()
        .resume();
    step_particles(&mut scene, 0.5);
    assert!(sys(&scene, e).particles[0].age > before.age);

    // Manual emit caps at max_particles.
    scene
        .get_mut(e)
        .unwrap()
        .get_mut::<ParticleSystem>()
        .unwrap()
        .max_particles = 2;
    let n = scene
        .get_mut(e)
        .unwrap()
        .get_mut::<ParticleSystem>()
        .unwrap()
        .emit(10);
    assert_eq!(n, 1);
    assert_eq!(sys(&scene, e).particle_count(), 2);

    // clear removes particles but keeps playback time.
    scene
        .get_mut(e)
        .unwrap()
        .get_mut::<ParticleSystem>()
        .unwrap()
        .clear();
    assert_eq!(sys(&scene, e).particle_count(), 0);

    // stop keeps existing particles alive and stops emission; play resets cycle time.
    let mut scene2 = Scene::new("stop");
    let mut ps2 = ParticleSystem::new().with_emission_rate(10.0).with_seed(1);
    ps2.start_lifetime = 10.0;
    let e2 = add_system(&mut scene2, ps2);
    step_particles(&mut scene2, 0.5);
    assert_eq!(sys(&scene2, e2).particle_count(), 5);
    scene2
        .get_mut(e2)
        .unwrap()
        .get_mut::<ParticleSystem>()
        .unwrap()
        .stop();
    step_particles(&mut scene2, 0.5);
    assert_eq!(
        sys(&scene2, e2).particle_count(),
        5,
        "existing particles survive stop"
    );
    assert!(sys(&scene2, e2).particles[0].age > 0.5);
    scene2
        .get_mut(e2)
        .unwrap()
        .get_mut::<ParticleSystem>()
        .unwrap()
        .play();
    assert_eq!(sys(&scene2, e2).elapsed, 0.0);
    step_particles(&mut scene2, 0.2);
    assert_eq!(
        sys(&scene2, e2).particle_count(),
        7,
        "emission resumed at 10/s"
    );

    // restart clears particles and resets time.
    scene2
        .get_mut(e2)
        .unwrap()
        .get_mut::<ParticleSystem>()
        .unwrap()
        .restart();
    assert_eq!(sys(&scene2, e2).particle_count(), 0);
    assert!(sys(&scene2, e2).playing);
}
