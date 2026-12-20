//! Emission rate, seeding and burst tests.

use crate::core::Scene;
use crate::particles::{
    step_particles, ParticleBurst, ParticleEvent, ParticleShape, ParticleSystem,
};

use super::{add_system, sys};

#[test]
fn emission_rate_accumulates_and_caps_at_max_particles() {
    let mut scene = Scene::new("emit");
    let ps = ParticleSystem::new()
        .with_emission_rate(10.0)
        .with_duration(10.0)
        .with_seed(7)
        .with_emission_rate(10.0);
    let e = add_system(&mut scene, ps);
    let ev = step_particles(&mut scene, 0.5);
    assert_eq!(
        sys(&scene, e).particle_count(),
        5,
        "10/s for 0.5s should emit 5"
    );
    assert!(ev
        .iter()
        .any(|ev| matches!(ev, ParticleEvent::Emitted { entity, count: 5 } if *entity == e)));
    step_particles(&mut scene, 0.25);
    assert_eq!(
        sys(&scene, e).particle_count(),
        7,
        "accumulator carries fractional emission"
    );
    step_particles(&mut scene, 0.25);
    assert_eq!(sys(&scene, e).particle_count(), 10);

    // Cap: never exceed max_particles.
    let mut scene2 = Scene::new("cap");
    let mut ps2 = ParticleSystem::new()
        .with_emission_rate(1000.0)
        .with_max_particles(3)
        .with_seed(1);
    ps2.start_lifetime = 10.0;
    let e2 = add_system(&mut scene2, ps2);
    step_particles(&mut scene2, 1.0);
    assert_eq!(sys(&scene2, e2).particle_count(), 3);
    let more = step_particles(&mut scene2, 1.0);
    assert_eq!(sys(&scene2, e2).particle_count(), 3);
    assert!(!more
        .iter()
        .any(|ev| matches!(ev, ParticleEvent::Emitted { .. })));
}

#[test]
fn deterministic_seeded_directions() {
    let make = |seed: u64| {
        let mut scene = Scene::new("det");
        let ps = ParticleSystem::new()
            .with_shape(ParticleShape::sphere(0.5))
            .with_emission_rate(20.0)
            .with_seed(seed);
        let e = add_system(&mut scene, ps);
        for _ in 0..4 {
            step_particles(&mut scene, 1.0 / 60.0);
        }
        (scene, e)
    };
    let (s1, e1) = make(42);
    let (s2, e2) = make(42);
    let (s3, e3) = make(43);
    let p1 = &sys(&s1, e1).particles;
    let p2 = &sys(&s2, e2).particles;
    let p3 = &sys(&s3, e3).particles;
    assert!(!p1.is_empty());
    assert_eq!(p1, p2, "same seed and step sequence must be identical");
    assert_ne!(p1, p3, "different seeds should produce different particles");
    // Every particle has finite state and valid lifetime/age.
    for p in p1 {
        assert!(p.position.is_finite() && p.velocity.is_finite());
        assert!(p.age >= 0.0 && p.age < p.lifetime);
        assert!(p.size.is_finite() && p.color.r.is_finite());
    }
}

#[test]
fn bursts_fire_once_and_restart_on_loop() {
    let mut scene = Scene::new("burst");
    let ps = ParticleSystem::new()
        .with_emission_rate(0.0)
        .with_duration(1.0)
        .with_looping(true)
        .with_bursts(vec![ParticleBurst::new(0.0, 2), ParticleBurst::new(0.5, 3)])
        .with_seed(5);
    let e = add_system(&mut scene, ps);

    let ev = step_particles(&mut scene, 0.25);
    assert_eq!(
        sys(&scene, e).particle_count(),
        2,
        "time-0 burst fires on first step"
    );
    assert!(ev
        .iter()
        .any(|ev| matches!(ev, ParticleEvent::Burst { entity, count: 2 } if *entity == e)));

    let ev = step_particles(&mut scene, 0.25);
    assert_eq!(sys(&scene, e).particle_count(), 5);
    assert!(ev
        .iter()
        .any(|ev| matches!(ev, ParticleEvent::Burst { count: 3, .. })));

    let ev = step_particles(&mut scene, 0.25);
    assert_eq!(
        sys(&scene, e).particle_count(),
        5,
        "bursts must not fire twice in one cycle"
    );
    assert!(!ev
        .iter()
        .any(|ev| matches!(ev, ParticleEvent::Burst { .. })));

    // Cross the loop boundary (elapsed .75 + .5 = 1.25): wrap to .25 and re-fire time-0 burst.
    let ev = step_particles(&mut scene, 0.5);
    assert!(ev
        .iter()
        .any(|ev| matches!(ev, ParticleEvent::LoopRestart { entity } if *entity == e)));
    assert_eq!(
        sys(&scene, e).particle_count(),
        7,
        "time-0 burst fires again after looping"
    );
    let elapsed = sys(&scene, e).elapsed;
    assert!(
        (elapsed - 0.25).abs() < 1e-4,
        "elapsed after wrap {elapsed}"
    );

    // Next .25 reaches time 0.5 again and fires the second burst.
    step_particles(&mut scene, 0.25);
    assert_eq!(sys(&scene, e).particle_count(), 10);
}
