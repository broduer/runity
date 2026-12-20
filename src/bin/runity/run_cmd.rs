//! Playback command (`run`).

use std::fs;
use std::path::PathBuf;

use runity::assets::ProjectSettings;
use runity::core::Scene;
use runity::prelude::*;

use crate::cli::{flag_value, parse_usize_flag, positional};

pub(crate) fn cmd_run(args: &[String]) -> Result<(), String> {
    let Some(project) = positional(
        args,
        &["--frames", "--render", "--width", "--height", "--dt"],
    ) else {
        return Err("usage: runity run <project> [--frames N] [--render <png>] [--width W] [--height H] [--dt S]".to_string());
    };
    let dir = PathBuf::from(&project);
    let project_file = if dir.is_file() {
        dir.clone()
    } else {
        dir.join("project.json")
    };
    let settings = ProjectSettings::load(&project_file)
        .map_err(|e| format!("cannot load project '{}': {e}", project_file.display()))?;
    let project_root = if dir.is_file() {
        dir.parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."))
    } else {
        dir.clone()
    };
    let scene_rel = if settings.default_scene.trim().is_empty() {
        "Scenes/Main.runity.json"
    } else {
        settings.default_scene.as_str()
    };
    let scene_path = project_root.join(scene_rel);
    let scene = Scene::load(&scene_path)
        .map_err(|e| format!("cannot load scene '{}': {e}", scene_path.display()))?;

    let frames = parse_usize_flag(args, "--frames", 60)?;
    let width = parse_usize_flag(args, "--width", 640)?;
    let height = parse_usize_flag(args, "--height", 400)?;
    let dt = match flag_value(args, "--dt") {
        None => 1.0 / 60.0,
        Some(v) => v
            .parse::<f32>()
            .ok()
            .filter(|d| d.is_finite() && *d > 0.0)
            .ok_or_else(|| format!("invalid --dt value '{v}': expected a positive number"))?,
    };

    let mut engine = Engine::with_scene(scene);
    engine.primary_camera = engine.active_camera();
    engine.ui_screen_size = Vec2::new(width as f32, height as f32);
    for _ in 0..frames {
        engine.update(dt);
    }
    println!(
        "Ran '{}' for {} frames ({:.2}s simulated), {} objects, scene time {:.2}s",
        settings.project_name,
        frames,
        frames as f32 * dt,
        engine.scene.object_count(),
        engine.time.time
    );
    if let Some(render_path) = flag_value(args, "--render") {
        let image = engine.render(width, height)?;
        let path = PathBuf::from(&render_path);
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("cannot create render directory: {e}"))?;
            }
        }
        image.save_png(&path)?;
        println!(
            "Rendered {}x{} image to {} ({} objects, {} triangles, {} draw calls)",
            width,
            height,
            path.display(),
            engine.last_render_stats.visible_objects,
            engine.last_render_stats.triangles_submitted,
            engine.last_render_stats.draw_calls
        );
    }
    Ok(())
}
