//! Scene-side networking components: identity, transform replication and manager settings.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::core::Prefab;
use crate::networking::transport::{ClientId, NetworkRole};

/// Identity component for a replicated object.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NetworkIdentity {
    /// Network id assigned by the server. `0` means "assign on registration".
    pub net_id: u32,
    /// Client that may send authoritative transform updates. `ClientId::SERVER` = server-owned.
    pub owner: ClientId,
    /// Name of the prefab used to spawn this object on clients (empty for a placeholder).
    pub prefab: String,
    /// True on the local machine for the local player's object.
    pub is_local_player: bool,
    /// Server-only objects are never spawned or replicated to clients.
    pub server_only: bool,
}

impl NetworkIdentity {
    /// Creates an identity owned by the server with no net id yet.
    pub fn new(prefab: impl Into<String>) -> Self {
        Self {
            net_id: 0,
            owner: ClientId::SERVER,
            prefab: prefab.into(),
            is_local_player: false,
            server_only: false,
        }
    }

    /// Sets an explicit network id.
    pub fn with_net_id(mut self, net_id: u32) -> Self {
        self.net_id = net_id;
        self
    }

    /// Sets the owning client.
    pub fn with_owner(mut self, owner: ClientId) -> Self {
        self.owner = owner;
        self
    }

    /// Marks this object as the local player's object.
    pub fn with_local_player(mut self) -> Self {
        self.is_local_player = true;
        self
    }

    /// Marks the object as server-only (not replicated to clients).
    pub fn with_server_only(mut self, server_only: bool) -> Self {
        self.server_only = server_only;
        self
    }
}

crate::impl_component!(NetworkIdentity, "NetworkIdentity");

/// Which parts of the transform are replicated and how remote updates are applied.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NetworkTransform {
    /// Enables replication for this object.
    pub enabled: bool,
    /// Replicate position.
    pub sync_position: bool,
    /// Replicate rotation.
    pub sync_rotation: bool,
    /// Replicate scale.
    pub sync_scale: bool,
    /// Blend factor `0..=1` applied to each received update. `0` snaps to the received
    /// state; values in `(0, 1)` ease toward it on every update.
    pub interpolation: f32,
}

impl Default for NetworkTransform {
    fn default() -> Self {
        Self {
            enabled: true,
            sync_position: true,
            sync_rotation: true,
            sync_scale: true,
            interpolation: 0.0,
        }
    }
}

impl NetworkTransform {
    /// Default transform replication (all channels, no smoothing).
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the interpolation blend factor (clamped to `0..=1`).
    pub fn with_interpolation(mut self, interpolation: f32) -> Self {
        self.interpolation = if interpolation.is_finite() {
            interpolation.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self
    }

    /// Chooses which channels are replicated.
    pub fn with_sync(mut self, position: bool, rotation: bool, scale: bool) -> Self {
        self.sync_position = position;
        self.sync_rotation = rotation;
        self.sync_scale = scale;
        self
    }
}

crate::impl_component!(NetworkTransform, "NetworkTransform");

/// Scene-level network configuration and prefab registry.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NetworkManager {
    /// Configured role.
    /// [`NetworkRuntime::start_with_transport`](crate::networking::runtime::NetworkRuntime::start_with_transport)
    /// sets the same role when started.
    pub role: NetworkRole,
    /// Informational server address (the in-memory transport ignores it).
    pub server_address: String,
    /// Informational server port.
    pub server_port: u16,
    /// Snapshot rate in Hz (default 20).
    pub tick_rate: f32,
    /// Maximum number of joined clients.
    pub max_clients: u32,
    /// Optional scene guid/name loaded when offline.
    pub offline_scene_guid: String,
    /// Prefabs that can be dynamically spawned over the network, keyed by name.
    pub prefabs: BTreeMap<String, Prefab>,
}

impl Default for NetworkManager {
    fn default() -> Self {
        Self {
            role: NetworkRole::Offline,
            server_address: "127.0.0.1".to_string(),
            server_port: 7777,
            tick_rate: 20.0,
            max_clients: 16,
            offline_scene_guid: String::new(),
            prefabs: BTreeMap::new(),
        }
    }
}

impl NetworkManager {
    /// Creates a manager configured for `role`.
    pub fn new(role: NetworkRole) -> Self {
        Self {
            role,
            ..Self::default()
        }
    }

    /// Registers a prefab for dynamic spawning under `name`.
    pub fn register_prefab(&mut self, name: impl Into<String>, prefab: Prefab) -> &mut Self {
        self.prefabs.insert(name.into(), prefab);
        self
    }

    /// Builder form of [`register_prefab`](Self::register_prefab).
    pub fn with_prefab(mut self, name: impl Into<String>, prefab: Prefab) -> Self {
        self.register_prefab(name, prefab);
        self
    }

    /// Looks up a registered prefab by name.
    pub fn prefab(&self, name: &str) -> Option<&Prefab> {
        self.prefabs.get(name)
    }

    /// Sets the snapshot rate in Hz.
    pub fn with_tick_rate(mut self, tick_rate: f32) -> Self {
        if tick_rate.is_finite() && tick_rate > 0.0 {
            self.tick_rate = tick_rate;
        }
        self
    }

    /// Sets the maximum number of joined clients.
    pub fn with_max_clients(mut self, max_clients: u32) -> Self {
        self.max_clients = max_clients;
        self
    }
}

crate::impl_component!(NetworkManager, "NetworkManager");
