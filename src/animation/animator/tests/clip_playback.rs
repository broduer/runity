use super::*;
use crate::animation::clip::QuatKey;
use crate::math::Quat;

fn channel_clip(
    name: &str,
    duration: f32,
    looped: bool,
    pos_x: (f32, f32),
    yaw: (f32, f32),
    scale: (f32, f32),
) -> AnimationClip {
    let mut clip = AnimationClip::new(name).with_looped(looped);
    clip.tracks.push(AnimationTrack::position(
        "",
        vec![
            Vec3Key::linear(0.0, Vec3::new(pos_x.0, 0.0, 0.0)),
            Vec3Key::linear(duration, Vec3::new(pos_x.1, 0.0, 0.0)),
        ],
    ));
    clip.tracks.push(AnimationTrack::rotation(
        "",
        vec![
            QuatKey::linear(0.0, Quat::from_euler(Vec3::new(0.0, yaw.0, 0.0))),
            QuatKey::linear(duration, Quat::from_euler(Vec3::new(0.0, yaw.1, 0.0))),
        ],
    ));
    clip.tracks.push(AnimationTrack::scale(
        "",
        vec![
            Vec3Key::linear(0.0, Vec3::splat(scale.0)),
            Vec3Key::linear(duration, Vec3::splat(scale.1)),
        ],
    ));
    clip
}

fn yaw(quat: Quat) -> f32 {
    quat.euler_angles().y
}

fn yaw_error(actual: f32, expected: f32) -> f32 {
    let mut delta = (actual - expected).rem_euclid(360.0);
    if delta > 180.0 {
        delta -= 360.0;
    }
    delta.abs()
}

#[test]
fn clip_sampling_drives_position_rotation_and_scale_tracks() {
    let mut scene = Scene::new("sampling");
    let root = scene.create_game_object("Root");
    let clip = channel_clip("Move", 2.0, false, (0.0, 10.0), (0.0, 90.0), (1.0, 3.0));
    let mut animator = Animator::from_clip(clip);
    assert_eq!(animator.current_clip(), Some("Move"));
    assert!(animator.clip("Move").is_some());

    step_animator(&mut animator, &mut scene, root, 1.0);
    assert!((scene.local_position(root).x - 5.0).abs() < 1e-4);
    assert!(yaw_error(yaw(scene.local_rotation(root)), 45.0) < 0.5);
    assert!((scene.local_scale(root).x - 2.0).abs() < 1e-4);
    assert!((animator.current_clip_time() - 1.0).abs() < 1e-4);

    // A non-looping clip clamps at its duration and holds the last sampled values.
    step_animator(&mut animator, &mut scene, root, 5.0);
    assert!((animator.current_clip_time() - 2.0).abs() < 1e-4);
    assert!((scene.local_position(root).x - 10.0).abs() < 1e-4);
    assert!(yaw_error(yaw(scene.local_rotation(root)), 90.0) < 0.5);
    assert!((scene.local_scale(root).x - 3.0).abs() < 1e-4);
}

#[test]
fn looped_clip_wraps_time_pose_and_events() {
    let mut scene = Scene::new("loop");
    let root = scene.create_game_object("Root");
    let mut clip = channel_clip("Loop", 1.0, true, (0.0, 10.0), (0.0, 90.0), (1.0, 3.0));
    clip.add_event(AnimationEvent::new(0.5, "Ping"));
    let mut animator = Animator::from_clip(clip);

    let events = step_animator(&mut animator, &mut scene, root, 0.6);
    assert!(events.iter().any(|event| event.function == "Ping"));
    assert!((animator.current_clip_time() - 0.6).abs() < 1e-4);
    assert!((scene.local_position(root).x - 6.0).abs() < 1e-4);

    // Crossing the loop point wraps the clock, and the 0.5 s event fires again when the new
    // loop reaches it.
    let events = step_animator(&mut animator, &mut scene, root, 0.9);
    assert!(
        events.iter().any(|event| event.function == "Ping"),
        "Ping should fire again after wrap: {events:?}"
    );
    assert!((animator.current_clip_time() - 0.5).abs() < 1e-4);
    assert!((scene.local_position(root).x - 5.0).abs() < 1e-4);
    assert!(yaw_error(yaw(scene.local_rotation(root)), 45.0) < 0.5);
    assert!((scene.local_scale(root).x - 2.0).abs() < 1e-4);

    // Advancing exactly to the end wraps back to time zero.
    step_animator(&mut animator, &mut scene, root, 0.5);
    assert!(animator.current_clip_time().abs() < 1e-4);
    assert!(scene.local_position(root).x.abs() < 1e-4);
    assert_eq!(animator.current_clip(), Some("Loop"));
}

