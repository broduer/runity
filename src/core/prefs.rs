//! Persistent key/value settings, modelled after Unity's `PlayerPrefs`.

use std::collections::HashMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// A single stored preference value, tagged by type in JSON.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value")]
pub enum PrefValue {
    /// 64-bit signed integer.
    Int(i64),
    /// 64-bit floating-point number.
    Float(f64),
    /// UTF-8 string.
    String(String),
}

/// In-memory key/value store for player settings, modelled after Unity's `PlayerPrefs`.
///
/// Values keep their original type, but getters convert between types where possible and
/// fall back to the caller's default value when a key is missing or cannot be converted.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct PlayerPrefs {
    values: HashMap<String, PrefValue>,
}

impl PlayerPrefs {
    /// Creates an empty store.
    pub fn new() -> Self {
        Self::default()
    }

    /// Stores an integer under `key`, replacing any existing value.
    pub fn set_int(&mut self, key: &str, value: i64) {
        self.values.insert(key.to_string(), PrefValue::Int(value));
    }

    /// Returns the value at `key` as an integer. Floats are truncated, strings are trimmed and
    /// parsed, and missing or unparseable values return `default`.
    pub fn get_int(&self, key: &str, default: i64) -> i64 {
        match self.values.get(key) {
            Some(PrefValue::Int(v)) => *v,
            Some(PrefValue::Float(v)) => *v as i64,
            Some(PrefValue::String(v)) => v.trim().parse::<i64>().unwrap_or(default),
            None => default,
        }
    }

    /// Stores a floating-point number under `key`, replacing any existing value.
    pub fn set_float(&mut self, key: &str, value: f64) {
        self.values.insert(key.to_string(), PrefValue::Float(value));
    }

    /// Returns the value at `key` as a float. Integers convert to floats, strings are trimmed
    /// and parsed, and missing or unparseable values return `default`.
    pub fn get_float(&self, key: &str, default: f64) -> f64 {
        match self.values.get(key) {
            Some(PrefValue::Float(v)) => *v,
            Some(PrefValue::Int(v)) => *v as f64,
            Some(PrefValue::String(v)) => v.trim().parse::<f64>().unwrap_or(default),
            None => default,
        }
    }

    /// Stores a string under `key`, replacing any existing value.
    pub fn set_string(&mut self, key: &str, value: impl Into<String>) {
        self.values
            .insert(key.to_string(), PrefValue::String(value.into()));
    }

    /// Returns the value at `key` as a string. Numbers are formatted as decimal text, and a
    /// missing key returns `default`.
    pub fn get_string(&self, key: &str, default: &str) -> String {
        match self.values.get(key) {
            Some(PrefValue::String(v)) => v.clone(),
            Some(PrefValue::Int(v)) => v.to_string(),
            Some(PrefValue::Float(v)) => v.to_string(),
            None => default.to_string(),
        }
    }

    /// Stores a bool as integer `1` (true) or `0` (false) under `key`.
    pub fn set_bool(&mut self, key: &str, value: bool) {
        self.set_int(key, if value { 1 } else { 0 });
    }

    /// Reads `key` with [`Self::get_int`] and returns `true` when the result is non-zero.
    pub fn get_bool(&self, key: &str, default: bool) -> bool {
        self.get_int(key, if default { 1 } else { 0 }) != 0
    }

    /// Returns `true` when `key` exists in the store.
    pub fn has_key(&self, key: &str) -> bool {
        self.values.contains_key(key)
    }

    /// Removes `key`. Returns `true` when the key existed.
    pub fn delete_key(&mut self, key: &str) -> bool {
        self.values.remove(key).is_some()
    }

    /// Removes all keys and values.
    pub fn delete_all(&mut self) {
        self.values.clear();
    }

    /// Returns all keys in sorted order.
    pub fn keys(&self) -> Vec<String> {
        let mut keys: Vec<String> = self.values.keys().cloned().collect();
        keys.sort();
        keys
    }

    /// Serializes the store to pretty-printed JSON. Errors are returned as strings.
    pub fn to_json(&self) -> Result<String, String> {
        serde_json::to_string_pretty(self)
            .map_err(|e| format!("failed to serialize PlayerPrefs: {e}"))
    }

    /// Parses a JSON document produced by [`Self::to_json`]. Errors are returned as strings.
    pub fn from_json(json: &str) -> Result<Self, String> {
        serde_json::from_str(json).map_err(|e| format!("failed to parse PlayerPrefs: {e}"))
    }

    /// Writes pretty-printed JSON to `path`, creating parent directories when needed.
    /// Errors are returned as strings and include the failing path.
    pub fn save(&self, path: impl AsRef<Path>) -> Result<(), String> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
            }
        }
        std::fs::write(path, self.to_json()?)
            .map_err(|e| format!("cannot write {}: {e}", path.display()))
    }

    /// Reads and parses the JSON file at `path`. Errors are returned as strings and include the
    /// failing path or parse error.
    pub fn load(path: impl AsRef<Path>) -> Result<Self, String> {
        let path = path.as_ref();
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        Self::from_json(&text)
    }

    /// Loads from disk when present, otherwise returns empty prefs.
    pub fn load_or_default(path: impl AsRef<Path>) -> Self {
        Self::load(path).unwrap_or_default()
    }
}
