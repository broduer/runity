//! Shared helpers and test modules for the editor.

use super::*;
use crate::math::Quat;
use crate::physics::Collider;
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

mod command;
mod editing;
mod playback;
mod scene;

fn temp_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!(
        "runity_editor_test_{tag}_{}_{}",
        std::process::id(),
        nanos
    ));
    let _ = fs::create_dir_all(&dir);
    dir
}

fn approx(a: Vec3, b: Vec3) -> bool {
    (a - b).magnitude() < 1e-3
}
