use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::asset::{Asset, AssetContent};
use super::id::AssetId;
use super::record::AssetRecord;

/// File-backed catalog of assets with metadata, labels and deterministic ids.
#[derive(Clone, Debug, Default)]
pub struct AssetDatabase {
    pub(super) root: PathBuf,
    pub(super) next_serial: u64,
    pub(super) records: BTreeMap<AssetId, AssetRecord>,
}

impl AssetDatabase {
    /// Creates an empty database whose individual asset files live under `root`.
    pub fn new(root: impl AsRef<Path>) -> Self {
        Self {
            root: root.as_ref().to_path_buf(),
            next_serial: 1,
            records: BTreeMap::new(),
        }
    }

    /// Root directory used by [`Self::create_asset_at_path`] and [`Self::scan_dir`] helpers.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Changes the root directory without touching files.
    pub fn set_root(&mut self, root: impl AsRef<Path>) {
        self.root = root.as_ref().to_path_buf();
    }

    /// Number of assets in the catalog.
    pub fn len(&self) -> usize {
        self.records.len()
    }

    /// True when the catalog holds no assets.
    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    pub(super) fn next_id(&mut self, name: &str) -> AssetId {
        for _ in 0..10_000 {
            let serial = self.next_serial;
            self.next_serial = self.next_serial.wrapping_add(1);
            let id = AssetId::from_seed_bytes(format!("{name}#{serial}").as_bytes());
            if !self.records.contains_key(&id) {
                return id;
            }
        }
        // Extremely defensive fallback: derive from the ever-increasing counter until free.
        loop {
            let serial = self.next_serial;
            self.next_serial = self.next_serial.wrapping_add(1);
            let id = AssetId::new(format!("{:032x}", serial));
            if !self.records.contains_key(&id) {
                return id;
            }
        }
    }

    pub(super) fn clean_name(name: &str, fallback: &str) -> String {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            if fallback.trim().is_empty() {
                "Asset".to_string()
            } else {
                fallback.trim().to_string()
            }
        } else {
            trimmed.to_string()
        }
    }

    pub(super) fn clean_labels<S: AsRef<str>>(labels: &[S]) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for label in labels {
            let trimmed = label.as_ref().trim();
            if !trimmed.is_empty() && !out.iter().any(|existing| existing == trimmed) {
                out.push(trimmed.to_string());
            }
        }
        out
    }

    /// Adds an in-memory asset under `name` and returns its new id.
    ///
    /// Empty or whitespace-only names fall back to the asset type name. To also write an
    /// individual asset file, use [`Self::create_asset_at_path`].
    pub fn create_asset(&mut self, name: impl Into<String>, asset: Asset) -> AssetId {
        let name = Self::clean_name(&name.into(), asset.type_name());
        let id = self.next_id(&name);
        self.records.insert(
            id.clone(),
            AssetRecord {
                id: id.clone(),
                name,
                path: String::new(),
                labels: Vec::new(),
                asset,
            },
        );
        id
    }

    /// Borrows the asset payload for `id`.
    pub fn get(&self, id: &AssetId) -> Option<&Asset> {
        self.records.get(id).map(|r| &r.asset)
    }

    /// Mutably borrows the asset payload for `id`.
    pub fn get_mut(&mut self, id: &AssetId) -> Option<&mut Asset> {
        self.records.get_mut(id).map(|r| &mut r.asset)
    }

    /// Borrows a typed payload (for example `get_typed::<AudioClip>(&id)`). Returns `None`
    /// when the id is missing or the asset has another type.
    pub fn get_typed<T: AssetContent>(&self, id: &AssetId) -> Option<&T> {
        self.get(id).and_then(T::from_asset)
    }

    /// Mutably borrows a typed payload. Returns `None` when the id is missing or the asset
    /// has another type.
    pub fn get_typed_mut<T: AssetContent>(&mut self, id: &AssetId) -> Option<&mut T> {
        self.get_mut(id).and_then(T::from_asset_mut)
    }

    /// Borrows the full record (name, path, labels, asset) for `id`.
    pub fn record(&self, id: &AssetId) -> Option<&AssetRecord> {
        self.records.get(id)
    }

    /// Mutably borrows the full record for `id`.
    pub fn record_mut(&mut self, id: &AssetId) -> Option<&mut AssetRecord> {
        self.records.get_mut(id)
    }

    /// Removes an asset and returns its payload, or `None` when `id` is unknown.
    pub fn remove(&mut self, id: &AssetId) -> Option<Asset> {
        self.records.remove(id).map(|r| r.asset)
    }

    /// All asset ids in ascending id order.
    pub fn ids(&self) -> Vec<AssetId> {
        self.records.keys().cloned().collect()
    }

    /// Iterates over all records in ascending id order.
    pub fn iter(&self) -> impl Iterator<Item = &AssetRecord> {
        self.records.values()
    }

    /// Ids of assets whose type label equals `type_name` (for example `"Texture"`).
    pub fn find_by_type(&self, type_name: &str) -> Vec<AssetId> {
        self.records
            .values()
            .filter(|r| r.asset.type_name() == type_name)
            .map(|r| r.id.clone())
            .collect()
    }

    /// Ids of assets whose name equals `name` exactly.
    pub fn find_by_name(&self, name: &str) -> Vec<AssetId> {
        self.records
            .values()
            .filter(|r| r.name == name)
            .map(|r| r.id.clone())
            .collect()
    }

    /// Replaces the labels of an asset. Labels are trimmed, empty labels are dropped and
    /// duplicates are removed. Returns false when `id` is unknown.
    pub fn set_labels<S: AsRef<str>>(&mut self, id: &AssetId, labels: &[S]) -> bool {
        match self.records.get_mut(id) {
            Some(record) => {
                record.labels = Self::clean_labels(labels);
                true
            }
            None => false,
        }
    }

    /// Adds one label if it is non-empty and not already present. Returns false when `id`
    /// is unknown or the label is empty.
    pub fn add_label(&mut self, id: &AssetId, label: &str) -> bool {
        let label = label.trim();
        if label.is_empty() {
            return false;
        }
        match self.records.get_mut(id) {
            Some(record) => {
                if !record.labels.iter().any(|existing| existing == label) {
                    record.labels.push(label.to_string());
                }
                true
            }
            None => false,
        }
    }

    /// Removes a label. Returns true when the asset existed and the label was removed.
    pub fn remove_label(&mut self, id: &AssetId, label: &str) -> bool {
        match self.records.get_mut(id) {
            Some(record) => {
                let before = record.labels.len();
                record.labels.retain(|existing| existing != label);
                record.labels.len() != before
            }
            None => false,
        }
    }

    /// Labels of an asset, or `None` when `id` is unknown.
    pub fn labels(&self, id: &AssetId) -> Option<&[String]> {
        self.records.get(id).map(|r| r.labels.as_slice())
    }

    /// Ids of assets carrying `label`.
    pub fn find_by_label(&self, label: &str) -> Vec<AssetId> {
        let label = label.trim();
        if label.is_empty() {
            return Vec::new();
        }
        self.records
            .values()
            .filter(|r| r.labels.iter().any(|l| l == label))
            .map(|r| r.id.clone())
            .collect()
    }

    /// Inserts or replaces a record (used by bundle extraction).
    pub(crate) fn upsert_record(&mut self, mut record: AssetRecord) {
        record.name = Self::clean_name(&record.name, record.asset.type_name());
        record.labels = Self::clean_labels(&record.labels);
        self.records.insert(record.id.clone(), record);
    }
}
