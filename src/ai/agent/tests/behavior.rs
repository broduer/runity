use super::*;

#[test]
fn behavior_tree_sequence_selector_running_and_wait() {
    let mut board = Blackboard::new();
    board.set("hp", 10);
    assert_eq!(board.get_i64("hp"), 10);
    assert!(board.get_bool("hp"));
    assert!(board.contains("hp"));
    assert_eq!(board.remove("hp"), Some(AiValue::Int(10)));
    assert!(board.is_empty());

    let flag = Rc::new(Cell::new(0));
    let f2 = flag.clone();
    let mut tree = BehaviorTree::new(BehaviorNode::sequence(vec![
        BehaviorNode::condition(|b: &Blackboard| b.get_bool("go")),
        BehaviorNode::wait(0.5),
        BehaviorNode::action(move |_b, _dt| {
            f2.set(f2.get() + 1);
            BehaviorStatus::Success
        }),
    ]));
    tree.blackboard.set("go", true);
    assert_eq!(tree.tick(0.25), BehaviorStatus::Running);
    assert_eq!(flag.get(), 0);
    assert_eq!(tree.tick(0.25), BehaviorStatus::Success);
    assert_eq!(flag.get(), 1);
    // Tree restarts from the first child on the next tick and runs again.
    assert_eq!(tree.tick(0.1), BehaviorStatus::Running);

    // Selector picks the first succeeding child; failures fall through.
    let mut sel = BehaviorTree::new(BehaviorNode::selector(vec![
        BehaviorNode::condition(|b: &Blackboard| b.get_bool("blocked")),
        BehaviorNode::succeeder(BehaviorNode::failer(BehaviorNode::condition(|_| true))),
        BehaviorNode::failer(BehaviorNode::condition(|_| false)),
    ]));
    assert_eq!(sel.tick(0.1), BehaviorStatus::Success);
    sel.blackboard.set("blocked", true);
    assert_eq!(sel.tick(0.1), BehaviorStatus::Success);

    // Running action resumes until it reports Success.
    let counter = Rc::new(Cell::new(0));
    let c2 = counter.clone();
    let mut running = BehaviorTree::new(BehaviorNode::action(move |_b, _dt| {
        c2.set(c2.get() + 1);
        if c2.get() >= 3 {
            BehaviorStatus::Success
        } else {
            BehaviorStatus::Running
        }
    }));
    assert_eq!(running.tick(0.1), BehaviorStatus::Running);
    assert_eq!(running.tick(0.1), BehaviorStatus::Running);
    assert_eq!(running.tick(0.1), BehaviorStatus::Success);
    assert_eq!(counter.get(), 3);

    // Repeat, inverter, succeeder and failer.
    let mut inv = BehaviorTree::new(BehaviorNode::inverter(BehaviorNode::condition(|_| true)));
    assert_eq!(inv.tick(0.1), BehaviorStatus::Failure);
    let mut rep = BehaviorTree::new(BehaviorNode::repeat(BehaviorNode::condition(|_| true), 2));
    assert_eq!(rep.tick(0.1), BehaviorStatus::Running);
    assert_eq!(rep.tick(0.1), BehaviorStatus::Success);
    let mut zero_wait = BehaviorTree::new(BehaviorNode::wait(0.0));
    assert_eq!(zero_wait.tick(0.1), BehaviorStatus::Success);
}

#[test]
fn behavior_node_action_trait_works() {
    struct CountAction(Rc<Cell<u32>>);
    impl AiAction for CountAction {
        fn tick(&mut self, _blackboard: &mut Blackboard, _dt: f32) -> BehaviorStatus {
            self.0.set(self.0.get() + 1);
            BehaviorStatus::Success
        }
    }
    let count = Rc::new(Cell::new(0));
    let mut tree = BehaviorTree::new(BehaviorNode::Action {
        label: Some("Count".into()),
        action: Box::new(CountAction(count.clone())),
    });
    assert_eq!(tree.tick(0.016), BehaviorStatus::Success);
    assert_eq!(count.get(), 1);
    assert!(format!("{:?}", tree.root).contains("Count"));
}

