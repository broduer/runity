//! Animation clip files and external clip references for scenes and prefabs.
//!
//! Animation clips serialize as JSON. An [`ExternalAnimationClip`] component references a
//! clip file by asset path; scene and prefab loaders resolve the path relative to the
//! containing file, load the clip, add it to the object's [`Animator`] (creating a clip
//! animator when needed), and start it when `play_on_load` is true.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::assets::resolve_asset_path;
use crate::core::{Entity, GameObject, Prefab, Scene};

use super::animator::{Animator, AnimatorController};
use super::clip::AnimationClip;

fn default_play_on_load() -> bool {
    true
}

/// Component that references an animation clip JSON file by asset path.
///
/// Scene and prefab loaders resolve `path` relative to the file that contains the component
/// (absolute paths are used as written), parse the clip, and add it to the object's
/// [`Animator`] under `name` (or the clip's own name / file stem when `name` is `None`).
/// When `play_on_load` is true the clip starts from time zero after loading. The component
/// stays on the object so saving the scene or prefab keeps the reference. Each component
/// also remembers its last loaded library key at runtime, so refreshing stays correct when
/// components are reordered or removed; equality compares only the saved reference fields.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ExternalAnimationClip {
    /// Path to the clip JSON file. Relative paths resolve from the scene or prefab folder.
    pub path: String,
    /// Optional library name override. `None` uses the clip name or file stem.
    #[serde(default)]
    pub name: Option<String>,
    /// When true (the default), start this clip when the scene or prefab loads.
    #[serde(default = "default_play_on_load")]
    pub play_on_load: bool,
    /// Library key last resolved or refreshed for this reference. Runtime-only.
    #[serde(skip)]
    pub(crate) linked_key: Option<String>,
}

impl PartialEq for ExternalAnimationClip {
    fn eq(&self, other: &Self) -> bool {
        self.path == other.path
            && self.name == other.name
            && self.play_on_load == other.play_on_load
    }
}

impl Eq for ExternalAnimationClip {}

impl ExternalAnimationClip {
    /// Creates a reference to `path` that starts playing when the scene or prefab loads.
    pub fn new(path: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            name: None,
            play_on_load: true,
            linked_key: None,
        }
    }

    /// Stores the loaded clip under `name` instead of its own name.
    pub fn with_name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// Sets whether the clip starts automatically when loaded.
    pub fn with_play_on_load(mut self, play_on_load: bool) -> Self {
        self.play_on_load = play_on_load;
        self
    }

    /// Returns the library key recorded for this reference by the last load or refresh.
    pub fn linked_key(&self) -> Option<&str> {
        self.linked_key.as_deref()
    }
}

crate::impl_component!(ExternalAnimationClip, "ExternalAnimationClip");

/// Writes `clip` as pretty-printed JSON to `path`, creating parent folders when needed.
pub fn save_animation_clip(clip: &AnimationClip, path: impl AsRef<Path>) -> Result<(), String> {
    let path = path.as_ref();
    if path.as_os_str().is_empty() {
        return Err("cannot save animation clip: path is empty".to_string());
    }
    if path.is_dir() {
        return Err(format!(
            "cannot save animation clip '{}': path is a directory",
            path.display()
        ));
    }
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("cannot create directory '{}': {e}", parent.display()))?;
        }
    }
    let json = serde_json::to_string_pretty(clip)
        .map_err(|e| format!("failed to serialize animation clip: {e}"))?;
    fs::write(path, json)
        .map_err(|e| format!("cannot write animation clip '{}': {e}", path.display()))
}

fn clip_stem(path: &Path) -> Option<&str> {
    let stem = path.file_stem()?.to_str()?;
    let stem = stem.strip_suffix(".clip").unwrap_or(stem);
    if stem.trim().is_empty() {
        None
    } else {
        Some(stem)
    }
}

/// Reads and parses an animation clip JSON file from `path`.
///
/// The clip is sanitized (finite keys sorted, events sorted) before returning. When the clip
/// has no name, the file stem becomes its name (with a `.clip` suffix stripped, so
/// `wave.clip.json` becomes `wave`). A missing, directory, unreadable, or malformed file
/// returns an error that names the path.
pub fn load_animation_clip(path: impl AsRef<Path>) -> Result<AnimationClip, String> {
    let path = path.as_ref();
    if path.as_os_str().is_empty() {
        return Err("cannot load animation clip: path is empty".to_string());
    }
    if path.is_dir() {
        return Err(format!(
            "cannot load animation clip '{}': path is a directory",
            path.display()
        ));
    }
    let text = fs::read_to_string(path)
        .map_err(|e| format!("cannot read animation clip '{}': {e}", path.display()))?;
    let clip: AnimationClip = serde_json::from_str(&text)
        .map_err(|e| format!("cannot parse animation clip '{}': {e}", path.display()))?;
    let mut clip = clip.sanitized();
    if clip.name.trim().is_empty() {
        if let Some(stem) = clip_stem(path) {
            clip.name = stem.to_string();
        }
    }
    Ok(clip)
}

struct LoadedClip {
    reference: ExternalAnimationClip,
    old_key: Option<String>,
    key: String,
    clip: AnimationClip,
}

fn clip_key_name(key: &str) -> String {
    let trimmed = key.trim();
    if trimmed.is_empty() {
        "Clip".to_string()
    } else {
        trimmed.to_string()
    }
}

fn record_object_clip_keys(object: &mut GameObject, keys: &[String]) {
    let mut keys = keys.iter();
    for reference in object.all_mut::<ExternalAnimationClip>() {
        if let Some(key) = keys.next() {
            reference.linked_key = Some(key.clone());
        }
    }
}

