use super::*;
use crate::animation::clip::QuatKey;
use crate::math::Quat;

fn stride_clip(looped: bool) -> AnimationClip {
    let mut clip = AnimationClip::new("Stride").with_looped(looped);
    clip.add_track(AnimationTrack::position(
        "",
        vec![
            Vec3Key::linear(0.0, Vec3::ZERO),
            Vec3Key::linear(1.0, Vec3::new(10.0, 0.0, 0.0)),
        ],
    ));
    clip.add_track(AnimationTrack::rotation(
        "",
        vec![
            QuatKey::linear(0.0, Quat::IDENTITY),
            QuatKey::linear(1.0, Quat::from_euler(Vec3::new(0.0, 90.0, 0.0))),
        ],
    ));
    clip.add_track(AnimationTrack::scale(
        "",
        vec![
            Vec3Key::linear(0.0, Vec3::ONE),
            Vec3Key::linear(1.0, Vec3::splat(2.0)),
        ],
    ));
    clip.add_track(AnimationTrack::position(
        "Child",
        vec![
            Vec3Key::linear(0.0, Vec3::ZERO),
            Vec3Key::linear(1.0, Vec3::new(4.0, 0.0, 0.0)),
        ],
    ));
    clip
}

fn rotation_angle(q: Quat) -> f32 {
    q.angle(Quat::IDENTITY)
}

fn move_turn_clip(name: &str, distance: f32, yaw: f32) -> AnimationClip {
    let mut clip = move_clip(name, distance, 1.0, true);
    clip.add_track(AnimationTrack::rotation(
        "",
        vec![
            QuatKey::linear(0.0, Quat::IDENTITY),
            QuatKey::linear(1.0, Quat::from_euler(Vec3::new(0.0, yaw, 0.0))),
        ],
    ));
    clip
}

#[test]
fn root_motion_offset_over_a_loop() {
    let clip = stride_clip(true);
    assert!(clip.has_root_track());

    let half = clip.extract_root_motion(0.0, 0.5);
    assert!((half.position.x - 5.0).abs() < 1e-4);
    assert!((rotation_angle(half.rotation) - 45.0).abs() < 0.5);

    // Crossing the loop point adds the end of the loop and the start of the next loop
    // (2.5 + 2.5) without subtracting the end-to-start reset jump.
    let wrapped = clip.extract_root_motion(0.75, 1.25);
    assert!((wrapped.position.x - 5.0).abs() < 1e-3);
    assert!((rotation_angle(wrapped.rotation) - 45.0).abs() < 0.5);

    // Two full loops contribute twice the root displacement.
    let two_loops = clip.extract_root_motion(0.0, 2.0);
    assert!((two_loops.position.x - 20.0).abs() < 1e-3);
    assert!((rotation_angle(two_loops.rotation) - 180.0).abs() < 0.5);

    let (position, rotation) = half.apply_to(Vec3::new(1.0, 0.0, 0.0), Quat::IDENTITY);
    assert!((position.x - 6.0).abs() < 1e-3);
    assert!((rotation.angle(Quat::IDENTITY) - 45.0).abs() < 0.5);

    // The animator strips root tracks from the pose and exposes the extracted offset.
    let mut scene = Scene::new("root_motion");
    let root = scene.create_game_object("Root");
    let child = scene.create_child(root, "Child").unwrap();
    scene.set_local_position(root, Vec3::new(1.0, 2.0, 3.0));
    let mut animator = Animator::from_clip(stride_clip(true));
    animator.set_root_motion(true);
    assert!(animator.is_root_motion_enabled());

    step_animator(&mut animator, &mut scene, root, 0.25);
    assert_eq!(scene.local_position(root), Vec3::new(1.0, 2.0, 3.0));
    assert!(scene.local_rotation(root).angle(Quat::IDENTITY) < 1e-3);
    assert!((scene.local_scale(root).x - 1.25).abs() < 1e-4);
    assert!((scene.local_position(child).x - 1.0).abs() < 1e-4);
    assert!((animator.current_clip_time() - 0.25).abs() < 1e-4);
    assert!((animator.root_motion_delta().position.x - 2.5).abs() < 1e-4);
    assert!((rotation_angle(animator.root_motion_delta().rotation) - 22.5).abs() < 0.5);
    assert!((animator.total_root_motion().position.x - 2.5).abs() < 1e-4);

    // A 1.0 s step from 0.25 s wraps the clip: delta is a full loop (10), total is 12.5.
    step_animator(&mut animator, &mut scene, root, 1.0);
    assert!((animator.current_clip_time() - 0.25).abs() < 1e-4);
    assert_eq!(scene.local_position(root), Vec3::new(1.0, 2.0, 3.0));
    assert!(scene.local_rotation(root).angle(Quat::IDENTITY) < 1e-3);
    assert!((scene.local_scale(root).x - 1.25).abs() < 1e-4);
    assert!((scene.local_position(child).x - 1.0).abs() < 1e-4);
    assert!((animator.root_motion_delta().position.x - 10.0).abs() < 1e-3);
    assert!((rotation_angle(animator.root_motion_delta().rotation) - 90.0).abs() < 0.5);
    assert!((animator.total_root_motion().position.x - 12.5).abs() < 1e-3);

    let taken = animator.take_root_motion();
    assert!((taken.position.x - 12.5).abs() < 1e-3);
    assert!(animator.total_root_motion().is_zero());
    assert!(animator.root_motion_delta().is_zero());
    step_animator(&mut animator, &mut scene, root, 0.25);
    assert!((animator.total_root_motion().position.x - 2.5).abs() < 1e-4);
}

