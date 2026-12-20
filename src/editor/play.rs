//! Play, pause, step and stop simulation control.

use super::{Editor, EditorMode, DEFAULT_STEP};

impl Editor {
    /// Starts simulating: snapshots the scene and switches to Playing. Returns false unless the
    /// editor is in Edit mode.
    pub fn play(&mut self) -> bool {
        if self.mode != EditorMode::Edit {
            return false;
        }
        self.play_snapshot = Some(self.engine.scene.clone());
        self.mode = EditorMode::Playing;
        true
    }

    /// Pauses a running simulation.
    pub fn pause(&mut self) -> bool {
        if self.mode == EditorMode::Playing {
            self.mode = EditorMode::Paused;
            true
        } else {
            false
        }
    }

    /// Resumes a paused simulation.
    pub fn resume(&mut self) -> bool {
        if self.mode == EditorMode::Paused {
            self.mode = EditorMode::Playing;
            true
        } else {
            false
        }
    }

    /// Advances the simulation by one editor frame (1/60 s). In [`EditorMode::Paused`] the
    /// mode stays paused. Returns false in Edit mode.
    pub fn step(&mut self) -> bool {
        self.step_dt(DEFAULT_STEP)
    }

    /// Advances the simulation by `dt` seconds when playing or paused. Invalid values are ignored.
    pub fn step_dt(&mut self, dt: f32) -> bool {
        if self.mode == EditorMode::Edit || !(dt.is_finite() && dt > 0.0) {
            return false;
        }
        self.engine.update(dt);
        true
    }

    /// Stops simulating and restores the scene snapshot captured by [`Editor::play`]. Undo and
    /// redo history from editing is preserved. Returns false when not playing or paused.
    pub fn stop(&mut self) -> bool {
        if self.mode == EditorMode::Edit {
            return false;
        }
        if let Some(snapshot) = self.play_snapshot.take() {
            self.engine.scene = snapshot;
        }
        self.mode = EditorMode::Edit;
        self.sanitize_selection();
        true
    }
}
