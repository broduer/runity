//! Events reported by the network runtime.

use crate::core::Entity;
use crate::networking::transport::ClientId;

use super::types::{RpcCall, RpcTarget};

/// Something the runtime observed this step. Drain with
/// [`NetworkRuntime::take_events`](super::NetworkRuntime::take_events) or read the return value
/// of [`step_network`](super::step_network).
#[derive(Clone, Debug, PartialEq)]
pub enum NetworkEvent {
    /// A client joined this server/host.
    ClientJoined {
        /// Client id assigned to the new client.
        client: ClientId,
        /// Display name supplied in the join request.
        player_name: String,
    },
    /// A joined client disconnected from this server/host.
    ClientLeft {
        /// Client id that left.
        client: ClientId,
    },
    /// This runtime's join request was accepted.
    Connected {
        /// Client id assigned to this runtime by the server.
        client: ClientId,
    },
    /// This runtime's join request was rejected.
    ConnectionRejected {
        /// Reason reported by the server.
        reason: String,
    },
    /// This runtime's connection to a server ended.
    Disconnected {
        /// Client id carried by the disconnect message (`ClientId::SERVER` when the server
        /// stopped).
        client: ClientId,
        /// Reason for the disconnect.
        reason: String,
    },
    /// A network object was registered (server) or instantiated (client).
    Spawned {
        /// Network id of the object.
        net_id: u32,
        /// Local entity that represents the object.
        entity: Entity,
        /// Owning client id.
        owner: ClientId,
        /// Prefab name the object was registered with (may be empty).
        prefab: String,
    },
    /// A network object was removed locally.
    Despawned {
        /// Network id of the removed object.
        net_id: u32,
        /// Local entity that was removed.
        entity: Entity,
    },
    /// A remote transform was applied to `entity`.
    TransformApplied {
        /// Network id of the object.
        net_id: u32,
        /// Local entity whose transform was updated.
        entity: Entity,
    },
    /// A client tried to move an object it does not own; the update was ignored.
    TransformRejected {
        /// Network id of the object the update targeted.
        net_id: u32,
        /// Client id that sent the rejected update.
        sender: ClientId,
    },
    /// An RPC was delivered to this runtime's inbox.
    RpcReceived {
        /// Client id that sent the call.
        sender: ClientId,
        /// Method name, target object and JSON arguments.
        call: RpcCall,
        /// Recipients the call was routed to.
        target: RpcTarget,
    },
    /// Ownership of an object changed.
    OwnershipChanged {
        /// Network id of the object.
        net_id: u32,
        /// New owning client id.
        owner: ClientId,
    },
    /// Non-fatal protocol or transport problem (for example a malformed packet).
    Warning(String),
}
