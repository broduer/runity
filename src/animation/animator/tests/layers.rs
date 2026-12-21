use super::*;
use crate::animation::clip::QuatKey;
use crate::animation::layers::AnimationLayer;
use crate::math::Quat;

fn static_pose_clip(name: &str, x: f32, yaw_deg: Option<f32>) -> AnimationClip {
    let mut clip = AnimationClip::new(name);
    clip.add_track(AnimationTrack::position(
        "",
        vec![Vec3Key::linear(0.0, Vec3::new(x, 0.0, 0.0))],
    ));
    if let Some(yaw) = yaw_deg {
        clip.add_track(AnimationTrack::rotation(
            "",
            vec![QuatKey::linear(
                0.0,
                Quat::from_euler(Vec3::new(0.0, yaw, 0.0)),
            )],
        ));
    }
    clip
}

fn moving_root_clip(name: &str, distance: f32) -> AnimationClip {
    let mut clip = AnimationClip::new(name).with_looped(true);
    clip.add_track(AnimationTrack::position(
        "",
        vec![
            Vec3Key::linear(0.0, Vec3::ZERO),
            Vec3Key::linear(1.0, Vec3::new(distance, 0.0, 0.0)),
        ],
    ));
    clip
}

fn yaw_error(actual: f32, expected: f32) -> f32 {
    let mut delta = (actual - expected).rem_euclid(360.0);
    if delta > 180.0 {
        delta -= 360.0;
    }
    delta.abs()
}

#[test]
fn mask_filters_layer_tracks_to_named_paths() {
    let mut scene = Scene::new("mask");
    let root = scene.create_game_object("Root");
    let child = scene.create_child(root, "Child").unwrap();
    let other = scene.create_child(root, "Other").unwrap();

    let mut base = AnimationClip::new("Base");
    base.add_track(AnimationTrack::position(
        "",
        vec![Vec3Key::linear(0.0, Vec3::ZERO)],
    ));
    base.add_track(AnimationTrack::position(
        "Child",
        vec![Vec3Key::linear(0.0, Vec3::ZERO)],
    ));
    base.add_track(AnimationTrack::position(
        "Other",
        vec![Vec3Key::linear(0.0, Vec3::ZERO)],
    ));

    let mut layer_clip = AnimationClip::new("Layer");
    layer_clip.add_track(AnimationTrack::position(
        "",
        vec![Vec3Key::linear(0.0, Vec3::new(50.0, 0.0, 0.0))],
    ));
    layer_clip.add_track(AnimationTrack::position(
        "Child",
        vec![Vec3Key::linear(0.0, Vec3::new(20.0, 0.0, 0.0))],
    ));
    layer_clip.add_track(AnimationTrack::position(
        "Other",
        vec![Vec3Key::linear(0.0, Vec3::new(30.0, 0.0, 0.0))],
    ));

    let mut animator = Animator::from_clips([base, layer_clip]);
    animator.add_layer(AnimationLayer::new("ArmLayer", "Layer").with_mask(["Child"]));
    step_animator(&mut animator, &mut scene, root, 0.1);

    assert!(
        scene.local_position(root).x.abs() < 1e-4,
        "root track is masked out"
    );
    assert!((scene.local_position(child).x - 20.0).abs() < 1e-4);
    assert!(
        scene.local_position(other).x.abs() < 1e-4,
        "other track is masked out"
    );
}

#[test]
fn layer_weight_blends_across_stacked_layers() {
    let mut scene = Scene::new("weights");
    let root = scene.create_game_object("Root");
    let base = static_pose_clip("Base", 0.0, Some(0.0));
    let first = static_pose_clip("FirstClip", 10.0, Some(20.0));
    let second = static_pose_clip("SecondClip", 20.0, Some(60.0));
    let mut animator = Animator::from_clips([base, first, second]);
    animator.add_layer(AnimationLayer::new("First", "FirstClip").with_weight(0.5));
    animator.add_layer(AnimationLayer::new("Second", "SecondClip").with_weight(0.5));

    // Base 0 -> First 50% of 10 = 5 -> Second 50% of 20 = 12.5 (layer order matters).
    step_animator(&mut animator, &mut scene, root, 0.1);
    assert!((scene.local_position(root).x - 12.5).abs() < 1e-4);
    assert!(yaw_error(scene.local_euler_angles(root).y, 35.0) < 0.5);

    // Weight zero turns a layer off; an unknown layer name is ignored.
    assert!(animator.set_layer_weight("First", 0.0));
    assert!(!animator.set_layer_weight("Missing", 1.0));
    step_animator(&mut animator, &mut scene, root, 0.1);
    assert!((scene.local_position(root).x - 10.0).abs() < 1e-4);
    assert!(yaw_error(scene.local_euler_angles(root).y, 30.0) < 0.5);

    // Weight one fully overrides lower layers for channels the layer drives.
    assert!(animator.set_layer_weight("Second", 1.0));
    step_animator(&mut animator, &mut scene, root, 0.1);
    assert!((scene.local_position(root).x - 20.0).abs() < 1e-4);
    assert!(yaw_error(scene.local_euler_angles(root).y, 60.0) < 0.5);

    // Disabling the top layer leaves only the enabled lower pose.
    assert!(animator.set_layer_weight("First", 0.5));
    assert!(animator.set_layer_enabled("Second", false));
    assert!(!animator.set_layer_enabled("Missing", true));
    step_animator(&mut animator, &mut scene, root, 0.1);
    assert!((scene.local_position(root).x - 5.0).abs() < 1e-4);
    assert!(yaw_error(scene.local_euler_angles(root).y, 10.0) < 0.5);
}