#[test]
fn clip_with_no_root_track_extracts_zero_and_keeps_child_pose() {
    let mut clip = AnimationClip::new("ArmSwing").with_looped(true);
    clip.add_track(AnimationTrack::position(
        "Child",
        vec![
            Vec3Key::linear(0.0, Vec3::ZERO),
            Vec3Key::linear(1.0, Vec3::new(4.0, 0.0, 0.0)),
        ],
    ));
    assert!(!clip.has_root_track());
    assert!(clip.extract_root_motion(0.0, 1.0).is_zero());
    assert!(clip.extract_root_motion(0.0, 5.0).is_zero());

    let mut scene = Scene::new("no_root");
    let root = scene.create_game_object("Root");
    let child = scene.create_child(root, "Child").unwrap();
    scene.set_local_position(root, Vec3::new(2.0, 0.0, 0.0));
    let mut animator = Animator::from_clip(clip);
    animator.set_root_motion(true);
    step_animator(&mut animator, &mut scene, root, 0.5);

    assert!((scene.local_position(child).x - 2.0).abs() < 1e-4);
    assert_eq!(scene.local_position(root), Vec3::new(2.0, 0.0, 0.0));
    assert!(animator.root_motion_delta().is_zero());
    assert!(animator.total_root_motion().is_zero());
}

#[test]
fn non_looping_root_motion_clamps_at_the_end_and_resets() {
    let clip = stride_clip(false);
    let partial = clip.extract_root_motion(0.25, 0.75);
    assert!((partial.position.x - 5.0).abs() < 1e-4);
    let clamped = clip.extract_root_motion(0.5, 5.0);
    assert!((clamped.position.x - 5.0).abs() < 1e-4);
    assert!(clip.extract_root_motion(1.5, 2.0).is_zero());

    let mut scene = Scene::new("non_loop");
    let root = scene.create_game_object("Root");
    let child = scene.create_child(root, "Child").unwrap();
    let mut animator = Animator::from_clip(stride_clip(false));
    animator.set_root_motion(true);
    step_animator(&mut animator, &mut scene, root, 0.5);
    assert!((animator.total_root_motion().position.x - 5.0).abs() < 1e-4);
    step_animator(&mut animator, &mut scene, root, 1.0);
    assert!((animator.current_clip_time() - 1.0).abs() < 1e-4);
    assert!((animator.total_root_motion().position.x - 10.0).abs() < 1e-3);
    assert!((scene.local_position(child).x - 4.0).abs() < 1e-4);
    step_animator(&mut animator, &mut scene, root, 0.5);
    assert!((animator.root_motion_delta().position.x).abs() < 1e-4);
    assert!((animator.total_root_motion().position.x - 10.0).abs() < 1e-3);

    animator.reset_root_motion();
    assert!(animator.total_root_motion().is_zero());
    assert!(animator.root_motion_delta().is_zero());
    assert!(animator.is_root_motion_enabled());
}

