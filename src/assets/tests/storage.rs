use super::*;

#[test]
fn save_and_load_round_trip() {
    let tmp = TempDir::new("roundtrip");
    let root = tmp.path().join("project");
    let mut db = AssetDatabase::new(&root);
    let tone = AudioClip::sine("tone", 330.0, 0.2, 16_000, 0.6);
    let id1 = db.create_asset("Tone", Asset::AudioClip(tone.clone()));
    let id2 = db.create_asset("Note", text_asset("hello"));
    db.set_labels(&id1, &["audio", "sfx"]);
    db.record_mut(&id1).unwrap().path = "audio/tone.asset.json".into();
    let project_file = tmp.path().join("nested/library.json");
    db.save(&project_file).unwrap();
    assert!(project_file.exists());

    let loaded = AssetDatabase::load(&project_file).unwrap();
    assert_eq!(loaded.root(), root.as_path());
    assert_eq!(loaded.len(), 2);
    assert_eq!(loaded.get_typed::<AudioClip>(&id1).unwrap(), &tone);
    assert_eq!(loaded.get_typed::<String>(&id2).unwrap(), "hello");
    assert_eq!(
        loaded.record(&id1).unwrap().labels,
        vec!["audio".to_string(), "sfx".to_string()]
    );
    assert_eq!(loaded.record(&id1).unwrap().path, "audio/tone.asset.json");
    assert_eq!(loaded.find_by_type("AudioClip"), vec![id1.clone()]);

    // New assets created after loading get fresh ids and survive another round trip.
    let mut loaded = loaded;
    let id3 = loaded.create_asset("More", text_asset("more"));
    assert_ne!(id3, id1);
    assert_ne!(id3, id2);
    loaded.save(&project_file).unwrap();
    let again = AssetDatabase::load(&project_file).unwrap();
    assert_eq!(again.len(), 3);
    assert_eq!(again.get_typed::<String>(&id3).unwrap(), "more");
}