#[test]
fn masked_path_that_does_not_exist_is_ignored() {
    let mut scene = Scene::new("missing_mask");
    let root = scene.create_game_object("Root");
    let child = scene.create_child(root, "Child").unwrap();

    let mut base = AnimationClip::new("Base");
    base.add_track(AnimationTrack::position(
        "",
        vec![Vec3Key::linear(0.0, Vec3::ZERO)],
    ));
    base.add_track(AnimationTrack::position(
        "Child",
        vec![Vec3Key::linear(0.0, Vec3::ZERO)],
    ));

    let mut layer_clip = AnimationClip::new("Wave").with_looped(true);
    for path in ["", "Child", "Ghost"] {
        layer_clip.add_track(AnimationTrack::position(
            path,
            vec![
                Vec3Key::linear(0.0, Vec3::ZERO),
                Vec3Key::linear(1.0, Vec3::new(100.0, 0.0, 0.0)),
            ],
        ));
    }

    let mut animator = Animator::from_clips([base, layer_clip]);
    animator.add_layer(AnimationLayer::new("GhostMask", "Wave").with_mask(["Missing/Path"]));
    step_animator(&mut animator, &mut scene, root, 0.5);
    assert!(scene.local_position(root).x.abs() < 1e-4);
    assert!(scene.local_position(child).x.abs() < 1e-4);
    assert!((animator.layer_time("GhostMask").unwrap() - 0.5).abs() < 1e-4);

    // A mask with one missing path and one existing path still drives the existing path.
    animator.add_layer(AnimationLayer::new("GhostMask", "Wave").with_mask([
        "Missing/Path",
        "Child",
        "Ghost",
    ]));
    step_animator(&mut animator, &mut scene, root, 0.5);
    assert!(
        scene.local_position(root).x.abs() < 1e-4,
        "root is not masked in"
    );
    assert!((scene.local_position(child).x - 50.0).abs() < 1e-3);
    assert!((animator.layer_time("GhostMask").unwrap() - 0.5).abs() < 1e-4);
}

#[test]
fn layer_speed_and_events_follow_the_layer_clock() {
    let mut scene = Scene::new("layer_speed");
    let root = scene.create_game_object("Root");
    let base = static_pose_clip("Base", 0.0, None);
    let mut wave = AnimationClip::new("Wave").with_looped(true);
    wave.add_track(AnimationTrack::position(
        "",
        vec![
            Vec3Key::linear(0.0, Vec3::ZERO),
            Vec3Key::linear(1.0, Vec3::new(10.0, 0.0, 0.0)),
        ],
    ));
    wave.add_event(AnimationEvent::new(0.5, "Beat"));
    let mut animator = Animator::from_clips([base, wave]);
    animator.add_layer(
        AnimationLayer::new("Fast", "Wave")
            .with_weight(1.0)
            .with_speed(2.0),
    );

    let events = step_animator(&mut animator, &mut scene, root, 0.25);
    assert!((animator.layer_time("Fast").unwrap() - 0.5).abs() < 1e-4);
    assert!((scene.local_position(root).x - 5.0).abs() < 1e-4);
    assert!(events.iter().any(|event| event.function == "Beat"));

    // Speed zero pauses the layer clock and its events while the layer still holds its pose.
    animator.layer_mut("Fast").unwrap().set_speed(0.0);
    let events = step_animator(&mut animator, &mut scene, root, 0.5);
    assert!((animator.layer_time("Fast").unwrap() - 0.5).abs() < 1e-4);
    assert!((scene.local_position(root).x - 5.0).abs() < 1e-4);
    assert!(events.is_empty());
}

#[test]
fn layers_do_not_redrive_root_motion_tracks() {
    let mut scene = Scene::new("layer_root_motion");
    let root = scene.create_game_object("Root");
    let child = scene.create_child(root, "Child").unwrap();
    scene.set_local_position(root, Vec3::new(1.0, 2.0, 3.0));
    let base = moving_root_clip("Base", 10.0);
    let mut layer_clip = moving_root_clip("Upper", 100.0);
    layer_clip.add_track(AnimationTrack::position(
        "Child",
        vec![
            Vec3Key::linear(0.0, Vec3::ZERO),
            Vec3Key::linear(1.0, Vec3::new(20.0, 0.0, 0.0)),
        ],
    ));
    let mut animator = Animator::from_clips([base, layer_clip]);
    animator.add_layer(
        AnimationLayer::new("RootLayer", "Upper")
            .with_mask(["", "Child"])
            .with_weight(1.0),
    );
    animator.set_root_motion(true);

    step_animator(&mut animator, &mut scene, root, 0.25);
    // Both the base and the layer root position tracks are stripped; only the Child is layered.
    assert_eq!(scene.local_position(root), Vec3::new(1.0, 2.0, 3.0));
    assert!((scene.local_position(child).x - 5.0).abs() < 1e-4);
    assert!((animator.root_motion_delta().position.x - 2.5).abs() < 1e-4);
    assert!((animator.total_root_motion().position.x - 2.5).abs() < 1e-4);
}