#[test]
fn named_root_paths_and_euler_tracks_extract_and_strip() {
    let mut clip = AnimationClip::new("NamedRoot").with_looped(true);
    clip.add_track(AnimationTrack::position(
        "Hero",
        vec![
            Vec3Key::linear(0.0, Vec3::ZERO),
            Vec3Key::linear(1.0, Vec3::new(10.0, 0.0, 0.0)),
        ],
    ));
    clip.add_track(AnimationTrack::euler(
        "Hero",
        vec![
            Vec3Key::linear(0.0, Vec3::ZERO),
            Vec3Key::linear(1.0, Vec3::new(0.0, 90.0, 0.0)),
        ],
    ));
    assert!(!clip.has_root_track());
    assert!(clip.extract_root_motion(0.0, 0.5).is_zero());
    assert!(clip.has_root_track_named("Hero"));
    assert!(!clip.has_root_track_named("Other"));

    let half = clip.extract_root_motion_named("Hero", 0.0, 0.5);
    assert!((half.position.x - 5.0).abs() < 1e-4);
    assert!((rotation_angle(half.rotation) - 45.0).abs() < 0.5);
    let wrapped = clip.extract_root_motion_named("Hero", 0.75, 1.25);
    assert!((wrapped.position.x - 5.0).abs() < 1e-3);
    assert!((rotation_angle(wrapped.rotation) - 45.0).abs() < 0.5);

    let mut scene = Scene::new("named_root");
    let root = scene.create_game_object("Hero");
    scene.set_local_position(root, Vec3::new(1.0, 2.0, 3.0));
    let mut animator = Animator::from_clip(clip);
    animator.set_root_motion(true);
    step_animator(&mut animator, &mut scene, root, 0.25);
    assert_eq!(scene.local_position(root), Vec3::new(1.0, 2.0, 3.0));
    assert!(scene.local_rotation(root).angle(Quat::IDENTITY) < 1e-3);
    assert!((animator.root_motion_delta().position.x - 2.5).abs() < 1e-4);
    assert!((rotation_angle(animator.root_motion_delta().rotation) - 22.5).abs() < 0.5);
}

#[test]
fn crossfade_blends_outgoing_and_incoming_root_motion() {
    let mut scene = Scene::new("crossfade_root");
    let root = scene.create_game_object("Root");
    scene.set_local_position(root, Vec3::new(1.0, 0.0, 0.0));
    let mut outgoing = AnimationClip::new("Out");
    outgoing.add_track(AnimationTrack::position(
        "",
        vec![
            Vec3Key::linear(0.0, Vec3::ZERO),
            Vec3Key::linear(1.0, Vec3::new(10.0, 0.0, 0.0)),
        ],
    ));
    outgoing.add_track(AnimationTrack::rotation(
        "",
        vec![
            QuatKey::linear(0.0, Quat::IDENTITY),
            QuatKey::linear(1.0, Quat::from_euler(Vec3::new(0.0, 10.0, 0.0))),
        ],
    ));
    let mut incoming = AnimationClip::new("In");
    incoming.add_track(AnimationTrack::position(
        "",
        vec![
            Vec3Key::linear(0.0, Vec3::ZERO),
            Vec3Key::linear(1.0, Vec3::new(20.0, 0.0, 0.0)),
        ],
    ));
    incoming.add_track(AnimationTrack::rotation(
        "",
        vec![
            QuatKey::linear(0.0, Quat::IDENTITY),
            QuatKey::linear(1.0, Quat::from_euler(Vec3::new(0.0, 20.0, 0.0))),
        ],
    ));
    let mut animator = Animator::from_clips([outgoing, incoming]);
    animator.set_root_motion(true);

    step_animator(&mut animator, &mut scene, root, 0.25);
    assert!((animator.total_root_motion().position.x - 2.5).abs() < 1e-4);
    assert!((rotation_angle(animator.total_root_motion().rotation) - 2.5).abs() < 0.2);
    assert!(animator.crossfade_to_clip("In", 1.0));
    assert!(animator.total_root_motion().is_zero());

    // At alpha 0.25: outgoing delta 2.5, incoming delta 5 -> blended 3.125 for position and
    // rotation.
    step_animator(&mut animator, &mut scene, root, 0.25);
    assert_eq!(scene.local_position(root), Vec3::new(1.0, 0.0, 0.0));
    assert!(scene.local_rotation(root).angle(Quat::IDENTITY) < 1e-3);
    assert!((animator.root_motion_delta().position.x - 3.125).abs() < 1e-3);
    assert!((rotation_angle(animator.root_motion_delta().rotation) - 3.125).abs() < 0.2);
    assert!((animator.total_root_motion().position.x - 3.125).abs() < 1e-3);
    assert!((rotation_angle(animator.total_root_motion().rotation) - 3.125).abs() < 0.2);

    // At alpha 1: outgoing delta 5, incoming delta 15 (0.25 s to the 1.0 s clip end) -> only
    // the incoming 15 remains.
    step_animator(&mut animator, &mut scene, root, 1.0);
    assert!(!animator.is_clip_crossfading());
    assert_eq!(scene.local_position(root), Vec3::new(1.0, 0.0, 0.0));
    assert!(scene.local_rotation(root).angle(Quat::IDENTITY) < 1e-3);
    assert!((animator.root_motion_delta().position.x - 15.0).abs() < 1e-3);
    assert!((rotation_angle(animator.root_motion_delta().rotation) - 15.0).abs() < 0.3);
    assert!((animator.total_root_motion().position.x - 18.125).abs() < 1e-3);
    assert!((rotation_angle(animator.total_root_motion().rotation) - 18.125).abs() < 0.3);
}

