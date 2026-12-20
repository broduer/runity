use super::*;

#[test]
fn bundle_build_load_extract_and_corruption() {
    let tmp = TempDir::new("bundle");
    let mut db = AssetDatabase::new(tmp.path().join("root"));
    let tone = AudioClip::sine("tone", 550.0, 0.1, 8_000, 0.4);
    let audio_id = db.create_asset("Tone", Asset::AudioClip(tone.clone()));
    let text_id = db.create_asset("Readme", text_asset("bundle text"));
    db.set_labels(&audio_id, &["sfx"]);
    db.record_mut(&audio_id).unwrap().path = "audio/tone.json".into();

    let bundle = AssetBundle::from_ids(&db, &[audio_id.clone(), text_id.clone()]).unwrap();
    assert_eq!(bundle.entries.len(), 2);
    let path = tmp.path().join("out/game.bundle");
    AssetBundle::build(bundle.entries.clone(), &path).unwrap();
    assert!(path.exists());
    let bytes = fs::read(&path).unwrap();
    assert_eq!(&bytes[0..8], BUNDLE_MAGIC);
    assert_ne!(crc32(b"abc"), crc32(b"abd"));
    assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    assert_eq!(fnv1a64(b"abc"), 0xe71f_a219_0541_574b);

    let loaded = AssetBundle::load(&path).unwrap();
    assert_eq!(loaded.entries.len(), 2);
    assert_eq!(loaded.entries[0].id, audio_id);
    assert_eq!(loaded.entries[0].name, "Tone");
    assert_eq!(loaded.entries[0].path, "audio/tone.json");
    assert_eq!(loaded.entries[0].labels, vec!["sfx".to_string()]);
    assert_eq!(loaded.entries[1].name, "Readme");

    let mut out_db = AssetDatabase::new(tmp.path().join("out_root"));
    assert_eq!(loaded.extract_into(&mut out_db).unwrap(), 2);
    assert_eq!(out_db.len(), 2);
    assert_eq!(out_db.get_typed::<AudioClip>(&audio_id).unwrap(), &tone);
    assert_eq!(out_db.get_typed::<String>(&text_id).unwrap(), "bundle text");
    assert_eq!(out_db.find_by_label("sfx"), vec![audio_id.clone()]);
    assert_eq!(out_db.record(&audio_id).unwrap().path, "audio/tone.json");
    // Round-trip the extracted database through disk as well.
    let out_file = tmp.path().join("out_db.json");
    out_db.save(&out_file).unwrap();
    assert_eq!(AssetDatabase::load(&out_file).unwrap().len(), 2);

    // Corruptions.
    let mut bad_crc = bytes.clone();
    let last = bad_crc.len() - 1;
    bad_crc[last] ^= 0x01;
    assert!(AssetBundle::from_bytes(&bad_crc)
        .unwrap_err()
        .contains("checksum"));
    let truncated = &bytes[..bytes.len() - 3];
    assert!(AssetBundle::from_bytes(truncated)
        .unwrap_err()
        .contains("length mismatch"));
    let mut trailing = bytes.clone();
    trailing.push(0);
    assert!(AssetBundle::from_bytes(&trailing).is_err());
    let mut bad_magic = bytes.clone();
    bad_magic[0] = b'X';
    assert!(AssetBundle::from_bytes(&bad_magic)
        .unwrap_err()
        .contains("magic"));
    let mut bad_version = bytes.clone();
    bad_version[8..12].copy_from_slice(&99u32.to_le_bytes());
    assert!(AssetBundle::from_bytes(&bad_version)
        .unwrap_err()
        .contains("version"));
    assert!(AssetBundle::from_bytes(&[]).is_err());
    assert!(AssetBundle::from_bytes(b"short").is_err());
    // Valid header and checksum over a payload that is not a valid bundle JSON document.
    let payload = b"bagcg";
    let mut header_garbage = Vec::new();
    header_garbage.extend_from_slice(BUNDLE_MAGIC);
    header_garbage.extend_from_slice(&1u32.to_le_bytes());
    header_garbage.extend_from_slice(&crc32(payload).to_le_bytes());
    header_garbage.extend_from_slice(&(payload.len() as u64).to_le_bytes());
    header_garbage.extend_from_slice(payload);
    assert!(AssetBundle::from_bytes(&header_garbage)
        .unwrap_err()
        .contains("invalid asset bundle payload"));
    // Payload with matching checksum but unsupported inner version.
    let payload = br#"{"version":9,"entries":[]}"#;
    let mut bad_inner = Vec::new();
    bad_inner.extend_from_slice(BUNDLE_MAGIC);
    bad_inner.extend_from_slice(&1u32.to_le_bytes());
    bad_inner.extend_from_slice(&crc32(payload).to_le_bytes());
    bad_inner.extend_from_slice(&(payload.len() as u64).to_le_bytes());
    bad_inner.extend_from_slice(payload);
    assert!(AssetBundle::from_bytes(&bad_inner)
        .unwrap_err()
        .contains("payload version"));
    assert!(AssetBundle::load(tmp.path().join("missing.bundle")).is_err());
    assert!(AssetBundle::load("").is_err());
    assert!(AssetBundle::build(Vec::new(), "").is_err());

    // Duplicate/empty ids are rejected by build and by extraction.
    let dup = vec![
        BundleEntry::new(audio_id.clone(), "A", text_asset("a")),
        BundleEntry::new(audio_id.clone(), "B", text_asset("b")),
    ];
    assert!(AssetBundle {
        entries: dup.clone()
    }
    .to_bytes()
    .is_err());
    assert!(AssetBundle::build(dup.clone(), tmp.path().join("dup.bundle")).is_err());
    let empty_id_bundle = AssetBundle {
        entries: vec![BundleEntry::new(AssetId::new(""), "A", text_asset("a"))],
    };
    assert!(empty_id_bundle.to_bytes().unwrap_err().contains("empty id"));
    assert!(empty_id_bundle
        .extract_into(&mut AssetDatabase::new("x"))
        .is_err());
    let dup_bundle = AssetBundle { entries: dup };
    assert!(dup_bundle
        .extract_into(&mut AssetDatabase::new("x"))
        .is_err());

    // from_ids rejects missing and repeated ids; from_database collects everything.
    assert!(AssetBundle::from_ids(&db, &[AssetId::new("missing")]).is_err());
    assert!(AssetBundle::from_ids(&db, &[audio_id.clone(), audio_id.clone()]).is_err());
    assert_eq!(AssetBundle::from_database(&db).entries.len(), 2);
    // Empty bundle round-trips.
    let empty = AssetBundle::new(Vec::new());
    let empty_bytes = empty.to_bytes().unwrap();
    assert_eq!(
        AssetBundle::from_bytes(&empty_bytes).unwrap().entries.len(),
        0
    );
    // Builder metadata.
    let e = BundleEntry::new(text_id.clone(), "T", text_asset("x"))
        .with_path("p.json")
        .with_labels(&["a", "b"]);
    assert_eq!(e.path, "p.json");
    assert_eq!(e.labels, vec!["a".to_string(), "b".to_string()]);
}
