//! Animation clip files and external clip references for scenes and prefabs.
//!
//! Animation clips serialize as JSON. An [`ExternalAnimationClip`] component references a
//! clip file by asset path; scene and prefab loaders resolve the path relative to the
//! containing file, load the clip, add it to the object's [`Animator`] (creating a clip
//! animator when needed), and start it when `play_on_load` is true.

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::assets::resolve_asset_path;
use crate::core::{GameObject, Prefab, Scene};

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
/// stays on the object so saving the scene or prefab keeps the reference.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExternalAnimationClip {
    /// Path to the clip JSON file. Relative paths resolve from the scene or prefab folder.
    pub path: String,
    /// Optional library name override. `None` uses the clip name or file stem.
    #[serde(default)]
    pub name: Option<String>,
    /// When true (the default), start this clip when the scene or prefab loads.
    #[serde(default = "default_play_on_load")]
    pub play_on_load: bool,
}

impl ExternalAnimationClip {
    /// Creates a reference to `path` that starts playing when the scene or prefab loads.
    pub fn new(path: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            name: None,
            play_on_load: true,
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

/// Resolves and attaches every [`ExternalAnimationClip`] in `scene`.
///
/// Paths resolve relative to `source_file`, the scene file that contains the references.
/// Each clip is added to the object's [`Animator`], creating one when the object has none.
/// References with `play_on_load` start that clip.
pub fn resolve_scene_animation_clips(
    scene: &mut Scene,
    source_file: impl AsRef<Path>,
) -> Result<(), String> {
    let source_file = source_file.as_ref();
    for object in scene.objects.values_mut() {
        resolve_object_animation_clips(object, source_file)?;
    }
    Ok(())
}

/// Resolves and attaches every [`ExternalAnimationClip`] in `prefab`.
///
/// Paths resolve relative to `source_file`, the prefab file that contains the references.
pub fn resolve_prefab_animation_clips(
    prefab: &mut Prefab,
    source_file: impl AsRef<Path>,
) -> Result<(), String> {
    let source_file = source_file.as_ref();
    for object in &mut prefab.objects {
        resolve_object_animation_clips(object, source_file)?;
    }
    Ok(())
}

fn resolve_object_animation_clips(
    object: &mut GameObject,
    source_file: &Path,
) -> Result<(), String> {
    let references: Vec<ExternalAnimationClip> =
        object.all::<ExternalAnimationClip>().cloned().collect();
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
            Some(name) => name.to_string(),
            None => {
                let clip_name = clip.name.trim();
                if clip_name.is_empty() {
                    "Clip".to_string()
                } else {
                    clip_name.to_string()
                }
            }
        };
        if object.get::<Animator>().is_none() {
            object.add(Animator::new(AnimatorController::new("ClipPlayer")));
        }
        let Some(animator) = object.get_mut::<Animator>() else {
            return Err(context("object has no animator after creation".to_string()));
        };
        animator.add_clip_named(key.clone(), clip);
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
    Ok(())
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
}
