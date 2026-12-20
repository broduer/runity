//! Editor tests.

use super::*;

#[test]
fn undo_redo_transforms_rename_create_duplicate_delete() {
    let mut editor = Editor::new(Engine::new());
    let id = editor.create_object("Hero");
    assert_eq!(editor.selected, Some(id));
    assert!(editor.can_undo());

    assert!(editor.move_selected(Vec3::new(1.0, 2.0, 3.0)));
    assert!(approx(
        editor.engine.scene.position(id),
        Vec3::new(1.0, 2.0, 3.0)
    ));
    assert!(editor.rotate_selected(Vec3::new(0.0, 90.0, 0.0)));
    let euler = editor.engine.scene.euler_angles(id);
    assert!(
        (euler.y - 90.0).abs() < 1e-2,
        "yaw should be 90 degrees, got {euler:?}"
    );
    assert!(editor.scale_selected(Vec3::new(0.5, 0.5, 0.5)));
    assert!(approx(
        editor.engine.scene.local_scale(id),
        Vec3::new(1.5, 1.5, 1.5)
    ));
    assert!(editor.scale_selected(Vec3::new(-100.0, 0.0, 0.0)));
    assert!(
        (editor.engine.scene.local_scale(id).x - MIN_SCALE).abs() < 1e-6,
        "scale is clamped positive"
    );
    assert!(editor.rename_selected("  Champion  "));
    assert_eq!(editor.engine.scene.get(id).unwrap().name, "Champion");

    assert!(!editor.rename_selected("   "), "empty name rejected");
    assert!(!editor.move_selected(Vec3::new(f32::NAN, 0.0, 0.0)));
    assert!(!editor.rotate_selected(Vec3::new(0.0, f32::INFINITY, 0.0)));
    assert!(!editor.scale_selected(Vec3::new(0.0, f32::NAN, 0.0)));

    // Undo in reverse order: rename, scale(-100), scale, rotate, move, create.
    assert!(editor.undo());
    assert_eq!(editor.engine.scene.get(id).unwrap().name, "Hero");
    assert!(editor.undo());
    assert!(approx(
        editor.engine.scene.local_scale(id),
        Vec3::new(1.5, 1.5, 1.5)
    ));
    assert!(editor.undo());
    assert!(approx(
        editor.engine.scene.local_scale(id),
        Vec3::new(1.0, 1.0, 1.0)
    ));
    assert!(editor.undo());
    assert!(editor.engine.scene.euler_angles(id).magnitude() < 1e-2);
    assert!(editor.undo());
    assert!(approx(editor.engine.scene.position(id), Vec3::ZERO));
    assert!(editor.can_undo());
    assert!(editor.undo());
    assert!(
        !editor.engine.scene.contains(id),
        "undoing create removes the object"
    );
    assert_eq!(editor.selected, None, "stale selection is cleared");
    assert!(!editor.can_undo());
    assert!(editor.inspector().is_none());

    // Redo everything and verify the final state returns.
    let mut redone = 0;
    while editor.redo() {
        redone += 1;
    }
    assert_eq!(redone, 6);
    assert!(editor.engine.scene.contains(id));
    assert_eq!(editor.engine.scene.get(id).unwrap().name, "Champion");
    assert!(!editor.can_redo());
    assert!(editor.can_undo());

    // A new edit clears the redo stack.
    assert!(editor.undo());
    assert!(editor.can_redo());
    assert!(editor.select(Some(id)));
    assert!(editor.move_selected(Vec3::new(5.0, 0.0, 0.0)));
    assert!(!editor.can_redo(), "new edits clear redo history");

    // Duplicate creates an independent copy and selects it.
    let orig_pos = editor.engine.scene.position(id);
    let copy = editor.duplicate_selected().expect("duplicate");
    assert_ne!(copy, id);
    assert_eq!(editor.selected, Some(copy));
    assert_eq!(editor.engine.scene.get(copy).unwrap().name, "Hero");
    assert!(approx(editor.engine.scene.position(copy), orig_pos));
    assert!(editor.move_selected(Vec3::new(0.0, 10.0, 0.0)));
    assert!(
        approx(editor.engine.scene.position(id), orig_pos),
        "moving the copy leaves the original unchanged"
    );
    // Undo move and duplicate.
    assert!(editor.undo());
    assert!(editor.undo());
    assert!(!editor.engine.scene.contains(copy));
    assert!(editor.redo());
    assert!(editor.engine.scene.contains(copy));

    // Delete subtree, undo restores it, redo deletes it again.
    let child = editor
        .engine
        .scene
        .create_child(copy, "Child")
        .expect("child");
    editor.select(Some(copy));
    assert!(editor.delete_selected());
    assert!(!editor.engine.scene.contains(copy));
    assert!(!editor.engine.scene.contains(child));
    assert_eq!(editor.selected, None);
    assert!(editor.undo());
    assert!(editor.engine.scene.contains(copy));
    assert!(editor.engine.scene.contains(child));
    assert!(editor.redo());
    assert!(!editor.engine.scene.contains(child));
}

