use super::*;
use crate::ai::NavMesh;
use crate::animation::{AnimationClip, AnimatorController, TimelineAsset};
use crate::audio::AudioClip;
use crate::core::{Prefab, Scene};
use crate::math::{Color, Vec3};
use crate::render::{Material, Mesh, Texture2D};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

mod bundle;
mod database;
mod files;
mod obj_loader;
mod settings;
mod storage;
mod variants;

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let path = std::env::temp_dir().join(format!(
            "runity_assets_{}_{}_{}",
            std::process::id(),
            tag,
            n
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn text_asset(s: &str) -> Asset {
    Asset::Text(s.to_string())
}
