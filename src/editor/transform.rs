//! Selection transforms, duplication, deletion and creation.

use crate::core::Entity;
use crate::math::Vec3;

use super::{Editor, EditorMode, MIN_SCALE};

fn finite3(v: Vec3) -> bool {
    v.is_finite()
}

impl Editor {
    /// Moves the selection by `delta` in world space. No-op without a selected object.
    pub fn move_selected(&mut self, delta: Vec3) -> bool {
        let Some(id) = self.selected else {
            return false;
        };
        if !self.engine.scene.contains(id) || !finite3(delta) {
            return false;
        }
        self.edit_scene("Move", |scene| {
            let p = scene.position(id);
            scene.set_position(id, p + delta);
        });
        true
    }

    /// Rotates the selection by `delta_degrees` (world-space Euler angles, degrees).
    pub fn rotate_selected(&mut self, delta_degrees: Vec3) -> bool {
        let Some(id) = self.selected else {
            return false;
        };
        if !self.engine.scene.contains(id) || !finite3(delta_degrees) {
            return false;
        }
        self.edit_scene("Rotate", |scene| {
            let e = scene.euler_angles(id);
            scene.set_euler_angles(id, e + delta_degrees);
        });
        true
    }

    /// Adds `delta` to the selection's local scale. Each component is clamped to at least 0.001
    /// so scales never become zero, negative or non-finite.
    pub fn scale_selected(&mut self, delta: Vec3) -> bool {
        let Some(id) = self.selected else {
            return false;
        };
        if !self.engine.scene.contains(id) || !finite3(delta) {
            return false;
        }
        self.edit_scene("Scale", |scene| {
            let s = scene.local_scale(id);
            let clamped = |v: f32, d: f32| {
                let value = v + d;
                if value.is_finite() {
                    value.max(MIN_SCALE)
                } else {
                    MIN_SCALE
                }
            };
            scene.set_local_scale(
                id,
                Vec3::new(
                    clamped(s.x, delta.x),
                    clamped(s.y, delta.y),
                    clamped(s.z, delta.z),
                ),
            );
        });
        true
    }

    /// Renames the selection. Empty or whitespace-only names are rejected.
    pub fn rename_selected(&mut self, name: &str) -> bool {
        let Some(id) = self.selected else {
            return false;
        };
        let name = name.trim();
        if name.is_empty() || !self.engine.scene.contains(id) {
            return false;
        }
        self.edit_scene("Rename", |scene| {
            if let Some(obj) = scene.get_mut(id) {
                obj.name = name.to_string();
            }
        });
        true
    }

    /// Duplicates the selection's subtree, selects the copy and returns its new id.
    pub fn duplicate_selected(&mut self) -> Option<Entity> {
        let id = self.selected?;
        if !self.engine.scene.contains(id) {
            return None;
        }
        let before = self.engine.scene.clone();
        let new_id = self.engine.scene.duplicate(id)?;
        if self.mode == EditorMode::Edit {
            self.push_undo("Duplicate", before);
        }
        self.selected = Some(new_id);
        Some(new_id)
    }

    /// Deletes the selection and its descendants, clearing the selection.
    pub fn delete_selected(&mut self) -> bool {
        let Some(id) = self.selected else {
            return false;
        };
        if !self.engine.scene.contains(id) {
            self.selected = None;
            return false;
        }
        let before = self.engine.scene.clone();
        let removed = self.engine.scene.destroy(id);
        if removed && self.mode == EditorMode::Edit {
            self.push_undo("Delete", before);
        }
        self.selected = None;
        removed
    }

    /// Creates an empty object, selects it and returns its id. Empty names become "GameObject".
    /// Recorded as undoable in Edit mode.
    pub fn create_object(&mut self, name: &str) -> Entity {
        let clean = name.trim();
        let name = if clean.is_empty() {
            "GameObject"
        } else {
            clean
        };
        let before = self.engine.scene.clone();
        let entity = self.engine.scene.create_game_object(name);
        if self.mode == EditorMode::Edit {
            self.push_undo("Create", before);
        }
        self.selected = Some(entity);
        entity
    }
}
