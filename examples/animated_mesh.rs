//! Animates an imported OBJ mesh with an external base clip plus a masked layer clip, walks a
//! character from a root-motion clip applied through ECS fixed steps, and writes a frame image.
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

    // The layered clip drives only rotation. It sits above the base clip with weight 0.5, so
    // its twist blends with the base yaw while the base position and scale tracks stay intact.
    let mut twist = AnimationClip::new("ImportedLayerTwist").with_looped(true);
    twist.add_track(AnimationTrack::rotation(
        "",
        vec![
            QuatKey::smooth(0.0, Quat::from_euler(Vec3::ZERO)),
            QuatKey::smooth(0.5, Quat::from_euler(Vec3::new(0.0, 45.0, 0.0))),
            QuatKey::smooth(1.0, Quat::from_euler(Vec3::ZERO)),
        ],
    ));
    let layer_clip_path = out_dir.join("imported_layer.clip.json");
    save_animation_clip(&twist, &layer_clip_path)?;

    // The scene references the imported mesh, the base clip, and the layer clip by asset path.
    let mesh_path = root.join("tests/fixtures/obj/cube.obj");
    let mut scene = Scene::new("AnimatedMeshScene");
    let object = scene.create_game_object("Animated Imported Cube");
    {
        let obj = scene.get_mut(object).unwrap();
        obj.add(ExternalMesh::new(
            mesh_path.to_string_lossy().replace('\\', "/"),
        ));
        obj.add(ExternalAnimationClip::new("imported_bob.clip.json"));
        obj.add(
            ExternalAnimationClip::new("imported_layer.clip.json")
                .with_name("ImportedLayerTwist")
                .with_play_on_load(false),
        );
        let mut animator = Animator::new(AnimatorController::new("LayeredClipPlayer"));
        animator.add_layer(
            AnimationLayer::new("TwistLayer", "ImportedLayerTwist")
                .with_mask([""])
                .with_weight(0.5),
        );
        obj.add(animator);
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
    let loaded_layer = loaded_animator
        .layer("TwistLayer")
        .ok_or_else(|| "TwistLayer missing after scene load".to_string())?;
    println!(
        "loaded base clip '{}' on imported mesh, current clip = {:?}",
        loaded_animator
            .clip("ImportedBob")
            .map(|clip| clip.name.as_str())
            .unwrap_or("missing"),
        loaded_animator.current_clip()
    );
    println!(
        "loaded layer '{}' with clip '{}', weight {:.2}, mask {:?}",
        loaded_layer.name, loaded_layer.clip, loaded_layer.weight, loaded_layer.mask
    );

    let mut engine = Engine::with_scene(loaded);
    let camera = engine.create_camera();
    engine.scene.set_position(camera, Vec3::new(2.4, 1.6, -4.5));
    engine
        .scene
        .look_at(camera, Vec3::new(0.0, 0.6, 0.0), Vec3::UP);
    let sun = engine.create_light();
    engine
        .scene
        .set_euler_angles(sun, Vec3::new(48.0, 150.0, 0.0));

    // A second character walks along +X from a looping root-motion clip. An ECS FixedUpdate
    // system applies the extracted motion through character_move so the capsule stays on the
    // ground plane and collides with physics colliders.
    let ground = engine.create_primitive(Primitive::Plane, "Ground");
    engine.scene.get_mut(ground).unwrap().add(Collider::plane());
    let mut walk = AnimationClip::new("Walk").with_looped(true);
    walk.add_track(AnimationTrack::position(
        "",
        vec![
            Vec3Key::linear(0.0, Vec3::ZERO),
            Vec3Key::linear(1.0, Vec3::new(1.25, 0.0, 0.0)),
        ],
    ));
    walk.add_track(AnimationTrack::position(
        "WalkerBody",
        vec![
            Vec3Key::linear(0.0, Vec3::new(0.0, -1.0, 0.0)),
            Vec3Key::linear(0.5, Vec3::new(0.0, -0.88, 0.0)),
            Vec3Key::linear(1.0, Vec3::new(0.0, -1.0, 0.0)),
        ],
    ));
    // The root is the capsule center at y = 1.0. The capsule mesh spans local y 0..1, so the
    // visual child is scaled by 2 and moved down by 1 to span y = 0..2 above the ground plane.
    let walker = engine.scene.create_game_object("Walker");
    engine.scene.set_position(walker, Vec3::new(-1.5, 1.0, 0.0));
    let walker_body = engine.create_primitive(Primitive::Capsule, "WalkerBody");
    if !engine.scene.set_parent(walker_body, Some(walker), false) {
        return Err("could not parent walking character body".to_string());
    }
    engine
        .scene
        .set_local_position(walker_body, Vec3::new(0.0, -1.0, 0.0));
    engine
        .scene
        .set_local_scale(walker_body, Vec3::new(1.0, 2.0, 1.0));
    {
        let object = engine.scene.get_mut(walker).unwrap();
        object.add(CharacterController::new(0.5, 2.0));
        let mut walker_animator = Animator::from_clip(walk);
        walker_animator.set_root_motion(true);
        object.add(walker_animator);
    }
    let walker_ecs = engine.ecs.spawn();
    if !engine.link_ecs_entity(walker_ecs, walker) {
        return Err("could not link walking character to ECS".to_string());
    }
    engine
        .ecs
        .add_named_system(STAGE_FIXED_UPDATE, "walker_root_motion", move |world| {
            if let Some(commands) = world.resource_mut::<AnimationCommands>() {
                commands.apply_root_motion(walker_ecs);
            }
        });

    // 2 s clip run for 2.4 s: the 2 s loop wraps and playback continues at 0.4 s. The walker
    // clip loops every second, so the character walks 3 units along +X over the same run.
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
    let layer = animator
        .layer("TwistLayer")
        .ok_or_else(|| "TwistLayer missing after update".to_string())?;
    println!(
        "clip {} at {:.2}s with layer '{}' (weight {:.2}): pos=({:.2}, {:.2}, {:.2}), yaw={:.1}, scale={:.2}",
        animator.current_clip().unwrap_or("none"),
        animator.current_clip_time(),
        layer.name,
        layer.weight,
        position.x,
        position.y,
        position.z,
        rotation.y,
        scale.x
    );
    // Base-only yaw at 0.4 s is 8.8 degrees; the 0.5-weight twist layer raises it above 10.
    if animator.current_clip() != Some("ImportedBob")
        || animator.current_clip_time() >= 1.0
        || position.y <= 0.01
        || rotation.y <= 10.0
        || layer.weight != 0.5
    {
        return Err("imported mesh did not animate, loop, or blend its layer clip".to_string());
    }

    let walker_animator = engine
        .scene
        .get(walker)
        .and_then(|obj| obj.get::<Animator>())
        .ok_or_else(|| "walker Animator missing after update".to_string())?;
    let walker_position = engine.scene.local_position(walker);
    let walker_body_position = engine.scene.local_position(walker_body);
    let walker_grounded = engine
        .scene
        .get(walker)
        .and_then(|object| object.get::<CharacterController>())
        .is_some_and(|controller| controller.is_grounded);
    let walker_ecs_position = engine
        .ecs
        .get::<Transform>(walker_ecs)
        .map(|transform| transform.local_position)
        .ok_or_else(|| "walker ECS Transform missing after update".to_string())?;
    println!(
        "walker clip '{}' at {:.2}s with root motion from ECS: pos=({:.2}, {:.2}, {:.2}), body y={:.2}, grounded={}, ecs x={:.2}",
        walker_animator.current_clip().unwrap_or("none"),
        walker_animator.current_clip_time(),
        walker_position.x,
        walker_position.y,
        walker_position.z,
        walker_body_position.y,
        walker_grounded,
        walker_ecs_position.x
    );
    if !walker_animator.is_root_motion_enabled()
        || walker_position.x < 1.0
        || (walker_position.y - 1.0).abs() > 0.1
        || !walker_grounded
        || walker_body_position.y <= -0.97
        || (walker_ecs_position.x - walker_position.x).abs() > 1e-2
    {
        return Err(
            "walking character did not move grounded from its root-motion clip".to_string(),
        );
    }

    let image = engine.render(640, 400)?;
    let frame_path = root.join("target/animated_mesh.png");
    image.save_png(&frame_path)?;
    println!("wrote {}", frame_path.display());
    Ok(())
}
