//! Editor tests.

use super::*;

#[test]
fn command_parser_covers_edit_play_and_error_cases() {
    let mut editor = Editor::new(Engine::new());
    assert!(editor.run_command("help").contains("Commands:"));
    assert!(editor.run_command("ls") == "(empty scene)");
    assert!(editor.run_command("mode") == "Edit");

    let out = editor.run_command("create Big Hero");
    assert!(out.contains("Created #1 'Big Hero'"), "{out}");
    assert_eq!(editor.selected(), Some(1));
    assert!(editor
        .run_command("select Big Hero")
        .contains("Selected #1"));
    let out = editor.run_command("move 1 2 3");
    assert!(out.contains("Moved #1 to (1.00, 2.00, 3.00)"), "{out}");
    assert!(approx(
        editor.engine.scene.position(1),
        Vec3::new(1.0, 2.0, 3.0)
    ));
    let out = editor.run_command("rotate 0 90 0");
    assert!(out.contains("Rotated #1"), "{out}");
    let out = editor.run_command("scale 0.5 0 0");
    assert!(out.contains("Scaled #1 to (1.50, 1.00, 1.00)"), "{out}");
    let out = editor.run_command("rename New Name");
    assert!(out.contains("Renamed #1 to 'New Name'"), "{out}");
    assert_eq!(editor.engine.scene.get(1).unwrap().name, "New Name");
    let out = editor.run_command("inspect");
    assert!(
        out.contains("'New Name'") && out.contains("position: (1.00, 2.00, 3.00)"),
        "{out}"
    );
    let out = editor.run_command("ls");
    assert!(out.contains("#1 New Name"), "{out}");

    let out = editor.run_command("duplicate");
    assert!(out.contains("Duplicated as #2"), "{out}");
    assert_eq!(editor.selected(), Some(2));
    assert!(editor.run_command("ls").contains("#2 New Name"));
    assert!(editor.run_command("delete").contains("Deleted #2"));
    assert!(editor.run_command("ls").lines().count() == 1);

    let out = editor.run_command("undo");
    assert_eq!(out, "Undid: Delete", "{out}");
    assert!(editor.engine.scene.contains(2));
    let out = editor.run_command("redo");
    assert_eq!(out, "Redid: Delete", "{out}");
    assert!(!editor.engine.scene.contains(2));
    assert_eq!(editor.run_command("undo"), "Undid: Delete");
    assert!(editor
        .run_command("create Standalone")
        .contains("Created #3"));

    // Error handling.
    assert!(editor.run_command("").starts_with("Error:"));
    assert!(editor
        .run_command("frobnicate")
        .starts_with("Error: unknown command"));
    assert!(editor
        .run_command("select Missing")
        .starts_with("Error: no object matches"));
    assert!(editor.run_command("select").starts_with("Error: usage"));
    assert!(editor.run_command("create").starts_with("Error: usage"));
    assert!(editor.run_command("create").starts_with("Error: usage"));
    assert!(editor.run_command("rename").starts_with("Error: usage"));
    assert!(editor.run_command("move 1 2").starts_with("Error: usage"));
    assert!(editor.run_command("move a b c").starts_with("Error: usage"));
    assert!(editor
        .run_command("move 1 2 inf")
        .starts_with("Error: usage"));
    assert!(editor
        .run_command("scale 1 2 3 4")
        .starts_with("Error: usage"));
    assert!(editor.run_command("save").starts_with("Error: usage"));
    assert!(editor.run_command("open").starts_with("Error: usage"));
    assert!(editor.run_command("select none") == "Selection cleared");
    assert!(editor
        .run_command("move 1 0 0")
        .starts_with("Error: nothing selected"));
    assert!(editor
        .run_command("rename X")
        .starts_with("Error: nothing selected"));
    assert!(editor
        .run_command("duplicate")
        .starts_with("Error: nothing selected"));
    assert!(editor
        .run_command("delete")
        .starts_with("Error: nothing selected"));
    assert!(editor.run_command("inspect") == "No selection");
    assert!(editor
        .run_command("pause")
        .starts_with("Error: not playing"));
    assert!(editor
        .run_command("resume")
        .starts_with("Error: not paused"));
    assert!(editor
        .run_command("step")
        .starts_with("Error: not playing or paused"));
    assert!(editor
        .run_command("stop")
        .starts_with("Error: not playing or paused"));
    assert!(editor
        .run_command("open /definitely/not/a/scene.json")
        .starts_with("Error:"));

    // Play / step / stop through commands.
    assert!(editor.run_command("select 1").contains("Selected #1"));
    let before = editor.engine.scene.position(1);
    assert_eq!(editor.run_command("play"), "Playing");
    assert!(editor.run_command("mode") == "Playing");
    assert!(editor.run_command("play").starts_with("Error:"));
    assert!(editor.run_command("step").starts_with("Stepped:"));
    assert!(editor.run_command("step 0.05").starts_with("Stepped:"));
    assert!(editor.run_command("step abc").starts_with("Error:"));
    assert!(editor.run_command("step -1").starts_with("Error:"));
    assert_eq!(editor.run_command("pause"), "Paused");
    assert!(editor.run_command("step").starts_with("Stepped:"));
    assert!(editor.run_command("mode") == "Paused");
    assert_eq!(editor.run_command("resume"), "Playing");
    assert!(editor.edit_scene("Runtime", |s| {
        s.set_position(1, Vec3::new(42.0, 0.0, 0.0));
    }));
    assert_eq!(editor.run_command("stop"), "Stopped");
    assert!(editor.run_command("mode") == "Edit");
    assert!(
        approx(editor.engine.scene.position(1), before),
        "stop restored scene through REPL"
    );
    let stats = editor.run_command("stats");
    assert!(
        stats.contains("mode: Edit") && stats.contains("objects:"),
        "{stats}"
    );
    assert_eq!(editor.run_command("quit"), "Quit");
}
