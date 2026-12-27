//! Core object model: GameObjects, Components, Scenes, Prefabs, Time, Input and runtime helpers.
//!
//! The API follows Unity's terminology and behavior where practical. `Entity` is the
//! stable numeric identifier of a `GameObject` inside one `Scene`.

mod component;
mod coroutine;
mod events;
mod gameobject;
mod input;
mod log;
mod prefab;
mod prefs;
mod scene;
mod time;
mod transform;

pub use component::Component;
pub use coroutine::{CoroutineAction, CoroutineHandle, CoroutineState};
pub use events::{EventBus, UnityEvent};
pub use gameobject::{component_ref, component_ref_mut, GameObject};
pub use input::{ActionBinding, Input, KeyCode, MouseButton, Touch, TouchPhase};
pub use log::{LogBuffer, LogEntry, LogLevel};
pub use prefab::{Prefab, PrefabInstance};
pub use prefs::{PlayerPrefs, PrefValue};
pub use scene::Scene;
pub use time::Time;
pub use transform::Transform;

/// Stable identifier of a GameObject within a scene.
pub type Entity = u64;