/// Resolves and attaches every [`ExternalAnimationClip`] in `scene`.
///
/// Paths resolve relative to `source_file`, the scene file that contains the references,
/// except references inside a prefab instance subtree, which resolve relative to that
/// instance's prefab file. Each clip is added to the object's [`Animator`], creating one when
/// the object has none. References with `play_on_load` start that clip. Every clip is loaded
/// before any animator changes, and each component records its loaded library key at runtime
/// for later refresh calls.
pub fn resolve_scene_animation_clips(
    scene: &mut Scene,
    source_file: impl AsRef<Path>,
) -> Result<(), String> {
    let source_file = source_file.as_ref();
    let mut loaded = Vec::new();
    for (&entity, object) in &scene.objects {
        let source = scene
            .prefab_source_for_object(entity)
            .unwrap_or_else(|| source_file.to_path_buf());
        loaded.push((entity, load_object_animation_clips(object, Some(&source))?));
    }
    for (entity, clips) in loaded {
        let Some(object) = scene.get_mut(entity) else {
            continue;
        };
        let keys: Vec<String> = clips.iter().map(|item| item.key.clone()).collect();
        for item in clips {
            apply_initial_clip(object, item);
        }
        record_object_clip_keys(object, &keys);
    }
    Ok(())
}

/// Resolves and attaches every [`ExternalAnimationClip`] in `prefab`.
///
/// Paths resolve relative to `source_file`, the prefab file that contains the references,
/// except references inside a nested prefab instance subtree, which resolve relative to that
/// nested prefab file.
pub fn resolve_prefab_animation_clips(
    prefab: &mut Prefab,
    source_file: impl AsRef<Path>,
) -> Result<(), String> {
    let source_file = source_file.as_ref();
    let mut loaded = Vec::new();
    for object in &prefab.objects {
        let source = prefab
            .prefab_source_for_object(object.id)
            .unwrap_or_else(|| source_file.to_path_buf());
        loaded.push(load_object_animation_clips(object, Some(&source))?);
    }
    for (object, clips) in prefab.objects.iter_mut().zip(loaded) {
        let keys: Vec<String> = clips.iter().map(|item| item.key.clone()).collect();
        for item in clips {
            apply_initial_clip(object, item);
        }
        record_object_clip_keys(object, &keys);
    }
    Ok(())
}

/// Reloads every [`ExternalAnimationClip`] in `scene` relative to `source_file` for objects
/// outside prefab instance subtrees, and relative to each instance's prefab file for objects
/// inside prefab instance subtrees.
///
/// Returns the number of changed linked clip references. All clips are loaded before any
/// animator changes, so an error leaves the previous clips, playback cursors, crossfades,
/// layers and active clip names unchanged. Existing linked clips keep their current playback
/// state and cursor; an explicit name override or renamed clip moves active playback and
/// layers to the new library key and removes the old linked key when no other reference uses
/// it. When several references shared one old key, active playback follows the new key of the
/// last refreshed reference, matching load order. A missing animator is recreated and treated
/// like an initial load, so `play_on_load` applies again. Linked clips whose reference
/// component was removed are removed from the animator and counted as changed.
pub(crate) fn refresh_scene_animation_clips(
    scene: &mut Scene,
    default_source: Option<&Path>,
) -> Result<usize, String> {
    let mut loaded: BTreeMap<Entity, Vec<LoadedClip>> = BTreeMap::new();
    for (&entity, object) in &scene.objects {
        let source = scene
            .prefab_source_for_object(entity)
            .or_else(|| default_source.map(Path::to_path_buf));
        let clips = load_object_animation_clips(object, source.as_deref())?;
        if !clips.is_empty() {
            loaded.insert(entity, clips);
        }
    }
    let entities: Vec<Entity> = scene.objects.keys().copied().collect();
    let mut changed = 0;
    for entity in entities {
        let Some(object) = scene.get_mut(entity) else {
            continue;
        };
        let items = loaded.remove(&entity).unwrap_or_default();
        changed += refresh_object_animation_clips(object, items);
    }
    Ok(changed)
}

/// Reloads every [`ExternalAnimationClip`] in `prefab` relative to `source_file` (or a nested
/// prefab instance's prefab file) and returns the number of changed clip references. Loading
/// is transactional and playback state, cursor, layers and crossfades are preserved.
pub(crate) fn refresh_prefab_animation_clips(
    prefab: &mut Prefab,
    source_file: Option<&Path>,
) -> Result<usize, String> {
    let mut loaded = Vec::with_capacity(prefab.objects.len());
    for object in &prefab.objects {
        let source = prefab
            .prefab_source_for_object(object.id)
            .or_else(|| source_file.map(Path::to_path_buf));
        loaded.push(load_object_animation_clips(object, source.as_deref())?);
    }
    let mut changed = 0;
    for (object, items) in prefab.objects.iter_mut().zip(loaded) {
        changed += refresh_object_animation_clips(object, items);
    }
    Ok(changed)
}

