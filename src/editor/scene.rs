//! Saving and loading editor scenes.

use std::fs;
use std::path::Path;

use crate::core::Scene;

use super::{Editor, EditorMode};

impl Editor {
    /// Saves the current scene as JSON, creating parent directories when needed.
    pub fn save_scene(&mut self, path: impl AsRef<Path>) -> Result<(), String> {
        let path = path.as_ref();
        if path.as_os_str().is_empty() {
            return Err("scene path is empty".to_string());
        }
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("cannot create directory '{}': {e}", parent.display()))?;
            }
        }
        self.engine.scene.save(path)
    }

    /// Opens a scene JSON file, replacing the current scene and clearing play/undo state.
    pub fn open_scene(&mut self, path: impl AsRef<Path>) -> Result<(), String> {
        let path = path.as_ref();
        if path.as_os_str().is_empty() {
            return Err("scene path is empty".to_string());
        }
        let scene = Scene::load(path)?;
        if let Some(camera) = self.engine.primary_camera {
            if !scene.contains(camera) {
                self.engine.primary_camera = None;
            }
        }
        self.engine.scene = scene;
        self.mode = EditorMode::Edit;
        self.play_snapshot = None;
        self.selected = None;
        self.undo_stack.clear();
        self.redo_stack.clear();
        Ok(())
    }
}
