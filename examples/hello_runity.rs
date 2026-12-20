//! Minimal Runity example: build a small lit scene, simulate it for a second, and save a frame.
//!
//! Run with: `cargo run --example hello_runity`

use runity::prelude::*;

fn main() -> Result<(), String> {
    let mut engine = Engine::new();

    // Camera.
    let camera = engine.create_camera();
    engine.scene.set_position(camera, Vec3::new(4.0, 3.0, -6.5));
    engine
        .scene
        .look_at(camera, Vec3::new(0.0, 0.8, 0.0), Vec3::UP);

    // Sun with shadows.
    let sun = engine.create_light();
    engine
        .scene
        .set_euler_angles(sun, Vec3::new(50.0, 150.0, 0.0));

    // Ground.
    let ground = engine.create_primitive(Primitive::Plane, "Ground");
    engine.scene.set_scale(ground, Vec3::new(1.6, 1.0, 1.6));
    engine.scene.get_mut(ground).unwrap().add(Collider::plane());

    // A falling, spinning cube.
    let cube = engine.create_primitive(Primitive::Cube, "Falling Cube");
    engine.scene.set_position(cube, Vec3::new(0.0, 3.0, 0.0));
    {
        let obj = engine.scene.get_mut(cube).unwrap();
        obj.add(Rigidbody::dynamic(1.0));
        obj.add(Collider::box_collider(Vec3::ONE));
    }

    // A gold torus and a toon capsule as set dressing.
    let torus = engine.create_primitive(Primitive::Torus, "Gold Torus");
    engine.scene.set_position(torus, Vec3::new(1.7, 0.4, 0.9));
    engine.scene.set_scale(torus, Vec3::splat(0.5));
    let capsule = engine.create_primitive(Primitive::Capsule, "Capsule");
    engine
        .scene
        .set_position(capsule, Vec3::new(-1.5, 1.0, 0.4));

    // Simulate 1.2 seconds at 60 FPS: the cube falls and comes to rest on the ground.
    engine.run_for(1.2, 1.0 / 60.0);
    println!(
        "cube rest height = {:.2}, simulated {:.2}s, {} objects",
        engine.scene.position(cube).y,
        engine.time.time,
        engine.scene.object_count()
    );

    // Render a frame and save it as PNG.
    let image = engine.render(640, 400)?;
    image.save_png("target/hello_runity.png")?;
    println!("wrote target/hello_runity.png");
    Ok(())
}
