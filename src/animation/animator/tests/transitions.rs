use super::*;

#[test]
fn bool_and_trigger_transitions_with_crossfade() {
    let mut controller = AnimatorController::new("Test");
    controller.add_parameter(AnimatorParameter::bool("walk", false));
    controller.add_parameter(AnimatorParameter::trigger("jump"));
    let idle = AnimatorState::new("Idle", Some(move_clip("Idle", 0.0, 1.0, true)));
    let walk = AnimatorState::new("Walk", Some(move_clip("Walk", 10.0, 1.0, true)));
    let jump = AnimatorState::new("Jump", Some(move_clip("Jump", 20.0, 0.5, false)));
    controller.add_state(idle);
    controller.add_state(walk);
    controller.add_state(jump);
    controller.add_transition(
        "Idle",
        AnimatorTransition::new("Walk").with_condition(AnimatorCondition::if_set("walk")),
    );
    controller.add_transition(
        "Walk",
        AnimatorTransition::new("Idle").with_condition(AnimatorCondition::if_not_set("walk")),
    );
    controller.add_transition(
        "Idle",
        AnimatorTransition::new("Jump")
            .with_condition(AnimatorCondition::if_set("jump"))
            .with_duration(0.2),
    );
    controller.add_transition("Jump", AnimatorTransition::new("Idle").with_exit_time(0.9));

    let mut scene = Scene::new("anim");
    let root = scene.create_game_object("Root");
    let mut animator = Animator::new(controller);
    scene.get_mut(root).unwrap().add(animator.clone());

    let events = step_animator(&mut animator, &mut scene, root, 0.1);
    assert!(events.is_empty());
    assert_eq!(animator.current_state(), "Idle");

    animator.set_bool("walk", true);
    step_animator(&mut animator, &mut scene, root, 0.1);
    assert_eq!(animator.current_state(), "Walk");
    // Walk now plays and advances x.
    step_animator(&mut animator, &mut scene, root, 0.5);
    assert!(
        (scene.position(root).x - 5.0).abs() < 0.2,
        "Walk x={}",
        scene.position(root).x
    );

    animator.set_bool("walk", false);
    step_animator(&mut animator, &mut scene, root, 0.1);
    assert_eq!(animator.current_state(), "Idle");

    // Trigger jump with a crossfade: state switches immediately, pose blends over 0.2s.
    animator.set_trigger("jump");
    step_animator(&mut animator, &mut scene, root, 0.05);
    assert_eq!(animator.current_state(), "Jump");
    assert!(animator.is_transitioning());
    animate_jump_crossfade(&mut animator, &mut scene, root);
    // Jump time is now 0.25 of its 0.5s clip (normalized 0.5 < exit time 0.9).
    step_animator(&mut animator, &mut scene, root, 0.1);
    assert_eq!(animator.current_state(), "Jump");
    assert!(
        (scene.position(root).x - 14.0).abs() < 0.3,
        "Jump at t=0.35, x={}",
        scene.position(root).x
    );
    step_animator(&mut animator, &mut scene, root, 0.09);
    assert_eq!(
        animator.current_state(),
        "Jump",
        "normalized 0.88 is still below exit time 0.9"
    );
    // Crossing normalized exit time 0.9 fires Jump -> Idle.
    step_animator(&mut animator, &mut scene, root, 0.03);
    assert_eq!(animator.current_state(), "Idle");
    assert!(
        scene.position(root).x.abs() < 0.2,
        "Idle pose resets x, got {}",
        scene.position(root).x
    );
}

#[test]
fn float_condition_and_exit_time_gate_transition() {
    let mut controller = AnimatorController::new("Speed");
    controller.add_parameter(AnimatorParameter::float("speed", 0.0));
    controller.add_state(AnimatorState::new(
        "Idle",
        Some(move_clip("Idle", 0.0, 1.0, true)),
    ));
    controller.add_state(AnimatorState::new(
        "Run",
        Some(move_clip("Run", 5.0, 1.0, true)),
    ));
    controller.add_transition(
        "Idle",
        AnimatorTransition::new("Run")
            .with_condition(AnimatorCondition::greater("speed", 0.5))
            .with_exit_time(0.5),
    );
    let mut scene = Scene::new("anim2");
    let root = scene.create_game_object("Root");
    let mut animator = Animator::new(controller);
    animator.set_float("speed", 2.0);

    // At t=0.2 normalized time is 0.2 < 0.5: must stay in Idle.
    step_animator(&mut animator, &mut scene, root, 0.2);
    assert_eq!(animator.current_state(), "Idle");
    // At t=0.6 normalized time 0.6 >= 0.5: transitions.
    step_animator(&mut animator, &mut scene, root, 0.4);
    assert_eq!(animator.current_state(), "Run");
}

#[test]
fn trigger_is_consumed_and_events_fire() {
    let mut clip = move_clip("Clip", 1.0, 1.0, false);
    clip.add_event(AnimationEvent::new(0.5, "Hit"));
    let mut controller = AnimatorController::new("C");
    controller.add_parameter(AnimatorParameter::trigger("go"));
    controller.add_state(AnimatorState::new("A", Some(clip)));
    controller.add_state(AnimatorState::new(
        "B",
        Some(move_clip("B", 2.0, 1.0, false)),
    ));
    controller.add_transition(
        "A",
        AnimatorTransition::new("B").with_condition(AnimatorCondition::if_set("go")),
    );
    controller.add_transition(
        "B",
        AnimatorTransition::new("A").with_condition(AnimatorCondition::if_set("go")),
    );

    let mut scene = Scene::new("ev");
    let root = scene.create_game_object("Root");
    let mut animator = Animator::new(controller);
    animator.set_trigger("go");
    step_animator(&mut animator, &mut scene, root, 0.1);
    assert_eq!(animator.current_state(), "B");
    assert!(!animator.get_bool("go"), "trigger consumed by transition");
    // B has no events; next step stays B even though trigger was consumed.
    step_animator(&mut animator, &mut scene, root, 0.1);
    assert_eq!(animator.current_state(), "B");

    // Now test events in A.
    animator.set_trigger("go");
    step_animator(&mut animator, &mut scene, root, 0.1);
    assert_eq!(animator.current_state(), "A");
    let evs = step_animator(&mut animator, &mut scene, root, 0.5);
    assert!(
        evs.iter().any(|e| e.function == "Hit"),
        "expected Hit event in {evs:?}"
    );
}
