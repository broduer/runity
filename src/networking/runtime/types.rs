//! Wire protocol messages, RPC calls and transform snapshots.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::core::{Entity, Scene};
use crate::math::{Quat, Vec3};
use crate::networking::transport::ClientId;

/// A serializable transform sample for one networked object.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct TransformSnapshot {
    /// Network id of the object.
    pub net_id: u32,
    /// World-space position.
    pub position: Vec3,
    /// World-space rotation.
    pub rotation: Quat,
    /// Local scale (matches `Scene::scale`).
    pub scale: Vec3,
}

impl TransformSnapshot {
    /// Reads the current transform of `entity` from `scene`.
    pub fn from_scene(scene: &Scene, net_id: u32, entity: Entity) -> Self {
        Self {
            net_id,
            position: scene.position(entity),
            rotation: scene.rotation(entity),
            scale: scene.scale(entity),
        }
    }

    /// True when all fields are finite and the rotation is usable.
    pub fn is_finite(&self) -> bool {
        self.position.is_finite() && self.rotation.is_finite() && self.scale.is_finite()
    }
}

/// An RPC call: target object, method name and JSON arguments.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RpcCall {
    /// Target object's network id. `0` means no specific object (global call).
    pub net_id: u32,
    /// Method/event name.
    pub name: String,
    /// JSON arguments.
    pub args: Vec<Value>,
}

impl RpcCall {
    /// Global RPC with no arguments.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            net_id: 0,
            name: name.into(),
            args: Vec::new(),
        }
    }

    /// RPC on a specific networked object.
    pub fn on(net_id: u32, name: impl Into<String>) -> Self {
        Self {
            net_id,
            name: name.into(),
            args: Vec::new(),
        }
    }

    /// Adds one JSON argument.
    pub fn with_arg(mut self, value: Value) -> Self {
        self.args.push(value);
        self
    }

    /// Replaces all arguments.
    pub fn with_args(mut self, args: Vec<Value>) -> Self {
        self.args = args;
        self
    }
}

/// Who receives an RPC.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RpcTarget {
    /// Only the server (or host) handles the call.
    Server,
    /// Every connected client; the server/host also handles calls it originates or relays.
    All,
    /// Every connected client except the sender; the server does not echo it locally.
    Others,
    /// The owner of the target object (or the server when the owner is the server).
    Owner,
}

/// Wire protocol message. Encoded as JSON inside
/// [`NetworkPacket::payload`](crate::networking::transport::NetworkPacket::payload).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum NetworkMessage {
    /// Client asks to join the server.
    JoinRequest {
        /// Display name sent by the joining client.
        player_name: String,
    },
    /// Server accepted the client with the given id.
    JoinAccepted {
        /// Client id assigned by the server.
        client_id: ClientId,
        /// Server tick at the time of acceptance.
        tick: u32,
    },
    /// Server refused the connection.
    JoinRejected {
        /// Human-readable reason for the rejection.
        reason: String,
    },
    /// Endpoint is leaving (client id or `ClientId::SERVER`).
    Disconnect {
        /// Client id of the leaving endpoint, or `ClientId::SERVER` when the server stops.
        client_id: ClientId,
        /// Reason for leaving.
        reason: String,
    },
    /// Tells a client to create (or update) a network object from a registered prefab.
    Spawn {
        /// Network id to assign to the object.
        net_id: u32,
        /// Registered prefab name used to instantiate the object.
        prefab: String,
        /// Owning client id.
        owner: ClientId,
        /// Initial world-space position.
        position: Vec3,
        /// Initial world-space rotation.
        rotation: Quat,
        /// Initial local scale.
        scale: Vec3,
    },
    /// Tells a client to remove a network object.
    Despawn {
        /// Network id of the object to remove.
        net_id: u32,
    },
    /// Periodic server snapshot of all replicated transforms.
    Snapshot {
        /// Server tick that produced the snapshot.
        tick: u32,
        /// Transform samples for all replicated objects.
        transforms: Vec<TransformSnapshot>,
    },
    /// Ownership change for a network object.
    Ownership {
        /// Network id of the object whose ownership changes.
        net_id: u32,
        /// New owning client id.
        owner: ClientId,
    },
    /// Client-to-server transform update; the server accepts it only from the owner.
    ClientTransform {
        /// Transform sample sent by the owning client.
        state: TransformSnapshot,
    },
    /// Remote procedure call.
    Rpc {
        /// Method name, target object and JSON arguments.
        call: RpcCall,
        /// Recipients of the call.
        target: RpcTarget,
        /// Client id that sent the call.
        sender: ClientId,
    },
    /// Latency probe.
    Ping {
        /// Timestamp in seconds, echoed back in the matching [`NetworkMessage::Pong`].
        time: f32,
    },
    /// Latency reply.
    Pong {
        /// Timestamp copied from the matching [`NetworkMessage::Ping`].
        time: f32,
    },
    /// Application-defined payload delivered to the peer's inbox.
    Custom {
        /// Application-defined message kind.
        kind: String,
        /// Application-defined payload string.
        payload: String,
    },
}
