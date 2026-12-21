//! Benchmark comparing the broad phase against an all-pairs scan on large 3D and 2D levels.
//!
//! Run with: `cargo run --release --example physics_benchmark`

use std::time::Instant;

use runity::core::Scene;
use runity::math::{Vec2, Vec3};
use runity::physics::*;

const GRID_3D: i32 = 30;
const GRID_2D: i32 = 40;
const STEPS: usize = 5;
const RUNS: usize = 3;

/// A large 3D level with `GRID_3D^2` kinematic boxes on a 2-unit grid.
/// Boxes are spaced apart, so exact narrow phase finds no contacts; all-pairs still tests every
/// pair while sweep-and-prune rejects far pairs using bounds. Kinematic bodies avoid the terrain
/// ground-contact scan, keeping the benchmark focused on pair filtering.
fn scene_3d() -> Scene {
    let mut scene = Scene::new("broad-phase-bench-3d");
    for gz in 0..GRID_3D {
        for gx in 0..GRID_3D {
            let entity = scene.create_game_object("Box");
            scene.set_position(entity, Vec3::new(gx as f32 * 2.0, 0.5, gz as f32 * 2.0));
            let mut rb = Rigidbody::dynamic(1.0);
            rb.use_gravity = false;
            rb.is_kinematic = true;
            let obj = scene.get_mut(entity).unwrap();
            obj.add(rb);
            obj.add(Collider::box_collider(Vec3::splat(0.5)));
        }
    }
    scene
}

/// A large 2D level with `GRID_2D^2` dynamic circles on a 2-unit grid, with gravity disabled.
fn scene_2d() -> Scene {
    let mut scene = Scene::new("broad-phase-bench-2d");
    for gy in 0..GRID_2D {
        for gx in 0..GRID_2D {
            let entity = scene.create_game_object("Circle");
            scene.set_position(entity, Vec3::new(gx as f32 * 2.0, gy as f32 * 2.0, 0.0));
            let mut rb = Rigidbody2D::dynamic(1.0);
            rb.gravity_scale = 0.0;
            let obj = scene.get_mut(entity).unwrap();
            obj.add(rb);
            obj.add(Collider2D::circle(0.4));
        }
    }
    scene
}

fn bench_3d(broad_phase: bool) -> f64 {
    let mut scene = scene_3d();
    let mut settings = PhysicsSettings::default();
    settings.gravity = Vec3::ZERO;
    settings.broad_phase = broad_phase;
    let mut runtime = PhysicsRuntime::default();
    // Warm up caches and branch prediction.
    step_physics(&mut scene, &settings, &mut runtime, 1.0 / 60.0);
    let start = Instant::now();
    for _ in 0..STEPS {
        step_physics(&mut scene, &settings, &mut runtime, 1.0 / 60.0);
    }
    start.elapsed().as_secs_f64() * 1000.0 / STEPS as f64
}

fn bench_2d(broad_phase: bool) -> f64 {
    let mut scene = scene_2d();
    let mut settings = Physics2DSettings::default();
    settings.gravity = Vec2::ZERO;
    settings.broad_phase = broad_phase;
    let mut runtime = Physics2DRuntime::default();
    step_physics2d(&mut scene, &settings, &mut runtime, 1.0 / 60.0);
    let start = Instant::now();
    for _ in 0..STEPS {
        step_physics2d(&mut scene, &settings, &mut runtime, 1.0 / 60.0);
    }
    start.elapsed().as_secs_f64() * 1000.0 / STEPS as f64
}

fn best_ms(mut run: impl FnMut() -> f64) -> f64 {
    (0..RUNS).map(|_| run()).fold(f64::INFINITY, f64::min)
}

fn main() {
    let boxes = (GRID_3D * GRID_3D) as usize;
    let circles = (GRID_2D * GRID_2D) as usize;

    let on_3d = best_ms(|| bench_3d(true));
    let off_3d = best_ms(|| bench_3d(false));
    println!("3D: {boxes} kinematic boxes, {STEPS} steps, best of {RUNS} runs (ms/step)");
    println!("  broad phase on : {on_3d:.3} ms/step");
    println!("  broad phase off: {off_3d:.3} ms/step");
    println!("  speedup        : {:.1}x", off_3d / on_3d.max(1e-9));

    let on_2d = best_ms(|| bench_2d(true));
    let off_2d = best_ms(|| bench_2d(false));
    println!("2D: {circles} dynamic circles, {STEPS} steps, best of {RUNS} runs (ms/step)");
    println!("  broad phase on : {on_2d:.3} ms/step");
    println!("  broad phase off: {off_2d:.3} ms/step");
    println!("  speedup        : {:.1}x", off_2d / on_2d.max(1e-9));
}