#[test]
fn state_machine_root_motion_extracts_and_strips() {
    let mut controller = AnimatorController::new("Locomotion");
    controller.add_state(AnimatorState::new("Walk", Some(stride_clip(true))));
    let mut animator = Animator::new(controller);
    animator.set_root_motion(true);

    let mut scene = Scene::new("state_root");
    let root = scene.create_game_object("Root");
    let child = scene.create_child(root, "Child").unwrap();
    scene.set_local_position(root, Vec3::new(1.0, 2.0, 3.0));

    step_animator(&mut animator, &mut scene, root, 0.25);
    assert_eq!(animator.current_state(), "Walk");
    assert_eq!(scene.local_position(root), Vec3::new(1.0, 2.0, 3.0));
    assert!(scene.local_rotation(root).angle(Quat::IDENTITY) < 1e-3);
    assert!((scene.local_scale(root).x - 1.25).abs() < 1e-4);
    assert!((scene.local_position(child).x - 1.0).abs() < 1e-4);
    assert!((animator.root_motion_delta().position.x - 2.5).abs() < 1e-4);
    assert!((rotation_angle(animator.root_motion_delta().rotation) - 22.5).abs() < 0.5);
    assert!((animator.total_root_motion().position.x - 2.5).abs() < 1e-4);

    // A full-loop step wraps the state clip: delta 10, total 12.5, root pose stays stripped.
    step_animator(&mut animator, &mut scene, root, 1.0);
    assert_eq!(animator.current_state(), "Walk");
    assert_eq!(scene.local_position(root), Vec3::new(1.0, 2.0, 3.0));
    assert!(scene.local_rotation(root).angle(Quat::IDENTITY) < 1e-3);
    assert!((scene.local_scale(root).x - 1.25).abs() < 1e-4);
    assert!((scene.local_position(child).x - 1.0).abs() < 1e-4);
    assert!((animator.root_motion_delta().position.x - 10.0).abs() < 1e-3);
    assert!((rotation_angle(animator.root_motion_delta().rotation) - 90.0).abs() < 0.5);
    assert!((animator.total_root_motion().position.x - 12.5).abs() < 1e-3);
}

