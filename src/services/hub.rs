//! ServiceHub grouping one instance of every local service.

use std::fmt;

use super::ads::{AdProvider, LocalAdProvider};
use super::analytics::Analytics;
use super::cloud_save::CloudSave;
use super::iap::{IapProvider, LocalIapProvider};
use super::leaderboard::Leaderboard;
use super::remote_config::RemoteConfig;

/// One instance of every local service, owned by the engine.
///
/// Construct with [`ServiceHub::new`] for fully local defaults (in-memory cloud save, local
/// IAP catalog, local ads, in-memory leaderboard), then optionally replace services with the
/// `with_*` builder methods.
pub struct ServiceHub {
    /// Analytics recorder.
    pub analytics: Analytics,
    /// Remote configuration store.
    pub remote_config: RemoteConfig,
    /// Cloud save store.
    pub cloud_save: CloudSave,
    /// In-app purchase provider.
    pub iap: Box<dyn IapProvider>,
    /// Leaderboard.
    pub leaderboard: Leaderboard,
    /// Ad provider.
    pub ads: Box<dyn AdProvider>,
}

impl fmt::Debug for ServiceHub {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ServiceHub")
            .field("analytics", &self.analytics)
            .field("remote_config", &self.remote_config)
            .field("cloud_save", &self.cloud_save)
            .field("iap", &"dyn IapProvider")
            .field("leaderboard", &self.leaderboard)
            .field("ads", &"dyn AdProvider")
            .finish()
    }
}

impl Default for ServiceHub {
    fn default() -> Self {
        Self::new()
    }
}

impl ServiceHub {
    /// Creates a hub with local providers for every service.
    pub fn new() -> Self {
        Self {
            analytics: Analytics::new(),
            remote_config: RemoteConfig::new(),
            cloud_save: CloudSave::in_memory(),
            iap: Box::new(LocalIapProvider::with_default_products()),
            leaderboard: Leaderboard::new(),
            ads: Box::new(LocalAdProvider::new()),
        }
    }

    /// Replaces the analytics recorder and returns the hub.
    pub fn with_analytics(mut self, analytics: Analytics) -> Self {
        self.analytics = analytics;
        self
    }

    /// Replaces the remote configuration store and returns the hub.
    pub fn with_remote_config(mut self, remote_config: RemoteConfig) -> Self {
        self.remote_config = remote_config;
        self
    }

    /// Replaces the cloud save store and returns the hub.
    pub fn with_cloud_save(mut self, cloud_save: CloudSave) -> Self {
        self.cloud_save = cloud_save;
        self
    }

    /// Replaces the in-app purchase provider and returns the hub.
    pub fn with_iap(mut self, iap: Box<dyn IapProvider>) -> Self {
        self.iap = iap;
        self
    }

    /// Replaces the leaderboard and returns the hub.
    pub fn with_leaderboard(mut self, leaderboard: Leaderboard) -> Self {
        self.leaderboard = leaderboard;
        self
    }

    /// Replaces the ad provider and returns the hub.
    pub fn with_ads(mut self, ads: Box<dyn AdProvider>) -> Self {
        self.ads = ads;
        self
    }
}
