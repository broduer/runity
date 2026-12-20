//! Leaderboard tests (best scores, ordering and file persistence).

use super::super::*;
use super::TempDir;
use std::fs;

#[test]
fn leaderboard_keeps_best_and_orders_ties_deterministically() {
    let mut board = Leaderboard::new();
    assert!(board.is_empty());
    assert!(board.submit("alice", 100).unwrap());
    assert!(board.submit("bob", 150).unwrap());
    assert!(board.submit("alice", 120).unwrap(), "new personal best");
    assert!(
        !board.submit("alice", 120).unwrap(),
        "equal score is not a new best"
    );
    assert!(
        !board.submit("alice", 50).unwrap(),
        "lower score is ignored"
    );
    assert_eq!(board.best("alice"), Some(120));
    assert_eq!(board.best("nobody"), None);
    assert_eq!(board.len(), 2);

    // Ties break by player id ascending.
    board.submit("carol", 150).unwrap();
    board.submit("dave", 150).unwrap();
    let top = board.top(10);
    let ids: Vec<&str> = top.iter().map(|e| e.player_id.as_str()).collect();
    assert_eq!(ids, vec!["bob", "carol", "dave", "alice"]);
    assert_eq!(top[0].score, 150);
    assert_eq!(board.rank("alice"), Some(4));
    assert_eq!(board.rank("bob"), Some(1));
    assert_eq!(board.rank("nobody"), None);
    assert_eq!(board.top(2).len(), 2);
    assert_eq!(board.top(2)[0].player_id, "bob");
    assert!(board.top(0).is_empty(), "top(0) is empty");
    assert_eq!(board.all().len(), 4);

    // Negative scores are valid; empty player ids are rejected.
    assert!(board.submit("eve", -5).unwrap());
    assert_eq!(board.best("eve"), Some(-5));
    assert_eq!(board.top(99).last().unwrap().player_id, "eve");
    assert!(board.submit("", 10).is_err());
    assert!(board.submit("   ", 10).is_err());
    assert_eq!(board.len(), 5, "invalid submit changed nothing");

    // JSON round-trip.
    let json = board.to_json().unwrap();
    let parsed = Leaderboard::from_json(&json).unwrap();
    assert_eq!(parsed.all(), board.all());
    assert!(Leaderboard::from_json("not json").is_err());
    assert!(Leaderboard::from_json(r#"[{"player_id":"","score":1}]"#).is_err());
    board.clear().unwrap();
    assert!(board.is_empty());
    assert_eq!(board.top(5).len(), 0);
}

#[test]
fn leaderboard_file_persistence_and_errors() {
    let dir = TempDir::new("leaderboard");
    let path = dir.path.join("data").join("leaderboard.json");
    {
        let mut board = Leaderboard::open(&path).unwrap();
        assert!(board.is_empty(), "missing file starts empty");
        board.submit("alice", 10).unwrap();
        board.submit("bob", 20).unwrap();
        assert!(path.exists());
    }
    let mut board = Leaderboard::open(&path).unwrap();
    assert_eq!(board.best("alice"), Some(10));
    assert_eq!(board.best("bob"), Some(20));
    assert_eq!(board.rank("bob"), Some(1));
    board.submit("alice", 30).unwrap();
    let reloaded = Leaderboard::open(&path).unwrap();
    assert_eq!(reloaded.best("alice"), Some(30));
    assert_eq!(reloaded.rank("alice"), Some(1));
    board.clear().unwrap();
    let empty = Leaderboard::open(&path).unwrap();
    assert!(empty.is_empty());
    assert_eq!(empty.top(3).len(), 0);

    // Malformed file returns an error.
    fs::write(&path, "{ broken").unwrap();
    let err = Leaderboard::open(&path).unwrap_err();
    assert!(
        err.contains("invalid leaderboard"),
        "unexpected error: {err}"
    );
    fs::write(&path, r#"[{"player_id":"  ","score":1}]"#).unwrap();
    assert!(Leaderboard::open(&path)
        .unwrap_err()
        .contains("empty player id"));
    // A failed submit leaves the previous value (in-memory JSON parse errors are handled).
    fs::write(&path, "[not valid]").unwrap();
    let broken = Leaderboard::open(&path);
    assert!(broken.is_err());
}