#[test]
fn state_machine_transition_blends_root_motion() {
    let mut controller = AnimatorController::new("Locomotion");
    controller.add_parameter(AnimatorParameter::bool("run", false));
    controller.add_parameter(AnimatorParameter::bool("halt", false));
    controller.add_state(AnimatorState::new(
        "Walk",
        Some(move_turn_clip("Walk", 10.0, 10.0)),
    ));
    controller.add_state(AnimatorState::new(
        "Run",
        Some(move_turn_clip("Run", 20.0, 20.0)),
    ));
    let mut idle_clip = AnimationClip::new("Idle");
    idle_clip.add_track(AnimationTrack::position(
        "",
        vec![Vec3Key::linear(0.0, Vec3::new(5.0, 0.0, 0.0))],
    ));
    controller.add_state(AnimatorState::new("Idle", Some(idle_clip)));
    controller.add_transition(
        "Walk",
        AnimatorTransition::new("Run")
            .with_condition(AnimatorCondition::if_set("run"))
            .with_duration(1.0),
    );
    controller.add_transition(
        "Run",
        AnimatorTransition::new("Idle").with_condition(AnimatorCondition::if_set("halt")),
    );
    let mut animator = Animator::new(controller);
    animator.set_root_motion(true);

    let mut scene = Scene::new("state_transition_root");
    let root = scene.create_game_object("Root");
    scene.set_local_position(root, Vec3::new(1.0, 0.0, 0.0));

    step_animator(&mut animator, &mut scene, root, 0.25);
    assert_eq!(animator.current_state(), "Walk");
    assert!((animator.total_root_motion().position.x - 2.5).abs() < 1e-4);
    assert!((rotation_angle(animator.total_root_motion().rotation) - 2.5).abs() < 0.2);
    assert_eq!(scene.local_position(root), Vec3::new(1.0, 0.0, 0.0));
    assert!(scene.local_rotation(root).angle(Quat::IDENTITY) < 1e-3);

    // Trigger Walk -> Run with a 1 s crossfade. The trigger frame still extracts Walk motion.
    animator.set_bool("run", true);
    step_animator(&mut animator, &mut scene, root, 0.25);
    assert_eq!(animator.current_state(), "Run");
    assert!(animator.is_transitioning());
    assert!((animator.root_motion_delta().position.x - 2.5).abs() < 1e-4);
    assert!((rotation_angle(animator.root_motion_delta().rotation) - 2.5).abs() < 0.2);
    assert!((animator.total_root_motion().position.x - 5.0).abs() < 1e-4);
    assert!((rotation_angle(animator.total_root_motion().rotation) - 5.0).abs() < 0.2);
    assert_eq!(scene.local_position(root), Vec3::new(1.0, 0.0, 0.0));

    // At alpha 0.25: outgoing Walk delta 2.5, incoming Run delta 5 -> 3.125.
    step_animator(&mut animator, &mut scene, root, 0.25);
    assert!(animator.is_transitioning());
    assert!((animator.root_motion_delta().position.x - 3.125).abs() < 1e-3);
    assert!((rotation_angle(animator.root_motion_delta().rotation) - 3.125).abs() < 0.2);
    assert!((animator.total_root_motion().position.x - 8.125).abs() < 1e-3);
    assert!((rotation_angle(animator.total_root_motion().rotation) - 8.125).abs() < 0.3);
    assert_eq!(scene.local_position(root), Vec3::new(1.0, 0.0, 0.0));
    assert!(scene.local_rotation(root).angle(Quat::IDENTITY) < 1e-3);

    // At alpha 1: Run contributes 20 and Walk 10, so only the incoming Run delta remains.
    step_animator(&mut animator, &mut scene, root, 1.0);
    assert_eq!(animator.current_state(), "Run");
    assert!(!animator.is_transitioning());
    assert!((animator.root_motion_delta().position.x - 20.0).abs() < 1e-3);
    assert!((rotation_angle(animator.root_motion_delta().rotation) - 20.0).abs() < 0.3);
    assert!((animator.total_root_motion().position.x - 28.125).abs() < 1e-3);
    assert!((rotation_angle(animator.total_root_motion().rotation) - 28.125).abs() < 0.5);
    assert_eq!(scene.local_position(root), Vec3::new(1.0, 0.0, 0.0));
    assert!(scene.local_rotation(root).angle(Quat::IDENTITY) < 1e-3);

    // Instant Run -> Idle evaluates the destination root track at zero but still strips it.
    animator.set_bool("halt", true);
    step_animator(&mut animator, &mut scene, root, 0.1);
    assert_eq!(animator.current_state(), "Idle");
    assert!((animator.total_root_motion().position.x - 30.125).abs() < 1e-3);
    assert!((rotation_angle(animator.total_root_motion().rotation) - 30.125).abs() < 0.5);
    assert_eq!(scene.local_position(root), Vec3::new(1.0, 0.0, 0.0));
    assert!(scene.local_rotation(root).angle(Quat::IDENTITY) < 1e-3);
    step_animator(&mut animator, &mut scene, root, 0.1);
    assert_eq!(scene.local_position(root), Vec3::new(1.0, 0.0, 0.0));
    assert!(animator.root_motion_delta().is_zero());
}

