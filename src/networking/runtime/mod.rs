//! Network messages, components and the deterministic network runtime.
//!
//! [`NetworkRuntime`] owns the transport endpoint and protocol state. Call
//! [`step_network`] once per frame with the scene and runtime; it polls the transport,
//! handles joins/leaves, replicates transforms and prefab spawns, enforces ownership and
//! routes RPCs. The engine integrator only needs to keep a `NetworkRuntime`, call
//! `step_network`, and read the returned [`NetworkEvent`]s and `runtime.inbox`.

mod client;
mod components;
mod events;
mod server;
mod session;
#[cfg(test)]
mod tests;
mod types;

pub use self::components::{NetworkIdentity, NetworkManager, NetworkTransform};
pub use self::events::NetworkEvent;
pub use self::session::step_network;
pub use self::types::{NetworkMessage, RpcCall, RpcTarget, TransformSnapshot};

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::fmt;

use crate::core::{Entity, Scene};
use crate::math::{Quat, Vec3};
use crate::networking::transport::{ClientId, NetworkRole, NetworkTransport};

#[derive(Clone, Debug)]
struct ClientInfo {
    player_name: String,
}

/// Owns one networking endpoint: role, transport, replicated-object maps, events and inbox.
///
/// Typical flow:
/// 1. Configure `runtime.manager` (prefabs, tick rate).
/// 2. Call `start_server`, `start_host` or `start_client` with a
///    [`MemoryHub`](crate::networking::transport::MemoryHub) (or
///    `start_with_transport` with any [`NetworkTransport`]).
/// 3. Call [`step_network`] each frame.
pub struct NetworkRuntime {
    /// Active role.
    pub role: NetworkRole,
    /// Client id of this runtime (`None` for a dedicated server; `Some(ClientId::SERVER)` for a
    /// host).
    pub local_client: Option<ClientId>,
    /// True when the endpoint is connected (server/host immediately, client after `JoinAccepted`).
    pub connected: bool,
    /// The active transport, if started.
    pub transport: Option<Box<dyn NetworkTransport>>,
    /// Network configuration and prefab registry used by this runtime.
    pub manager: NetworkManager,
    /// Current snapshot tick.
    pub tick: u32,
    /// Time accumulated toward the next snapshot.
    pub accumulator: f32,
    /// Application-facing inbox: received RPCs and `Custom` messages.
    pub inbox: Vec<NetworkMessage>,
    /// Events produced by the runtime. [`step_network`] drains this; `poll` and the
    /// `start_*`/`stop`/`send_*` methods append to it.
    pub events: Vec<NetworkEvent>,
    /// Network id -> scene entity for every object known to this runtime.
    pub net_entities: BTreeMap<u32, Entity>,
    /// Scene entity -> network id.
    pub entity_nets: HashMap<Entity, u32>,
    /// Packets sent by this runtime.
    pub packets_sent: u64,
    /// Packets received (and decoded or rejected as malformed) by this runtime.
    pub packets_received: u64,
    clients: BTreeMap<ClientId, ClientInfo>,
    owners: HashMap<u32, ClientId>,
    last_sent: HashMap<u32, TransformSnapshot>,
    pending: VecDeque<(ClientId, NetworkMessage)>,
    pending_initial: Vec<ClientId>,
    pending_cleanup: Vec<ClientId>,
    server_only_nets: BTreeSet<u32>,
    next_net_id: u32,
}

impl Default for NetworkRuntime {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for NetworkRuntime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NetworkRuntime")
            .field("role", &self.role)
            .field("local_client", &self.local_client)
            .field("connected", &self.connected)
            .field("tick", &self.tick)
            .field("net_entities", &self.net_entities.len())
            .field("clients", &self.clients.len())
            .field("packets_sent", &self.packets_sent)
            .field("packets_received", &self.packets_received)
            .finish()
    }
}

fn spawn_message(scene: &Scene, net_id: u32, entity: Entity) -> Option<NetworkMessage> {
    let obj = scene.get(entity)?;
    let identity = obj.get::<NetworkIdentity>()?;
    if identity.server_only {
        return None;
    }
    let state = TransformSnapshot::from_scene(scene, net_id, entity);
    if !state.is_finite() {
        return None;
    }
    let rotation = if state.rotation.magnitude() > 1e-6 {
        state.rotation.normalized()
    } else {
        Quat::IDENTITY
    };
    Some(NetworkMessage::Spawn {
        net_id,
        prefab: identity.prefab.clone(),
        owner: identity.owner,
        position: state.position,
        rotation,
        scale: state.scale,
    })
}

fn apply_state_to_scene(
    scene: &mut Scene,
    entity: Entity,
    state: &TransformSnapshot,
    cfg: &NetworkTransform,
    blend: f32,
) {
    if !cfg.enabled || scene.get(entity).is_none() {
        return;
    }
    let t = if blend.is_finite() {
        blend.clamp(0.0, 1.0)
    } else {
        0.0
    };
    if cfg.sync_position && state.position.is_finite() {
        let target = state.position;
        let value = if t > 0.0 {
            Vec3::lerp(scene.position(entity), target, t)
        } else {
            target
        };
        if value.is_finite() {
            scene.set_position(entity, value);
        }
    }
    if cfg.sync_rotation && state.rotation.is_finite() && state.rotation.magnitude() > 1e-6 {
        let target = state.rotation.normalized();
        let value = if t > 0.0 {
            Quat::slerp(scene.rotation(entity).normalized(), target, t)
        } else {
            target
        };
        if value.is_finite() && value.magnitude() > 1e-6 {
            scene.set_rotation(entity, value);
        }
    }
    if cfg.sync_scale && state.scale.is_finite() {
        let target = state.scale;
        let value = if t > 0.0 {
            Vec3::lerp(scene.scale(entity), target, t)
        } else {
            target
        };
        if value.is_finite() {
            scene.set_scale(entity, value);
        }
    }
}

fn state_differs(
    previous: &TransformSnapshot,
    current: &TransformSnapshot,
    cfg: &NetworkTransform,
) -> bool {
    if cfg.sync_position && (previous.position - current.position).magnitude() > 1e-4 {
        return true;
    }
    if cfg.sync_rotation {
        let a = previous.rotation.normalized();
        let b = current.rotation.normalized();
        let dot = a.dot(b).abs().clamp(-1.0, 1.0);
        let angle = 2.0 * dot.acos().to_degrees();
        if angle > 0.05 {
            return true;
        }
    }
    if cfg.sync_scale {
        let d = previous.scale - current.scale;
        if d.x.abs() > 1e-4 || d.y.abs() > 1e-4 || d.z.abs() > 1e-4 {
            return true;
        }
    }
    false
}
