use super::*;

#[test]
fn scene_and_prefab_files_and_assets() {
    let tmp = TempDir::new("scenes");
    let mut scene = Scene::new("Level");
    let hero = scene.create_game_object("Hero");
    scene.set_position(hero, Vec3::new(1.0, 2.0, 3.0));
    let scene_path = tmp.path().join("scenes/Level.scene.json");
    save_scene(&scene, &scene_path).unwrap();
    let loaded = load_scene(&scene_path).unwrap();
    assert_eq!(loaded.objects.len(), 1);
    let loaded_hero = loaded.roots[0];
    assert_eq!(loaded.get(loaded_hero).unwrap().name, "Hero");
    assert!((loaded.position(loaded_hero) - Vec3::new(1.0, 2.0, 3.0)).magnitude() < 1e-6);
    assert!(save_scene(&scene, "").is_err());
    assert!(load_scene(tmp.path().join("nope.json")).is_err());
    assert!(load_scene(tmp.path().join("scenes")).is_err());

    let prefab = Prefab::from_scene(&scene, hero, "HeroPrefab").unwrap();
    let prefab_path = tmp.path().join("prefabs/Hero.prefab.json");
    save_prefab(&prefab, &prefab_path).unwrap();
    let loaded_prefab = load_prefab(&prefab_path).unwrap();
    assert_eq!(loaded_prefab.name, "HeroPrefab");
    assert!(save_prefab(&prefab, "").is_err());
    assert!(load_prefab(tmp.path().join("nope.prefab.json")).is_err());

    // Scene and Prefab assets persist inside the asset database.
    let mut db = AssetDatabase::new(tmp.path().join("root"));
    let sid = db.create_asset("Level", Asset::Scene(scene));
    let pid = db.create_asset("Hero", Asset::Prefab(prefab));
    let file = tmp.path().join("db.json");
    db.save(&file).unwrap();
    let mut back = AssetDatabase::load(&file).unwrap();
    assert_eq!(back.get_typed::<Scene>(&sid).unwrap().name, "Level");
    let prefab_back = back.get_typed::<Prefab>(&pid).unwrap();
    assert_eq!(prefab_back.name, "HeroPrefab");
    assert_eq!(prefab_back.objects.len(), 1);
    assert_eq!(back.get_typed::<Scene>(&sid).unwrap().objects.len(), 1);
    // Mutable record access works.
    back.record_mut(&sid).unwrap().name = "Renamed".into();
    assert_eq!(back.record(&sid).unwrap().name, "Renamed");
}

