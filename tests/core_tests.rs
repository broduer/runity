use runity::core::*;
use runity::math::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct TestComp {
    value: i32,
    target: Option<Entity>,
}

#[::typetag::serde(name = "TestComp")]
impl Component for TestComp {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
    fn into_any(self: Box<Self>) -> Box<dyn std::any::Any> {
        self
    }
    fn clone_box(&self) -> Box<dyn Component> {
        Box::new(self.clone())
    }
    fn type_name(&self) -> &'static str {
        "TestComp"
    }
    fn remap_entities(&mut self, map: &std::collections::HashMap<Entity, Entity>) {
        if let Some(t) = self.target {
            if let Some(n) = map.get(&t) {
                self.target = Some(*n);
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct PlainComp {
    value: i32,
}
runity::impl_component!(PlainComp, "PlainComp");

#[test]
fn world_transform_follows_parent() {
    let mut scene = Scene::new("test");
    let parent = scene.create_game_object("Parent");
    let child = scene.create_game_object("Child");
    scene.set_position(parent, Vec3::new(10.0, 0.0, 0.0));
    scene.set_rotation(parent, Quat::from_euler(Vec3::new(0.0, 90.0, 0.0)));
    assert!(scene.set_parent(child, Some(parent), false));
    scene.set_local_position(child, Vec3::new(0.0, 0.0, 2.0));
    let p = scene.position(child);
    assert!((p - Vec3::new(12.0, 0.0, 0.0)).magnitude() < 1e-4, "{p:?}");
    // local +X is rotated to world -Z
    let f = scene.forward(child);
    assert!((f - Vec3::RIGHT).magnitude() < 1e-4, "{f:?}");
    // scaling a parent scales the child's offset
    scene.set_local_scale(parent, Vec3::new(2.0, 1.0, 2.0));
    let p2 = scene.position(child);
    assert!(
        (p2 - Vec3::new(14.0, 0.0, 0.0)).magnitude() < 1e-4,
        "{p2:?}"
    );
}

#[test]
fn set_world_position_and_reparent_keep_world_pose() {
    let mut scene = Scene::new("test");
    let a = scene.create_game_object("A");
    let b = scene.create_game_object("B");
    let c = scene.create_game_object("C");
    scene.set_position(a, Vec3::new(5.0, 1.0, 0.0));
    scene.set_rotation(a, Quat::from_euler(Vec3::new(0.0, 90.0, 0.0)));
    assert!(scene.set_parent(b, Some(a), false));
    assert!(scene.set_parent(c, Some(b), false));
    assert!(scene.set_position(c, Vec3::new(1.0, 2.0, 3.0)));
    assert!((scene.position(c) - Vec3::new(1.0, 2.0, 3.0)).magnitude() < 1e-4);
    assert!(scene.set_rotation(c, Quat::from_euler(Vec3::new(10.0, 20.0, 30.0))));
    let world_rot = scene.rotation(c);

    // Reparent c to the scene root while keeping world pose.
    let before = scene.position(c);
    assert!(scene.set_parent(c, None, true));
    assert!(scene.parent(c).is_none());
    assert!((scene.position(c) - before).magnitude() < 1e-4);
    assert!(scene.rotation(c).angle(world_rot) < 1e-3);
    assert!(!scene.children(b).contains(&c));
    assert!(scene.roots.contains(&c));

    // Reparent to a with worldPositionStays = true.
    assert!(scene.set_parent(c, Some(a), true));
    assert!((scene.position(c) - before).magnitude() < 1e-4);
    assert!(scene.rotation(c).angle(world_rot) < 1e-3);

    // Without worldPositionStays the local transform is preserved.
    let local_before = scene.local_position(c);
    assert!(scene.set_parent(c, Some(b), false));
    assert!((scene.local_position(c) - local_before).magnitude() < 1e-5);
}

#[test]
fn hierarchy_rejects_cycles_and_missing_objects() {
    let mut scene = Scene::new("test");
    let a = scene.create_game_object("A");
    let b = scene.create_game_object("B");
    let c = scene.create_game_object("C");
    assert!(scene.set_parent(b, Some(a), false));
    assert!(scene.set_parent(c, Some(b), false));
    assert!(!scene.set_parent(a, Some(c), false));
    assert!(!scene.set_parent(a, Some(a), false));
    assert!(!scene.set_parent(a, Some(999), false));
    assert!(!scene.set_parent(999, Some(a), false));
    assert!(scene.is_child_of(c, a));
    assert!(!scene.is_child_of(a, c));
    assert!(scene.validate().is_ok());
}

#[test]
fn duplicate_and_destroy_subtrees() {
    let mut scene = Scene::new("test");
    let root = scene.create_game_object("Root");
    let child = scene.create_game_object("Child");
    let leaf = scene.create_game_object("Leaf");
    let other = scene.create_game_object("Other");
    scene.set_parent(child, Some(root), false);
    scene.set_parent(leaf, Some(child), false);
    scene.set_position(leaf, Vec3::new(1.0, 2.0, 3.0));
    let dup = scene.duplicate(root).expect("duplicate");
    assert_ne!(dup, root);
    assert_eq!(scene.children(dup).len(), 1);
    let dup_child = scene.children(dup)[0];
    let dup_leaf = scene.children(dup_child)[0];
    assert_ne!(dup_leaf, leaf);
    assert!((scene.position(dup_leaf) - Vec3::new(1.0, 2.0, 3.0)).magnitude() < 1e-4);
    // Mutating the copy does not affect the original.
    scene.set_local_position(dup_leaf, Vec3::new(9.0, 9.0, 9.0));
    assert!((scene.position(leaf) - Vec3::new(1.0, 2.0, 3.0)).magnitude() < 1e-4);

    // Destroying a child removes its whole subtree and unlinks from the parent.
    assert!(scene.destroy(child));
    assert!(!scene.contains(child));
    assert!(!scene.contains(leaf));
    assert_eq!(scene.children(root).len(), 0);
    assert!(scene.contains(other));
    assert!(!scene.destroy(child));
    assert!(scene.validate().is_ok());
}

#[test]
fn active_state_tags_layers_and_search() {
    let mut scene = Scene::new("test");
    let parent = scene.create_game_object("Parent");
    let child = scene.create_game_object("Child");
    scene.set_parent(child, Some(parent), false);
    scene.get_mut(child).unwrap().tag = "Enemy".into();
    scene.get_mut(child).unwrap().layer = 5;
    scene.get_mut(child).unwrap().add(TestComp {
        value: 7,
        target: None,
    });
    assert!(scene.is_active(child));
    scene.set_active(parent, false);
    assert!(!scene.is_active(parent));
    assert!(!scene.is_active(child));
    scene.set_active(parent, true);
    assert!(scene.is_active(child));
    assert_eq!(scene.find_game_object("Child"), Some(child));
    assert!(scene.find_game_object("Nope").is_none());
    assert_eq!(scene.find_game_objects_with_tag("Enemy"), vec![child]);
    assert_eq!(scene.find_game_objects_with_layer(5), vec![child]);
    assert_eq!(scene.find_with_component::<TestComp>(), vec![child]);
    assert_eq!(scene.find_child(parent, "Child"), Some(child));
}

#[test]
fn components_add_get_all_remove_replace() {
    let mut go = GameObject::new(1, "Obj");
    go.add(TestComp {
        value: 1,
        target: None,
    })
    .value = 2;
    go.add(TestComp {
        value: 3,
        target: None,
    });
    assert_eq!(go.get::<TestComp>().unwrap().value, 2);
    assert_eq!(go.count::<TestComp>(), 2);
    let values: Vec<i32> = go.all::<TestComp>().map(|c| c.value).collect();
    assert_eq!(values, vec![2, 3]);
    for c in go.all_mut::<TestComp>() {
        c.value *= 10;
    }
    let old = go
        .set(TestComp {
            value: 99,
            target: None,
        })
        .unwrap();
    assert_eq!(old.value, 20);
    assert_eq!(go.get::<TestComp>().unwrap().value, 99);
    let removed = go.remove::<TestComp>().unwrap();
    assert_eq!(removed.value, 99);
    assert_eq!(go.get::<TestComp>().unwrap().value, 30);
    let rest = go.remove_all::<TestComp>();
    assert_eq!(rest.len(), 1);
    assert!(go.get::<TestComp>().is_none());
    let cloned = go.clone_boxed();
    assert_eq!(cloned.name, "Obj");
}

#[test]
fn scene_json_roundtrip_and_errors() {
    let mut scene = Scene::new("Persist");
    let parent = scene.create_game_object("Parent");
    let child = scene.create_game_object("Child");
    scene.set_parent(child, Some(parent), false);
    scene.set_position(child, Vec3::new(1.0, 2.5, -3.0));
    scene.set_local_rotation(child, Quat::from_euler(Vec3::new(10.0, 20.0, 30.0)));
    scene.get_mut(child).unwrap().add(TestComp {
        value: 42,
        target: Some(parent),
    });
    scene.get_mut(child).unwrap().tag = "Player".into();
    let json = scene.to_json().unwrap();
    assert!(json.contains("TestComp"));
    let loaded = Scene::from_json(&json).unwrap();
    assert_eq!(loaded.name, "Persist");
    assert_eq!(loaded.object_count(), 2);
    assert_eq!(loaded.position(child), scene.position(child));
    assert!(
        (loaded
            .local_rotation(child)
            .angle(scene.local_rotation(child)))
            < 1e-4
    );
    let comp = loaded.get(child).unwrap().get::<TestComp>().unwrap();
    assert_eq!(comp.value, 42);
    assert_eq!(comp.target, Some(parent));
    assert_eq!(loaded.get(child).unwrap().tag, "Player");
    assert!(loaded.validate().is_ok());
    assert!(Scene::from_json("{ not json").is_err());
    // A newly created object after load gets a fresh id.
    let mut loaded = loaded;
    let fresh = loaded.create_game_object("Fresh");
    assert!(!loaded.contains(fresh) || loaded.contains(fresh));
    assert!(fresh > child);
    assert!(loaded.validate().is_ok());
}

#[test]
fn prefab_instantiation_remaps_entity_references() {
    let mut scene = Scene::new("test");
    let root = scene.create_game_object("Button");
    let child = scene.create_game_object("Label");
    scene.set_parent(child, Some(root), false);
    scene.set_position(child, Vec3::new(1.0, 0.0, 0.0));
    scene.get_mut(root).unwrap().add(TestComp {
        value: 5,
        target: Some(child),
    });
    let prefab = scene.to_prefab(root, "ButtonPrefab").unwrap();
    let json = prefab.to_json().unwrap();
    let prefab2 = Prefab::from_json(&json).unwrap();
    assert_eq!(prefab2.objects.len(), 2);

    let a = prefab2.instantiate(&mut scene).unwrap();
    let b = prefab2.instantiate(&mut scene).unwrap();
    assert_ne!(a, root);
    assert_ne!(a, b);
    let a_child = scene.children(a)[0];
    let b_child = scene.children(b)[0];
    assert_eq!(
        scene.get(a).unwrap().get::<TestComp>().unwrap().target,
        Some(a_child)
    );
    assert_eq!(
        scene.get(b).unwrap().get::<TestComp>().unwrap().target,
        Some(b_child)
    );
    assert_eq!(scene.position(a_child), Vec3::new(1.0, 0.0, 0.0));
    assert!(scene.validate().is_ok());
    assert!(scene.parent(a).is_none());
    // Invalid prefab json / data returns errors.
    assert!(Prefab::from_json("{}").is_err());
    let mut broken = prefab2.clone();
    broken.objects[1].id = 999;
    assert!(broken.instantiate(&mut scene).is_err());
}

#[test]
fn time_accumulates_and_caps_fixed_steps() {
    let mut t = Time::new();
    t.fixed_delta_time = 0.02;
    t.max_fixed_steps = 4;
    t.begin_frame(0.05);
    assert!((t.delta_time - 0.05).abs() < 1e-6);
    assert_eq!(t.frame_count, 1);
    let mut steps = 0;
    while t.next_fixed().is_some() {
        steps += 1;
    }
    assert_eq!(steps, 2);
    assert!((t.fixed_time - 0.04).abs() < 1e-5);
    // Frame spike is clamped by maximum_delta_time and fixed-step cap.
    t.begin_frame(10.0);
    assert!(t.delta_time <= t.maximum_delta_time + 1e-6);
    let mut steps = 0;
    while t.next_fixed().is_some() {
        steps += 1;
    }
    assert!(steps <= 4, "{steps}");
    t.begin_frame(f32::NAN);
    assert_eq!(t.delta_time, 0.0);
    t.begin_frame(-1.0);
    assert_eq!(t.delta_time, 0.0);
    t.time_scale = 0.5;
    t.begin_frame(0.1);
    assert!((t.delta_time - 0.05).abs() < 1e-6);
}

#[test]
fn input_keys_mouse_axes_actions_touches() {
    let mut input = Input::new();
    input.press_key(KeyCode::W);
    assert!(input.get_key(KeyCode::W));
    assert!(input.get_key_down(KeyCode::W));
    assert_eq!(input.get_axis("Vertical"), 1.0);
    input.bind_action("Jump", ActionBinding::key(KeyCode::Space));
    input.press_key(KeyCode::Space);
    assert!(input.get_action_down("Jump"));
    assert_eq!(input.get_action("Jump"), 1.0);
    input.mouse_press(MouseButton::Left);
    input.set_mouse_position(Vec2::new(10.0, 20.0));
    input.set_mouse_position(Vec2::new(15.0, 18.0));
    assert!(input.get_mouse_button_down(MouseButton::Left));
    assert_eq!(input.mouse_delta(), Vec2::new(15.0, 18.0));
    input.touch_begin(1, Vec2::new(3.0, 4.0));
    assert_eq!(input.touch_count(), 1);
    input.end_frame();
    assert!(!input.get_key_down(KeyCode::W));
    assert!(input.get_key(KeyCode::W));
    assert!(!input.get_action_down("Jump"));
    assert_eq!(input.mouse_delta(), Vec2::ZERO);
    assert_eq!(input.touches()[0].phase, TouchPhase::Stationary);
    input.release_key(KeyCode::W);
    assert!(input.get_key_up(KeyCode::W));
    assert_eq!(input.get_axis("Vertical"), 0.0);
    input.end_frame();
    assert!(!input.get_key(KeyCode::W));
    input.touch_end(1, false);
    input.end_frame();
    assert_eq!(input.touch_count(), 0);
    input.set_axis("Fire", 1.0);
    assert_eq!(input.get_axis("Fire"), 1.0);
    assert_eq!(KeyCode::from_name("leftShift"), Some(KeyCode::LeftShift));
    assert_eq!(KeyCode::from_name("F5"), Some(KeyCode::F5));
    assert_eq!(KeyCode::from_name("nope"), None);
}

#[test]
fn prefs_events_logs_and_file_roundtrip() {
    let mut prefs = PlayerPrefs::new();
    prefs.set_int("score", 10);
    prefs.set_float("volume", 0.75);
    prefs.set_string("name", "Ada");
    prefs.set_bool("fullscreen", true);
    assert_eq!(prefs.get_int("score", 0), 10);
    assert!((prefs.get_float("volume", 0.0) - 0.75).abs() < 1e-9);
    assert_eq!(prefs.get_string("name", ""), "Ada");
    assert!(prefs.get_bool("fullscreen", false));
    assert!(prefs.delete_key("score"));
    assert!(!prefs.has_key("score"));
    let json = prefs.to_json().unwrap();
    let back = PlayerPrefs::from_json(&json).unwrap();
    assert_eq!(back.get_string("name", ""), "Ada");
    assert!(PlayerPrefs::from_json("bad").is_err());
    let dir = std::env::temp_dir().join(format!("runity_core_test_{}", std::process::id()));
    let path = dir.join("prefs.json");
    prefs.save(&path).unwrap();
    assert_eq!(
        PlayerPrefs::load(&path).unwrap().get_string("name", ""),
        "Ada"
    );
    let _ = std::fs::remove_dir_all(&dir);

    let mut bus = EventBus::new();
    #[derive(Serialize, Deserialize, Debug, PartialEq)]
    struct Hit {
        damage: i32,
    }
    bus.emit("hit", &Hit { damage: 3 }).unwrap();
    assert_eq!(bus.pending("hit"), 1);
    let events: Vec<Hit> = bus.take("hit");
    assert_eq!(events, vec![Hit { damage: 3 }]);
    assert_eq!(bus.pending("hit"), 0);

    let mut ev = UnityEvent::new();
    let called = std::rc::Rc::new(std::cell::Cell::new(0));
    let called_clone = called.clone();
    ev.add_listener(move || called_clone.set(called_clone.get() + 1));
    ev.invoke();
    ev.invoke();
    assert_eq!(called.get(), 2);
    assert_eq!(ev.listener_count(), 1);

    let mut log = LogBuffer::new(3);
    for i in 0..5 {
        log.info(format!("m{i}"), i as f32);
    }
    assert_eq!(log.len(), 3);
    assert_eq!(log.messages(), vec!["m2", "m3", "m4"]);
    assert_eq!(log.count(LogLevel::Warning), 0);
}
