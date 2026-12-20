//! Selection, undo/redo history and undoable scene edits.

use crate::core::{Entity, Scene};
use crate::engine::Engine;

use super::{Editor, EditorMode, UndoEntry, MAX_UNDO};

fn scene_fingerprint(scene: &Scene) -> String {
    scene.to_json().unwrap_or_else(|_| format!("{scene:?}"))
}

impl Editor {
    /// Creates an editor around an engine in [`EditorMode::Edit`].
    pub fn new(engine: Engine) -> Self {
        Self {
            engine,
            mode: EditorMode::Edit,
            selected: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            play_snapshot: None,
        }
    }

    // ------------------------------------------------------------ selection

    /// Selects an object, or clears the selection with `None`. Returns false when `Some(id)`
    /// does not exist in the scene.
    pub fn select(&mut self, entity: Option<Entity>) -> bool {
        match entity {
            Some(id) if self.engine.scene.contains(id) => {
                self.selected = Some(id);
                true
            }
            Some(_) => {
                self.selected = None;
                false
            }
            None => {
                self.selected = None;
                true
            }
        }
    }

    /// Currently selected entity id.
    pub fn selected(&self) -> Option<Entity> {
        self.selected
    }

    pub(super) fn sanitize_selection(&mut self) {
        if let Some(id) = self.selected {
            if !self.engine.scene.contains(id) {
                self.selected = None;
            }
        }
    }

    // --------------------------------------------------------------- undo

    pub(super) fn push_undo(&mut self, label: &str, before: Scene) {
        let after = self.engine.scene.clone();
        if scene_fingerprint(&before) == scene_fingerprint(&after) {
            return;
        }
        self.undo_stack.push(UndoEntry {
            label: label.to_string(),
            before,
            after,
        });
        if self.undo_stack.len() > MAX_UNDO {
            let overflow = self.undo_stack.len() - MAX_UNDO;
            self.undo_stack.drain(0..overflow);
        }
        self.redo_stack.clear();
    }

    /// Runs `f` on the scene as one undoable edit. Returns true when the scene changed.
    /// While playing or paused the closure runs, but no undo entry is recorded.
    pub fn edit_scene<F: FnOnce(&mut Scene)>(&mut self, label: &str, f: F) -> bool {
        let before = self.engine.scene.clone();
        f(&mut self.engine.scene);
        let changed = scene_fingerprint(&before) != scene_fingerprint(&self.engine.scene);
        if changed && self.mode == EditorMode::Edit {
            self.push_undo(label, before);
        }
        if changed {
            self.sanitize_selection();
        }
        changed
    }

    /// Whether an undo entry exists.
    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    /// Whether a redo entry exists.
    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    /// Number of undo entries.
    pub fn undo_len(&self) -> usize {
        self.undo_stack.len()
    }

    /// Number of redo entries.
    pub fn redo_len(&self) -> usize {
        self.redo_stack.len()
    }

    /// Reverts the most recent edit-mode change. Returns false when nothing can be undone or
    /// while simulating.
    pub fn undo(&mut self) -> bool {
        self.undo_with_label().is_some()
    }

    pub(super) fn undo_with_label(&mut self) -> Option<String> {
        if self.mode != EditorMode::Edit {
            return None;
        }
        let entry = self.undo_stack.pop()?;
        self.engine.scene = entry.before.clone();
        let label = entry.label.clone();
        self.redo_stack.push(entry);
        self.sanitize_selection();
        Some(label)
    }

    /// Re-applies the most recently undone change. Returns false when nothing can be redone or
    /// while simulating.
    pub fn redo(&mut self) -> bool {
        self.redo_with_label().is_some()
    }

    pub(super) fn redo_with_label(&mut self) -> Option<String> {
        if self.mode != EditorMode::Edit {
            return None;
        }
        let entry = self.redo_stack.pop()?;
        self.engine.scene = entry.after.clone();
        let label = entry.label.clone();
        self.undo_stack.push(entry);
        self.sanitize_selection();
        Some(label)
    }
}
