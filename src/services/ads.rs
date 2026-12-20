//! Ad types, errors, trait and local ad provider.

use std::fmt;

use serde::{Deserialize, Serialize};

/// Ad format requested from an [`AdProvider`].
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AdType {
    /// Full-screen ad without a reward.
    Interstitial,
    /// Ad that grants a reward when shown successfully.
    Rewarded,
}

impl fmt::Display for AdType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AdType::Interstitial => write!(f, "interstitial"),
            AdType::Rewarded => write!(f, "rewarded"),
        }
    }
}

/// Outcome of one ad request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdResult {
    /// Type of ad that was requested.
    pub ad_type: AdType,
    /// True when the ad was displayed.
    pub shown: bool,
    /// True when the ad granted a reward (rewarded ads only).
    pub reward_granted: bool,
}

/// Errors returned by ad providers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AdError {
    /// No ad of the given type is loaded and ready to show.
    NotReady(AdType),
    /// The provider does not support the requested ad operation.
    Unsupported(String),
}

impl fmt::Display for AdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AdError::NotReady(kind) => write!(f, "no {kind} ad is ready"),
            AdError::Unsupported(reason) => write!(f, "ad operation not supported: {reason}"),
        }
    }
}

impl std::error::Error for AdError {}

/// Seam for real ad SDKs.
pub trait AdProvider {
    /// True when an ad of this type is loaded and can be shown.
    fn is_ready(&self, ad_type: AdType) -> bool;
    /// Marks an ad of this type as loaded or unloaded (used by tests and local providers).
    fn set_ready(&mut self, ad_type: AdType, ready: bool);
    /// Shows an ad. Returns [`AdError::NotReady`] when no ad is ready; a ready rewarded ad
    /// returns `shown = true` with `reward_granted = true`.
    fn show(&mut self, ad_type: AdType) -> Result<AdResult, AdError>;
}

/// Deterministic, offline ad provider. Both ad types start ready.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalAdProvider {
    /// Whether an interstitial ad is ready to show.
    pub interstitial_ready: bool,
    /// Whether a rewarded ad is ready to show.
    pub rewarded_ready: bool,
    /// Number of ads shown successfully.
    pub impressions: u64,
}

impl Default for LocalAdProvider {
    fn default() -> Self {
        Self {
            interstitial_ready: true,
            rewarded_ready: true,
            impressions: 0,
        }
    }
}

impl LocalAdProvider {
    /// Creates a provider with both ad types ready and zero impressions.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a provider with explicit initial readiness.
    pub fn with_ready(interstitial_ready: bool, rewarded_ready: bool) -> Self {
        Self {
            interstitial_ready,
            rewarded_ready,
            impressions: 0,
        }
    }

    /// Shows an interstitial ad. Same as `AdProvider::show(AdType::Interstitial)`.
    pub fn show_interstitial(&mut self) -> Result<AdResult, AdError> {
        self.show(AdType::Interstitial)
    }

    /// Shows a rewarded ad. Same as `AdProvider::show(AdType::Rewarded)`.
    pub fn show_rewarded(&mut self) -> Result<AdResult, AdError> {
        self.show(AdType::Rewarded)
    }
}

impl AdProvider for LocalAdProvider {
    fn is_ready(&self, ad_type: AdType) -> bool {
        match ad_type {
            AdType::Interstitial => self.interstitial_ready,
            AdType::Rewarded => self.rewarded_ready,
        }
    }

    fn set_ready(&mut self, ad_type: AdType, ready: bool) {
        match ad_type {
            AdType::Interstitial => self.interstitial_ready = ready,
            AdType::Rewarded => self.rewarded_ready = ready,
        }
    }

    fn show(&mut self, ad_type: AdType) -> Result<AdResult, AdError> {
        if !self.is_ready(ad_type) {
            return Err(AdError::NotReady(ad_type));
        }
        self.impressions = self.impressions.saturating_add(1);
        Ok(AdResult {
            ad_type,
            shown: true,
            reward_granted: ad_type == AdType::Rewarded,
        })
    }
}