fn refresh_object_animation_clips(object: &mut GameObject, items: Vec<LoadedClip>) -> usize {
    let old_animator = object.get::<Animator>();
    let had_animator = old_animator.is_some();
    let old_linked: BTreeSet<String> = old_animator
        .map(Animator::linked_clip_keys)
        .unwrap_or_default();
    if items.is_empty() {
        let mut changed = 0;
        if let Some(animator) = object.get_mut::<Animator>() {
            for key in old_linked {
                if animator.remove_clip(&key).is_some() {
                    changed += 1;
                }
            }
        }
        return changed;
    }
    if !had_animator {
        object.add(Animator::new(AnimatorController::new("ClipPlayer")));
    }
    let mut changed = 0;
    let mut remap = BTreeMap::new();
    let mut final_keys = BTreeSet::new();
    let mut old_component_keys = BTreeSet::new();
    let mut component_keys = Vec::with_capacity(items.len());
    for item in items {
        let LoadedClip {
            reference,
            old_key: recorded_key,
            key: raw_key,
            mut clip,
        } = item;
        let key = clip_key_name(&raw_key);
        let old_key = if had_animator {
            recorded_key.map(|key| clip_key_name(&key))
        } else {
            None
        };
        if let Some(old_key) = old_key {
            old_component_keys.insert(old_key.clone());
            clip.name = key.clone();
            let clip_changed = object
                .get::<Animator>()
                .and_then(|animator| animator.clip(&old_key))
                .map_or(true, |old| old_key != key || old != &clip);
            if clip_changed {
                changed += 1;
            }
            if let Some(animator) = object.get_mut::<Animator>() {
                animator.replace_linked_clip(&key, clip);
            }
            remap.insert(old_key, key.clone());
        } else {
            apply_initial_clip(
                object,
                LoadedClip {
                    reference,
                    old_key: None,
                    key: key.clone(),
                    clip,
                },
            );
            changed += 1;
        }
        final_keys.insert(key.clone());
        component_keys.push(key);
    }
    if let Some(animator) = object.get_mut::<Animator>() {
        if !remap.is_empty() {
            animator.remap_clip_keys(&remap);
        }
        let mut stale_candidates = old_linked;
        stale_candidates.extend(old_component_keys.iter().cloned());
        for old_key in stale_candidates {
            if !final_keys.contains(&old_key) && animator.remove_clip(&old_key).is_some() {
                if !old_component_keys.contains(&old_key) {
                    changed += 1;
                }
            }
        }
    }
    record_object_clip_keys(object, &component_keys);
    changed
}

fn load_object_animation_clips(
    object: &GameObject,
    source_file: Option<&Path>,
) -> Result<Vec<LoadedClip>, String> {
    let references: Vec<ExternalAnimationClip> =
        object.all::<ExternalAnimationClip>().cloned().collect();
    if references.is_empty() {
        return Ok(Vec::new());
    }
    let Some(source_file) = source_file else {
        return Err(format!(
            "cannot refresh external animation clips on '{}': no source file path",
            object.name
        ));
    };
    let mut loaded = Vec::with_capacity(references.len());
    for reference in references {
        let context = |message: String| {
            format!(
                "failed to resolve external animation clip '{}' from '{}': {message}",
                reference.path,
                source_file.display()
            )
        };
        let resolved = resolve_asset_path(source_file, &reference.path).map_err(&context)?;
        let clip = load_animation_clip(&resolved).map_err(&context)?;
        let key = match reference
            .name
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
        {
            Some(name) => clip_key_name(name),
            None => clip_key_name(clip.name.trim()),
        };
        loaded.push(LoadedClip {
            old_key: reference.linked_key.clone(),
            reference,
            key,
            clip,
        });
    }
    Ok(loaded)
}