#[test]
fn malformed_database_files_return_errors() {
    let tmp = TempDir::new("malformed");
    let write = |name: &str, text: &str| {
        let p = tmp.path().join(name);
        fs::write(&p, text).unwrap();
        p
    };
    assert!(AssetDatabase::load(tmp.path().join("missing.json")).is_err());
    assert!(AssetDatabase::load("").is_err());
    let bad_json = write("bad.json", "{ not json");
    assert!(AssetDatabase::load(&bad_json)
        .unwrap_err()
        .contains("invalid asset database JSON"));
    let no_version = write("noversion.json", r#"{"assets":[]}"#);
    assert!(AssetDatabase::load(&no_version)
        .unwrap_err()
        .contains("version"));
    let future = write("future.json", r#"{"version":99,"assets":[]}"#);
    assert!(AssetDatabase::load(&future)
        .unwrap_err()
        .contains("unsupported"));
    let dup = write(
        "dup.json",
        r#"{"version":1,"assets":[{"id":"a","asset":{"kind":"Text","data":"x"}},{"id":"a","asset":{"kind":"Text","data":"y"}}]}"#,
    );
    assert!(AssetDatabase::load(&dup).unwrap_err().contains("duplicate"));
    let empty_id = write(
        "empty_id.json",
        r#"{"version":1,"assets":[{"id":"","asset":{"kind":"Text","data":"x"}}]}"#,
    );
    assert!(AssetDatabase::load(&empty_id)
        .unwrap_err()
        .contains("empty id"));
    let missing_asset = write(
        "missing_asset.json",
        r#"{"version":1,"assets":[{"id":"a"}]}"#,
    );
    assert!(AssetDatabase::load(&missing_asset).is_err());
    let unknown_kind = write(
        "kind.json",
        r#"{"version":1,"assets":[{"id":"a","asset":{"kind":"Bogus","data":1}}]}"#,
    );
    assert!(AssetDatabase::load(&unknown_kind).is_err());
    // Root defaults and optional metadata fields are tolerated.
    let minimal = write(
        "minimal.json",
        r#"{"version":1,"assets":[{"id":"a","asset":{"kind":"Text","data":"ok"}}]}"#,
    );
    let loaded = AssetDatabase::load(&minimal).unwrap();
    assert_eq!(
        loaded.get_typed::<String>(&AssetId::new("a")).unwrap(),
        "ok"
    );
    assert_eq!(loaded.record(&AssetId::new("a")).unwrap().name, "Text");
}

#[test]
fn create_at_path_scan_dir_and_guards() {
    let tmp = TempDir::new("scan");
    let root = tmp.path().join("assets");
    let mut db = AssetDatabase::new(&root);
    let text_id = db
        .create_asset_at_path("docs/hello.asset.json", text_asset("hello"))
        .unwrap();
    let tex = Texture2D::new("tile", 2, 2, Color::RED);
    let tex_id = db
        .create_asset_at_path("textures/tile.json", Asset::Texture(tex.clone()))
        .unwrap();
    assert!(root.join("docs/hello.asset.json").exists());
    assert!(root.join("textures/tile.json").exists());
    assert_eq!(db.record(&text_id).unwrap().path, "docs/hello.asset.json");
    assert_eq!(db.record(&text_id).unwrap().name, "hello.asset");
    assert_eq!(db.find_by_type("Texture"), vec![tex_id.clone()]);
    // Envelope on disk is readable JSON with a version.
    let raw: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(root.join("textures/tile.json")).unwrap())
            .unwrap();
    assert_eq!(raw["version"], 1);
    assert_eq!(raw["asset"]["kind"], "Texture");

    // Invalid paths and duplicates are rejected without registering anything.
    let len_before = db.len();
    assert!(db.create_asset_at_path("", text_asset("x")).is_err());
    assert!(db
        .create_asset_at_path("../escape.json", text_asset("x"))
        .is_err());
    assert!(db
        .create_asset_at_path("docs/../../escape.json", text_asset("x"))
        .is_err());
    assert!(db
        .create_asset_at_path("/absolute.json", text_asset("x"))
        .is_err());
    assert!(db
        .create_asset_at_path("docs/hello.asset.json", text_asset("dup"))
        .is_err());
    assert_eq!(db.len(), len_before);
    assert!(!tmp.path().join("escape.json").exists());

    // Writing failure: a directory occupies the target path.
    fs::create_dir_all(root.join("blocked.json")).unwrap();
    assert!(db
        .create_asset_at_path("blocked.json", text_asset("x"))
        .is_err());
    assert_eq!(db.len(), len_before);

    // Scanning recovers both files into a fresh database.
    let mut scanned = AssetDatabase::new(&root);
    assert_eq!(scanned.scan_dir(&root).unwrap(), 2);
    assert_eq!(scanned.len(), 2);
    let found_text = scanned.find_by_name("hello.asset");
    assert_eq!(found_text.len(), 1);
    assert_eq!(
        scanned.get_typed::<String>(&found_text[0]).unwrap(),
        "hello"
    );
    assert_eq!(
        scanned.record(&found_text[0]).unwrap().path,
        "docs/hello.asset.json"
    );
    let found_tex = scanned.find_by_name("tile");
    assert_eq!(found_tex.len(), 1);
    let scanned_tex = scanned.get_typed::<Texture2D>(&found_tex[0]).unwrap();
    assert_eq!(scanned_tex.name, "tile");
    assert_eq!(scanned_tex.width, 2);
    assert_eq!(scanned_tex.pixels, tex.pixels);

    // Non-JSON files are ignored.
    fs::write(root.join("readme.txt"), "ignore me").unwrap();
    let clean = tmp.path().join("clean");
    fs::create_dir_all(&clean).unwrap();
    let mut ok_db = AssetDatabase::new(&clean);
    assert_eq!(ok_db.scan_dir(&clean).unwrap(), 0);

    // Malformed JSON, wrong version and non-envelope JSON produce errors naming the file.
    let broken_dir = tmp.path().join("broken");
    fs::create_dir_all(&broken_dir).unwrap();
    fs::write(broken_dir.join("bad.json"), "{ nope").unwrap();
    let mut broken_db = AssetDatabase::new(&broken_dir);
    let err = broken_db.scan_dir(&broken_dir).unwrap_err();
    assert!(
        err.contains("bad.json") && err.contains("invalid asset JSON"),
        "{err}"
    );

    let wrong_version_dir = tmp.path().join("wrongver");
    fs::create_dir_all(&wrong_version_dir).unwrap();
    fs::write(
        wrong_version_dir.join("a.json"),
        r#"{"version":7,"id":"x","asset":{"kind":"Text","data":"x"}}"#,
    )
    .unwrap();
    let mut wrong_db = AssetDatabase::new(&wrong_version_dir);
    assert!(wrong_db
        .scan_dir(&wrong_version_dir)
        .unwrap_err()
        .contains("unsupported"));

    let non_envelope_dir = tmp.path().join("nonenv");
    fs::create_dir_all(&non_envelope_dir).unwrap();
    fs::write(non_envelope_dir.join("a.json"), r#"{"hello":"world"}"#).unwrap();
    let mut non_env_db = AssetDatabase::new(&non_envelope_dir);
    assert!(non_env_db
        .scan_dir(&non_envelope_dir)
        .unwrap_err()
        .contains("version"));

    // Unreadable directory / not a directory.
    assert!(scanned.scan_dir(tmp.path().join("does_not_exist")).is_err());
    assert!(scanned.scan_dir(root.join("readme.txt")).is_err());
    assert!(scanned.scan_dir("").is_err());
}
