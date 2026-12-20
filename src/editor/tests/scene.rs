//! Editor tests.

use super::*;

#[test]
fn save_scene_open_scene_round_trip_and_repl_file_commands() {
    let dir = temp_dir("roundtrip");
    let path = dir.join("nested").join("scene.json");
    let mut engine = Engine::new();
    engine.scene.name = "EditorScene".to_string();
    let cube = engine.scene.create_game_object("Cube");
    engine.scene.set_position(cube, Vec3::new(3.0, 4.0, 5.0));
    engine
        .scene
        .get_mut(cube)
        .unwrap()
        .add(Collider::sphere(1.0));
    let child = engine.scene.create_child(cube, "Child").unwrap();
    engine
        .scene
        .set_local_position(child, Vec3::new(0.0, 1.0, 0.0));
    let mut editor = Editor::new(engine);
    editor.select(Some(cube));

    editor.save_scene(&path).expect("save scene");
    assert!(path.exists(), "save creates parent directories");
    // Mutate the live scene, then reload from disk.
    editor.move_selected(Vec3::new(1.0, 0.0, 0.0));
    assert!(approx(
        editor.engine.scene.position(cube),
        Vec3::new(4.0, 4.0, 5.0)
    ));
    editor.open_scene(&path).expect("open scene");
    assert_eq!(editor.engine.scene.name, "EditorScene");
    assert_eq!(editor.engine.scene.object_count(), 2);
    assert!(approx(
        editor.engine.scene.position(cube),
        Vec3::new(3.0, 4.0, 5.0)
    ));
    assert!(editor
        .engine
        .scene
        .get(cube)
        .unwrap()
        .get::<Collider>()
        .is_some());
    assert_eq!(editor.selected, None, "open clears selection");
    assert!(
        !editor.can_undo() && !editor.can_redo(),
        "open clears history"
    );
    assert_eq!(editor.mode, EditorMode::Edit);

    // Errors: missing file, malformed file, empty path.
    assert!(editor.open_scene(dir.join("missing.json")).is_err());
    let bad_path = dir.join("bad.json");
    fs::write(&bad_path, "{ this is not a scene").unwrap();
    assert!(editor.open_scene(&bad_path).is_err());
    assert!(editor.save_scene("").is_err());
    assert!(editor.open_scene("").is_err());

    // Scene survives an open of a file written by another editor.
    let mut engine2 = Engine::new();
    engine2.scene.create_game_object("Other");
    let mut editor2 = Editor::new(engine2);
    editor2.open_scene(&path).unwrap();
    editor2.select(Some(cube));
    assert!(approx(
        editor2.engine.scene.position(cube),
        Vec3::new(3.0, 4.0, 5.0)
    ));

    // REPL save/open commands, including quoted path with spaces.
    let spaced = dir.join("my scene.json");
    let mut repl = Editor::new(Engine::new());
    assert!(repl.run_command("create Box").contains("Created #1"));
    assert!(repl.run_command("move 7 8 9").contains("Moved #1"));
    let saved = repl.run_command(&format!("save \"{}\"", spaced.display()));
    assert!(saved.starts_with("Saved scene to"), "{saved}");
    assert!(spaced.exists());
    assert!(repl.run_command("move 1 0 0").contains("Moved"));
    let opened = repl.run_command(&format!("open \"{}\"", spaced.display()));
    assert!(opened.starts_with("Opened scene"), "{opened}");
    repl.run_command("select Box");
    let pos = repl.inspector().unwrap().position;
    assert!(
        approx(pos, Vec3::new(7.0, 8.0, 9.0)),
        "opened scene restored saved position, got {pos:?}"
    );
    assert!(repl.run_command("open \"\"").starts_with("Error: usage"));
    let _ = fs::remove_dir_all(&dir);
}