#[test]
fn steering_helpers_behave() {
    let v = seek(Vec3::ZERO, Vec3::new(10.0, 0.0, 0.0), 2.0);
    assert!((v - Vec3::new(2.0, 0.0, 0.0)).magnitude() < 1e-5);
    let v = flee(Vec3::ZERO, Vec3::new(10.0, 0.0, 0.0), 2.0);
    assert!((v - Vec3::new(-2.0, 0.0, 0.0)).magnitude() < 1e-5);
    let slow = arrive(Vec3::new(1.0, 0.0, 0.0), Vec3::ZERO, 4.0, 2.0);
    assert!(
        (slow.magnitude() - 2.0).abs() < 1e-5,
        "arrive slows inside radius: {slow:?}"
    );
    let far = arrive(Vec3::new(10.0, 0.0, 0.0), Vec3::ZERO, 4.0, 2.0);
    assert!((far.magnitude() - 4.0).abs() < 1e-5);
    assert_eq!(arrive(Vec3::ZERO, Vec3::ZERO, 4.0, 2.0), Vec3::ZERO);
    let w = wander(Vec3::ZERO, Vec3::FORWARD, 1.0, 0.5);
    assert!(
        w.is_finite() && (w.magnitude() - 1.0).abs() < 1e-4,
        "wander direction {w:?}"
    );
    assert_eq!(wander(Vec3::ZERO, Vec3::ZERO, 1.0, 0.5), Vec3::ZERO);
    let sep = separate(Vec3::ZERO, &[Vec3::new(0.5, 0.0, 0.0)], 2.0, 3.0);
    assert!(
        sep.x < -1.0 && sep.magnitude() <= 3.0 + 1e-4,
        "separate {sep:?}"
    );
    assert_eq!(separate(Vec3::ZERO, &[], 2.0, 3.0), Vec3::ZERO);
    assert_eq!(
        seek(Vec3::new(f32::NAN, 0.0, 0.0), Vec3::ZERO, 1.0),
        Vec3::ZERO
    );
}

#[test]
fn perception_uses_fov_range_and_occlusion() {
    let mut scene = Scene::new("perception");
    let target = scene.create_game_object("Target");
    scene.set_position(target, Vec3::new(0.0, 0.0, 5.0));
    scene
        .get_mut(target)
        .unwrap()
        .add(Collider::new(ColliderShape::sphere(0.5)));
    let eye = Vec3::ZERO;
    assert!(can_see_from(&scene, eye, Vec3::FORWARD, target, 10.0, 90.0));
    // Outside the view cone.
    assert!(!can_see_from(
        &scene,
        eye,
        Vec3::new(0.0, 0.0, -1.0),
        target,
        10.0,
        60.0
    ));
    // Out of range.
    assert!(!can_see_from(&scene, eye, Vec3::FORWARD, target, 2.0, 90.0));
    // can_see uses +Z as forward.
    assert!(can_see(&scene, eye, target, 10.0, 90.0));
    // Behind-the-eye target is not visible with a narrow cone.
    assert!(!can_see(
        &scene,
        Vec3::new(0.0, 0.0, 10.0),
        target,
        20.0,
        45.0
    ));

    // An occluder between eye and target blocks sight.
    let wall = scene.create_game_object("Wall");
    scene.set_position(wall, Vec3::new(0.0, 0.0, 2.5));
    scene
        .get_mut(wall)
        .unwrap()
        .add(Collider::new(ColliderShape::box_shape(Vec3::new(
            4.0, 4.0, 1.0,
        ))));
    assert!(
        !can_see_from(&scene, eye, Vec3::FORWARD, target, 10.0, 90.0),
        "wall should occlude target"
    );

    // Inactive targets and invalid inputs are not visible.
    scene.destroy(target);
    assert!(!can_see_from(
        &scene,
        eye,
        Vec3::FORWARD,
        target,
        10.0,
        90.0
    ));
    assert!(!can_see_from(
        &scene,
        eye,
        Vec3::FORWARD,
        target,
        f32::NAN,
        90.0
    ));
}