#[test]
fn tiny_root_motion_is_queued_and_sliced() {
    let mut clip = AnimationClip::new("Tiny").with_looped(true);
    clip.add_track(AnimationTrack::position(
        "",
        vec![
            Vec3Key::linear(0.0, Vec3::ZERO),
            Vec3Key::linear(1.0, Vec3::new(0.0004, 0.0, 0.0)),
        ],
    ));
    clip.add_track(AnimationTrack::rotation(
        "",
        vec![
            QuatKey::linear(0.0, Quat::IDENTITY),
            QuatKey::linear(1.0, Quat::from_euler(Vec3::new(0.0, 0.1, 0.0))),
        ],
    ));
    let mut scene = Scene::new("tiny_root");
    let root = scene.create_game_object("Root");
    let mut animator = Animator::from_clip(clip);
    animator.set_root_motion(true);

    step_animator(&mut animator, &mut scene, root, 0.001);
    let delta = animator.root_motion_delta();
    let quaternion_offset =
        delta.rotation.x.abs() + delta.rotation.y.abs() + delta.rotation.z.abs();
    assert!(delta.position.x > 0.0 && delta.position.x < 1e-6);
    assert!(quaternion_offset > 0.0);
    assert!(delta.is_zero(), "tiny delta is below the tolerance helper");
    assert!(delta.has_motion());
    assert!(animator.root_motion_pending_time > 0.0);

    let slice = animator.take_root_motion_slice(0.001);
    let slice_offset = slice.rotation.x.abs() + slice.rotation.y.abs() + slice.rotation.z.abs();
    assert!((slice.position.x - delta.position.x).abs() < 1e-10);
    assert!(slice_offset > 0.0);
    assert!(!animator.total_root_motion().has_motion());
    assert_eq!(animator.root_motion_pending_time, 0.0);
    assert!(animator.take_root_motion_slice(0.001).is_zero());
}

#[test]
fn slice_guards_and_clear_paths_reset_pending_time() {
    let mut scene = Scene::new("root_guards");
    let root = scene.create_game_object("Root");
    let mut animator = Animator::from_clip(stride_clip(true));
    animator.add_clip_named("Other", stride_clip(true));
    animator.set_root_motion(true);

    {
        let mut queue_one_frame = |animator: &mut Animator| {
            step_animator(animator, &mut scene, root, 0.25);
            assert!((animator.total_root_motion().position.x - 2.5).abs() < 1e-4);
        };

        queue_one_frame(&mut animator);
        assert!(animator.take_root_motion_slice(0.0).is_zero());
        assert!(animator.take_root_motion_slice(-0.125).is_zero());
        assert!(animator.take_root_motion_slice(f32::NAN).is_zero());
        assert!((animator.total_root_motion().position.x - 2.5).abs() < 1e-4);
        animator.root_motion_pending_time = f32::NAN;
        let slice = animator.take_root_motion_slice(0.125);
        assert!((slice.position.x - 2.5).abs() < 1e-4);
        assert!(!animator.total_root_motion().has_motion());
        assert_eq!(animator.root_motion_pending_time, 0.0);

        queue_one_frame(&mut animator);
        assert!(animator.play_clip("Other"));
        assert!(animator.take_root_motion_slice(0.125).is_zero());

        queue_one_frame(&mut animator);
        assert!(animator.crossfade_to_clip("Stride", 1.0));
        assert!(animator.take_root_motion_slice(0.125).is_zero());

        queue_one_frame(&mut animator);
        assert!(animator.stop_clip());
        assert!(animator.take_root_motion_slice(0.125).is_zero());

        assert!(animator.play_clip("Stride"));
        queue_one_frame(&mut animator);
        animator.set_root_motion(false);
        assert!(animator.take_root_motion_slice(0.125).is_zero());

        animator.set_root_motion(true);
        queue_one_frame(&mut animator);
        let taken = animator.take_root_motion();
        assert!((taken.position.x - 2.5).abs() < 1e-4);
        assert!(animator.take_root_motion_slice(0.125).is_zero());

        assert!(animator.play_clip("Other"));
        queue_one_frame(&mut animator);
        assert!(animator.remove_clip("Other").is_some());
        assert!(animator.take_root_motion_slice(0.125).is_zero());

        assert!(animator.play_clip("Stride"));
        queue_one_frame(&mut animator);
        animator.reset_root_motion();
        assert!(animator.take_root_motion_slice(0.125).is_zero());
    }
}
