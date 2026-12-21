//! Animates an imported OBJ mesh with an external animation clip and writes a frame image.
//!
//! Run with: `cargo run --example animated_mesh`

use std::path::PathBuf;

use runity::animation::{AnimationTrack, QuatKey, Vec3Key};
use runity::prelude::*;

fn main() -> Result<(), String> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let out_dir = root.join("target/animated_mesh");
    std::fs::create_dir_all(&out_dir)
        .map_err(|e| format!("cannot create output directory: {e}"))?;

    // A looping clip with position, rotation and scale tracks.
    let mut clip = AnimationClip::new("ImportedBob").with_looped(true);
    clip.add_track(AnimationTrack::position(
        "",
        vec![
            Vec3Key::smooth(0.0, Vec3::new(0.0, 0.0, 0.0)),
            Vec3Key::smooth(1.0, Vec3::new(0.0, 0.55, 0.0)),
            Vec3Key::smooth(2.0, Vec3::new(0.0, 0.0, 0.0)),
        ],
    ));
    clip.add_track(AnimationTrack::rotation(
        "",
        vec![
            QuatKey::smooth(0.0, Quat::from_euler(Vec3::ZERO)),
            QuatKey::smooth(1.0, Quat::from_euler(Vec3::new(0.0, 25.0, 0.0))),
            QuatKey::smooth(2.0, Quat::from_euler(Vec3::ZERO)),
        ],
    ));
    clip.add_track(AnimationTrack::scale(
        "",
        vec![
            Vec3Key::smooth(0.0, Vec3::splat(1.0)),
            Vec3Key::smooth(1.0, Vec3::splat(1.25)),
            Vec3Key::smooth(2.0, Vec3::splat(1.0)),
        ],
    ));
    let clip_path = out_dir.join("imported_bob.clip.json");
    save_animation_clip(&clip, &clip_path)?;

    // The scene references the imported mesh and the external clip by asset path.
    let mesh_path = root.join("tests/fixtures/obj/cube.obj");
    let mut scene = Scene::new("AnimatedMeshScene");
    let object = scene.create_game_object("Animated Imported Cube");
    {
        let obj = scene.get_mut(object).unwrap();
        obj.add(ExternalMesh::new(
            mesh_path.to_string_lossy().replace('\\', "/"),
        ));
        obj.add(ExternalAnimationClip::new("imported_bob.clip.json"));
    }
    let scene_path = out_dir.join("scene.scene.json");
    scene.save(&scene_path)?;

    // Loading the scene resolves both references: the OBJ becomes a MeshFilter/MeshRenderer and
    // the clip becomes an Animator that starts playing on the first update.
    let loaded = Scene::load(&scene_path)?;
    let loaded_object = loaded
        .find_game_object("Animated Imported Cube")
        .ok_or_else(|| "scene object missing after load".to_string())?;
    let loaded_animator = loaded
        .get(loaded_object)
        .and_then(|obj| obj.get::<Animator>())
        .ok_or_else(|| "external clip did not attach an Animator".to_string())?;
    println!(
        "loaded clip '{}' on imported mesh, current clip = {:?}",
        loaded_animator
            .clip("ImportedBob")
            .map(|clip| clip.name.as_str())
            .unwrap_or("missing"),
        loaded_animator.current_clip()
    );

    let mut engine = Engine::with_scene(loaded);
    let camera = engine.create_camera();
    engine.scene.set_position(camera, Vec3::new(1.6, 1.2, -3.0));
    engine
        .scene
        .look_at(camera, Vec3::new(0.0, 0.45, 0.0), Vec3::UP);
    let sun = engine.create_light();
    engine
        .scene
        .set_euler_angles(sun, Vec3::new(48.0, 150.0, 0.0));

    // 2 s clip run for 2.4 s: the 2 s loop wraps and playback continues at 0.4 s.
    engine.run_for(2.4, 1.0 / 60.0);

    let object = engine
        .scene
        .find_game_object("Animated Imported Cube")
        .ok_or_else(|| "scene object missing after update".to_string())?;
    let animator = engine
        .scene
        .get(object)
        .and_then(|obj| obj.get::<Animator>())
        .ok_or_else(|| "Animator missing after update".to_string())?;
    let position = engine.scene.local_position(object);
    let rotation = engine.scene.local_euler_angles(object);
    let scale = engine.scene.local_scale(object);
    println!(
        "clip {} at {:.2}s: pos=({:.2}, {:.2}, {:.2}), yaw={:.1}, scale={:.2}",
        animator.current_clip().unwrap_or("none"),
        animator.current_clip_time(),
        position.x,
        position.y,
        position.z,
        rotation.y,
        scale.x
    );
    if animator.current_clip() != Some("ImportedBob")
        || animator.current_clip_time() >= 1.0
        || position.y <= 0.01
    {
        return Err("imported mesh did not animate or loop from its external clip".to_string());
    }

    let image = engine.render(640, 400)?;
    let frame_path = root.join("target/animated_mesh.png");
    image.save_png(&frame_path)?;
    println!("wrote {}", frame_path.display());
    Ok(())
}