#[test]
fn engine_refreshes_all_linked_assets_and_presets_together() {
    use crate::animation::{
        save_animation_clip, AnimationClip, AnimationTrack, ExternalAnimationClip, Vec3Key,
    };
    use crate::audio::{DownmixOptions, DownmixPresetLibrary};
    use crate::engine::Engine;
    use crate::render::MeshFilter;

    let tmp = TempDir::new("refresh-all");
    let models = tmp.path().join("models");
    let animations = tmp.path().join("animations");
    let presets = tmp.path().join("presets");
    fs::create_dir_all(&models).unwrap();
    fs::create_dir_all(&animations).unwrap();
    fs::create_dir_all(&presets).unwrap();

    let obj_path = models.join("live.obj");
    fs::write(&obj_path, "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n").unwrap();
    let clip_path = animations.join("move.clip.json");
    let clip_to = |end: f32| {
        let mut clip = AnimationClip::new("Move");
        clip.add_track(AnimationTrack::position(
            "",
            vec![
                Vec3Key::linear(0.0, Vec3::ZERO),
                Vec3Key::linear(1.0, Vec3::new(end, 0.0, 0.0)),
            ],
        ));
        clip
    };
    save_animation_clip(&clip_to(1.0), &clip_path).unwrap();
    let preset_path = presets.join("shared.json");
    let save_presets = |lfe_gain: f32| {
        let mut library = DownmixPresetLibrary::new();
        library.insert("Live", DownmixOptions::new().with_lfe_gain(lfe_gain));
        crate::assets::save_downmix_presets(&library, &preset_path).unwrap();
    };
    save_presets(0.2);

    let mut scene = Scene::new("RefreshAll");
    let mesh_entity = scene.create_game_object("Mesh");
    scene
        .get_mut(mesh_entity)
        .unwrap()
        .add(ExternalMesh::new("../models/live.obj"));
    let anim_entity = scene.create_game_object("Anim");
    scene
        .get_mut(anim_entity)
        .unwrap()
        .add(ExternalAnimationClip::new("../animations/move.clip.json"));
    scene.set_audio_downmix_preset_file("../presets/shared.json");
    scene.set_audio_downmix_preset("Live");
    let scene_path = tmp.path().join("scenes/all.scene.json");
    save_scene(&scene, &scene_path).unwrap();

    let mut settings = ProjectSettings::new("RefreshProject", "3d").unwrap();
    settings.set_audio_downmix_preset_file("../presets/shared.json");
    settings.set_audio_downmix_preset("Live");
    let settings_path = tmp.path().join("project/settings.json");
    settings.save(&settings_path).unwrap();

    let mut engine = Engine::with_scene(load_scene(&scene_path).unwrap());
    let mut loaded_settings = ProjectSettings::load(&settings_path).unwrap();
    assert!(engine.apply_scene_audio_downmix_preset());
    assert!(engine.apply_project_audio_downmix_preset(&loaded_settings));
    assert!((engine.audio_downmix_options().lfe_gain - 0.2).abs() < 1e-4);

    // Update every linked asset and preset file.
    fs::write(&obj_path, "v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nf 1 2 3 4\n").unwrap();
    save_animation_clip(&clip_to(9.0), &clip_path).unwrap();
    save_presets(0.65);

    let report = engine.refresh_all_linked_assets(Some(&mut loaded_settings));
    assert!(report.is_complete(), "{:?}", report.errors);
    assert!(report.scene_presets_reloaded);
    assert!(report.project_presets_reloaded);
    assert_eq!(report.external_meshes_reloaded, 1);
    assert_eq!(report.animation_clips_reloaded, 1);
    assert_eq!(report.total_reloaded(), 4);
    assert!(!report.is_empty());
    assert_eq!(
        engine
            .scene
            .get(mesh_entity)
            .unwrap()
            .get::<MeshFilter>()
            .unwrap()
            .mesh
            .as_ref()
            .unwrap()
            .triangle_count(),
        2
    );
    engine.run_for(0.5, 0.05);
    let x = engine.scene.local_position(anim_entity).x;
    assert!((x - 4.5).abs() < 1e-2, "refreshed clip drives pose: {x}");
    assert!((engine.audio.downmix_options().lfe_gain - 0.65).abs() < 1e-4);
    assert!((engine.scene_audio.downmix_options().lfe_gain - 0.65).abs() < 1e-4);
    assert!(
        (loaded_settings
            .audio_downmix_preset_options("Live")
            .unwrap()
            .lfe_gain
            - 0.65)
            .abs()
            < 1e-4
    );

    // A scene with no linked assets or presets refreshes to an empty report.
    let mut fresh = Engine::new();
    let empty = fresh.refresh_all_linked_assets(None);
    assert!(empty.is_empty());
    assert!(empty.is_complete());
    assert_eq!(empty.total_reloaded(), 0);

    // One failing asset does not stop the other categories; the failed category keeps its state.
    fs::write(&obj_path, "v 0 0 0\nf 1 2 3\n").unwrap();
    let partial = engine.refresh_all_linked_assets(Some(&mut loaded_settings));
    assert!(!partial.is_complete());
    assert_eq!(partial.errors.len(), 1);
    assert!(
        partial.errors[0].contains("failed to resolve external mesh"),
        "{:?}",
        partial.errors
    );
    assert!(!partial.is_empty());
    assert_eq!(partial.external_meshes_reloaded, 0);
    assert_eq!(partial.animation_clips_reloaded, 0);
    assert!(!partial.scene_presets_reloaded);
    assert!(!partial.project_presets_reloaded);
    assert_eq!(partial.prefab_presets_reloaded, 0);
    assert_eq!(partial.total_reloaded(), 0);
    assert_eq!(partial.total_changed(), 0);
    assert_eq!(
        engine
            .scene
            .get(mesh_entity)
            .unwrap()
            .get::<MeshFilter>()
            .unwrap()
            .mesh
            .as_ref()
            .unwrap()
            .triangle_count(),
        2
    );
}

