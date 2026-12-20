//! Serialization, invalid-input and curve edge-case tests.

use crate::core::Scene;
use crate::math::Color;
use crate::particles::{
    collect_billboards, step_particles, ColorGradient, ColorStop, ParticleBurst, ParticleShape,
    ParticleSimulationSpace, ParticleSystem, SizeCurve,
};

use super::{add_system, sys};

#[test]
fn json_round_trip_and_invalid_input_guards() {
    let mut scene = Scene::new("json");
    let ps = ParticleSystem::new()
        .with_shape(ParticleShape::cone(30.0, 0.2))
        .with_emission_rate(12.0)
        .with_bursts(vec![ParticleBurst::new(0.25, 4)])
        .with_seed(77)
        .with_simulation_space(ParticleSimulationSpace::Local)
        .with_gravity_modifier(0.5)
        .with_color_over_lifetime(ColorGradient::two(
            Color::WHITE,
            Color::new(1.0, 0.2, 0.1, 0.0),
        ))
        .with_size_over_lifetime(SizeCurve::two(0.5, 1.5));
    let e = add_system(&mut scene, ps);
    step_particles(&mut scene, 0.1);
    assert!(!sys(&scene, e).particles.is_empty());

    let json = scene.to_json().unwrap();
    let loaded = Scene::from_json(&json).unwrap();
    let ps2 = loaded.get(e).unwrap().get::<ParticleSystem>().unwrap();
    assert_eq!(ps2.emission_rate, 12.0);
    assert_eq!(ps2.bursts, vec![ParticleBurst::new(0.25, 4)]);
    assert_eq!(ps2.shape, ParticleShape::cone(30.0, 0.2));
    assert_eq!(ps2.simulation_space, ParticleSimulationSpace::Local);
    assert_eq!(ps2.seed, 77);
    assert!(
        ps2.particles.is_empty(),
        "runtime particles are not serialized"
    );
    assert_eq!(ps2.elapsed, 0.0);
    assert!(ps2.playing);

    // A loaded system starts cleanly and still emits deterministically.
    let mut loaded = loaded;
    step_particles(&mut loaded, 0.25);
    let after = sys(&loaded, e);
    assert_eq!(after.particle_count(), 7, "3 continuous + 4 burst at 0.25s");
    assert!(after.particles.iter().all(|p| p.position.is_finite()));

    // Invalid dt values are ignored.
    let mut scene3 = Scene::new("dt");
    let e3 = add_system(&mut scene3, ParticleSystem::default());
    for dt in [0.0, -1.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let ev = step_particles(&mut scene3, dt);
        assert!(ev.is_empty(), "dt={dt} must be ignored");
        assert_eq!(sys(&scene3, e3).particle_count(), 0);
    }

    // Broken configs never panic and never create non-finite particles.
    let mut bad = ParticleSystem::new();
    bad.max_particles = 4;
    bad.looping = true;
    bad.duration = f32::NAN;
    bad.emission_rate = f32::NAN;
    bad.bursts = vec![
        ParticleBurst::new(f32::NAN, 3),
        ParticleBurst::new(0.0, 100_000),
        ParticleBurst::new(-1.0, 2),
    ];
    bad.start_lifetime = f32::NAN;
    bad.start_speed = f32::INFINITY;
    bad.start_size = f32::NEG_INFINITY;
    bad.start_color = Color::new(f32::NAN, 2.0, -1.0, 0.5);
    bad.gravity_modifier = f32::NAN;
    bad.shape = ParticleShape::sphere(f32::NAN);
    bad.color_over_lifetime = ColorGradient::new(vec![ColorStop {
        time: f32::NAN,
        color: Color::RED,
    }]);
    bad.size_over_lifetime = SizeCurve::new(vec![(f32::NAN, 5.0)]);
    bad.play_on_awake = false;
    bad.playing = true;
    let mut scene4 = Scene::new("bad");
    let e4 = add_system(&mut scene4, bad);
    for _ in 0..5 {
        step_particles(&mut scene4, 0.1);
    }
    let s4 = sys(&scene4, e4);
    assert!(s4.particle_count() <= 4);
    for p in &s4.particles {
        assert!(p.position.is_finite() && p.velocity.is_finite() && p.size.is_finite());
        assert!(p.color.r.is_finite() && p.color.g.is_finite() && p.color.b.is_finite());
    }
    let _ = collect_billboards(&scene4);

    // Duration 0 with looping must terminate and not emit continuous particles.
    let mut scene5 = Scene::new("zero-dur");
    let ps5 = ParticleSystem::new()
        .with_duration(0.0)
        .with_looping(true)
        .with_emission_rate(50.0);
    let e5 = add_system(&mut scene5, ps5);
    step_particles(&mut scene5, 1.0);
    assert_eq!(sys(&scene5, e5).particle_count(), 0);

    // Gradient and curve helpers handle edge cases.
    assert_eq!(ColorGradient::default().evaluate(0.5), Color::WHITE);
    assert_eq!(ColorGradient::new(vec![]).evaluate(0.5), Color::WHITE);
    assert_eq!(SizeCurve::default().evaluate(0.5), 1.0);
    assert_eq!(SizeCurve::new(vec![]).evaluate(0.5), 1.0);
    // Out-of-order stops are sorted before evaluation.
    let g = ColorGradient::new(vec![
        ColorStop {
            time: 1.0,
            color: Color::BLACK,
        },
        ColorStop {
            time: 0.0,
            color: Color::WHITE,
        },
    ]);
    let mid = g.evaluate(0.5);
    assert!((mid.r - 0.5).abs() < 1e-4);
}
