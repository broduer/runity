use super::*;

#[test]
fn non_looping_clip_holds_last_frame() {
    let mut controller = AnimatorController::new("Hold");
    controller.add_state(AnimatorState::new(
        "Once",
        Some(move_clip("Once", 5.0, 0.2, false)),
    ));
    let mut scene = Scene::new("hold");
    let root = scene.create_game_object("Root");
    let mut animator = Animator::new(controller);
    step_animator(&mut animator, &mut scene, root, 0.5);
    assert!(
        (animator.current_time() - 0.2).abs() < 1e-4,
        "time clamps at clip end: {}",
        animator.current_time()
    );
    assert!(
        (scene.position(root).x - 5.0).abs() < 1e-4,
        "clip holds last value, x={}",
        scene.position(root).x
    );
    // Advancing further keeps the final pose and does not panic.
    step_animator(&mut animator, &mut scene, root, 0.5);
    assert!((scene.position(root).x - 5.0).abs() < 1e-4);
}

#[test]
fn deserialized_animator_reinitializes_runtime_state() {
    let mut controller = AnimatorController::new("D");
    controller.add_parameter(AnimatorParameter::float("v", 3.0));
    controller.add_state(AnimatorState::new(
        "S",
        Some(move_clip("S", 0.0, 1.0, true)),
    ));
    let mut scene = Scene::new("de");
    let root = scene.create_game_object("Root");
    let anim = Animator::new(controller);
    scene.get_mut(root).unwrap().add(anim);
    let json = scene.to_json().unwrap();
    let mut loaded = Scene::from_json(&json).unwrap();
    let Some(mut anim) = loaded.get(root).and_then(|o| o.get::<Animator>()).cloned() else {
        panic!("animator missing after load")
    };
    step_animator(&mut anim, &mut loaded, root, 0.1);
    assert_eq!(anim.current_state(), "S");
    assert!((anim.get_float("v") - 3.0).abs() < 1e-5);
}