#[test]
fn refresh_all_applies_scene_preset_after_project_preset() {
    use crate::audio::{DownmixOptions, DownmixPresetLibrary};
    use crate::engine::Engine;

    let tmp = TempDir::new("refresh-precedence");
    let presets = tmp.path().join("presets");
    fs::create_dir_all(&presets).unwrap();
    let preset_path = presets.join("shared.json");
    let save_presets = |scene_lfe: f32, project_lfe: f32| {
        let mut library = DownmixPresetLibrary::new();
        library.insert(
            "ScenePreset",
            DownmixOptions::new().with_lfe_gain(scene_lfe),
        );
        library.insert(
            "ProjectPreset",
            DownmixOptions::new().with_lfe_gain(project_lfe),
        );
        crate::assets::save_downmix_presets(&library, &preset_path).unwrap();
    };
    save_presets(0.2, 0.8);

    let mut scene = Scene::new("Precedence");
    scene.set_audio_downmix_preset_file("../presets/shared.json");
    scene.set_audio_downmix_preset("ScenePreset");
    let scene_path = tmp.path().join("scenes/precedence.scene.json");
    save_scene(&scene, &scene_path).unwrap();

    let mut settings = ProjectSettings::new("PrecedenceProject", "3d").unwrap();
    settings.set_audio_downmix_preset_file("../presets/shared.json");
    settings.set_audio_downmix_preset("ProjectPreset");
    let settings_path = tmp.path().join("project/settings.json");
    settings.save(&settings_path).unwrap();

    let mut engine = Engine::with_scene(load_scene(&scene_path).unwrap());
    let mut loaded_settings = ProjectSettings::load(&settings_path).unwrap();
    save_presets(0.3, 0.7);
    let report = engine.refresh_all_linked_assets(Some(&mut loaded_settings));
    assert!(report.is_complete(), "{:?}", report.errors);
    assert!(report.scene_presets_reloaded);
    assert!(report.project_presets_reloaded);
    assert!((engine.audio.downmix_options().lfe_gain - 0.3).abs() < 1e-4);
    assert!((engine.scene_audio.downmix_options().lfe_gain - 0.3).abs() < 1e-4);
    assert!(
        (loaded_settings
            .audio_downmix_preset_options("ProjectPreset")
            .unwrap()
            .lfe_gain
            - 0.7)
            .abs()
            < 1e-4
    );
}

