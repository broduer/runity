use std::fs;
use std::path::Path;

use crate::audio::DownmixPresetLibrary;
use crate::core::{Prefab, Scene};

use super::obj::{resolve_prefab_assets, resolve_scene_assets};
use super::record::AssetResult;

fn ensure_file_path(path: &Path, what: &str) -> AssetResult<()> {
    if path.as_os_str().is_empty() {
        return Err(format!("cannot access {what}: path is empty"));
    }
    if path.is_dir() {
        return Err(format!(
            "cannot access {what} '{}': path is a directory",
            path.display()
        ));
    }
    Ok(())
}

fn create_parent(path: &Path) -> AssetResult<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("failed to create directory '{}': {e}", parent.display()))?;
        }
    }
    Ok(())
}

/// Serializes `scene` to JSON and writes it to `path`, creating parent folders.
pub fn save_scene(scene: &Scene, path: impl AsRef<Path>) -> AssetResult<()> {
    let path = path.as_ref();
    ensure_file_path(path, "scene")?;
    let json = scene
        .to_json()
        .map_err(|e| format!("failed to serialize scene: {e}"))?;
    create_parent(path)?;
    fs::write(path, json.as_bytes())
        .map_err(|e| format!("failed to write scene '{}': {e}", path.display()))
}

/// Reads and parses a scene JSON file.
pub fn load_scene(path: impl AsRef<Path>) -> AssetResult<Scene> {
    let path = path.as_ref();
    ensure_file_path(path, "scene")?;
    let text = fs::read_to_string(path)
        .map_err(|e| format!("failed to read scene '{}': {e}", path.display()))?;
    let mut scene = Scene::from_json(&text)
        .map_err(|e| format!("failed to load scene '{}': {e}", path.display()))?;
    resolve_scene_assets(&mut scene, path)?;
    crate::animation::resolve_scene_animation_clips(&mut scene, path)?;
    Ok(scene)
}

/// Serializes named audio downmix presets to versioned JSON at `path`, creating parent
/// folders. Scene and project settings can store the name of a saved preset.
pub fn save_downmix_presets(
    presets: &DownmixPresetLibrary,
    path: impl AsRef<Path>,
) -> AssetResult<()> {
    presets.save(path)
}

/// Loads named audio downmix presets from the JSON file at `path`.
pub fn load_downmix_presets(path: impl AsRef<Path>) -> AssetResult<DownmixPresetLibrary> {
    DownmixPresetLibrary::load(path)
}

/// Serializes `prefab` to JSON and writes it to `path`, creating parent folders.
pub fn save_prefab(prefab: &Prefab, path: impl AsRef<Path>) -> AssetResult<()> {
    let path = path.as_ref();
    ensure_file_path(path, "prefab")?;
    let json = prefab
        .to_json()
        .map_err(|e| format!("failed to serialize prefab: {e}"))?;
    create_parent(path)?;
    fs::write(path, json.as_bytes())
        .map_err(|e| format!("failed to write prefab '{}': {e}", path.display()))
}

/// Reads and parses a prefab JSON file.
pub fn load_prefab(path: impl AsRef<Path>) -> AssetResult<Prefab> {
    let path = path.as_ref();
    ensure_file_path(path, "prefab")?;
    let text = fs::read_to_string(path)
        .map_err(|e| format!("failed to read prefab '{}': {e}", path.display()))?;
    let mut prefab = Prefab::from_json(&text)
        .map_err(|e| format!("failed to load prefab '{}': {e}", path.display()))?;
    resolve_prefab_assets(&mut prefab, path)?;
    crate::animation::resolve_prefab_animation_clips(&mut prefab, path)?;
    Ok(prefab)
}
