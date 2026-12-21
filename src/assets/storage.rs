use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::asset::Asset;
use super::database::AssetDatabase;
use super::id::AssetId;
use super::record::{AssetRecord, AssetResult};
use super::DATABASE_VERSION;

#[derive(Debug, Deserialize)]
struct FormatVersionHeader {
    #[serde(default)]
    version: Option<serde_json::Value>,
}

#[derive(Debug, Serialize, Deserialize)]
struct DatabaseFile {
    version: u32,
    #[serde(default)]
    root: String,
    #[serde(default)]
    next_serial: u64,
    #[serde(default)]
    assets: Vec<AssetRecord>,
}

#[derive(Debug, Serialize, Deserialize)]
struct AssetFileEnvelope {
    version: u32,
    id: AssetId,
    #[serde(default)]
    name: String,
    #[serde(default)]
    labels: Vec<String>,
    asset: Asset,
}

impl AssetDatabase {
    /// Registers an asset at a path relative to the database root and writes its JSON
    /// envelope to disk immediately.
    ///
    /// Returns an error for empty or absolute paths, `..` traversal, non-UTF-8 components,
    /// paths already used by another asset, and write failures. Nothing is registered when
    /// writing fails.
    pub fn create_asset_at_path(
        &mut self,
        path: impl AsRef<Path>,
        asset: Asset,
    ) -> AssetResult<AssetId> {
        let relative = validate_relative_path(path.as_ref())?;
        if self.records.values().any(|r| r.path == relative) {
            return Err(format!(
                "an asset is already registered at path '{relative}'"
            ));
        }
        let name = path
            .as_ref()
            .file_stem()
            .and_then(|s| s.to_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| asset.type_name().to_string());
        let id = self.next_id(&name);
        let envelope = AssetFileEnvelope {
            version: DATABASE_VERSION,
            id: id.clone(),
            name: name.clone(),
            labels: Vec::new(),
            asset,
        };
        let full = self.root.join(&relative);
        write_asset_envelope(&full, &envelope)?;
        self.records.insert(
            id.clone(),
            AssetRecord {
                id: id.clone(),
                name,
                path: relative,
                labels: Vec::new(),
                asset: envelope.asset,
            },
        );
        Ok(id)
    }

    /// Resolves a database-relative asset path to a full path under [`Self::root`].
    ///
    /// The same validation as [`Self::create_asset_at_path`] applies: empty paths, absolute
    /// paths and `..` traversal are rejected.
    pub fn resolve_path(&self, relative_path: impl AsRef<Path>) -> AssetResult<PathBuf> {
        let relative = validate_relative_path(relative_path.as_ref())?;
        Ok(self.root.join(relative))
    }

    /// Finds the record registered at a database-relative path, if any.
    ///
    /// Returns `None` for invalid paths or when no record uses the normalized path.
    pub fn find_by_path(&self, relative_path: impl AsRef<Path>) -> Option<&AssetRecord> {
        let relative = validate_relative_path(relative_path.as_ref()).ok()?;
        self.records.values().find(|record| record.path == relative)
    }

