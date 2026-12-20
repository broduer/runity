//! Simulation space, shape, billboard and line/trail rendering tests.

use crate::core::Scene;
use crate::math::{Color, Quat, Vec3};
use crate::particles::{
    collect_billboards, step_particles, ParticleBurst, ParticleShape, ParticleSimulationSpace,
    ParticleSystem,
};
use crate::render::{
    render_scene, Camera, LineRenderer, RenderSettings, TonemapMode, TrailPoint, TrailRenderer,
};

use super::{add_system, sys};

#[test]
fn world_and_local_spaces_and_billboard_collection() {
    // World space: emitter moved/rotated/scaled; particles spawn in world space and ignore
    // emitter scale for billboard size, while direction rotates with the emitter.
    let mut scene = Scene::new("world");
    let mut ps = ParticleSystem::new()
        .with_shape(ParticleShape::box_shape(Vec3::ZERO))
        .with_emission_rate(0.0)
        .with_bursts(vec![ParticleBurst::new(0.0, 1)])
        .with_simulation_space(ParticleSimulationSpace::World)
        .with_seed(31);
    ps.start_lifetime = 1.0;
    ps.start_speed = 2.0;
    ps.start_size = 0.5;
    ps.start_color = Color::RED;
    let e = add_system(&mut scene, ps);
    scene.set_position(e, Vec3::new(10.0, 0.0, 0.0));
    scene.set_rotation(e, Quat::from_euler(Vec3::new(0.0, 90.0, 0.0)));
    scene.set_local_scale(e, Vec3::splat(2.0));
    step_particles(&mut scene, 0.1);
    let p = sys(&scene, e).particles[0].clone();
    assert!(
        (p.velocity - Vec3::new(2.0, 0.0, 0.0)).magnitude() < 1e-4,
        "yaw +90 sends forward to +X: {:?}",
        p.velocity
    );
    assert!(
        (p.position - Vec3::new(10.2, 0.0, 0.0)).magnitude() < 1e-3,
        "world position {:?}",
        p.position
    );
    let b = collect_billboards(&scene);
    assert_eq!(b.len(), 1);
    assert!((b[0].position - Vec3::new(10.2, 0.0, 0.0)).magnitude() < 1e-3);
    assert!(
        (b[0].size - 0.5).abs() < 1e-5,
        "world-space billboard size is not scaled by emitter: {}",
        b[0].size
    );
    assert!((b[0].color.r - 1.0).abs() < 1e-5 && b[0].color.g < 1e-5);

    // Local space: particles follow the emitter transform and billboard sizes scale.
    let mut scene2 = Scene::new("local");
    let mut ps2 = ParticleSystem::new()
        .with_shape(ParticleShape::box_shape(Vec3::ZERO))
        .with_emission_rate(0.0)
        .with_bursts(vec![ParticleBurst::new(0.0, 1)])
        .with_simulation_space(ParticleSimulationSpace::Local)
        .with_seed(32);
    ps2.start_lifetime = 1.0;
    ps2.start_speed = 2.0;
    ps2.start_size = 0.5;
    let e2 = add_system(&mut scene2, ps2);
    scene2.set_position(e2, Vec3::new(10.0, 0.0, 0.0));
    scene2.set_rotation(e2, Quat::from_euler(Vec3::new(0.0, 90.0, 0.0)));
    scene2.set_local_scale(e2, Vec3::splat(2.0));
    step_particles(&mut scene2, 0.1);
    let p2 = sys(&scene2, e2).particles[0].clone();
    assert!(
        (p2.velocity - Vec3::new(0.0, 0.0, 2.0)).magnitude() < 1e-4,
        "local velocity {:?}",
        p2.velocity
    );
    assert!(
        (p2.position - Vec3::new(0.0, 0.0, 0.2)).magnitude() < 1e-4,
        "local position {:?}",
        p2.position
    );
    let b2 = collect_billboards(&scene2);
    assert_eq!(b2.len(), 1);
    // Local positions also pass through the emitter scale (2x), so 0.2 local -> 0.4 world.
    assert!(
        (b2[0].position - Vec3::new(10.4, 0.0, 0.0)).magnitude() < 1e-3,
        "local billboard world position {:?}",
        b2[0].position
    );
    assert!(
        (b2[0].size - 1.0).abs() < 1e-4,
        "local billboard size scales with emitter: {}",
        b2[0].size
    );
}

