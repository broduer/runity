//! Editor tests.

use super::*;

#[test]
fn play_step_stop_restores_scene_and_mode_transitions() {
    let mut engine = Engine::new();
    let hero = engine.scene.create_game_object("Hero");
    engine.scene.set_position(hero, Vec3::new(1.0, 2.0, 3.0));
    let mut editor = Editor::new(engine);
    assert_eq!(editor.mode, EditorMode::Edit);
    assert!(editor.select(Some(hero)));
    assert!(editor.move_selected(Vec3::new(1.0, 0.0, 0.0)));
    assert!(approx(
        editor.engine.scene.position(hero),
        Vec3::new(2.0, 2.0, 3.0)
    ));
    assert!(editor.can_undo());

    assert!(!editor.step(), "step must be ignored in Edit mode");
    assert!(!editor.stop());
    assert!(!editor.pause());
    assert!(!editor.resume());

    assert!(editor.play());
    assert_eq!(editor.mode, EditorMode::Playing);
    assert!(!editor.play(), "cannot play while already playing");
    let frame_before = editor.engine.time.frame_count;
    assert!(editor.step());
    assert_eq!(editor.engine.time.frame_count, frame_before + 1);
    assert_eq!(editor.mode, EditorMode::Playing);

    // Scene changes made while playing are runtime-only and are not undoable.
    let undo_before = editor.undo_len();
    assert!(editor.edit_scene("Runtime", |scene| {
        scene.set_position(hero, Vec3::new(9.0, 9.0, 9.0));
    }));
    assert!(approx(
        editor.engine.scene.position(hero),
        Vec3::new(9.0, 9.0, 9.0)
    ));
    assert_eq!(
        editor.undo_len(),
        undo_before,
        "play-mode edits must not add undo entries"
    );
    assert!(!editor.undo(), "undo is disabled while playing");

    assert!(editor.pause());
    assert_eq!(editor.mode, EditorMode::Paused);
    let frame_paused = editor.engine.time.frame_count;
    assert!(
        editor.step(),
        "step advances exactly one frame while paused"
    );
    assert_eq!(editor.engine.time.frame_count, frame_paused + 1);
    assert_eq!(
        editor.mode,
        EditorMode::Paused,
        "stepping while paused keeps Paused mode"
    );
    assert!(editor.resume());
    assert_eq!(editor.mode, EditorMode::Playing);
    assert!(editor.pause());
    assert_eq!(editor.mode, EditorMode::Paused);

    assert!(editor.stop());
    assert_eq!(editor.mode, EditorMode::Edit);
    assert!(
        approx(editor.engine.scene.position(hero), Vec3::new(2.0, 2.0, 3.0)),
        "stop restores the pre-play snapshot"
    );
    assert_eq!(editor.selected, Some(hero));
    assert!(editor.can_undo(), "edit history survives play/stop");
    assert_eq!(editor.undo_len(), undo_before);
    assert!(editor.undo());
    assert!(approx(
        editor.engine.scene.position(hero),
        Vec3::new(1.0, 2.0, 3.0)
    ));
    assert!(editor.redo());
    assert!(approx(
        editor.engine.scene.position(hero),
        Vec3::new(2.0, 2.0, 3.0)
    ));
    assert!(!editor.stop());
}
