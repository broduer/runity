//! Typed remote configuration with JSON overrides.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Typed remote configuration: defaults overlaid with JSON overrides.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RemoteConfig {
    defaults: BTreeMap<String, Value>,
    overrides: BTreeMap<String, Value>,
}

impl RemoteConfig {
    /// Creates a configuration with no defaults and no overrides.
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a default value. It is used when no override exists for `key`.
    pub fn set_default<V: Into<Value>>(&mut self, key: impl Into<String>, value: V) {
        self.defaults.insert(key.into(), value.into());
    }

    /// Applies a remote JSON document. The top level must be an object mapping keys to
    /// values; a `null` value removes an existing override. Returns the number of keys
    /// applied. On any error the current configuration is unchanged.
    pub fn apply_json(&mut self, json: &str) -> Result<usize, String> {
        let value: Value =
            serde_json::from_str(json).map_err(|e| format!("invalid remote config JSON: {e}"))?;
        self.apply_value(value)
    }

    /// Applies an already parsed JSON value. See [`RemoteConfig::apply_json`].
    pub fn apply_value(&mut self, value: Value) -> Result<usize, String> {
        let Value::Object(map) = value else {
            return Err("remote config JSON must be an object".to_string());
        };
        let mut count = 0usize;
        for (key, value) in map {
            if value.is_null() {
                self.overrides.remove(&key);
            } else {
                self.overrides.insert(key, value);
            }
            count += 1;
        }
        Ok(count)
    }

    /// Effective raw value for `key` (override first, then default).
    pub fn get_raw(&self, key: &str) -> Option<&Value> {
        self.overrides.get(key).or_else(|| self.defaults.get(key))
    }

    /// Registers or replaces a single override value directly.
    pub fn set_override<V: Into<Value>>(&mut self, key: impl Into<String>, value: V) {
        self.overrides.insert(key.into(), value.into());
    }

    /// Removes the override for `key` and returns it, if one existed.
    pub fn remove_override(&mut self, key: &str) -> Option<Value> {
        self.overrides.remove(key)
    }

    /// Removes all overrides, keeping defaults unchanged.
    pub fn clear_overrides(&mut self) {
        self.overrides.clear();
    }

    /// True when an override exists for `key`.
    pub fn is_overridden(&self, key: &str) -> bool {
        self.overrides.contains_key(key)
    }

    /// Read-only view of all registered defaults.
    pub fn defaults(&self) -> &BTreeMap<String, Value> {
        &self.defaults
    }

    /// Read-only view of all current overrides.
    pub fn overrides(&self) -> &BTreeMap<String, Value> {
        &self.overrides
    }

    /// Effective value as a string (strings are returned verbatim; other JSON values use
    /// their compact JSON form).
    pub fn get_string(&self, key: &str) -> Option<String> {
        match self.get_raw(key)? {
            Value::String(s) => Some(s.clone()),
            Value::Null => None,
            other => Some(other.to_string()),
        }
    }

    /// Effective string value, or `default` when missing.
    pub fn get_string_or(&self, key: &str, default: &str) -> String {
        self.get_string(key).unwrap_or_else(|| default.to_string())
    }

    /// Effective boolean value. Accepts JSON booleans, the strings `"true"`/`"false"`
    /// (case-insensitive) and numbers (`0` is false, other numbers are true).
    pub fn get_bool(&self, key: &str) -> Option<bool> {
        match self.get_raw(key)? {
            Value::Bool(b) => Some(*b),
            Value::String(s) => {
                let t = s.trim();
                if t.eq_ignore_ascii_case("true") {
                    Some(true)
                } else if t.eq_ignore_ascii_case("false") {
                    Some(false)
                } else {
                    None
                }
            }
            Value::Number(n) => n.as_f64().map(|v| v != 0.0),
            _ => None,
        }
    }

    /// Effective boolean value (see [`RemoteConfig::get_bool`]), or `default` when missing or not
    /// convertible.
    pub fn get_bool_or(&self, key: &str, default: bool) -> bool {
        self.get_bool(key).unwrap_or(default)
    }

    /// Effective integer value. Accepts integers, finite floats (truncated), numeric strings
    /// and booleans (`true` = 1, `false` = 0).
    pub fn get_i64(&self, key: &str) -> Option<i64> {
        match self.get_raw(key)? {
            Value::Number(n) => {
                if let Some(i) = n.as_i64() {
                    Some(i)
                } else {
                    n.as_f64().filter(|f| f.is_finite()).map(|f| f as i64)
                }
            }
            Value::String(s) => s.trim().parse::<i64>().ok().or_else(|| {
                s.trim()
                    .parse::<f64>()
                    .ok()
                    .filter(|f| f.is_finite())
                    .map(|f| f as i64)
            }),
            Value::Bool(b) => Some(if *b { 1 } else { 0 }),
            _ => None,
        }
    }

    /// Effective integer value (see [`RemoteConfig::get_i64`]), or `default` when missing or not
    /// convertible.
    pub fn get_i64_or(&self, key: &str, default: i64) -> i64 {
        self.get_i64(key).unwrap_or(default)
    }

    /// Effective floating-point value. Accepts numbers and numeric strings.
    pub fn get_f64(&self, key: &str) -> Option<f64> {
        match self.get_raw(key)? {
            Value::Number(n) => n.as_f64().filter(|f| f.is_finite()),
            Value::String(s) => s.trim().parse::<f64>().ok().filter(|f| f.is_finite()),
            _ => None,
        }
    }

    /// Effective floating-point value (see [`RemoteConfig::get_f64`]), or `default` when missing
    /// or not convertible.
    pub fn get_f64_or(&self, key: &str, default: f64) -> f64 {
        self.get_f64(key).unwrap_or(default)
    }
}