fn apply_initial_clip(object: &mut GameObject, item: LoadedClip) {
    let LoadedClip {
        reference,
        key,
        clip,
        ..
    } = item;
    let key = clip_key_name(&key);
    if object.get::<Animator>().is_none() {
        object.add(Animator::new(AnimatorController::new("ClipPlayer")));
    }
    let Some(animator) = object.get_mut::<Animator>() else {
        return;
    };
    animator.add_clip_named(key.clone(), clip);
    animator.mark_linked_clip(&key);
    if reference.play_on_load {
        let _ = animator.play_clip(&key);
    } else if animator.current_clip() == Some(key.as_str()) {
        // Replacing the clip that is already playing with a paused reference must not
        // silently keep playing the new asset.
        animator.stop_clip();
    } else if animator.start_clip.as_deref() == Some(key.as_str()) {
        animator.start_clip = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    use crate::animation::clip::{AnimationEvent, AnimationTrack, QuatKey, Vec3Key};
    use crate::assets::{load_prefab, load_scene, save_prefab, save_scene};
    use crate::engine::Engine;
    use crate::math::{Quat, Vec3};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let n = COUNTER.fetch_add(1, Ordering::SeqCst);
            let path = std::env::temp_dir().join(format!(
                "runity_animation_{}_{}_{}",
                std::process::id(),
                tag,
                n
            ));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn sample_clip(name: &str) -> AnimationClip {
        let mut clip = AnimationClip::new(name).with_looped(true);
        clip.add_track(AnimationTrack::position(
            "",
            vec![
                Vec3Key::linear(0.0, Vec3::ZERO),
                Vec3Key::linear(1.0, Vec3::new(10.0, 0.0, 0.0)),
            ],
        ));
        clip.add_track(AnimationTrack::rotation(
            "",
            vec![
                QuatKey::linear(0.0, Quat::IDENTITY),
                QuatKey::linear(1.0, Quat::from_euler(Vec3::new(0.0, 90.0, 0.0))),
            ],
        ));
        clip.add_track(AnimationTrack::scale(
            "",
            vec![
                Vec3Key::linear(0.0, Vec3::ONE),
                Vec3Key::linear(1.0, Vec3::splat(2.0)),
            ],
        ));
        clip.add_event(AnimationEvent::new(0.5, "Step"));
        clip
    }

    fn moving_clip(name: &str, x: f32) -> AnimationClip {
        let mut clip = AnimationClip::new(name);
        clip.add_track(AnimationTrack::position(
            "",
            vec![
                Vec3Key::linear(0.0, Vec3::ZERO),
                Vec3Key::linear(1.0, Vec3::new(x, 0.0, 0.0)),
            ],
        ));
        clip
    }

    fn yaw(quat: Quat) -> f32 {
        quat.euler_angles().y
    }

    #[test]
    fn saves_and_loads_animation_clip_json() {
        let tmp = TempDir::new("roundtrip");
        let clip = sample_clip("Wave");
        let path = tmp.path().join("animations/wave.clip.json");
        save_animation_clip(&clip, &path).unwrap();

        let loaded = load_animation_clip(&path).unwrap();
        assert_eq!(loaded.name, "Wave");
        assert!(loaded.looped);
        assert_eq!(loaded.tracks.len(), 3);
        assert_eq!(loaded.events.len(), 1);
        assert_eq!(loaded.events[0].function, "Step");
        assert!((loaded.duration() - 1.0).abs() < 1e-5);
        let mut scene = Scene::new("roundtrip");
        let root = scene.create_game_object("Root");
        loaded.evaluate(&mut scene, root, 0.5);
        assert!((scene.local_position(root).x - 5.0).abs() < 1e-4);
        assert!((yaw(scene.local_rotation(root)) - 45.0).abs() < 0.5);
        assert!((scene.local_scale(root).x - 1.5).abs() < 1e-4);

        // A clip with an empty name takes the file stem.
        let mut unnamed = AnimationClip::new("");
        unnamed.add_track(AnimationTrack::position(
            "",
            vec![Vec3Key::linear(0.0, Vec3::ZERO)],
        ));
        let unnamed_path = tmp.path().join("fallback.clip.json");
        save_animation_clip(&unnamed, &unnamed_path).unwrap();
        assert_eq!(load_animation_clip(&unnamed_path).unwrap().name, "fallback");

        assert!(save_animation_clip(&clip, "").is_err());
        assert!(save_animation_clip(&clip, tmp.path()).is_err());
        assert!(load_animation_clip("").is_err());
        assert!(load_animation_clip(tmp.path()).is_err());
        let missing = load_animation_clip(tmp.path().join("nope.clip.json")).unwrap_err();
        assert!(missing.contains("cannot read animation clip"), "{missing}");
        assert!(missing.contains("nope.clip.json"), "{missing}");
        let bad_path = tmp.path().join("bad.clip.json");
        fs::write(&bad_path, "this is not json").unwrap();
        let bad = load_animation_clip(&bad_path).unwrap_err();
        assert!(bad.contains("cannot parse animation clip"), "{bad}");
        assert!(bad.contains("bad.clip.json"), "{bad}");
    }

    #[test]
    fn scenes_resolve_relative_clips_and_animate_the_loaded_object() {
        let tmp = TempDir::new("scene");
        save_animation_clip(
            &sample_clip("Wave"),
            tmp.path().join("animations/wave.clip.json"),
        )
        .unwrap();
        let mut scene = Scene::new("AnimatedScene");
        let root = scene.create_game_object("Animated");
        scene
            .get_mut(root)
            .unwrap()
            .add(ExternalAnimationClip::new("../animations/wave.clip.json"));
        let scene_path = tmp.path().join("scenes/Animated.scene.json");
        save_scene(&scene, &scene_path).unwrap();

        let loaded = load_scene(&scene_path).unwrap();
        let entity = loaded.find_game_object("Animated").unwrap();
        {
            let object = loaded.get(entity).unwrap();
            assert!(object.has::<ExternalAnimationClip>());
            let animator = object
                .get::<Animator>()
                .expect("external clip adds an Animator");
            assert!(animator.clip("Wave").is_some());
            assert_eq!(animator.current_clip(), Some("Wave"));
            assert_eq!(animator.start_clip.as_deref(), Some("Wave"));
        }
        let mut engine = Engine::with_scene(loaded);
        engine.run_for(0.25, 0.05);
        let entity = engine.scene.find_game_object("Animated").unwrap();
        assert!((engine.scene.local_position(entity).x - 2.5).abs() < 1e-3);
        assert!((yaw(engine.scene.local_rotation(entity)) - 22.5).abs() < 0.5);
        assert!((engine.scene.local_scale(entity).x - 1.25).abs() < 1e-3);
        let animator = engine.scene.get(entity).unwrap().get::<Animator>().unwrap();
        assert!((animator.current_clip_time() - 0.25).abs() < 1e-3);

        let core_loaded = Scene::load(&scene_path).unwrap();
        let core_entity = core_loaded.find_game_object("Animated").unwrap();
        let core_animator = core_loaded
            .get(core_entity)
            .unwrap()
            .get::<Animator>()
            .expect("Scene::load resolves the clip");
        assert_eq!(core_animator.current_clip(), Some("Wave"));
    }

    #[test]
    fn prefabs_resolve_relative_clips_and_instantiate_animation() {
        let tmp = TempDir::new("prefab");
        save_animation_clip(
            &sample_clip("Wave"),
            tmp.path().join("animations/wave.clip.json"),
        )
        .unwrap();
        let mut scene = Scene::new("PrefabSource");
        let root = scene.create_game_object("Animated");
        scene
            .get_mut(root)
            .unwrap()
            .add(ExternalAnimationClip::new("../animations/wave.clip.json"));
        let prefab = Prefab::from_scene(&scene, root, "AnimatedPrefab").unwrap();
        let prefab_path = tmp.path().join("prefabs/Animated.prefab.json");
        save_prefab(&prefab, &prefab_path).unwrap();

        let loaded = load_prefab(&prefab_path).unwrap();
        {
            let object = &loaded.objects[0];
            let animator = object
                .get::<Animator>()
                .expect("prefab clip adds an Animator");
            assert!(animator.clip("Wave").is_some());
            assert_eq!(animator.current_clip(), Some("Wave"));
        }
        assert!(loaded.objects[0].get::<Animator>().is_some());
        let core_loaded = Prefab::load(&prefab_path).unwrap();
        assert_eq!(
            core_loaded.objects[0]
                .get::<Animator>()
                .unwrap()
                .current_clip(),
            Some("Wave")
        );

        let mut target = Scene::new("Target");
        let instance = loaded.instantiate(&mut target).unwrap();
        let mut engine = Engine::with_scene(target);
        engine.run_for(0.5, 0.05);
        let entity = engine.scene.find_game_object("Animated").unwrap();
        assert_eq!(entity, instance);
        assert!((engine.scene.local_position(entity).x - 5.0).abs() < 1e-3);
    }

    #[test]
    fn external_clip_name_override_and_manual_play() {
        let tmp = TempDir::new("paused");
        save_animation_clip(
            &sample_clip("Wave"),
            tmp.path().join("animations/wave.clip.json"),
        )
        .unwrap();
        let mut scene = Scene::new("Paused");
        let root = scene.create_game_object("Paused");
        scene.get_mut(root).unwrap().add(
            ExternalAnimationClip::new("../animations/wave.clip.json")
                .with_name("Alias")
                .with_play_on_load(false),
        );
        let path = tmp.path().join("scenes/Paused.scene.json");
        save_scene(&scene, &path).unwrap();
        let mut loaded = load_scene(&path).unwrap();
        let entity = loaded.find_game_object("Paused").unwrap();
        let animator = loaded
            .get_mut(entity)
            .unwrap()
            .get_mut::<Animator>()
            .unwrap();
        assert!(animator.clip("Alias").is_some());
        assert!(animator.clip("Wave").is_none());
        assert_eq!(animator.current_clip(), None);
        assert_eq!(animator.start_clip, None);
        assert!(animator.play_clip("Alias"));
        assert_eq!(animator.current_clip(), Some("Alias"));
    }

    #[test]
    fn unnamed_clip_files_strip_the_clip_suffix_and_paused_duplicate_stops_playback() {
        let tmp = TempDir::new("duplicate");
        let mut unnamed = AnimationClip::new("");
        unnamed.add_track(AnimationTrack::position(
            "",
            vec![
                Vec3Key::linear(0.0, Vec3::ZERO),
                Vec3Key::linear(1.0, Vec3::new(4.0, 0.0, 0.0)),
            ],
        ));
        save_animation_clip(&unnamed, tmp.path().join("animations/wave.clip.json")).unwrap();
        let mut scene = Scene::new("Duplicate");
        let root = scene.create_game_object("Double");
        {
            let object = scene.get_mut(root).unwrap();
            object.add(
                ExternalAnimationClip::new("../animations/wave.clip.json").with_name("Shared"),
            );
            object.add(
                ExternalAnimationClip::new("../animations/wave.clip.json")
                    .with_name("Shared")
                    .with_play_on_load(false),
            );
        }
        let path = tmp.path().join("scenes/Duplicate.scene.json");
        save_scene(&scene, &path).unwrap();
        let loaded = load_scene(&path).unwrap();
        let entity = loaded.find_game_object("Double").unwrap();
        let animator = loaded
            .get(entity)
            .unwrap()
            .get::<Animator>()
            .expect("Animator");
        assert!(animator.clip("Shared").is_some());
        assert_eq!(animator.current_clip(), None);
        assert_eq!(animator.start_clip, None);

        // Without an override, the unnamed clip file becomes the library key "wave".
        let mut single = Scene::new("Single");
        let obj = single.create_game_object("Single");
        single
            .get_mut(obj)
            .unwrap()
            .add(ExternalAnimationClip::new("../animations/wave.clip.json"));
        let single_path = tmp.path().join("scenes/Single.scene.json");
        save_scene(&single, &single_path).unwrap();
        let single_loaded = load_scene(&single_path).unwrap();
        let entity = single_loaded.find_game_object("Single").unwrap();
        let animator = single_loaded
            .get(entity)
            .unwrap()
            .get::<Animator>()
            .unwrap();
        assert!(animator.clip("wave").is_some());
        assert_eq!(animator.current_clip(), Some("wave"));
    }

    #[test]
    fn missing_or_bad_external_clip_files_return_errors() {
        let tmp = TempDir::new("missing");
        let mut scene = Scene::new("Missing");
        let root = scene.create_game_object("Animated");
        scene
            .get_mut(root)
            .unwrap()
            .add(ExternalAnimationClip::new("../animations/nope.clip.json"));
        let scene_path = tmp.path().join("scenes/Missing.scene.json");
        save_scene(&scene, &scene_path).unwrap();
        let err = load_scene(&scene_path).unwrap_err();
        assert!(
            err.contains("failed to resolve external animation clip"),
            "{err}"
        );
        assert!(err.contains("nope.clip.json"), "{err}");
        assert!(Scene::load(&scene_path).is_err());

        let prefab = Prefab::from_scene(&scene, root, "MissingPrefab").unwrap();
        let prefab_path = tmp.path().join("prefabs/Missing.prefab.json");
        save_prefab(&prefab, &prefab_path).unwrap();
        let err = load_prefab(&prefab_path).unwrap_err();
        assert!(
            err.contains("failed to resolve external animation clip"),
            "{err}"
        );
        assert!(err.contains("nope.clip.json"), "{err}");
        assert!(Prefab::load(&prefab_path).is_err());

        fs::create_dir_all(tmp.path().join("animations")).unwrap();
        fs::write(tmp.path().join("animations/bad.clip.json"), "{ not json").unwrap();
        let mut bad_scene = Scene::new("BadClip");
        let bad_root = bad_scene.create_game_object("Animated");
        bad_scene
            .get_mut(bad_root)
            .unwrap()
            .add(ExternalAnimationClip::new("../animations/bad.clip.json"));
        let bad_path = tmp.path().join("scenes/Bad.scene.json");
        save_scene(&bad_scene, &bad_path).unwrap();
        let err = load_scene(&bad_path).unwrap_err();
        assert!(err.contains("cannot parse animation clip"), "{err}");
        assert!(err.contains("bad.clip.json"), "{err}");
    }

    #[test]
    fn scenes_refresh_external_animation_clips_live_and_keep_state_on_error() {
        let tmp = TempDir::new("refresh");
        let clip_path = tmp.path().join("animations/wave.clip.json");
        save_animation_clip(&sample_clip("Wave"), &clip_path).unwrap();

        let mut scene = Scene::new("RefreshAnim");
        let root = scene.create_game_object("Animated");
        scene
            .get_mut(root)
            .unwrap()
            .add(ExternalAnimationClip::new("../animations/wave.clip.json"));
        let scene_path = tmp.path().join("scenes/Refresh.scene.json");
        save_scene(&scene, &scene_path).unwrap();

        let mut engine = Engine::with_scene(load_scene(&scene_path).unwrap());
        let entity = engine.scene.find_game_object("Animated").unwrap();
        assert!(engine
            .scene
            .get(entity)
            .unwrap()
            .get::<Animator>()
            .unwrap()
            .clip("Wave")
            .is_some());
        engine.run_for(0.25, 0.05);
        let time_before = engine
            .scene
            .get(entity)
            .unwrap()
            .get::<Animator>()
            .unwrap()
            .current_clip_time();
        assert!((time_before - 0.25).abs() < 1e-3, "time {time_before}");

        // An in-memory scene with a reference needs a saved or explicit source path.
        let mut orphan = Scene::new("OrphanAnim");
        let orphan_root = orphan.create_game_object("Animated");
        orphan
            .get_mut(orphan_root)
            .unwrap()
            .add(ExternalAnimationClip::new("../animations/wave.clip.json"));
        let err = orphan.refresh_external_animation_clips().unwrap_err();
        assert!(err.contains("no source file path"), "{err}");
        assert_eq!(
            Scene::new("NoClips")
                .refresh_external_animation_clips()
                .unwrap(),
            0
        );

        // Updating the clip keeps the active clip name, cursor and start clip.
        let mut updated = AnimationClip::new("Wave");
        updated.add_track(AnimationTrack::position(
            "",
            vec![
                Vec3Key::linear(0.0, Vec3::new(20.0, 0.0, 0.0)),
                Vec3Key::linear(1.0, Vec3::new(40.0, 0.0, 0.0)),
            ],
        ));
        save_animation_clip(&updated, &clip_path).unwrap();
        assert_eq!(engine.scene.refresh_external_animation_clips().unwrap(), 1);
        {
            let animator = engine.scene.get(entity).unwrap().get::<Animator>().unwrap();
            assert_eq!(animator.current_clip(), Some("Wave"));
            assert_eq!(animator.start_clip.as_deref(), Some("Wave"));
            assert!((animator.current_clip_time() - time_before).abs() < 1e-3);
            assert_eq!(animator.clip("Wave").unwrap().tracks.len(), 1);
        }
        engine.run_for(0.05, 0.05);
        let moved = engine.scene.local_position(entity);
        assert!(moved.x > 15.0, "new clip data is used: {}", moved.x);
        let time_before_rename = engine
            .scene
            .get(entity)
            .unwrap()
            .get::<Animator>()
            .unwrap()
            .current_clip_time();

        // Renaming the clip without an override migrates playback and removes the old key.
        let mut renamed = AnimationClip::new("WaveRenamed");
        renamed.add_track(AnimationTrack::position(
            "",
            vec![
                Vec3Key::linear(0.0, Vec3::new(50.0, 0.0, 0.0)),
                Vec3Key::linear(1.0, Vec3::new(60.0, 0.0, 0.0)),
            ],
        ));
        save_animation_clip(&renamed, &clip_path).unwrap();
        assert_eq!(engine.scene.refresh_external_animation_clips().unwrap(), 1);
        {
            let animator = engine.scene.get(entity).unwrap().get::<Animator>().unwrap();
            assert_eq!(animator.current_clip(), Some("WaveRenamed"));
            assert_eq!(animator.start_clip.as_deref(), Some("WaveRenamed"));
            assert!(animator.clip("Wave").is_none());
            assert!(animator.clip("WaveRenamed").is_some());
            assert!((animator.current_clip_time() - time_before_rename).abs() < 1e-3);
        }

        // Broken and missing clip files keep the old clip and playback state.
        fs::write(&clip_path, "{ not json").unwrap();
        let err = engine.scene.refresh_external_animation_clips().unwrap_err();
        assert!(
            err.contains("failed to resolve external animation clip"),
            "{err}"
        );
        let animator = engine.scene.get(entity).unwrap().get::<Animator>().unwrap();
        assert_eq!(animator.current_clip(), Some("WaveRenamed"));
        assert!(animator.clip("WaveRenamed").is_some());
        assert!((animator.current_clip_time() - time_before_rename).abs() < 1e-3);
        fs::remove_file(&clip_path).unwrap();
        let err = engine.scene.refresh_external_animation_clips().unwrap_err();
        assert!(
            err.contains("failed to resolve external animation clip"),
            "{err}"
        );
        assert!(engine
            .scene
            .get(entity)
            .unwrap()
            .get::<Animator>()
            .unwrap()
            .clip("WaveRenamed")
            .is_some());

        // Explicit source paths are remembered for later no-argument refreshes.
        save_animation_clip(&sample_clip("Wave"), &clip_path).unwrap();
        assert_eq!(
            orphan
                .refresh_external_animation_clips_from(&scene_path)
                .unwrap(),
            1
        );
        let animator = orphan.get(orphan_root).unwrap().get::<Animator>().unwrap();
        assert!(animator.clip("Wave").is_some());
        save_animation_clip(&sample_clip("Later"), &clip_path).unwrap();
        assert_eq!(orphan.refresh_external_animation_clips().unwrap(), 1);
        let animator = orphan.get(orphan_root).unwrap().get::<Animator>().unwrap();
        assert!(animator.clip("Later").is_some());
        assert!(animator.clip("Wave").is_none());
    }

    #[test]
    fn shared_clip_key_rename_follows_the_last_reference() {
        let tmp = TempDir::new("shared_rename");
        let a_path = tmp.path().join("animations/a.clip.json");
        let b_path = tmp.path().join("animations/b.clip.json");
        save_animation_clip(&moving_clip("Shared", 10.0), &a_path).unwrap();
        save_animation_clip(&moving_clip("Shared", 100.0), &b_path).unwrap();

        let mut scene = Scene::new("SharedAnim");
        let root = scene.create_game_object("Animated");
        let object = scene.get_mut(root).unwrap();
        object.add(ExternalAnimationClip::new("../animations/a.clip.json"));
        object.add(ExternalAnimationClip::new("../animations/b.clip.json"));
        let scene_path = tmp.path().join("scenes/Shared.scene.json");
        save_scene(&scene, &scene_path).unwrap();

        let mut engine = Engine::with_scene(load_scene(&scene_path).unwrap());
        let entity = engine.scene.find_game_object("Animated").unwrap();
        assert_eq!(
            engine
                .scene
                .get(entity)
                .unwrap()
                .get::<Animator>()
                .unwrap()
                .current_clip(),
            Some("Shared")
        );
        engine.run_for(0.25, 0.05);
        let time_before = engine
            .scene
            .get(entity)
            .unwrap()
            .get::<Animator>()
            .unwrap()
            .current_clip_time();

        save_animation_clip(&moving_clip("First", 20.0), &a_path).unwrap();
        save_animation_clip(&moving_clip("Second", 200.0), &b_path).unwrap();
        assert_eq!(engine.scene.refresh_external_animation_clips().unwrap(), 2);
        {
            let animator = engine.scene.get(entity).unwrap().get::<Animator>().unwrap();
            assert_eq!(animator.current_clip(), Some("Second"));
            assert_eq!(animator.start_clip.as_deref(), Some("Second"));
            assert!(animator.clip("Shared").is_none());
            assert!(animator.clip("First").is_some());
            assert!(animator.clip("Second").is_some());
            assert!((animator.current_clip_time() - time_before).abs() < 1e-3);
        }
        engine.run_for(0.05, 0.05);
        let moved = engine.scene.local_position(entity);
        assert!(moved.x > 40.0, "last reference data is active: {}", moved.x);
    }

    #[test]
    fn recreated_animator_applies_play_on_load_again() {
        let tmp = TempDir::new("recreated_animator");
        let clip_path = tmp.path().join("animations/wave.clip.json");
        save_animation_clip(&sample_clip("Wave"), &clip_path).unwrap();

        let mut scene = Scene::new("RecreatedAnim");
        let playing = scene.create_game_object("Playing");
        scene
            .get_mut(playing)
            .unwrap()
            .add(ExternalAnimationClip::new("../animations/wave.clip.json"));
        let paused = scene.create_game_object("Paused");
        scene.get_mut(paused).unwrap().add(
            ExternalAnimationClip::new("../animations/wave.clip.json").with_play_on_load(false),
        );
        let scene_path = tmp.path().join("scenes/Recreated.scene.json");
        save_scene(&scene, &scene_path).unwrap();

        let mut engine = Engine::with_scene(load_scene(&scene_path).unwrap());
        let playing = engine.scene.find_game_object("Playing").unwrap();
        let paused = engine.scene.find_game_object("Paused").unwrap();
        assert!(engine
            .scene
            .get_mut(playing)
            .unwrap()
            .remove::<Animator>()
            .is_some());
        assert!(engine
            .scene
            .get_mut(paused)
            .unwrap()
            .remove::<Animator>()
            .is_some());

        assert_eq!(engine.scene.refresh_external_animation_clips().unwrap(), 2);
        {
            let animator = engine
                .scene
                .get(playing)
                .unwrap()
                .get::<Animator>()
                .unwrap();
            assert_eq!(animator.current_clip(), Some("Wave"));
            assert_eq!(animator.start_clip.as_deref(), Some("Wave"));
            assert!(animator.clip("Wave").is_some());
        }
        {
            let animator = engine.scene.get(paused).unwrap().get::<Animator>().unwrap();
            assert_eq!(animator.current_clip(), None);
            assert_eq!(animator.start_clip, None);
            assert!(animator.clip("Wave").is_some());
        }
        engine.run_for(0.1, 0.05);
        let animator = engine
            .scene
            .get(playing)
            .unwrap()
            .get::<Animator>()
            .unwrap();
        assert!((animator.current_clip_time() - 0.1).abs() < 1e-2);
    }

    #[test]
    fn clip_linkage_survives_component_reorder_and_cleanup_removal() {
        let tmp = TempDir::new("reorder");
        save_animation_clip(
            &moving_clip("A", 1.0),
            tmp.path().join("animations/a.clip.json"),
        )
        .unwrap();
        save_animation_clip(
            &moving_clip("B", 2.0),
            tmp.path().join("animations/b.clip.json"),
        )
        .unwrap();

        let mut scene = Scene::new("Reorder");
        let root = scene.create_game_object("Animated");
        let object = scene.get_mut(root).unwrap();
        object.add(ExternalAnimationClip::new("../animations/a.clip.json"));
        object.add(ExternalAnimationClip::new("../animations/b.clip.json"));
        let scene_path = tmp.path().join("scenes/Reorder.scene.json");
        save_scene(&scene, &scene_path).unwrap();

        let mut loaded = load_scene(&scene_path).unwrap();
        let entity = loaded.find_game_object("Animated").unwrap();
        {
            let object = loaded.get(entity).unwrap();
            let keys: Vec<(&str, Option<&str>)> = object
                .all::<ExternalAnimationClip>()
                .map(|clip| (clip.path.as_str(), clip.linked_key()))
                .collect();
            assert_eq!(
                keys,
                vec![
                    ("../animations/a.clip.json", Some("A")),
                    ("../animations/b.clip.json", Some("B")),
                ]
            );
            let a = object.all::<ExternalAnimationClip>().next().unwrap();
            assert_eq!(a, &ExternalAnimationClip::new("../animations/a.clip.json"));
            let animator = object.get::<Animator>().unwrap();
            assert_eq!(animator.current_clip(), Some("B"));
            assert_eq!(animator.start_clip.as_deref(), Some("B"));
        }

        // Moving the first reference to the end keeps each component's own linked key.
        {
            let object = loaded.get_mut(entity).unwrap();
            let moved = object.remove::<ExternalAnimationClip>().unwrap();
            object.add(moved);
        }
        assert_eq!(loaded.refresh_external_animation_clips().unwrap(), 0);
        {
            let object = loaded.get(entity).unwrap();
            let keys: Vec<(&str, Option<&str>)> = object
                .all::<ExternalAnimationClip>()
                .map(|clip| (clip.path.as_str(), clip.linked_key()))
                .collect();
            assert_eq!(
                keys,
                vec![
                    ("../animations/b.clip.json", Some("B")),
                    ("../animations/a.clip.json", Some("A")),
                ]
            );
            let animator = object.get::<Animator>().unwrap();
            assert_eq!(animator.current_clip(), Some("B"));
            assert!(animator.clip("A").is_some());
            assert!(animator.clip("B").is_some());
        }

        // Removing the component that owned the active clip removes only its stale clip.
        {
            let object = loaded.get_mut(entity).unwrap();
            let removed = object.remove::<ExternalAnimationClip>().unwrap();
            assert_eq!(removed.path, "../animations/b.clip.json");
        }
        assert_eq!(loaded.refresh_external_animation_clips().unwrap(), 1);
        {
            let animator = loaded.get(entity).unwrap().get::<Animator>().unwrap();
            assert_eq!(animator.current_clip(), None);
            assert_eq!(animator.start_clip, None);
            assert!(animator.clip("B").is_none());
            assert!(animator.clip("A").is_some());
        }
        assert_eq!(loaded.refresh_external_animation_clips().unwrap(), 0);

        // Removing the last reference cleans up the remaining linked clip.
        loaded
            .get_mut(entity)
            .unwrap()
            .remove::<ExternalAnimationClip>();
        assert_eq!(loaded.refresh_external_animation_clips().unwrap(), 1);
        let animator = loaded.get(entity).unwrap().get::<Animator>().unwrap();
        assert!(animator.clip("A").is_none());
        assert!(animator.linked_clip_keys().is_empty());
        assert_eq!(loaded.refresh_external_animation_clips().unwrap(), 0);
    }

    #[test]
    fn prefabs_refresh_linked_clips_with_change_counts_and_error_preservation() {
        let tmp = TempDir::new("prefab_refresh");
        let clip_path = tmp.path().join("animations/a.clip.json");
        save_animation_clip(&moving_clip("Move", 10.0), &clip_path).unwrap();

        let mut scene = Scene::new("PrefabSource");
        let root = scene.create_game_object("Animated");
        scene
            .get_mut(root)
            .unwrap()
            .add(ExternalAnimationClip::new("../animations/a.clip.json"));
        let prefab = Prefab::from_scene(&scene, root, "AnimatedPrefab").unwrap();
        let prefab_path = tmp.path().join("prefabs/Animated.prefab.json");
        save_prefab(&prefab, &prefab_path).unwrap();

        let mut loaded = load_prefab(&prefab_path).unwrap();
        assert_eq!(
            loaded.objects[0]
                .all::<ExternalAnimationClip>()
                .next()
                .unwrap()
                .linked_key(),
            Some("Move")
        );
        assert_eq!(loaded.refresh_external_animation_clips().unwrap(), 0);
        save_animation_clip(&moving_clip("Move", 30.0), &clip_path).unwrap();
        assert_eq!(loaded.refresh_external_animation_clips().unwrap(), 1);
        {
            let animator = loaded.objects[0].get::<Animator>().unwrap();
            assert_eq!(animator.current_clip(), Some("Move"));
            assert_eq!(animator.start_clip.as_deref(), Some("Move"));
            assert!(animator.clip("Move").is_some());
        }
        assert_eq!(loaded.refresh_external_animation_clips().unwrap(), 0);

        // Invalid clip data leaves the old animator clips untouched.
        fs::write(&clip_path, "{ broken").unwrap();
        let err = loaded.refresh_external_animation_clips().unwrap_err();
        assert!(
            err.contains("failed to resolve external animation clip"),
            "{err}"
        );
        assert!(loaded.objects[0]
            .get::<Animator>()
            .unwrap()
            .clip("Move")
            .is_some());

        // An in-memory prefab needs an explicit source path, then remembers it.
        let mut manual = prefab.clone();
        let err = manual.refresh_external_animation_clips().unwrap_err();
        assert!(err.contains("no source file path"), "{err}");
        save_animation_clip(&moving_clip("Move", 50.0), &clip_path).unwrap();
        assert_eq!(
            manual
                .refresh_external_animation_clips_from(&prefab_path)
                .unwrap(),
            1
        );
        save_animation_clip(&moving_clip("Move", 70.0), &clip_path).unwrap();
        assert_eq!(manual.refresh_external_animation_clips().unwrap(), 1);
        assert_eq!(manual.refresh_external_animation_clips().unwrap(), 0);
    }
}
