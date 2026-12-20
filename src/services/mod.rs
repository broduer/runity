//! Unity Services adapters with deterministic local implementations.
//!
//! Unity's cloud services (Analytics, Remote Config, Cloud Save, In-App Purchasing, Ads and
//! Leaderboards) require vendor accounts and network access. Runity keeps the same
//! programming model behind stable, testable local APIs:
//!
//! * [`Analytics`] records structured events and flushes them as JSON.
//! * [`RemoteConfig`] merges JSON overrides over typed defaults.
//! * [`CloudSave`] stores namespaced JSON values, persisted per namespace in a directory
//!   (or kept in memory when no directory is given).
//! * [`IapProvider`] + [`LocalIapProvider`] model products, purchases, receipts and restore.
//! * [`Leaderboard`] keeps each player's best score and can persist to a JSON file.
//! * [`AdProvider`] + [`LocalAdProvider`] model interstitial and rewarded ads.
//! * [`ServiceHub`] groups one instance of each service for the engine.
//!
//! Real backends can replace the local providers behind the [`IapProvider`] and
//! [`AdProvider`] traits, and the file/JSON seams of the other services.

mod ads;
mod analytics;
mod cloud_save;
mod hub;
mod iap;
mod leaderboard;
mod remote_config;

#[cfg(test)]
mod tests;

pub use ads::{AdError, AdProvider, AdResult, AdType, LocalAdProvider};
pub use analytics::{Analytics, AnalyticsEvent};
pub use cloud_save::CloudSave;
pub use hub::ServiceHub;
pub use iap::{IapError, IapProduct, IapProductKind, IapProvider, IapReceipt, LocalIapProvider};
pub use leaderboard::{Leaderboard, LeaderboardEntry};
pub use remote_config::RemoteConfig;
