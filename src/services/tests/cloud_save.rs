//! CloudSave tests (in-memory storage, persistence and malformed files).

use super::super::*;
use super::TempDir;
use serde_json::Value;
use std::fs;

#[test]
fn cloud_save_in_memory_and_validation() {
    let mut save = CloudSave::in_memory();
    assert!(!save.is_persistent());
    assert!(save.root().is_none());
    save.set("slot1", "coins", 42).unwrap();
    save.set("slot1", "name", "Hero").unwrap();
    save.set("slot2", "coins", 7).unwrap();
    assert_eq!(save.get("slot1", "coins"), Some(&serde_json::json!(42)));
    assert_eq!(save.get("slot2", "coins"), Some(&serde_json::json!(7)));
    assert_eq!(save.get_as::<i64>("slot1", "coins"), Some(42));
    assert_eq!(
        save.get_as::<String>("slot1", "coins"),
        None,
        "wrong type gives None"
    );
    assert!(save.has("slot1", "name"));
    assert!(!save.has("slot1", "missing"));
    assert_eq!(
        save.keys("slot1"),
        vec!["coins".to_string(), "name".to_string()]
    );
    assert_eq!(
        save.namespaces(),
        vec!["slot1".to_string(), "slot2".to_string()]
    );
    assert!(save.keys("unknown").is_empty());

    assert!(save.delete("slot1", "coins").unwrap());
    assert!(!save.delete("slot1", "coins").unwrap());
    assert!(save.get("slot1", "coins").is_none());
    assert!(save.clear_namespace("slot1").unwrap());
    assert!(!save.clear_namespace("slot1").unwrap());
    assert!(save.get("slot1", "name").is_none());
    assert!(save.remove_namespace("slot2").unwrap());
    assert!(!save.remove_namespace("slot2").unwrap());
    assert!(save.namespaces().is_empty());

    // Empty namespace/key are rejected and empty reads return None.
    assert!(save.set("", "k", 1).is_err());
    assert!(save.set("ns", "", 1).is_err());
    assert!(save.delete("", "k").is_err());
    assert!(save.delete("ns", "").is_err());
    assert!(save.clear_namespace("").is_err());
    assert!(save.remove_namespace("").is_err());
    assert!(save.get("", "k").is_none());
    assert!(save.get("ns", "").is_none());
    assert!(save.get("missing", "k").is_none());
}

#[test]
fn cloud_save_persists_namespaces_and_reloads() {
    let dir = TempDir::new("cloud");
    {
        let mut save = CloudSave::open(&dir.path).unwrap();
        assert!(save.is_persistent());
        assert_eq!(save.root(), Some(dir.path.as_path()));
        save.set("profile", "level", 12).unwrap();
        save.set("profile", "name", "Nova").unwrap();
        save.set(
            "profile",
            "inventory",
            serde_json::json!({"sword": true, "potions": 3}),
        )
        .unwrap();
        save.set("settings", "volume", 0.6).unwrap();
        save.set("slot_1", "level", 1).unwrap();
        save.set("slot/2", "level", 2).unwrap();
        save.delete("profile", "name").unwrap();
        save.flush().unwrap();
    }
    // Reload from disk.
    let mut save = CloudSave::open(&dir.path).unwrap();
    assert_eq!(save.get_as::<i64>("profile", "level"), Some(12));
    assert!(!save.has("profile", "name"));
    assert_eq!(save.get_as::<i32>("settings", "volume"), None);
    assert_eq!(save.get_as::<f64>("settings", "volume"), Some(0.6));
    let inventory: Value = save.get("profile", "inventory").cloned().unwrap();
    assert_eq!(inventory["potions"], serde_json::json!(3));
    assert_eq!(save.get_as::<i64>("slot_1", "level"), Some(1));
    assert_eq!(save.get_as::<i64>("slot/2", "level"), Some(2));
    assert_eq!(
        save.namespaces(),
        vec![
            "profile".to_string(),
            "settings".to_string(),
            "slot/2".to_string(),
            "slot_1".to_string()
        ]
    );

    // Deleting the last key removes the namespace and its file.
    save.delete("profile", "level").unwrap();
    save.delete("profile", "inventory").unwrap();
    assert!(save.get("profile", "level").is_none());
    save.clear_namespace("settings").unwrap();
    assert!(save.namespaces().iter().all(|ns| ns != "settings"));
    // A fresh open sees the deletions too.
    let reopened = CloudSave::open(&dir.path).unwrap();
    assert!(!reopened.has("profile", "level"));
    assert!(!reopened.has("settings", "volume"));
    assert_eq!(reopened.get_as::<i64>("slot_1", "level"), Some(1));
    assert!(!reopened.namespaces().contains(&"profile".to_string()));

    // remove_namespace deletes the persisted file as well.
    save.remove_namespace("slot_1").unwrap();
    let again = CloudSave::open(&dir.path).unwrap();
    assert!(again.get("slot_1", "level").is_none());
    assert_eq!(again.get_as::<i64>("slot/2", "level"), Some(2));
}

