//! Terminal scene editor command (`edit`).

use std::fs;
use std::io::{self, BufRead, Write};
use std::path::PathBuf;

use runity::core::Scene;
use runity::prelude::*;

use crate::cli::{flag_value, positional};

pub(crate) fn cmd_edit(args: &[String]) -> Result<(), String> {
    let Some(scene_arg) = positional(args, &["--script"]) else {
        return Err("usage: runity edit <scene> [--script <file>]".to_string());
    };
    let scene_path = PathBuf::from(&scene_arg);
    let engine = if scene_path.exists() {
        let scene = Scene::load(&scene_path)
            .map_err(|e| format!("cannot load scene '{}': {e}", scene_path.display()))?;
        println!(
            "Opened {} ({} objects). Type 'help' for commands.",
            scene_path.display(),
            scene.object_count()
        );
        Engine::with_scene(scene)
    } else {
        println!(
            "Scene '{}' does not exist yet; starting a new scene. Use 'save <path>' to write it.",
            scene_path.display()
        );
        Engine::with_scene(Scene::new("Scene"))
    };
    let mut editor = Editor::new(engine);
    if editor.engine.primary_camera.is_none() {
        editor.engine.primary_camera = editor.engine.active_camera();
    }
    let mut quit = false;

    if let Some(script_path) = flag_value(args, "--script") {
        let text = fs::read_to_string(&script_path)
            .map_err(|e| format!("cannot read script '{script_path}': {e}"))?;
        for (lineno, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let result = editor.run_command(line);
            println!("[{}] {} => {}", lineno + 1, line, result);
            if line.eq_ignore_ascii_case("quit") || line.eq_ignore_ascii_case("exit") {
                quit = true;
                break;
            }
        }
        if !quit && !scene_path.exists() {
            // Nothing else to do; the user can save explicitly with a script command.
        }
        return Ok(());
    }

    let stdin = io::stdin();
    loop {
        print!("runity> ");
        io::stdout().flush().ok();
        let mut line = String::new();
        match stdin.lock().read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {}
            Err(e) => return Err(format!("cannot read input: {e}")),
        }
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let result = editor.run_command(line);
        println!("{result}");
        if line.eq_ignore_ascii_case("quit") || line.eq_ignore_ascii_case("exit") {
            break;
        }
    }
    Ok(())
}
