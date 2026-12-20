//! Headless editor core: selection, hierarchy/inspector models, undoable scene edits,
//! play/pause/step/stop simulation, scene files and a terminal command interpreter.
//!
//! The editor works on an [`Engine`] and never opens windows. It is driven by method calls or
//! by [`Editor::run_command`], which implements the small REPL used by `runity edit`.

mod command;
mod edit;
mod inspect;
mod play;
mod scene;
mod transform;

#[cfg(test)]
mod tests;

use std::fmt;

use crate::core::{Entity, Scene};
use crate::engine::Engine;
use crate::math::Vec3;

/// Maximum number of undo snapshots kept in memory.
const MAX_UNDO: usize = 256;
/// Smallest allowed scale component after [`Editor::scale_selected`].
const MIN_SCALE: f32 = 0.001;
/// Default frame delta used by [`Editor::step`].
pub const DEFAULT_STEP: f32 = 1.0 / 60.0;

/// What the editor is currently doing.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum EditorMode {
    /// Scene editing. Changes are undoable.
    Edit,
    /// Simulating; [`Editor::step`] advances one frame.
    Playing,
    /// Simulation paused; [`Editor::step`] advances exactly one frame.
    Paused,
}

impl EditorMode {
    /// Human-readable mode name.
    pub fn label(self) -> &'static str {
        match self {
            EditorMode::Edit => "Edit",
            EditorMode::Playing => "Playing",
            EditorMode::Paused => "Paused",
        }
    }
}

impl fmt::Display for EditorMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// One row of the scene hierarchy view (depth-first, roots first).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HierarchyNode {
    /// Scene entity represented by this row.
    pub id: Entity,
    /// Display name of the object.
    pub name: String,
    /// Parent entity, or `None` for a scene root.
    pub parent: Option<Entity>,
    /// 0 for scene roots.
    pub depth: usize,
    /// Effective active state (this object and all of its ancestors).
    pub active: bool,
    /// The object's own active flag.
    pub active_self: bool,
    /// Direct child entities in hierarchy order.
    pub children: Vec<Entity>,
    /// Component type names in attachment order.
    pub components: Vec<String>,
}

/// Snapshot of the selected object shown by the inspector.
#[derive(Clone, Debug, PartialEq)]
pub struct InspectorModel {
    /// Entity id of the inspected object.
    pub id: Entity,
    /// Display name of the object.
    pub name: String,
    /// Effective active state in the hierarchy.
    pub active: bool,
    /// The object's own active flag, ignoring ancestor state.
    pub active_self: bool,
    /// User-defined tag string used for lookup and filtering.
    pub tag: String,
    /// Layer index used by cameras, lights and physics layer masks.
    pub layer: i32,
    /// Parent entity, or `None` when the object is a scene root.
    pub parent: Option<Entity>,
    /// World-space position.
    pub position: Vec3,
    /// World-space Euler angles in degrees.
    pub rotation: Vec3,
    /// Position in parent-local space.
    pub local_position: Vec3,
    /// Local Euler angles in degrees.
    pub local_rotation: Vec3,
    /// Scale relative to the parent transform.
    pub local_scale: Vec3,
    /// World-space lossy scale.
    pub scale: Vec3,
    /// Number of direct children.
    pub child_count: usize,
    /// Attached component type names in attachment order.
    pub components: Vec<String>,
}

struct UndoEntry {
    label: String,
    before: Scene,
    after: Scene,
}

/// Headless editor state around an [`Engine`].
pub struct Editor {
    /// Engine instance that the editor edits and simulates.
    pub engine: Engine,
    /// Current edit, play or paused state.
    pub mode: EditorMode,
    /// Currently selected entity, or `None` when nothing is selected.
    pub selected: Option<Entity>,
    undo_stack: Vec<UndoEntry>,
    redo_stack: Vec<UndoEntry>,
    play_snapshot: Option<Scene>,
}

impl Default for Editor {
    fn default() -> Self {
        Self::new(Engine::new())
    }
}
