use super::*;

#[test]
fn asset_id_is_deterministic_hex_and_ordered() {
    let a = AssetId::from_name("Hero");
    let b = AssetId::from_name("Hero");
    let c = AssetId::from_name("Villain");
    assert_eq!(a, b);
    assert_ne!(a, c);
    assert_eq!(a.as_str().len(), 32);
    assert!(a
        .as_str()
        .chars()
        .all(|ch| ch.is_ascii_hexdigit() && !ch.is_ascii_uppercase()));
    assert_ne!(AssetId::generate(1), AssetId::generate(2));
    assert_eq!(format!("{a}"), a.as_str());
    let from_str: AssetId = "custom-id".into();
    assert_eq!(from_str.as_str(), "custom-id");
    assert_eq!(AssetId::new("x"), AssetId::from("x"));
}

#[test]
fn crud_and_typed_getters() {
    let mut db = AssetDatabase::new("root");
    assert!(db.is_empty() && db.len() == 0);
    let tone = AudioClip::sine("tone", 440.0, 0.1, 8_000, 0.5);
    let tone_id = db.create_asset("Tone", Asset::AudioClip(tone.clone()));
    let tex_id = db.create_asset(
        "  Brick  ",
        Asset::Texture(Texture2D::new("brick", 2, 2, Color::WHITE)),
    );
    let unnamed_id = db.create_asset("   ", text_asset("hello"));
    assert_eq!(db.len(), 3);
    assert_eq!(db.get(&tone_id).unwrap().type_name(), "AudioClip");
    assert_eq!(db.get_typed::<AudioClip>(&tone_id).unwrap(), &tone);
    assert!(db.get_typed::<Texture2D>(&tone_id).is_none());
    assert_eq!(db.record(&tex_id).unwrap().name, "Brick");
    assert_eq!(db.record(&unnamed_id).unwrap().name, "Text");

    // Mutable typed access.
    *db.get_typed_mut::<String>(&unnamed_id).unwrap() = "changed".to_string();
    assert_eq!(db.get_typed::<String>(&unnamed_id).unwrap(), "changed");
    assert!(db.get_typed_mut::<AudioClip>(&tex_id).is_none());
    assert!(db.get_mut(&AssetId::new("missing")).is_none());

    let by_name = db.find_by_name("Tone");
    assert_eq!(by_name, vec![tone_id.clone()]);
    assert!(db.find_by_name("tone").is_empty(), "name search is exact");
    assert_eq!(db.find_by_type("Texture"), vec![tex_id.clone()]);
    assert_eq!(db.find_by_type("Nope").len(), 0);
    let ids = db.ids();
    assert_eq!(ids.len(), 3);
    assert!(ids.windows(2).all(|w| w[0] < w[1]));

    let removed = db.remove(&tone_id).unwrap();
    assert_eq!(removed.type_name(), "AudioClip");
    assert!(db.get(&tone_id).is_none());
    assert!(db.remove(&tone_id).is_none());
    assert_eq!(db.len(), 2);
}

#[test]
fn labels_are_normalized_and_searchable() {
    let mut db = AssetDatabase::new("root");
    let a = db.create_asset("A", text_asset("a"));
    let b = db.create_asset("B", text_asset("b"));
    assert!(db.set_labels(&a, &[" ui ", "menu", "", "ui", "  "]));
    assert_eq!(
        db.labels(&a).unwrap(),
        &["ui".to_string(), "menu".to_string()]
    );
    assert!(db.add_label(&a, "ui"));
    assert!(!db.add_label(&a, "   "));
    assert!(db.add_label(&a, "hud"));
    assert!(db.labels(&a).unwrap().contains(&"hud".to_string()));
    assert!(db.set_labels(&b, &["menu".to_string()]));
    let mut menu = db.find_by_label("menu");
    menu.sort();
    let mut expected = vec![a.clone(), b.clone()];
    expected.sort();
    assert_eq!(menu, expected);
    assert!(db.find_by_label("").is_empty());
    assert!(db.remove_label(&a, "hud"));
    assert!(!db.remove_label(&a, "hud"));
    assert!(!db.set_labels(&AssetId::new("nope"), &["x"]));
    assert!(db.labels(&AssetId::new("nope")).is_none());
}