#[test]
fn hierarchy_depth_first_and_inspector() {
    let mut engine = Engine::new();
    let scene = &mut engine.scene;
    let a = scene.create_game_object("A");
    let b = scene.create_child(a, "B").unwrap();
    let c = scene.create_child(a, "C").unwrap();
    let d = scene.create_child(b, "D").unwrap();
    let e = scene.create_game_object("E");
    scene.set_position(a, Vec3::new(10.0, 0.0, 0.0));
    scene.set_local_position(b, Vec3::new(1.0, 2.0, 3.0));
    scene.set_local_scale(b, Vec3::new(2.0, 2.0, 2.0));
    scene.set_rotation(b, Quat::from_euler(Vec3::new(0.0, 30.0, 0.0)));
    scene.set_active(b, false);
    scene.get_mut(b).unwrap().add(Collider::sphere(0.5));
    scene.get_mut(a).unwrap().tag = "Player".to_string();
    scene.get_mut(a).unwrap().layer = 4;
    let mut editor = Editor::new(engine);

    let nodes = editor.hierarchy();
    let ids: Vec<Entity> = nodes.iter().map(|n| n.id).collect();
    assert_eq!(ids, vec![a, b, d, c, e], "depth-first order");
    let depths: Vec<usize> = nodes.iter().map(|n| n.depth).collect();
    assert_eq!(depths, vec![0, 1, 2, 1, 0]);
    let parents: Vec<Option<Entity>> = nodes.iter().map(|n| n.parent).collect();
    assert_eq!(parents, vec![None, Some(a), Some(b), Some(a), None]);
    // B is inactive, which also makes D effectively inactive.
    let by_id = |id: Entity| nodes.iter().find(|n| n.id == id).unwrap().clone();
    assert!(by_id(a).active);
    assert!(!by_id(b).active && !by_id(b).active_self);
    assert!(!by_id(d).active);
    assert!(by_id(d).active_self);
    assert!(by_id(c).active);
    assert_eq!(by_id(a).children, vec![b, c]);
    assert_eq!(by_id(b).components, vec!["Collider".to_string()]);
    assert_eq!(by_id(a).name, "A");

    assert!(editor.select(Some(b)));
    let m = editor.inspector().expect("inspector for B");
    assert_eq!(m.id, b);
    assert_eq!(m.name, "B");
    assert_eq!(m.parent, Some(a));
    assert!(approx(m.position, Vec3::new(11.0, 2.0, 3.0)));
    assert!((m.rotation.y - 30.0).abs() < 1e-2, "world rotation {m:?}");
    assert!(approx(m.local_position, Vec3::new(1.0, 2.0, 3.0)));
    assert!(approx(m.local_scale, Vec3::new(2.0, 2.0, 2.0)));
    assert!(approx(m.scale, Vec3::new(2.0, 2.0, 2.0)));
    assert!(!m.active);
    assert!(!m.active_self);
    assert_eq!(m.child_count, 1);
    assert_eq!(m.components, vec!["Collider".to_string()]);

    assert!(editor.select(Some(a)));
    let ma = editor.inspector().unwrap();
    assert_eq!(ma.tag, "Player");
    assert_eq!(ma.layer, 4);
    assert_eq!(ma.child_count, 2);
    assert!(approx(ma.position, Vec3::new(10.0, 0.0, 0.0)));

    // Selection of a missing entity fails and clears.
    assert!(!editor.select(Some(9999)));
    assert_eq!(editor.selected(), None);
    assert!(editor.inspector().is_none());
    assert!(editor.select(None));
}

#[test]
fn edit_scene_records_only_real_changes_and_edit_scene_is_undoable() {
    let mut editor = Editor::new(Engine::new());
    let e = editor.engine.scene.create_game_object("Thing");
    assert!(
        !editor.edit_scene("Noop", |_| {}),
        "unchanged edit is not recorded"
    );
    assert!(!editor.can_undo());
    assert!(editor.edit_scene("Position", |scene| {
        scene.set_position(e, Vec3::new(2.0, 0.0, 0.0));
    }));
    assert!(editor.can_undo());
    assert!(editor.edit_scene("Tag", |scene| {
        scene.get_mut(e).unwrap().tag = "Enemy".to_string();
    }));
    assert_eq!(
        editor.rename_selected(""),
        false,
        "rename without selection fails"
    );
    assert!(editor.select(Some(e)));
    assert!(!editor.rename_selected(""));
    assert!(!editor.edit_scene("Empty rename", |_| {}));
    assert_eq!(editor.undo_len(), 2, "no-op edits do not add undo entries");
    // Undo/redo disabled outside Edit mode.
    assert!(editor.play());
    assert!(!editor.undo());
    assert!(!editor.redo());
    assert!(editor.stop());
    assert!(editor.undo());
    assert_eq!(editor.engine.scene.get(e).unwrap().tag, "Untagged");
    assert!(editor.redo());
    assert_eq!(editor.engine.scene.get(e).unwrap().tag, "Enemy");
}