#[test]
fn prefabs_and_instances_refresh_linked_assets_and_presets() {
    use crate::animation::{
        save_animation_clip, AnimationClip, AnimationTrack, ExternalAnimationClip, Vec3Key,
    };
    use crate::assets::{load_prefab, save_prefab};
    use crate::audio::{DownmixOptions, DownmixPresetLibrary};
    use crate::core::PrefabInstance;
    use crate::engine::Engine;
    use crate::render::MeshFilter;

    let tmp = TempDir::new("prefab-refresh");
    let models = tmp.path().join("models");
    let animations = tmp.path().join("animations");
    let presets = tmp.path().join("presets");
    let prefabs = tmp.path().join("prefabs/nested");
    let scenes = tmp.path().join("scenes");
    for dir in [&models, &animations, &presets, &prefabs, &scenes] {
        fs::create_dir_all(dir).unwrap();
    }

    let obj_path = models.join("live.obj");
    fs::write(&obj_path, "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n").unwrap();
    let clip_path = animations.join("move.clip.json");
    let clip_to = |end: f32| {
        let mut clip = AnimationClip::new("Move");
        clip.add_track(AnimationTrack::position(
            "",
            vec![
                Vec3Key::linear(0.0, Vec3::ZERO),
                Vec3Key::linear(1.0, Vec3::new(end, 0.0, 0.0)),
            ],
        ));
        clip
    };
    save_animation_clip(&clip_to(1.0), &clip_path).unwrap();
    let preset_path = presets.join("shared.json");
    let save_presets = |lfe_gain: f32| {
        let mut library = DownmixPresetLibrary::new();
        library.insert("Live", DownmixOptions::new().with_lfe_gain(lfe_gain));
        crate::assets::save_downmix_presets(&library, &preset_path).unwrap();
    };
    save_presets(0.2);

    let mut source_scene = Scene::new("PrefabSource");
    let panel = source_scene.create_game_object("Panel");
    let object = source_scene.get_mut(panel).unwrap();
    object.add(ExternalMesh::new("../../models/live.obj"));
    object.add(ExternalAnimationClip::new(
        "../../animations/move.clip.json",
    ));
    let mut prefab = Prefab::from_scene(&source_scene, panel, "PanelPrefab").unwrap();
    prefab.set_audio_downmix_preset_file("../../presets/shared.json");
    prefab.set_audio_downmix_preset("Live");
    let prefab_path = prefabs.join("Panel.prefab.json");
    save_prefab(&prefab, &prefab_path).unwrap();

    // Prefab files refresh their linked meshes, clips and presets in place.
    let mut loaded_prefab = load_prefab(&prefab_path).unwrap();
    let prefab_triangles = |prefab: &Prefab| {
        prefab.objects[0]
            .get::<MeshFilter>()
            .unwrap()
            .mesh
            .as_ref()
            .unwrap()
            .triangle_count()
    };
    assert_eq!(prefab_triangles(&loaded_prefab), 1);
    assert_eq!(
        loaded_prefab
            .audio_downmix_preset_options("Live")
            .unwrap()
            .lfe_gain,
        0.2
    );
    assert_eq!(loaded_prefab.refresh_external_meshes().unwrap(), 0);
    assert_eq!(loaded_prefab.refresh_external_animation_clips().unwrap(), 0);

    fs::write(&obj_path, "v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nf 1 2 3 4\n").unwrap();
    save_animation_clip(&clip_to(4.0), &clip_path).unwrap();
    save_presets(0.35);
    assert_eq!(loaded_prefab.refresh_external_meshes().unwrap(), 1);
    assert_eq!(prefab_triangles(&loaded_prefab), 2);
    assert_eq!(loaded_prefab.refresh_external_meshes().unwrap(), 0);
    assert_eq!(loaded_prefab.refresh_external_animation_clips().unwrap(), 1);
    assert_eq!(loaded_prefab.refresh_external_animation_clips().unwrap(), 0);
    assert!(loaded_prefab
        .refresh_linked_audio_downmix_presets()
        .unwrap());
    assert_eq!(
        loaded_prefab
            .audio_downmix_preset_options("Live")
            .unwrap()
            .lfe_gain,
        0.35
    );
    fs::write(&preset_path, "{ broken").unwrap();
    let err = loaded_prefab
        .refresh_linked_audio_downmix_presets()
        .unwrap_err();
    assert!(
        err.contains("failed to load linked downmix presets"),
        "{err}"
    );
    assert_eq!(
        loaded_prefab
            .audio_downmix_preset_options("Live")
            .unwrap()
            .lfe_gain,
        0.35
    );
    save_presets(0.35);

    // A saved scene keeps the prefab instance link and load resolves every asset from the
    // prefab folder even though the scene lives in a different folder.
    let scene_path = scenes.join("all.scene.json");
    save_scene(&Scene::new("InstanceScene"), &scene_path).unwrap();
    let mut scene = load_scene(&scene_path).unwrap();
    let instance_root = loaded_prefab.instantiate(&mut scene).unwrap();
    save_scene(&scene, &scene_path).unwrap();
    let reloaded = load_scene(&scene_path).unwrap();
    let root = reloaded.find_game_object("Panel").unwrap();
    assert_eq!(root, instance_root);
    {
        let object = reloaded.get(root).unwrap();
        let instance = object.get::<PrefabInstance>().unwrap();
        assert_eq!(instance.prefab_name, "PanelPrefab");
        assert!(instance
            .prefab_file()
            .unwrap()
            .ends_with("Panel.prefab.json"));
        assert_eq!(
            instance
                .audio_downmix_preset_options("Live")
                .unwrap()
                .lfe_gain,
            0.35
        );
        assert_eq!(
            object
                .get::<MeshFilter>()
                .unwrap()
                .mesh
                .as_ref()
                .unwrap()
                .triangle_count(),
            2
        );
        assert_eq!(
            object
                .get::<crate::animation::Animator>()
                .unwrap()
                .current_clip(),
            Some("Move")
        );
    }

    // Engine refresh-all updates instance assets and instance preset caches, and reports
    // actual changes only.
    fs::write(&obj_path, "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n").unwrap();
    save_animation_clip(&clip_to(8.0), &clip_path).unwrap();
    save_presets(0.6);
    let mut engine = Engine::with_scene(reloaded);
    let report = engine.refresh_all_linked_assets(None);
    assert!(report.is_complete(), "{:?}", report.errors);
    assert!(!report.scene_presets_reloaded);
    assert!(!report.project_presets_reloaded);
    assert_eq!(report.prefab_presets_reloaded, 1);
    assert_eq!(report.external_meshes_reloaded, 1);
    assert_eq!(report.animation_clips_reloaded, 1);
    assert_eq!(report.total_reloaded(), 3);
    assert!(!report.is_empty());
    {
        let object = engine.scene.get(root).unwrap();
        assert_eq!(
            object
                .get::<MeshFilter>()
                .unwrap()
                .mesh
                .as_ref()
                .unwrap()
                .triangle_count(),
            1
        );
        let animator = object.get::<crate::animation::Animator>().unwrap();
        assert_eq!(animator.current_clip(), Some("Move"));
        assert_eq!(animator.current_clip_time(), 0.0);
        let instance = object.get::<PrefabInstance>().unwrap();
        assert_eq!(
            instance
                .audio_downmix_preset_options("Live")
                .unwrap()
                .lfe_gain,
            0.6
        );
    }
    let unchanged = engine.refresh_all_linked_assets(None);
    assert!(unchanged.is_empty(), "{unchanged:?}");
    assert!(unchanged.is_complete());
    assert_eq!(unchanged.total_reloaded(), 0);

    assert!(engine.apply_prefab_instance_audio_downmix_preset(root));
    assert!((engine.audio.downmix_options().lfe_gain - 0.6).abs() < 1e-4);
    assert!((engine.scene_audio.downmix_options().lfe_gain - 0.6).abs() < 1e-4);

    // An unchanged instance preset skips reapply; a changed one applies; backend drift syncs.
    save_presets(0.8);
    assert!(engine
        .refresh_prefab_instance_audio_downmix_preset(root)
        .unwrap());
    assert!((engine.audio.downmix_options().lfe_gain - 0.8).abs() < 1e-4);
    engine.define_audio_downmix_preset("Live", DownmixOptions::new().with_lfe_gain(0.99));
    assert!(engine
        .refresh_prefab_instance_audio_downmix_preset(root)
        .unwrap());
    assert!(
        (engine.audio_downmix_presets().get("Live").unwrap().lfe_gain - 0.99).abs() < 1e-4,
        "unchanged preset refresh skipped reapply"
    );
    engine.set_audio_downmix_options(DownmixOptions::new().with_lfe_gain(0.11));
    assert!(engine
        .refresh_prefab_instance_audio_downmix_preset(root)
        .unwrap());
    assert!((engine.audio.downmix_options().lfe_gain - 0.8).abs() < 1e-4);
    assert!((engine.scene_audio.downmix_options().lfe_gain - 0.8).abs() < 1e-4);

    // A broken linked preset file records one prefab instance error and keeps the old cache.
    fs::write(&preset_path, "{ broken").unwrap();
    let failed = engine.refresh_all_linked_assets(None);
    assert!(!failed.is_complete());
    assert_eq!(failed.errors.len(), 1);
    assert!(
        failed.errors[0].contains("prefab instance 'PanelPrefab'"),
        "{:?}",
        failed.errors
    );
    assert_eq!(failed.prefab_presets_reloaded, 0);
    assert_eq!(failed.external_meshes_reloaded, 0);
    assert_eq!(failed.animation_clips_reloaded, 0);
    assert_eq!(
        engine
            .scene
            .get(root)
            .unwrap()
            .get::<PrefabInstance>()
            .unwrap()
            .audio_downmix_preset_options("Live")
            .unwrap()
            .lfe_gain,
        0.8
    );
}

