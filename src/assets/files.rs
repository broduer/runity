use std::fs;
use std::path::{Path, PathBuf};

use crate::audio::DownmixPresetLibrary;
use crate::core::{Entity, Prefab, PrefabInstance, Scene};

use super::obj::{resolve_asset_path, resolve_prefab_assets, resolve_scene_assets};
use super::record::AssetResult;
use super::settings::ProjectSettings;

/// Converts a source file path to an absolute path so later refreshes do not depend on the
/// current working directory. Existing files resolve through the filesystem canonicalizer;
/// missing relative paths join the current directory.
pub(crate) fn normalize_source_path(source_file: &Path) -> PathBuf {
    if let Ok(path) = fs::canonicalize(source_file) {
        return path;
    }
    if source_file.is_absolute() {
        return source_file.to_path_buf();
    }
    std::env::current_dir().map_or_else(|_| source_file.to_path_buf(), |cwd| cwd.join(source_file))
}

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
    resolve_scene_downmix_presets(&mut scene, path)?;
    resolve_scene_instance_downmix_presets(&mut scene, path)?;
    resolve_scene_assets(&mut scene, path)?;
    crate::animation::resolve_scene_animation_clips(&mut scene, path)?;
    scene.source_file = Some(normalize_source_path(path));
    Ok(scene)
}

/// Returns `true` when the selected preset is not embedded and a non-empty linked preset file
/// is configured, so loading or refreshing the linked library needs a source file path.
pub(crate) fn linked_downmix_needed(
    selected: Option<&str>,
    embedded: &DownmixPresetLibrary,
    linked_file: Option<&str>,
) -> bool {
    let Some(selected) = selected.map(str::trim).filter(|name| !name.is_empty()) else {
        return false;
    };
    if embedded.get(selected).is_some() {
        return false;
    }
    linked_file
        .map(str::trim)
        .is_some_and(|path| !path.is_empty())
}

/// Loads the linked library for a selection when it is needed. Returns an empty library and
/// `false` when there is no selection, the selection is embedded, or no link is set. Errors
/// leave the caller's existing cache untouched because nothing is assigned on failure.
fn load_linked_downmix_presets(
    selected: Option<&str>,
    embedded: &DownmixPresetLibrary,
    linked_file: Option<&str>,
    source_file: &Path,
) -> AssetResult<(DownmixPresetLibrary, bool)> {
    let Some(selected) = selected.map(str::trim).filter(|name| !name.is_empty()) else {
        return Ok((DownmixPresetLibrary::new(), false));
    };
    if embedded.get(selected).is_some() {
        return Ok((DownmixPresetLibrary::new(), false));
    }
    let Some(linked_file) = linked_file.map(str::trim).filter(|path| !path.is_empty()) else {
        return Ok((DownmixPresetLibrary::new(), false));
    };
    let path = resolve_asset_path(source_file, linked_file)?;
    let library = DownmixPresetLibrary::load(&path).map_err(|error| {
        format!(
            "failed to load linked downmix presets '{}': {error}",
            path.display()
        )
    })?;
    Ok((library, true))
}

/// Resolves the scene's linked downmix preset library when the selected preset has no
/// embedded definition. Returns `true` when a linked library file was loaded and `false`
/// when no linked library was needed (no selection, embedded selection or no link). Linked
/// definitions are cached at runtime only, so saving the scene keeps the link and embedded
/// definitions win when both exist. Missing selection or link fields leave the scene with an
/// empty cache so name-only legacy files still load. On error the previous cache is kept.
pub(crate) fn resolve_scene_downmix_presets(
    scene: &mut Scene,
    source_file: impl AsRef<Path>,
) -> AssetResult<bool> {
    let selected = scene.audio_downmix_preset.clone();
    let linked_file = scene.audio_downmix_preset_file.clone();
    let (linked, loaded) = load_linked_downmix_presets(
        selected.as_deref(),
        &scene.audio_downmix_presets,
        linked_file.as_deref(),
        source_file.as_ref(),
    )?;
    scene.audio_downmix_linked_presets = linked;
    Ok(loaded)
}

