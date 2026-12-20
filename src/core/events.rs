//! Simple event primitives: UnityEvent callbacks and a typed-by-name event queue.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A no-argument callback list, like Unity's persistent `UnityEvent`.
#[derive(Default)]
pub struct UnityEvent {
    listeners: Vec<Box<dyn FnMut()>>,
}

impl UnityEvent {
    /// Creates an empty listener list.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a no-argument listener that runs on every [`UnityEvent::invoke`].
    pub fn add_listener<F: FnMut() + 'static>(&mut self, f: F) {
        self.listeners.push(Box::new(f));
    }

    /// Calls every listener once, in registration order.
    pub fn invoke(&mut self) {
        for listener in &mut self.listeners {
            listener();
        }
    }

    /// Returns the number of registered listeners.
    pub fn listener_count(&self) -> usize {
        self.listeners.len()
    }

    /// Removes every registered listener.
    pub fn clear(&mut self) {
        self.listeners.clear();
    }
}

impl std::fmt::Debug for UnityEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UnityEvent")
            .field("listeners", &self.listeners.len())
            .finish()
    }
}

/// Named JSON event queues used for decoupled gameplay messages.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct EventBus {
    queues: HashMap<String, Vec<Value>>,
}

impl EventBus {
    /// Creates an event bus with no queued events.
    pub fn new() -> Self {
        Self::default()
    }

    /// Serializes `payload` to JSON and appends it to the queue for `name`.
    ///
    /// Returns an error when the payload cannot be serialized; nothing is queued in that case.
    pub fn emit<T: Serialize>(&mut self, name: &str, payload: &T) -> Result<(), String> {
        let value = serde_json::to_value(payload)
            .map_err(|e| format!("cannot serialize event '{name}': {e}"))?;
        self.queues.entry(name.to_string()).or_default().push(value);
        Ok(())
    }

    /// Appends an already-built JSON value to the queue for `name`.
    pub fn emit_raw(&mut self, name: &str, payload: Value) {
        self.queues
            .entry(name.to_string())
            .or_default()
            .push(payload);
    }

    /// Returns the number of queued values for `name`, or `0` when no queue exists.
    pub fn pending(&self, name: &str) -> usize {
        self.queues.get(name).map(|v| v.len()).unwrap_or(0)
    }

    /// Returns the queued values for `name` without removing them, or `None` when no queue exists.
    pub fn peek(&self, name: &str) -> Option<&[Value]> {
        self.queues.get(name).map(|v| v.as_slice())
    }

    /// Removes and deserializes all pending events for `name`.
    pub fn take<T: serde::de::DeserializeOwned>(&mut self, name: &str) -> Vec<T> {
        let Some(values) = self.queues.remove(name) else {
            return Vec::new();
        };
        values
            .into_iter()
            .filter_map(|v| serde_json::from_value(v).ok())
            .collect()
    }

    /// Removes and returns all raw values for `name`.
    pub fn take_raw(&mut self, name: &str) -> Vec<Value> {
        self.queues.remove(name).unwrap_or_default()
    }

    /// Removes all queued events for every name.
    pub fn clear(&mut self) {
        self.queues.clear();
    }

    /// Returns the names of all queues that hold at least one event, sorted alphabetically.
    pub fn event_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.queues.keys().cloned().collect();
        names.sort();
        names
    }
}