#[test]
fn cloud_save_sanitizes_namespaces_against_path_traversal() {
    let parent = TempDir::new("cloud_escape");
    let root = parent.path.join("saves");
    let mut save = CloudSave::open(&root).unwrap();
    let tricky = [
        "../../evil",
        "../outside",
        "a/b\\c",
        "..",
        "con:name*?",
        &"long".repeat(40),
    ];
    for (i, ns) in tricky.iter().enumerate() {
        save.set(ns, "value", i as i64).unwrap();
    }
    // A namespace that differs only in stripped characters must not collide.
    save.set("a/b", "value", 100).unwrap();
    save.set("ab", "value", 200).unwrap();

    // Every file created lives directly inside the root directory.
    let mut files = 0;
    for entry in fs::read_dir(&root).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        assert_eq!(
            path.parent().unwrap(),
            root.as_path(),
            "file escaped root: {}",
            path.display()
        );
        let name = entry.file_name().to_string_lossy().to_string();
        assert!(
            name.starts_with("ns_") && name.ends_with(".json"),
            "unexpected file name {name}"
        );
        assert!(
            !name.contains('/') && !name.contains('\\') && !name.contains(".."),
            "unsafe name {name}"
        );
        files += 1;
    }
    assert!(
        files >= tricky.len(),
        "expected files for tricky namespaces, got {files}"
    );
    // Nothing was written to the parent directory.
    let parent_entries: Vec<_> = fs::read_dir(&parent.path)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(
        parent_entries.len(),
        1,
        "only the saves dir should exist in the parent: {parent_entries:?}"
    );
    assert!(!parent.path.join("evil").exists());

    // Original namespace names survive a reload and stay separate.
    let reloaded = CloudSave::open(&root).unwrap();
    for (i, ns) in tricky.iter().enumerate() {
        assert_eq!(
            reloaded.get_as::<i64>(ns, "value"),
            Some(i as i64),
            "namespace {ns}"
        );
    }
    assert_eq!(reloaded.get_as::<i64>("a/b", "value"), Some(100));
    assert_eq!(reloaded.get_as::<i64>("ab", "value"), Some(200));
}

#[test]
fn cloud_save_rejects_malformed_files() {
    let dir = TempDir::new("cloud_bad");
    fs::write(dir.path.join("ns_broken.json"), "{ this is not json").unwrap();
    let err = CloudSave::open(&dir.path).unwrap_err();
    assert!(
        err.contains("invalid cloud save file"),
        "unexpected error: {err}"
    );

    let dir2 = TempDir::new("cloud_bad_version");
    fs::write(
        dir2.path.join("ns_future.json"),
        r#"{"format_version": 99, "namespace": "future", "values": {}}"#,
    )
    .unwrap();
    let err = CloudSave::open(&dir2.path).unwrap_err();
    assert!(
        err.contains("unsupported cloud save format version"),
        "unexpected error: {err}"
    );

    // Non-JSON files in the directory are ignored.
    let dir3 = TempDir::new("cloud_ignore");
    fs::write(dir3.path.join("notes.txt"), "hello").unwrap();
    let mut save = CloudSave::open(&dir3.path).unwrap();
    save.set("ns", "k", true).unwrap();
    assert_eq!(
        CloudSave::open(&dir3.path)
            .unwrap()
            .get_as::<bool>("ns", "k"),
        Some(true)
    );
}
