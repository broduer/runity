//! RemoteConfig tests (defaults, overrides and typed coercions).

use super::super::*;
use serde_json::Value;

#[test]
fn remote_config_defaults_and_overrides() {
    let mut rc = RemoteConfig::new();
    rc.set_default("welcome", "hello");
    rc.set_default("lives", 3);
    rc.set_default("music_volume", 0.8);
    rc.set_default("beta", false);
    assert_eq!(rc.get_string("welcome").as_deref(), Some("hello"));
    assert_eq!(rc.get_string_or("missing", "fallback"), "fallback");
    assert_eq!(rc.get_i64_or("lives", 0), 3);
    assert_eq!(rc.get_f64_or("music_volume", 0.0), 0.8);
    assert!(!rc.get_bool_or("beta", true));
    assert!(!rc.is_overridden("lives"));

    let applied = rc
        .apply_json(r#"{"lives": 5, "beta": "true", "welcome": "hi", "new_key": [1, 2, 3]}"#)
        .unwrap();
    assert_eq!(applied, 4);
    assert_eq!(rc.get_i64("lives"), Some(5));
    assert!(rc.is_overridden("lives"));
    assert_eq!(rc.get_string("welcome").as_deref(), Some("hi"));
    assert!(rc.get_bool("beta").unwrap());
    assert_eq!(rc.get_string("new_key").as_deref(), Some("[1,2,3]"));
    assert_eq!(rc.get_raw("music_volume"), Some(&serde_json::json!(0.8)));

    // Removing an override reveals the default again.
    rc.remove_override("lives");
    assert_eq!(rc.get_i64("lives"), Some(3));
    // A null override removes the override too.
    rc.apply_json(r#"{"lives": null, "music_volume": 0.5, "beta": false}"#)
        .unwrap();
    assert_eq!(rc.get_i64("lives"), Some(3));
    assert_eq!(rc.get_f64("music_volume"), Some(0.5));
    assert_eq!(rc.get_bool("beta"), Some(false));

    rc.set_override("welcome", "direct");
    assert_eq!(rc.get_string("welcome").as_deref(), Some("direct"));
    assert_eq!(rc.overrides().len(), 4);
    rc.clear_overrides();
    assert!(rc.overrides().is_empty());
    assert_eq!(rc.get_string("welcome").as_deref(), Some("hello"));
    assert_eq!(rc.defaults().len(), 4);
}

#[test]
fn remote_config_typed_coercions_and_errors() {
    let mut rc = RemoteConfig::new();
    rc.apply_json(r#"{"i": 7, "f": 2.5, "s_int": "42", "s_float": "1.25", "t": true, "s_bool": "TRUE", "bad": "abc", "zero": 0}"#).unwrap();
    assert_eq!(rc.get_i64("i"), Some(7));
    assert_eq!(rc.get_i64("f"), Some(2), "floats truncate to i64");
    assert_eq!(rc.get_i64("s_int"), Some(42));
    assert_eq!(rc.get_i64("s_float"), Some(1));
    assert_eq!(rc.get_i64("t"), Some(1));
    assert_eq!(rc.get_i64("bad"), None);
    assert_eq!(rc.get_f64("f"), Some(2.5));
    assert_eq!(rc.get_f64("s_float"), Some(1.25));
    assert_eq!(rc.get_f64("bad"), None);
    assert_eq!(rc.get_bool("t"), Some(true));
    assert_eq!(rc.get_bool("s_bool"), Some(true));
    assert_eq!(rc.get_bool("zero"), Some(false));
    assert_eq!(rc.get_bool("bad"), None);
    assert_eq!(rc.get_string("i").as_deref(), Some("7"));
    assert_eq!(rc.get_f64_or("missing", 9.5), 9.5);
    assert_eq!(rc.get_i64_or("missing", -1), -1);
    assert!(rc.get_bool_or("missing", true));

    // Errors are atomic: nothing changes.
    let before = rc.overrides().clone();
    assert!(rc.apply_json("{ not json").is_err());
    assert!(rc.apply_json("[1, 2, 3]").is_err());
    assert!(rc.apply_json("\"text\"").is_err());
    assert!(rc.apply_json("null").is_err());
    assert!(rc.apply_value(Value::Bool(true)).is_err());
    assert_eq!(rc.overrides(), &before);
}