#[test]
fn all_shapes_emit_finite_particles() {
    let shapes = [
        ParticleShape::sphere(1.0),
        ParticleShape::hemisphere(1.0),
        ParticleShape::cone(25.0, 0.3),
        ParticleShape::cone(0.0, 0.0),
        ParticleShape::box_shape(Vec3::new(1.0, 2.0, 0.5)),
        ParticleShape::circle(0.75),
        ParticleShape::sphere(f32::NAN),
        ParticleShape::cone(f32::NAN, f32::NEG_INFINITY),
    ];
    for (i, shape) in shapes.into_iter().enumerate() {
        let mut scene = Scene::new("shape");
        let mut ps = ParticleSystem::new()
            .with_emission_rate(0.0)
            .with_bursts(vec![ParticleBurst::new(0.0, 20)])
            .with_shape(shape.clone())
            .with_seed(100 + i as u64);
        ps.start_speed = 1.0;
        let e = add_system(&mut scene, ps);
        step_particles(&mut scene, 0.1);
        let particles = &sys(&scene, e).particles;
        assert!(!particles.is_empty());
        for p in particles {
            assert!(
                p.position.is_finite() && p.velocity.is_finite(),
                "shape {shape:?} produced non-finite particle"
            );
            let offset = p.position - p.velocity * 0.1;
            assert!(
                offset.magnitude() < 5.0,
                "spawn offset too large for {shape:?}: {offset:?}"
            );
        }
    }
}

#[test]
fn inactive_systems_do_not_step_or_collect_and_line_ribbon_renders() {
    let mut scene = Scene::new("ribbon");
    let cam = scene.create_game_object("Camera");
    scene.set_position(cam, Vec3::new(0.0, 0.0, -10.0));
    let mut camera = Camera::default_2d();
    camera.clear_color = Color::from_rgb8(8, 12, 24);
    scene.get_mut(cam).unwrap().add(camera);

    // Inactive particle system: no emission, no billboards.
    let inactive = add_system(
        &mut scene,
        ParticleSystem::new()
            .with_emission_rate(100.0)
            .with_bursts(vec![ParticleBurst::new(0.0, 5)]),
    );
    scene.get_mut(inactive).unwrap().active_self = false;
    let ev = step_particles(&mut scene, 0.2);
    assert!(ev.is_empty());
    assert_eq!(sys(&scene, inactive).particle_count(), 0);

    // Active system (not rendered by render_scene; collected as billboards).
    let active = add_system(
        &mut scene,
        ParticleSystem::new().with_emission_rate(10.0).with_seed(2),
    );
    step_particles(&mut scene, 0.2);
    assert_eq!(sys(&scene, active).particle_count(), 2);
    assert_eq!(collect_billboards(&scene).len(), 2);

    // LineRenderer ribbon and TrailRenderer ribbon both draw visible pixels.
    let line = scene.create_game_object("Line");
    scene.get_mut(line).unwrap().add(LineRenderer::new(
        vec![Vec3::new(-3.0, 1.0, 0.0), Vec3::new(3.0, 1.0, 0.0)],
        0.4,
        Color::WHITE,
    ));
    let trail = scene.create_game_object("Trail");
    let mut tr = TrailRenderer::default();
    tr.color = Color::GREEN;
    tr.width = 0.5;
    tr.points = vec![
        TrailPoint {
            position: Vec3::new(-2.5, -1.0, 0.0),
            age: 0.0,
        },
        TrailPoint {
            position: Vec3::new(0.0, -0.5, 0.0),
            age: 0.2,
        },
        TrailPoint {
            position: Vec3::new(2.5, -1.0, 0.0),
            age: 0.5,
        },
    ];
    scene.get_mut(trail).unwrap().add(tr);

    let settings = RenderSettings {
        tonemap: TonemapMode::None,
        gamma_correction: false,
        vignette: 0.0,
        sun_glow: 0.0,
        shadows_enabled: false,
        ..RenderSettings::default()
    };
    let img = render_scene(&scene, cam, 128, 128, &settings);
    let bg = Color::from_rgb8(8, 12, 24);
    let lit = img.count_pixels_different_from(bg, 0.05);
    assert!(
        lit > 80,
        "line and trail ribbons should be visible, lit pixels = {lit}"
    );
    // Line at world y=+1 maps to screen y = 64 - (1/5)*64 ~= 51.2; sample near the center.
    let on_line = img.pixel(64, 51);
    assert!(
        on_line.r > 0.6 && on_line.g > 0.6 && on_line.b > 0.6,
        "line pixel {on_line:?}"
    );
    // Trail at world y=-1 maps to screen y ~= 76.8; green dominates.
    let mut green_found = false;
    for y in 70..84 {
        for x in 30..98 {
            let c = img.pixel(x, y);
            if c.g > 0.2 && c.g > c.r * 1.3 && c.g > c.b * 1.3 {
                green_found = true;
            }
        }
    }
    assert!(green_found, "trail ribbon should draw green pixels");
    assert!(img
        .pixels
        .iter()
        .all(|c| c.r.is_finite() && c.g.is_finite() && c.b.is_finite()));
}
