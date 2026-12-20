//! Namespaced, file-backed cloud save storage.

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Serialize, Deserialize)]
struct NamespaceFile {
    format_version: u32,
    namespace: String,
    values: BTreeMap<String, Value>,
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Builds a safe, collision-resistant file name for a namespace. Only ASCII alphanumerics,
/// `-` and `_` survive in the readable prefix; a hash of the original name keeps distinct
/// namespaces apart (including ones that differ only in stripped characters).
fn namespace_file_name(namespace: &str) -> String {
    let mut safe: String = namespace
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(32)
        .collect();
    if safe.is_empty() {
        safe.push_str("namespace");
    }
    format!("ns_{}_{:016x}.json", safe, fnv1a64(namespace.as_bytes()))
}

/// File-backed namespaced key/value store for cloud saves.
///
/// Each namespace is stored in its own JSON file inside the root directory, named
/// `ns_<sanitized-prefix>_<hash>.json`; namespaces and keys can be arbitrary strings and
/// cannot escape the root directory. Every mutation persists immediately. Create the store
/// with [`CloudSave::open`] for file persistence or [`CloudSave::in_memory`] (aliased as
/// [`CloudSave::new`]) for an in-memory fallback that never touches the disk.
#[derive(Clone, Debug)]
pub struct CloudSave {
    root: Option<PathBuf>,
    data: BTreeMap<String, BTreeMap<String, Value>>,
}

impl Default for CloudSave {
    fn default() -> Self {
        Self::in_memory()
    }
}

impl CloudSave {
    /// Creates an in-memory store with no file persistence (the safe fallback).
    pub fn in_memory() -> Self {
        Self {
            root: None,
            data: BTreeMap::new(),
        }
    }

    /// Creates an in-memory store. Alias for [`CloudSave::in_memory`].
    pub fn new() -> Self {
        Self::in_memory()
    }

    /// Opens (or creates) a cloud save store in `root`.
    ///
    /// The directory is created when missing. Existing `.json` namespace files are loaded;
    /// a malformed file, an empty stored namespace or an unsupported format version returns
    /// an error. The directory should be dedicated to this store because every `.json` file
    /// in it is treated as a namespace file.
    pub fn open(root: impl AsRef<Path>) -> Result<Self, String> {
        let root = root.as_ref().to_path_buf();
        fs::create_dir_all(&root).map_err(|e| {
            format!(
                "failed to create cloud save directory {}: {e}",
                root.display()
            )
        })?;
        let mut paths: Vec<PathBuf> = Vec::new();
        let entries = fs::read_dir(&root).map_err(|e| {
            format!(
                "failed to read cloud save directory {}: {e}",
                root.display()
            )
        })?;
        for entry in entries {
            let entry =
                entry.map_err(|e| format!("failed to read cloud save directory entry: {e}"))?;
            let path = entry.path();
            let is_file = entry.file_type().map(|t| t.is_file()).unwrap_or(false);
            if is_file && path.extension().and_then(|e| e.to_str()) == Some("json") {
                paths.push(path);
            }
        }
        paths.sort();
        let mut data: BTreeMap<String, BTreeMap<String, Value>> = BTreeMap::new();
        for path in paths {
            let text = fs::read_to_string(&path)
                .map_err(|e| format!("failed to read cloud save file {}: {e}", path.display()))?;
            let file: NamespaceFile = serde_json::from_str(&text)
                .map_err(|e| format!("invalid cloud save file {}: {e}", path.display()))?;
            if file.format_version > 1 {
                return Err(format!(
                    "unsupported cloud save format version {} in {}",
                    file.format_version,
                    path.display()
                ));
            }
            if file.namespace.is_empty() {
                return Err(format!(
                    "invalid cloud save file {}: empty namespace",
                    path.display()
                ));
            }
            data.insert(file.namespace, file.values);
        }
        Ok(Self {
            root: Some(root),
            data,
        })
    }

    /// Root directory, or `None` for an in-memory store.
    pub fn root(&self) -> Option<&Path> {
        self.root.as_deref()
    }

    /// True when changes are persisted to disk.
    pub fn is_persistent(&self) -> bool {
        self.root.is_some()
    }

    fn validate_key(namespace: &str, key: &str) -> Result<(), String> {
        if namespace.is_empty() {
            return Err("cloud save namespace must not be empty".to_string());
        }
        if key.is_empty() {
            return Err("cloud save key must not be empty".to_string());
        }
        Ok(())
    }

