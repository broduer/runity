use super::*;

#[test]
fn every_asset_variant_round_trips_through_json_and_database() {
    let mut scene = Scene::new("VariantScene");
    let root = scene.create_game_object("Root");
    let prefab = Prefab::from_scene(&scene, root, "VariantPrefab").unwrap();
    let variants: Vec<(&str, Asset)> = vec![
        ("Mesh", Asset::Mesh(Mesh::cube())),
        (
            "Texture",
            Asset::Texture(Texture2D::new("tex", 2, 2, Color::WHITE)),
        ),
        (
            "Material",
            Asset::Material(Material::pbr(Color::RED, 0.3, 0.6)),
        ),
        (
            "AudioClip",
            Asset::AudioClip(AudioClip::sine("tone", 440.0, 0.05, 8_000, 0.5)),
        ),
        (
            "AnimationClip",
            Asset::AnimationClip(AnimationClip::new("clip").with_looped(true)),
        ),
        (
            "AnimatorController",
            Asset::AnimatorController(AnimatorController::new("ctrl")),
        ),
        ("Prefab", Asset::Prefab(prefab)),
        ("Scene", Asset::Scene(scene)),
        (
            "NavMesh",
            Asset::NavMesh(NavMesh::new(Vec3::ZERO, 1.0, 4, 4)),
        ),
        ("Timeline", Asset::Timeline(TimelineAsset::new("tl", 2.0))),
        ("Bytes", Asset::Bytes(vec![0, 1, 2, 254, 255])),
        ("Text", Asset::Text("hello".to_string())),
    ];
    let tmp = TempDir::new("variants");
    let mut db = AssetDatabase::new(tmp.path().join("root"));
    for (expected_type, asset) in variants {
        assert_eq!(asset.type_name(), expected_type);
        // Direct JSON round trip of the tagged enum.
        let json = serde_json::to_string(&asset).unwrap();
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["kind"], expected_type);
        let back: Asset = serde_json::from_str(&json).unwrap();
        assert_eq!(back.type_name(), expected_type);
        let id = db.create_asset(format!("Asset {expected_type}"), asset);
        assert_eq!(db.find_by_type(expected_type), vec![id]);
    }
    assert_eq!(db.len(), 12);
    let file = tmp.path().join("all.json");
    db.save(&file).unwrap();
    let loaded = AssetDatabase::load(&file).unwrap();
    assert_eq!(loaded.len(), 12);
    for t in [
        "Mesh",
        "Texture",
        "Material",
        "AudioClip",
        "AnimationClip",
        "AnimatorController",
        "Prefab",
        "Scene",
        "NavMesh",
        "Timeline",
        "Bytes",
        "Text",
    ] {
        assert_eq!(loaded.find_by_type(t).len(), 1, "missing type {t}");
    }
    let bytes_id = loaded.find_by_type("Bytes")[0].clone();
    assert_eq!(
        loaded.get_typed::<Vec<u8>>(&bytes_id).unwrap(),
        &vec![0u8, 1, 2, 254, 255]
    );
    let nav_id = loaded.find_by_type("NavMesh")[0].clone();
    let nav = loaded.get_typed::<NavMesh>(&nav_id).unwrap();
    assert_eq!((nav.width, nav.depth), (4, 4));
    let ctrl_id = loaded.find_by_type("AnimatorController")[0].clone();
    assert_eq!(
        loaded
            .get_typed::<AnimatorController>(&ctrl_id)
            .unwrap()
            .name,
        "ctrl"
    );
    let tl_id = loaded.find_by_type("Timeline")[0].clone();
    assert_eq!(
        loaded.get_typed::<TimelineAsset>(&tl_id).unwrap().name,
        "tl"
    );
    let mat_id = loaded.find_by_type("Material")[0].clone();
    assert!(!loaded
        .get_typed::<Material>(&mat_id)
        .unwrap()
        .name
        .is_empty());
    let mesh_id = loaded.find_by_type("Mesh")[0].clone();
    assert!(!loaded
        .get_typed::<Mesh>(&mesh_id)
        .unwrap()
        .vertices
        .is_empty());
    assert!(loaded.get_typed::<Mesh>(&bytes_id).is_none());
}