#[test]
fn unchanged_preset_refresh_skips_reapply_and_reports_no_change() {
    use crate::audio::{DownmixOptions, DownmixPresetLibrary};
    use crate::engine::Engine;

    let tmp = TempDir::new("skip-preset-reapply");
    let presets = tmp.path().join("presets");
    fs::create_dir_all(&presets).unwrap();
    let preset_path = presets.join("shared.json");
    let save_presets = |lfe_gain: f32| {
        let mut library = DownmixPresetLibrary::new();
        library.insert("Live", DownmixOptions::new().with_lfe_gain(lfe_gain));
        crate::assets::save_downmix_presets(&library, &preset_path).unwrap();
    };
    save_presets(0.2);

    let mut scene = Scene::new("SkipPreset");
    scene.set_audio_downmix_preset_file("../presets/shared.json");
    scene.set_audio_downmix_preset("Live");
    let scene_path = tmp.path().join("scenes/skip.scene.json");
    save_scene(&scene, &scene_path).unwrap();

    let mut engine = Engine::with_scene(load_scene(&scene_path).unwrap());
    assert!(engine.apply_scene_audio_downmix_preset());
    assert!((engine.audio_downmix_options().lfe_gain - 0.2).abs() < 1e-4);

    // Unchanged linked data with matching backends skips re-applying the selected preset.
    engine.define_audio_downmix_preset("Live", DownmixOptions::new().with_lfe_gain(0.99));
    let report = engine.refresh_all_linked_assets(None);
    assert!(report.is_empty(), "{report:?}");
    assert!(report.is_complete());
    assert_eq!(report.total_changed(), 0);
    assert!((engine.audio_downmix_options().lfe_gain - 0.2).abs() < 1e-4);
    assert!(
        (engine.audio_downmix_presets().get("Live").unwrap().lfe_gain - 0.99).abs() < 1e-4,
        "reapply must be skipped when the linked library did not change"
    );

    save_presets(0.65);
    let changed = engine.refresh_all_linked_assets(None);
    assert!(changed.is_complete(), "{:?}", changed.errors);
    assert!(changed.scene_presets_reloaded);
    assert_eq!(changed.total_reloaded(), 1);
    assert!((engine.audio_downmix_options().lfe_gain - 0.65).abs() < 1e-4);
    assert!((engine.scene_audio.downmix_options().lfe_gain - 0.65).abs() < 1e-4);
    assert!((engine.audio_downmix_presets().get("Live").unwrap().lfe_gain - 0.65).abs() < 1e-4);
    assert!(engine.refresh_all_linked_assets(None).is_empty());
}

