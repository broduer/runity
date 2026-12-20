//! Analytics tests (logging, guards and JSON/file flushing).

use super::super::*;
use super::{params, TempDir};
use std::fs;

#[test]
fn analytics_logs_and_flushes_json() {
    let mut analytics = Analytics::new();
    analytics.advance(0.25);
    assert!(analytics.log_event("app_start"));
    analytics.advance(0.5);
    assert!(analytics.log_event_with("level_start", params(&[("level", "3"), ("mode", "hard")])));
    assert_eq!(analytics.pending_count(), 2);
    assert_eq!(analytics.total_logged(), 2);
    assert_eq!(analytics.events()[0].sequence, 1);
    assert_eq!(analytics.events()[1].sequence, 2);
    assert!((analytics.events()[1].time - 0.75).abs() < 1e-6);
    assert_eq!(
        analytics.events()[1]
            .parameters
            .get("level")
            .map(String::as_str),
        Some("3")
    );

    let json = analytics.flush_json().unwrap();
    let parsed: Vec<AnalyticsEvent> = serde_json::from_str(&json).unwrap();
    assert_eq!(parsed.len(), 2);
    assert_eq!(parsed[0].name, "app_start");
    assert_eq!(parsed[1].name, "level_start");
    assert_eq!(
        parsed[1].parameters.get("mode").map(String::as_str),
        Some("hard")
    );
    assert_eq!(analytics.pending_count(), 0, "flush clears pending events");
    assert_eq!(analytics.total_logged(), 2, "total_logged is cumulative");
    assert_eq!(analytics.flush_json().unwrap().trim(), "[]");

    // Sequences keep increasing after a flush.
    assert!(analytics.log_event("next"));
    assert_eq!(analytics.events()[0].sequence, 3);
    assert_eq!(analytics.total_logged(), 3);
}

#[test]
fn analytics_guards_and_file_flush() {
    let mut analytics = Analytics::new();
    assert!(!analytics.log_event(""), "empty name is rejected");
    assert!(!analytics.log_event("   "));
    assert_eq!(analytics.pending_count(), 0);

    analytics.enabled = false;
    assert!(!analytics.log_event("ignored"));
    assert_eq!(analytics.total_logged(), 0);
    analytics.enabled = true;

    // Invalid clock advances are ignored; logging still works.
    analytics.advance(f32::NAN);
    analytics.advance(-1.0);
    analytics.advance(f32::INFINITY);
    assert_eq!(analytics.clock, 0.0);
    assert!(analytics.log_event("ok"));
    analytics.clear();
    assert_eq!(analytics.pending_count(), 0);

    let dir = TempDir::new("analytics");
    let path = dir.path.join("nested").join("events.json");
    assert!(analytics.log_event("one"));
    assert!(analytics.log_event("two"));
    let flushed = analytics.flush_to_file(&path).unwrap();
    assert_eq!(flushed, 2);
    assert_eq!(analytics.pending_count(), 0);
    let text = fs::read_to_string(&path).unwrap();
    let parsed: Vec<AnalyticsEvent> = serde_json::from_str(&text).unwrap();
    assert_eq!(parsed.len(), 2);
    // Flushing an empty log writes an empty array.
    assert_eq!(analytics.flush_to_file(&path).unwrap(), 0);
    let parsed: Vec<AnalyticsEvent> =
        serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert!(parsed.is_empty());
}
