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