    fn persist(&self, namespace: &str) -> Result<(), String> {
        let Some(root) = &self.root else {
            return Ok(());
        };
        let path = root.join(namespace_file_name(namespace));
        let empty = self
            .data
            .get(namespace)
            .map(|m| m.is_empty())
            .unwrap_or(true);
        if empty {
            return match fs::remove_file(&path) {
                Ok(()) => Ok(()),
                Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
                Err(e) => Err(format!(
                    "failed to remove cloud save file {}: {e}",
                    path.display()
                )),
            };
        }
        let values = self.data.get(namespace).cloned().unwrap_or_default();
        fs::create_dir_all(root).map_err(|e| {
            format!(
                "failed to create cloud save directory {}: {e}",
                root.display()
            )
        })?;
        let payload = NamespaceFile {
            format_version: 1,
            namespace: namespace.to_string(),
            values,
        };
        let json = serde_json::to_string_pretty(&payload)
            .map_err(|e| format!("failed to serialize cloud save namespace: {e}"))?;
        fs::write(&path, json)
            .map_err(|e| format!("failed to write cloud save file {}: {e}", path.display()))
    }

    /// Stores `value` under `namespace`/`key` and persists the namespace. Returns an error
    /// (leaving memory unchanged) if the namespace or key is empty or the write fails.
    pub fn set<V: Into<Value>>(
        &mut self,
        namespace: &str,
        key: &str,
        value: V,
    ) -> Result<(), String> {
        Self::validate_key(namespace, key)?;
        let previous = self
            .data
            .entry(namespace.to_string())
            .or_default()
            .insert(key.to_string(), value.into());
        if let Err(err) = self.persist(namespace) {
            if let Some(map) = self.data.get_mut(namespace) {
                match previous {
                    Some(old) => {
                        map.insert(key.to_string(), old);
                    }
                    None => {
                        map.remove(key);
                    }
                }
                if map.is_empty() {
                    self.data.remove(namespace);
                }
            }
            return Err(err);
        }
        Ok(())
    }

    /// Returns a stored value, or `None` when the namespace/key is missing or empty.
    pub fn get(&self, namespace: &str, key: &str) -> Option<&Value> {
        if namespace.is_empty() || key.is_empty() {
            return None;
        }
        self.data.get(namespace).and_then(|m| m.get(key))
    }

    /// Deserializes the stored value into `T`. Returns `None` when missing or when the value
    /// does not match `T`.
    pub fn get_as<T: serde::de::DeserializeOwned>(&self, namespace: &str, key: &str) -> Option<T> {
        let value = self.get(namespace, key)?.clone();
        serde_json::from_value(value).ok()
    }

    /// True when the namespace contains `key`.
    pub fn has(&self, namespace: &str, key: &str) -> bool {
        self.get(namespace, key).is_some()
    }

    /// Deletes a key. Returns `true` when a value existed. Persists the namespace.
    pub fn delete(&mut self, namespace: &str, key: &str) -> Result<bool, String> {
        Self::validate_key(namespace, key)?;
        let previous = match self.data.get_mut(namespace).and_then(|m| m.remove(key)) {
            Some(v) => v,
            None => return Ok(false),
        };
        if self
            .data
            .get(namespace)
            .map(|m| m.is_empty())
            .unwrap_or(false)
        {
            self.data.remove(namespace);
        }
        if let Err(err) = self.persist(namespace) {
            self.data
                .entry(namespace.to_string())
                .or_default()
                .insert(key.to_string(), previous);
            return Err(err);
        }
        Ok(true)
    }

    /// Removes every key in a namespace. Returns `true` when the namespace had data.
    pub fn clear_namespace(&mut self, namespace: &str) -> Result<bool, String> {
        if namespace.is_empty() {
            return Err("cloud save namespace must not be empty".to_string());
        }
        let existed = self
            .data
            .remove(namespace)
            .map(|m| !m.is_empty())
            .unwrap_or(false);
        if existed {
            if let Err(err) = self.persist(namespace) {
                return Err(err);
            }
        }
        Ok(existed)
    }

    /// Removes a namespace and its file. Returns `true` when the namespace existed.
    pub fn remove_namespace(&mut self, namespace: &str) -> Result<bool, String> {
        if namespace.is_empty() {
            return Err("cloud save namespace must not be empty".to_string());
        }
        let existed = self.data.remove(namespace).is_some();
        if existed {
            if let Some(root) = &self.root {
                let path = root.join(namespace_file_name(namespace));
                match fs::remove_file(&path) {
                    Ok(()) => {}
                    Err(e) if e.kind() == ErrorKind::NotFound => {}
                    Err(e) => {
                        return Err(format!(
                            "failed to remove cloud save file {}: {e}",
                            path.display()
                        ))
                    }
                }
            }
        }
        Ok(existed)
    }

    /// Sorted keys in a namespace (empty when the namespace does not exist).
    pub fn keys(&self, namespace: &str) -> Vec<String> {
        self.data
            .get(namespace)
            .map(|m| m.keys().cloned().collect())
            .unwrap_or_default()
    }

    /// All namespaces in sorted order.
    pub fn namespaces(&self) -> Vec<String> {
        self.data.keys().cloned().collect()
    }

    /// Rewrites every namespace to disk. For an in-memory store this is a no-op.
    pub fn flush(&mut self) -> Result<(), String> {
        let namespaces: Vec<String> = self.data.keys().cloned().collect();
        for ns in namespaces {
            self.persist(&ns)?;
        }
        Ok(())
    }
}