#[test]
fn layers_apply_over_controller_state_pose() {
    let mut controller = crate::animation::animator::AnimatorController::new("BaseController");
    controller.add_state(crate::animation::animator::AnimatorState::new(
        "Base",
        Some(moving_root_clip("BaseClip", 10.0)),
    ));
    let mut animator = Animator::new(controller);
    animator.add_clip_named("UpperClip", moving_root_clip("UpperClip", 20.0));
    animator.add_layer(AnimationLayer::new("Upper", "UpperClip").with_weight(0.5));
    let mut scene = Scene::new("controller_layer");
    let root = scene.create_game_object("Root");

    step_animator(&mut animator, &mut scene, root, 0.25);
    assert_eq!(animator.current_state(), "Base");
    assert!((animator.layer_time("Upper").unwrap() - 0.25).abs() < 1e-4);
    // Base state pose x=2.5, layer pose x=5, weight 0.5 -> 3.75.
    assert!((scene.local_position(root).x - 3.75).abs() < 1e-4);
}

#[test]
fn layer_mut_rename_and_clip_swap_reset_clock() {
    let mut scene = Scene::new("layer_clock");
    let root = scene.create_game_object("Root");
    let base = static_pose_clip("Base", 0.0, None);
    let a = moving_root_clip("A", 10.0);
    let b = moving_root_clip("B", 20.0);
    let mut animator = Animator::from_clips([base, a, b]);
    animator.add_layer(AnimationLayer::new("First", "A").with_weight(1.0));

    step_animator(&mut animator, &mut scene, root, 0.25);
    assert!((animator.layer_time("First").unwrap() - 0.25).abs() < 1e-4);
    assert!((scene.local_position(root).x - 2.5).abs() < 1e-4);

    animator.layer_mut("First").unwrap().name = "Renamed".to_string();
    assert_eq!(animator.layer_time("First"), None);
    assert_eq!(animator.layer_time("Renamed"), None);
    step_animator(&mut animator, &mut scene, root, 0.25);
    assert_eq!(animator.layer_time("First"), None);
    assert!((animator.layer_time("Renamed").unwrap() - 0.25).abs() < 1e-4);
    assert!((scene.local_position(root).x - 2.5).abs() < 1e-4);

    animator.layer_mut("Renamed").unwrap().clip = "B".to_string();
    assert_eq!(animator.layer_time("Renamed"), None);
    step_animator(&mut animator, &mut scene, root, 0.25);
    assert!((animator.layer_time("Renamed").unwrap() - 0.25).abs() < 1e-4);
    assert!((scene.local_position(root).x - 5.0).abs() < 1e-4);
}

#[test]
fn layer_api_clamps_values_and_round_trips_through_json() {
    let mut animator = Animator::new(AnimatorController::new("Layers"));
    animator.add_clip_named("Base", static_pose_clip("Base", 0.0, None));
    animator.add_clip_named("Upper", static_pose_clip("Upper", 10.0, None));
    animator.add_layer(
        AnimationLayer::new("", "Upper")
            .with_mask(["Child"])
            .with_weight(2.0)
            .with_speed(-3.0)
            .with_enabled(false),
    );
    let layer = animator
        .layer("Layer")
        .expect("empty layer name becomes Layer");
    assert_eq!(layer.clip, "Upper");
    assert_eq!(layer.weight, 1.0);
    assert_eq!(layer.speed, 0.0);
    assert!(!layer.enabled);
    assert!(animator.set_layer_weight("Layer", 0.25));
    assert_eq!(animator.layer("Layer").unwrap().weight, 0.25);
    assert!(animator.set_layer_speed("Layer", 2.0));
    assert_eq!(animator.layer("Layer").unwrap().speed, 2.0);
    assert!(!animator.set_layer_speed("Missing", 2.0));
    animator.set_root_motion(true);

    let json = serde_json::to_string(&animator).unwrap();
    let mut loaded: Animator = serde_json::from_str(&json).unwrap();
    assert_eq!(loaded.layers, animator.layers);
    assert!(loaded.is_root_motion_enabled());
    assert_eq!(loaded.layer_time("Layer"), None);
    assert_eq!(loaded.clip("Upper").unwrap().name, "Upper");

    assert!(loaded.remove_layer("Layer").is_some());
    assert!(loaded.remove_layer("Layer").is_none());
    loaded.add_layer(AnimationLayer::new("Temporary", "Upper"));
    loaded.clear_layers();
    assert!(loaded.layers.is_empty());
}
