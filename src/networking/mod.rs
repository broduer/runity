//! Networking: in-memory transport, roles (server/client/host), snapshots, spawning,
//! ownership, RPC relay and transform replication.
//!
//! The [`Transport`] trait is the seam for real sockets; [`MemoryHub`] and
//! [`MemoryTransport`] provide a deterministic in-process implementation. Scene-side
//! components are [`NetworkIdentity`], [`NetworkTransform`] and [`NetworkManager`].
//! [`NetworkRuntime`] holds protocol state and is advanced once per frame with
//! [`step_network`].

pub mod runtime;
pub mod transport;

pub use runtime::{
    step_network, NetworkEvent, NetworkIdentity, NetworkManager, NetworkMessage, NetworkRuntime,
    NetworkTransform, RpcCall, RpcTarget, TransformSnapshot,
};
pub use transport::{
    ClientId, MemoryHub, MemoryTransport, NetworkPacket, NetworkRole, NetworkTransport, Transport,
};