/// Resolves the linked downmix preset library of every prefab instance root in `scene` relative
/// to its prefab file, falling back to the scene file for in-memory prefabs. Linked definitions
/// are runtime-only and errors leave the previous cache unchanged.
pub(crate) fn resolve_scene_instance_downmix_presets(
    scene: &mut Scene,
    source_file: impl AsRef<Path>,
) -> AssetResult<()> {
    let source_file = source_file.as_ref();
    let instances: Vec<(Entity, Option<PathBuf>)> = scene
        .objects
        .iter()
        .filter(|(_, object)| object.get::<PrefabInstance>().is_some())
        .map(|(&entity, _)| (entity, scene.prefab_source_for_object(entity)))
        .collect();
    for (entity, prefab_source) in instances {
        let base = match prefab_source {
            Some(path) if path.is_absolute() => path,
            Some(path) => source_file
                .parent()
                .map(|parent| parent.join(&path))
                .unwrap_or(path),
            None => normalize_source_path(source_file),
        };
        if let Some(instance) = scene
            .get_mut(entity)
            .and_then(|object| object.get_mut::<PrefabInstance>())
        {
            resolve_prefab_instance_downmix_presets(instance, &base)?;
        }
    }
    Ok(())
}

/// Resolves the prefab's linked downmix preset library, using the same runtime cache and
/// legacy rules as scene loading. Returns `true` when a linked library file was loaded and
/// leaves the previous cache unchanged on error.
pub(crate) fn resolve_prefab_downmix_presets(
    prefab: &mut Prefab,
    source_file: impl AsRef<Path>,
) -> AssetResult<bool> {
    let selected = prefab.audio_downmix_preset.clone();
    let linked_file = prefab.audio_downmix_preset_file.clone();
    let (linked, loaded) = load_linked_downmix_presets(
        selected.as_deref(),
        &prefab.audio_downmix_presets,
        linked_file.as_deref(),
        source_file.as_ref(),
    )?;
    prefab.audio_downmix_linked_presets = linked;
    Ok(loaded)
}

/// Resolves a prefab instance's linked downmix preset library relative to its prefab file.
pub(crate) fn resolve_prefab_instance_downmix_presets(
    instance: &mut PrefabInstance,
    source_file: impl AsRef<Path>,
) -> AssetResult<bool> {
    let selected = instance.audio_downmix_preset.clone();
    let linked_file = instance.audio_downmix_preset_file.clone();
    let (linked, loaded) = load_linked_downmix_presets(
        selected.as_deref(),
        &instance.audio_downmix_presets,
        linked_file.as_deref(),
        source_file.as_ref(),
    )?;
    instance.audio_downmix_linked_presets = linked;
    Ok(loaded)
}

/// Resolves the settings' linked downmix preset library, using the same runtime cache and
/// legacy rules as scene loading. Returns `true` when a linked library file was loaded and
/// leaves the previous cache unchanged on error.
pub(crate) fn resolve_project_downmix_presets(
    settings: &mut ProjectSettings,
    source_file: impl AsRef<Path>,
) -> AssetResult<bool> {
    let selected = settings.audio_downmix_preset().map(str::to_string);
    let linked_file = settings.audio_downmix_preset_file().map(str::to_string);
    let (linked, loaded) = load_linked_downmix_presets(
        selected.as_deref(),
        &settings.audio_downmix_presets,
        linked_file.as_deref(),
        source_file.as_ref(),
    )?;
    settings.audio_downmix_linked_presets = linked;
    Ok(loaded)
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
    resolve_prefab_downmix_presets(&mut prefab, path)?;
    resolve_prefab_assets(&mut prefab, path)?;
    crate::animation::resolve_prefab_animation_clips(&mut prefab, path)?;
    prefab.source_file = Some(normalize_source_path(path));
    Ok(prefab)
}
