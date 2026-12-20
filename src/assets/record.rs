use serde::{Deserialize, Serialize};

use super::asset::Asset;
use super::id::AssetId;

/// One catalog entry: identity, metadata, and the asset payload.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AssetRecord {
    /// Stable identifier of the record.
    pub id: AssetId,
    /// Human-readable asset name; empty when not set.
    #[serde(default)]
    pub name: String,
    /// Relative path inside the database root, using forward slashes. Empty for in-memory
    /// assets not written to an individual file.
    #[serde(default)]
    pub path: String,
    /// Labels attached to the record for grouping and lookup.
    #[serde(default)]
    pub labels: Vec<String>,
    /// Typed payload of the asset.
    pub asset: Asset,
}

/// Result of writing or loading an asset file or project file. Storage errors are strings
/// with the offending path and cause, matching the rest of the crate.
pub type AssetResult<T> = Result<T, String>;