#[test]
fn speed_scales_clip_time_and_can_pause() {
    let mut scene = Scene::new("speed");
    let root = scene.create_game_object("Root");
    let mut animator = Animator::from_clip(move_clip("Run", 10.0, 1.0, false));
    animator.set_speed(2.0);

    step_animator(&mut animator, &mut scene, root, 0.25);
    assert!((animator.current_clip_time() - 0.5).abs() < 1e-4);
    assert!((scene.local_position(root).x - 5.0).abs() < 1e-4);

    // Zero, negative finite and non-finite speeds pause playback.
    animator.set_speed(0.0);
    step_animator(&mut animator, &mut scene, root, 0.5);
    assert!((animator.current_clip_time() - 0.5).abs() < 1e-4);
    assert!((scene.local_position(root).x - 5.0).abs() < 1e-4);
    animator.set_speed(-4.0);
    step_animator(&mut animator, &mut scene, root, 0.5);
    assert!((animator.current_clip_time() - 0.5).abs() < 1e-4);
    animator.set_speed(f32::NAN);
    step_animator(&mut animator, &mut scene, root, 0.5);
    assert!((animator.current_clip_time() - 0.5).abs() < 1e-4);

    // Half speed advances half as far.
    animator.set_speed(0.5);
    step_animator(&mut animator, &mut scene, root, 0.4);
    assert!((animator.current_clip_time() - 0.7).abs() < 1e-4);
    assert!((scene.local_position(root).x - 7.0).abs() < 1e-4);
}

#[test]
fn crossfade_blends_clips_across_position_rotation_and_scale() {
    let mut scene = Scene::new("crossfade");
    let root = scene.create_game_object("Root");
    let idle = channel_clip("Idle", 1.0, false, (0.0, 10.0), (0.0, 90.0), (1.0, 3.0));
    let run = channel_clip(
        "Run",
        1.0,
        false,
        (100.0, 120.0),
        (180.0, 180.0),
        (4.0, 6.0),
    );
    let mut animator = Animator::from_clips([idle, run]);

    step_animator(&mut animator, &mut scene, root, 0.25);
    assert_eq!(animator.current_clip(), Some("Idle"));
    assert!((scene.local_position(root).x - 2.5).abs() < 1e-4);

    assert!(animator.crossfade_to_clip("Run", 0.5));
    assert_eq!(animator.current_clip(), Some("Run"));
    assert!(animator.is_clip_crossfading());
    assert!(animator.is_crossfading());

    // After 0.25 s: outgoing Idle is at 0.5 (x=5, yaw=45, scale=2) and incoming Run is at
    // 0.25 (x=105, yaw=180, scale=4.5). Halfway blending gives x=55, yaw=112.5, scale=3.25.
    step_animator(&mut animator, &mut scene, root, 0.25);
    assert!((scene.local_position(root).x - 55.0).abs() < 1e-3);
    assert!(yaw_error(yaw(scene.local_rotation(root)), 112.5) < 0.5);
    assert!((scene.local_scale(root).x - 3.25).abs() < 1e-4);
    assert!(animator.is_clip_crossfading());

    // The next 0.25 s completes the 0.5 s crossfade and leaves only the incoming clip pose.
    step_animator(&mut animator, &mut scene, root, 0.25);
    assert!(!animator.is_clip_crossfading());
    assert!(!animator.is_crossfading());
    assert_eq!(animator.current_clip(), Some("Run"));
    assert!((animator.current_clip_time() - 0.5).abs() < 1e-4);
    assert!((scene.local_position(root).x - 110.0).abs() < 1e-4);
    assert!(yaw_error(yaw(scene.local_rotation(root)), 180.0) < 0.5);
    assert!((scene.local_scale(root).x - 5.0).abs() < 1e-4);
}

#[test]
fn missing_clip_is_ignored_and_keeps_playback_state() {
    let mut scene = Scene::new("missing");
    let root = scene.create_game_object("Root");
    let mut animator = Animator::from_clip(move_clip("Walk", 10.0, 1.0, true));
    step_animator(&mut animator, &mut scene, root, 0.25);
    assert!((animator.current_clip_time() - 0.25).abs() < 1e-4);

    assert!(!animator.play_clip("DoesNotExist"));
    assert_eq!(animator.current_clip(), Some("Walk"));
    assert!(!animator.crossfade_to_clip("DoesNotExist", 0.5));
    assert_eq!(animator.current_clip(), Some("Walk"));
    assert!(!animator.is_clip_crossfading());
    assert!((animator.current_clip_time() - 0.25).abs() < 1e-4);

    step_animator(&mut animator, &mut scene, root, 0.25);
    assert!((animator.current_clip_time() - 0.5).abs() < 1e-4);
    assert!((scene.local_position(root).x - 5.0).abs() < 1e-4);

    // A missing start clip in a controller animator does not panic or move the object.
    let mut empty_controller = Animator::new(AnimatorController::new("Empty"));
    empty_controller.add_clip(move_clip("Walk", 10.0, 1.0, true));
    empty_controller.start_clip = Some("MissingStart".to_string());
    let events = step_animator(&mut empty_controller, &mut scene, root, 0.25);
    assert!(events.is_empty());
    assert_eq!(empty_controller.current_clip(), None);
}