#[test]
fn prefab_engine_preset_refresh_applies_only_when_changed() {
    use crate::assets::{load_prefab, save_prefab};
    use crate::audio::{DownmixOptions, DownmixPresetLibrary};
    use crate::core::GameObject;
    use crate::engine::Engine;

    let tmp = TempDir::new("prefab-engine-preset");
    let presets = tmp.path().join("presets");
    let prefabs = tmp.path().join("prefabs");
    fs::create_dir_all(&presets).unwrap();
    fs::create_dir_all(&prefabs).unwrap();
    let preset_path = presets.join("shared.json");
    let save_presets = |lfe_gain: f32| {
        let mut library = DownmixPresetLibrary::new();
        library.insert("Live", DownmixOptions::new().with_lfe_gain(lfe_gain));
        crate::assets::save_downmix_presets(&library, &preset_path).unwrap();
    };
    save_presets(0.25);

    let mut prefab = Prefab::from_game_object("PresetPrefab", GameObject::new(1, "Root"));
    prefab.set_audio_downmix_preset_file("../presets/shared.json");
    prefab.set_audio_downmix_preset("Live");
    let prefab_path = prefabs.join("Preset.prefab.json");
    save_prefab(&prefab, &prefab_path).unwrap();
    let mut loaded = load_prefab(&prefab_path).unwrap();

    let mut engine = Engine::new();
    assert!(engine.apply_prefab_audio_downmix_preset(&loaded));
    assert!((engine.audio_downmix_options().lfe_gain - 0.25).abs() < 1e-4);
    engine.define_audio_downmix_preset("Live", DownmixOptions::new().with_lfe_gain(0.99));
    assert!(engine
        .refresh_prefab_audio_downmix_preset(&mut loaded)
        .unwrap());
    assert!(
        (engine.audio_downmix_presets().get("Live").unwrap().lfe_gain - 0.99).abs() < 1e-4,
        "unchanged prefab preset refresh skips reapply"
    );
    save_presets(0.7);
    assert!(engine
        .refresh_prefab_audio_downmix_preset(&mut loaded)
        .unwrap());
    assert!((engine.audio_downmix_options().lfe_gain - 0.7).abs() < 1e-4);
    assert!((engine.scene_audio.downmix_options().lfe_gain - 0.7).abs() < 1e-4);
}
