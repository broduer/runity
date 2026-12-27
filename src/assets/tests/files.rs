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
    assert_eq!(partial.external_meshes_reloaded, 0);
    assert_eq!(partial.animation_clips_reloaded, 1);
    assert!(partial.scene_presets_reloaded);
    assert!(partial.project_presets_reloaded);
    assert_eq!(partial.total_reloaded(), 3);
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