    /// Writes the whole catalog as a versioned JSON project file, creating parent folders.
    pub fn save(&self, path: impl AsRef<Path>) -> AssetResult<()> {
        let path = path.as_ref();
        if path.as_os_str().is_empty() {
            return Err("cannot save asset database: path is empty".to_string());
        }
        let root = self
            .root
            .to_str()
            .ok_or_else(|| "asset database root is not valid UTF-8".to_string())?
            .to_string();
        let file = DatabaseFile {
            version: DATABASE_VERSION,
            root,
            next_serial: self.next_serial,
            assets: self.records.values().cloned().collect(),
        };
        let json = serde_json::to_string_pretty(&file)
            .map_err(|e| format!("failed to serialize asset database: {e}"))?;
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).map_err(|e| {
                    format!("failed to create directory '{}': {e}", parent.display())
                })?;
            }
        }
        fs::write(path, json.as_bytes())
            .map_err(|e| format!("failed to write asset database '{}': {e}", path.display()))
    }

    /// Loads a catalog previously written by [`Self::save`].
    ///
    /// Malformed JSON, missing fields, unsupported versions, empty identifiers and
    /// duplicate identifiers return readable errors.
    pub fn load(path: impl AsRef<Path>) -> AssetResult<Self> {
        let path = path.as_ref();
        if path.as_os_str().is_empty() {
            return Err("cannot load asset database: path is empty".to_string());
        }
        let text = fs::read_to_string(path)
            .map_err(|e| format!("failed to read asset database '{}': {e}", path.display()))?;
        let header: FormatVersionHeader = serde_json::from_str(&text)
            .map_err(|e| format!("invalid asset database JSON in '{}': {e}", path.display()))?;
        let version = header
            .version
            .as_ref()
            .and_then(|v| v.as_u64())
            .ok_or_else(|| {
                format!(
                    "asset database '{}' is missing a numeric 'version'",
                    path.display()
                )
            })?;
        if version != DATABASE_VERSION as u64 {
            return Err(format!(
                "unsupported asset database version {version} in '{}' (expected {DATABASE_VERSION})",
                path.display()
            ));
        }
        // Parse directly from the text (not via `serde_json::Value`) so integer-keyed maps in
        // embedded Scene/Prefab values keep their native map-key handling.
        let file: DatabaseFile = serde_json::from_str(&text)
            .map_err(|e| format!("invalid asset database '{}': {e}", path.display()))?;
        let mut records = BTreeMap::new();
        for mut record in file.assets {
            if record.id.is_empty() {
                return Err(format!(
                    "asset database '{}' contains an asset with an empty id",
                    path.display()
                ));
            }
            if records.contains_key(&record.id) {
                return Err(format!(
                    "asset database '{}' contains duplicate asset id '{}'",
                    path.display(),
                    record.id
                ));
            }
            record.name = Self::clean_name(&record.name, record.asset.type_name());
            record.labels = Self::clean_labels(&record.labels);
            record.path = record.path.replace('\\', "/");
            records.insert(record.id.clone(), record);
        }
        Ok(Self {
            root: PathBuf::from(file.root),
            next_serial: file.next_serial,
            records,
        })
    }

    /// Recursively imports every `.json` asset envelope under `dir`.
    ///
    /// Files with other extensions are ignored. Every `.json` file must be a valid asset
    /// envelope (version 1); malformed or non-envelope JSON returns an error naming the
    /// file. Imported records receive a path relative to `dir` when they have none, and a
    /// fresh id when the stored id is already used by a different imported asset. Returns
    /// the number of imported assets.
    pub fn scan_dir(&mut self, dir: impl AsRef<Path>) -> AssetResult<usize> {
        let dir = dir.as_ref();
        if dir.as_os_str().is_empty() {
            return Err("cannot scan asset directory: path is empty".to_string());
        }
        let meta = fs::metadata(dir)
            .map_err(|e| format!("failed to scan directory '{}': {e}", dir.display()))?;
        if !meta.is_dir() {
            return Err(format!("cannot scan '{}': not a directory", dir.display()));
        }
        let mut files = Vec::new();
        collect_json_files(dir, &mut files)?;
        files.sort();
        let mut imported = 0usize;
        for file in files {
            let text = fs::read_to_string(&file)
                .map_err(|e| format!("failed to read asset file '{}': {e}", file.display()))?;
            let header: FormatVersionHeader = serde_json::from_str(&text)
                .map_err(|e| format!("invalid asset JSON in '{}': {e}", file.display()))?;
            let version = header
                .version
                .as_ref()
                .and_then(|v| v.as_u64())
                .ok_or_else(|| {
                    format!(
                        "asset file '{}' is missing a numeric 'version'",
                        file.display()
                    )
                })?;
            if version != DATABASE_VERSION as u64 {
                return Err(format!("unsupported asset file version {version} in '{}' (expected {DATABASE_VERSION})", file.display()));
            }
            let envelope: AssetFileEnvelope = serde_json::from_str(&text)
                .map_err(|e| format!("invalid asset envelope '{}': {e}", file.display()))?;
            if envelope.id.is_empty() {
                return Err(format!("asset file '{}' has an empty id", file.display()));
            }
            let rel = file.strip_prefix(dir).unwrap_or(&file);
            let rel_path = rel.to_string_lossy().replace('\\', "/");
            let name = Self::clean_name(&envelope.name, envelope.asset.type_name());
            let id = if self.records.contains_key(&envelope.id) {
                self.next_id(&name)
            } else {
                envelope.id.clone()
            };
            self.records.insert(
                id.clone(),
                AssetRecord {
                    id,
                    name,
                    path: rel_path,
                    labels: Self::clean_labels(&envelope.labels),
                    asset: envelope.asset,
                },
            );
            imported += 1;
        }
        Ok(imported)
    }
}

fn collect_json_files(dir: &Path, out: &mut Vec<PathBuf>) -> AssetResult<()> {
    let read = fs::read_dir(dir)
        .map_err(|e| format!("failed to read directory '{}': {e}", dir.display()))?;
    let mut entries: Vec<fs::DirEntry> = Vec::new();
    for entry in read {
        entries.push(
            entry.map_err(|e| {
                format!("failed to read directory entry in '{}': {e}", dir.display())
            })?,
        );
    }
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let ft = entry
            .file_type()
            .map_err(|e| format!("failed to inspect '{}': {e}", entry.path().display()))?;
        if ft.is_dir() {
            // Do not follow directory symlinks, which avoids cycles.
            collect_json_files(&entry.path(), out)?;
        } else if ft.is_file() {
            let is_json = entry
                .path()
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("json"))
                .unwrap_or(false);
            if is_json {
                out.push(entry.path());
            }
        }
    }
    Ok(())
}

/// Validates a relative asset path and returns its normalized forward-slash form.
fn validate_relative_path(path: &Path) -> AssetResult<String> {
    if path.as_os_str().is_empty() {
        return Err("asset path is empty".to_string());
    }
    if path.is_absolute() {
        return Err(format!(
            "asset path '{}' must be relative to the database root",
            path.display()
        ));
    }
    let mut parts: Vec<String> = Vec::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => {
                let text = part
                    .to_str()
                    .ok_or_else(|| "asset path contains non-UTF-8 characters".to_string())?;
                if text.is_empty()
                    || text == "."
                    || text == ".."
                    || text.contains('\\')
                    || text.contains('\0')
                {
                    return Err(format!(
                        "invalid asset path component '{}'",
                        text.escape_default()
                    ));
                }
                parts.push(text.to_string());
            }
            Component::CurDir => {}
            Component::ParentDir => {
                return Err(format!(
                    "asset path '{}' must not contain '..'",
                    path.display()
                ))
            }
            Component::RootDir | Component::Prefix(_) => {
                return Err(format!(
                    "asset path '{}' must be relative to the database root",
                    path.display()
                ))
            }
        }
    }
    if parts.is_empty() {
        return Err("asset path is empty".to_string());
    }
    Ok(parts.join("/"))
}

fn write_asset_envelope(path: &Path, envelope: &AssetFileEnvelope) -> AssetResult<()> {
    let json = serde_json::to_string_pretty(envelope)
        .map_err(|e| format!("failed to serialize asset: {e}"))?;
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("failed to create directory '{}': {e}", parent.display()))?;
        }
    }
    fs::write(path, json.as_bytes())
        .map_err(|e| format!("failed to write asset file '{}': {e}", path.display()))
}
