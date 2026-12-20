use super::*;

#[test]
fn project_settings_round_trip_and_validation() {
    let tmp = TempDir::new("settings");
    let settings = ProjectSettings::new("Demo", "2D").unwrap();
    assert_eq!(settings.template, "2d");
    assert_eq!(settings.version, PROJECT_SETTINGS_VERSION);
    assert!(!settings.default_scene.is_empty());
    assert!(ProjectSettings::new("   ", "3d").is_err());
    assert!(ProjectSettings::new("Demo", "vr").is_err());
    let path = tmp.path().join("cfg/ProjectSettings.json");
    settings.save(&path).unwrap();
    let loaded = ProjectSettings::load(&path).unwrap();
    assert_eq!(loaded, settings);

    let mut invalid = settings.clone();
    invalid.template = "bogus".into();
    assert!(invalid.validate().is_err());
    assert!(invalid.to_json().is_err());
    assert!(invalid.save(tmp.path().join("invalid.json")).is_err());
    let mut bad_version = settings.clone();
    bad_version.version = 9;
    assert!(bad_version.validate().unwrap_err().contains("version"));
    assert!(settings.save("").is_err());
    assert!(ProjectSettings::load(tmp.path().join("missing.json")).is_err());
    assert!(ProjectSettings::from_json("{ nope").is_err());
    assert!(
        ProjectSettings::from_json(r#"{"version":1,"project_name":"X","template":"bogus"}"#)
            .is_err()
    );
    // Missing optional fields fall back to defaults.
    let minimal = ProjectSettings::from_json("{}").unwrap();
    assert_eq!(minimal.project_name, "Runity Project");
    assert_eq!(minimal.template, "3d");
    for t in PROJECT_TEMPLATES {
        assert!(ProjectSettings::new("P", t).is_ok());
    }
}
