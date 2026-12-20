//! Self-describing asset bundle container with a magic header and CRC32 checksum.
//!
//! Layout (little endian):
//! `magic[8] = "RUNITYB1"`, `format_version: u32`, `crc32: u32`, `payload_len: u64`,
//! then `payload_len` bytes of UTF-8 JSON describing the entries.

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::{Asset, AssetDatabase, AssetId, AssetRecord, AssetResult};

/// Magic bytes at the start of every bundle file.
pub const BUNDLE_MAGIC: &[u8; 8] = b"RUNITYB1";
/// Current bundle container version.
pub const BUNDLE_VERSION: u32 = 1;
const HEADER_LEN: usize = 8 + 4 + 4 + 8;

/// FNV-1a 64-bit hash of `bytes` (exposed for tests and content addressing).
pub fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// CRC32 (IEEE 802.3, reflected polynomial `0xEDB88320`) of `bytes`.
pub fn crc32(bytes: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in bytes {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// One asset and its metadata inside a bundle.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BundleEntry {
    /// Unique identifier of the asset.
    pub id: AssetId,
    /// Human-readable asset name.
    #[serde(default)]
    pub name: String,
    /// Relative source path of the asset; empty when unknown.
    #[serde(default)]
    pub path: String,
    /// Labels used to group or filter the asset.
    #[serde(default)]
    pub labels: Vec<String>,
    /// The asset payload.
    pub asset: Asset,
}

impl BundleEntry {
    /// Creates an entry with an empty path and no labels.
    pub fn new(id: AssetId, name: impl Into<String>, asset: Asset) -> Self {
        Self {
            id,
            name: name.into(),
            path: String::new(),
            labels: Vec::new(),
            asset,
        }
    }

    /// Sets the relative path stored with this entry.
    pub fn with_path(mut self, path: impl Into<String>) -> Self {
        self.path = path.into();
        self
    }

    /// Sets the labels stored with this entry.
    pub fn with_labels<S: AsRef<str>>(mut self, labels: &[S]) -> Self {
        self.labels = labels.iter().map(|l| l.as_ref().to_string()).collect();
        self
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct BundlePayload {
    version: u32,
    entries: Vec<BundleEntry>,
}

/// A built or loaded collection of assets with a checksummed container format.
#[derive(Clone, Debug)]
pub struct AssetBundle {
    /// Entries contained in the bundle, in insertion order.
    pub entries: Vec<BundleEntry>,
}

impl AssetBundle {
    /// Creates a bundle from entries without writing anything.
    pub fn new(entries: Vec<BundleEntry>) -> Self {
        Self { entries }
    }

    /// Collects every asset in `db` (ascending id order) into a bundle.
    pub fn from_database(db: &AssetDatabase) -> Self {
        Self {
            entries: db
                .iter()
                .map(|r| BundleEntry {
                    id: r.id.clone(),
                    name: r.name.clone(),
                    path: r.path.clone(),
                    labels: r.labels.clone(),
                    asset: r.asset.clone(),
                })
                .collect(),
        }
    }

    /// Collects the selected assets. Returns an error when any id is missing or repeated.
    pub fn from_ids(db: &AssetDatabase, ids: &[AssetId]) -> AssetResult<Self> {
        let mut entries = Vec::with_capacity(ids.len());
        let mut seen = Vec::new();
        for id in ids {
            if seen.contains(id) {
                return Err(format!("duplicate asset id '{id}' in bundle selection"));
            }
            let record = db
                .record(id)
                .ok_or_else(|| format!("asset '{id}' does not exist"))?;
            seen.push(id.clone());
            entries.push(BundleEntry {
                id: record.id.clone(),
                name: record.name.clone(),
                path: record.path.clone(),
                labels: record.labels.clone(),
                asset: record.asset.clone(),
            });
        }
        Ok(Self { entries })
    }

    fn validate_entries(entries: &[BundleEntry]) -> AssetResult<()> {
        let mut seen = Vec::new();
        for entry in entries {
            if entry.id.is_empty() {
                return Err("bundle contains an entry with an empty id".to_string());
            }
            if seen.contains(&entry.id) {
                return Err(format!("bundle contains duplicate asset id '{}'", entry.id));
            }
            seen.push(entry.id.clone());
        }
        Ok(())
    }

    /// Encodes the bundle to bytes (header + JSON payload).
    pub fn to_bytes(&self) -> AssetResult<Vec<u8>> {
        Self::validate_entries(&self.entries)?;
        let payload = BundlePayload {
            version: BUNDLE_VERSION,
            entries: self.entries.clone(),
        };
        let json = serde_json::to_vec(&payload)
            .map_err(|e| format!("failed to serialize asset bundle: {e}"))?;
        let payload_len = u64::try_from(json.len())
            .map_err(|_| "asset bundle payload is too large".to_string())?;
        let checksum = crc32(&json);
        let mut out = Vec::with_capacity(HEADER_LEN + json.len());
        out.extend_from_slice(BUNDLE_MAGIC);
        out.extend_from_slice(&BUNDLE_VERSION.to_le_bytes());
        out.extend_from_slice(&checksum.to_le_bytes());
        out.extend_from_slice(&payload_len.to_le_bytes());
        out.extend_from_slice(&json);
        Ok(out)
    }

    /// Decodes and validates bytes produced by [`Self::to_bytes`]. Rejects bad magic,
    /// unsupported versions, truncated data, trailing bytes, checksum mismatches and
    /// malformed payloads.
    pub fn from_bytes(bytes: &[u8]) -> AssetResult<Self> {
        if bytes.len() < HEADER_LEN {
            return Err(format!(
                "asset bundle is too short ({} bytes, need at least {HEADER_LEN})",
                bytes.len()
            ));
        }
        if &bytes[0..8] != BUNDLE_MAGIC {
            return Err("not a Runity asset bundle: bad magic header".to_string());
        }
        let version = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
        if version != BUNDLE_VERSION {
            return Err(format!(
                "unsupported asset bundle version {version} (expected {BUNDLE_VERSION})"
            ));
        }
        let checksum = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]);
        let payload_len = u64::from_le_bytes([
            bytes[16], bytes[17], bytes[18], bytes[19], bytes[20], bytes[21], bytes[22], bytes[23],
        ]);
        let actual_len = (bytes.len() - HEADER_LEN) as u64;
        if payload_len != actual_len {
            return Err(format!(
                "asset bundle payload length mismatch: header says {payload_len} bytes, file has {actual_len}"
            ));
        }
        let payload = &bytes[HEADER_LEN..];
        let actual_crc = crc32(payload);
        if actual_crc != checksum {
            return Err(format!(
                "asset bundle checksum mismatch: header {checksum:08x}, payload {actual_crc:08x}"
            ));
        }
        let parsed: BundlePayload = serde_json::from_slice(payload)
            .map_err(|e| format!("invalid asset bundle payload: {e}"))?;
        if parsed.version != BUNDLE_VERSION {
            return Err(format!(
                "asset bundle payload version {} is not supported (expected {BUNDLE_VERSION})",
                parsed.version
            ));
        }
        Self::validate_entries(&parsed.entries)?;
        Ok(Self {
            entries: parsed.entries,
        })
    }

    /// Builds the bundle and writes it to `path`, creating parent folders.
    pub fn build(entries: Vec<BundleEntry>, path: impl AsRef<Path>) -> AssetResult<()> {
        let path = path.as_ref();
        if path.as_os_str().is_empty() {
            return Err("cannot write asset bundle: path is empty".to_string());
        }
        let bundle = Self { entries };
        let bytes = bundle.to_bytes()?;
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).map_err(|e| {
                    format!("failed to create directory '{}': {e}", parent.display())
                })?;
            }
        }
        fs::write(path, bytes)
            .map_err(|e| format!("failed to write asset bundle '{}': {e}", path.display()))
    }

    /// Loads and validates a bundle from `path`.
    pub fn load(path: impl AsRef<Path>) -> AssetResult<Self> {
        let path = path.as_ref();
        if path.as_os_str().is_empty() {
            return Err("cannot load asset bundle: path is empty".to_string());
        }
        let bytes = fs::read(path)
            .map_err(|e| format!("failed to read asset bundle '{}': {e}", path.display()))?;
        Self::from_bytes(&bytes)
            .map_err(|e| format!("failed to load asset bundle '{}': {e}", path.display()))
    }

    /// Writes the bundle entries into the given output file (an alias for [`Self::build`]).
    pub fn save(&self, path: impl AsRef<Path>) -> AssetResult<()> {
        Self::build(self.entries.clone(), path)
    }

    /// Inserts every entry into `db`, replacing records with the same id. Returns the number
    /// of entries extracted. Entry payloads are cloned, so the bundle can be reused.
    pub fn extract_into(&self, db: &mut AssetDatabase) -> AssetResult<usize> {
        Self::validate_entries(&self.entries)?;
        for entry in &self.entries {
            db.upsert_record(AssetRecord {
                id: entry.id.clone(),
                name: entry.name.clone(),
                path: entry.path.clone(),
                labels: entry.labels.clone(),
                asset: entry.asset.clone(),
            });
        }
        Ok(self.entries.len())
    }
}