#[test]
fn empty_clip_plays_safely_without_changing_the_pose() {
    let mut scene = Scene::new("empty");
    let root = scene.create_game_object("Root");
    scene.set_local_position(root, Vec3::new(1.0, 2.0, 3.0));
    scene.set_local_rotation(root, Quat::from_euler(Vec3::new(0.0, 30.0, 0.0)));
    scene.set_local_scale(root, Vec3::new(2.0, 2.0, 2.0));
    let empty = AnimationClip::new("Empty");
    assert_eq!(empty.duration(), 0.0);
    assert!(empty.tracks.is_empty());
    let mut animator = Animator::from_clip(empty);
    assert_eq!(animator.current_clip(), Some("Empty"));
    assert!(animator.play_clip("Empty"));

    let events = step_animator(&mut animator, &mut scene, root, 0.5);
    assert!(events.is_empty());
    assert_eq!(animator.current_clip(), Some("Empty"));
    assert_eq!(animator.current_clip_time(), 0.0);
    assert_eq!(scene.local_position(root), Vec3::new(1.0, 2.0, 3.0));
    assert!((yaw(scene.local_rotation(root)) - 30.0).abs() < 0.5);
    assert_eq!(scene.local_scale(root), Vec3::new(2.0, 2.0, 2.0));

    step_animator(&mut animator, &mut scene, root, 5.0);
    assert_eq!(animator.current_clip_time(), 0.0);
    assert_eq!(scene.local_position(root), Vec3::new(1.0, 2.0, 3.0));
}

#[test]
fn crossfade_finish_samples_outgoing_only_tracks_at_final_time() {
    let mut scene = Scene::new("outgoing");
    let root = scene.create_game_object("Root");
    let child = scene.create_child(root, "Child").unwrap();
    let mut outgoing = AnimationClip::new("Outgoing");
    outgoing.add_track(AnimationTrack::position(
        "",
        vec![
            Vec3Key::linear(0.0, Vec3::ZERO),
            Vec3Key::linear(1.0, Vec3::new(10.0, 0.0, 0.0)),
        ],
    ));
    let mut incoming = AnimationClip::new("Incoming");
    incoming.add_track(AnimationTrack::position(
        "Child",
        vec![
            Vec3Key::linear(0.0, Vec3::new(100.0, 0.0, 0.0)),
            Vec3Key::linear(1.0, Vec3::new(120.0, 0.0, 0.0)),
        ],
    ));
    let mut animator = Animator::from_clips([outgoing, incoming]);
    step_animator(&mut animator, &mut scene, root, 0.25);
    assert!((scene.local_position(root).x - 2.5).abs() < 1e-4);

    assert!(animator.crossfade_to_clip("Incoming", 0.5));
    step_animator(&mut animator, &mut scene, root, 0.25);
    assert!(animator.is_clip_crossfading());
    assert!((scene.local_position(root).x - 5.0).abs() < 1e-4);
    assert!((scene.local_position(child).x - 52.5).abs() < 1e-3);

    // At the finishing step the outgoing-only root track is evaluated at 0.75 s (x=7.5)
    // instead of freezing at its previous 0.5 s value.
    step_animator(&mut animator, &mut scene, root, 0.25);
    assert!(!animator.is_clip_crossfading());
    assert_eq!(animator.current_clip(), Some("Incoming"));
    assert!((scene.local_position(root).x - 7.5).abs() < 1e-3);
    assert!((scene.local_position(child).x - 110.0).abs() < 1e-3);
}

#[test]
fn playing_clip_clears_inactive_controller_crossfade() {
    use crate::animation::animator::{
        AnimatorCondition, AnimatorController, AnimatorParameter, AnimatorState, AnimatorTransition,
    };

    let mut controller = AnimatorController::new("Controller");
    controller.add_parameter(AnimatorParameter::trigger("go"));
    controller.add_state(AnimatorState::new(
        "Idle",
        Some(move_clip("Idle", 0.0, 1.0, true)),
    ));
    controller.add_state(AnimatorState::new(
        "Walk",
        Some(move_clip("Walk", 10.0, 1.0, true)),
    ));
    controller.add_transition(
        "Idle",
        AnimatorTransition::new("Walk")
            .with_condition(AnimatorCondition::if_set("go"))
            .with_duration(0.5),
    );
    let mut animator = Animator::new(controller);
    animator.add_clip_named("Clip", move_clip("Clip", 5.0, 1.0, true));
    let mut scene = Scene::new("clear");
    let root = scene.create_game_object("Root");

    animator.set_trigger("go");
    step_animator(&mut animator, &mut scene, root, 0.25);
    assert_eq!(animator.current_state(), "Walk");
    assert!(animator.is_transitioning());

    assert!(animator.play_clip("Clip"));
    assert!(!animator.is_transitioning());
    assert!(!animator.is_crossfading());
    assert!(!animator.is_clip_crossfading());
    step_animator(&mut animator, &mut scene, root, 0.25);
    assert_eq!(animator.current_clip(), Some("Clip"));
    assert!((scene.local_position(root).x - 1.25).abs() < 1e-3);

    // Stopping direct playback resumes the controller without a stale transition.
    assert!(animator.stop_clip());
    assert!(!animator.is_transitioning());
    assert!(!animator.is_crossfading());
    step_animator(&mut animator, &mut scene, root, 0.5);
    assert_eq!(animator.current_state(), "Walk");
    assert!(!animator.is_transitioning());
}
