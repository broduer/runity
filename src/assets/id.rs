use std::borrow::Borrow;
use std::fmt;

use serde::{Deserialize, Serialize};

/// Stable identifier of an asset. The string form is 32 lowercase hex characters
/// (a deterministic, 128-bit FNV-1a based value, not a random UUID).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct AssetId(String);

impl AssetId {
    /// Wraps an existing identifier string. Empty or arbitrary strings are accepted here;
    /// database loading rejects empty identifiers.
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    /// Returns the identifier as a string slice.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Returns true when the identifier string is empty.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Deterministically derives an id from a name. The same name always yields the same
    /// id, so callers that need uniqueness among different assets should use the database.
    pub fn from_name(name: &str) -> Self {
        Self::from_seed_bytes(format!("runity.asset:{name}").as_bytes())
    }

    /// Deterministically derives an id from a numeric seed.
    pub fn generate(seed: u64) -> Self {
        Self::from_seed_bytes(format!("runity.asset.serial:{seed}").as_bytes())
    }

    pub(super) fn from_seed_bytes(bytes: &[u8]) -> Self {
        let a = fnv1a64_seeded(bytes, 0xcbf2_9ce4_8422_2325);
        let b = fnv1a64_seeded(bytes, 0x8422_2325_cbf2_9ce4);
        Self(format!("{a:016x}{b:016x}"))
    }
}

impl fmt::Display for AssetId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl AsRef<str> for AssetId {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl Borrow<str> for AssetId {
    fn borrow(&self) -> &str {
        &self.0
    }
}

impl From<&str> for AssetId {
    fn from(value: &str) -> Self {
        Self::new(value)
    }
}

impl From<String> for AssetId {
    fn from(value: String) -> Self {
        Self::new(value)
    }
}

fn fnv1a64_seeded(bytes: &[u8], seed: u64) -> u64 {
    let mut hash = seed;
    for &b in bytes {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}
