//! Transport abstraction and deterministic in-memory transport.
//!
//! [`NetworkTransport`] (re-exported as [`Transport`]) is the seam for real sockets. Runity
//! ships [`MemoryHub`] / [`MemoryTransport`], which route JSON packets between endpoints in
//! process without any OS networking. Packets are deterministic: they are delivered in FIFO
//! order and only when the receiver calls `recv`.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard};

use serde::{Deserialize, Serialize};

/// Identifies a network endpoint. `ClientId(0)` is reserved for the server.
#[derive(
    Copy, Clone, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
pub struct ClientId(pub u64);

impl ClientId {
    /// The server endpoint (id `0`).
    pub const SERVER: ClientId = ClientId(0);

    /// Builds a client id from a raw number.
    pub const fn new(id: u64) -> Self {
        ClientId(id)
    }

    /// Returns the raw number.
    pub const fn raw(self) -> u64 {
        self.0
    }

    /// True for the server endpoint.
    pub const fn is_server(self) -> bool {
        self.0 == 0
    }
}

impl fmt::Display for ClientId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_server() {
            write!(f, "server")
        } else {
            write!(f, "client-{}", self.0)
        }
    }
}

impl From<u64> for ClientId {
    fn from(id: u64) -> Self {
        ClientId(id)
    }
}

/// Role of a [`crate::networking::NetworkRuntime`].
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum NetworkRole {
    /// No networking.
    #[default]
    Offline,
    /// Authoritative server without a local player.
    Server,
    /// Remote client connected to a server.
    Client,
    /// Server plus a local player on the same runtime.
    Host,
}

impl NetworkRole {
    /// True when the runtime owns authoritative state (server or host).
    pub fn is_server(self) -> bool {
        matches!(self, NetworkRole::Server | NetworkRole::Host)
    }

    /// True when the runtime represents a client (remote client or host's local player).
    pub fn is_client(self) -> bool {
        matches!(self, NetworkRole::Client | NetworkRole::Host)
    }

    /// True when networking is active.
    pub fn is_online(self) -> bool {
        self != NetworkRole::Offline
    }
}

/// A transport-level packet: sender, recipient and an encoded payload.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkPacket {
    /// Endpoint id of the sender. Transports overwrite this with the authenticated sender.
    pub from: ClientId,
    /// Endpoint id of the recipient.
    pub to: ClientId,
    /// Encoded message bytes; [`Self::decode`] parses them as JSON.
    pub payload: Vec<u8>,
}

impl NetworkPacket {
    /// Creates a packet with raw bytes. Transports overwrite `from` with the authenticated
    /// sender endpoint when a packet is sent, so callers cannot spoof one another.
    pub fn new(from: ClientId, to: ClientId, payload: Vec<u8>) -> Self {
        Self { from, to, payload }
    }

    /// Decodes the payload as a message type.
    pub fn decode<M: serde::de::DeserializeOwned>(&self) -> Result<M, String> {
        serde_json::from_slice(&self.payload).map_err(|e| format!("malformed packet: {e}"))
    }
}

/// A bidirectional message channel for one endpoint.
///
/// Implement this trait for a real socket backend and pass it to
/// [`crate::networking::NetworkRuntime::start_with_transport`]. `send` is called with the
/// recipient id and a packet whose `from` is filled with this endpoint; `recv` drains
/// incoming packets without blocking.
pub trait NetworkTransport: Send {
    /// The endpoint id of this transport.
    fn endpoint(&self) -> ClientId;
    /// Sends a packet to `to`. Returns an error if the recipient is unreachable.
    fn send(&mut self, to: ClientId, packet: NetworkPacket) -> Result<(), String>;
    /// Drains all packets that have arrived at this endpoint.
    fn recv(&mut self) -> Vec<NetworkPacket>;
    /// Closes the endpoint.
    fn disconnect(&mut self) -> Result<(), String>;
    /// True while the endpoint is usable.
    fn is_connected(&self) -> bool;
}

/// Short alias for [`NetworkTransport`], usable as `Box<dyn Transport>`.
pub use NetworkTransport as Transport;

#[derive(Default)]
struct HubInner {
    next_client_id: u64,
    endpoints: BTreeSet<ClientId>,
    inboxes: BTreeMap<ClientId, VecDeque<NetworkPacket>>,
}

/// Shared in-memory network hub. Clone it to hand out transports; all clones share queues.
#[derive(Clone, Default)]
pub struct MemoryHub {
    inner: Arc<Mutex<HubInner>>,
}

impl MemoryHub {
    /// Creates an empty hub.
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> MutexGuard<'_, HubInner> {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Creates a transport endpoint for the server (`ClientId::SERVER`).
    pub fn server_transport(&self) -> MemoryTransport {
        let mut hub = self.lock();
        hub.endpoints.insert(ClientId::SERVER);
        hub.inboxes.entry(ClientId::SERVER).or_default();
        drop(hub);
        MemoryTransport {
            hub: self.clone(),
            endpoint: ClientId::SERVER,
            connected: true,
        }
    }

    /// Connects a client with an explicit non-zero id.
    pub fn connect_client_with_id(&self, id: ClientId) -> Result<MemoryTransport, String> {
        if id.is_server() {
            return Err("client id 0 is reserved for the server".to_string());
        }
        let mut hub = self.lock();
        if hub.endpoints.contains(&id) {
            return Err(format!("client {id} is already connected"));
        }
        hub.endpoints.insert(id);
        hub.inboxes.insert(id, VecDeque::new());
        drop(hub);
        Ok(MemoryTransport {
            hub: self.clone(),
            endpoint: id,
            connected: true,
        })
    }

    /// Connects a new client with the next automatic id and returns `(id, transport)`.
    pub fn client_transport(&self) -> (ClientId, MemoryTransport) {
        loop {
            let id = {
                let mut hub = self.lock();
                hub.next_client_id = hub.next_client_id.wrapping_add(1).max(1);
                ClientId(hub.next_client_id)
            };
            if let Ok(transport) = self.connect_client_with_id(id) {
                return (id, transport);
            }
        }
    }

    /// Client ids currently registered on the hub (server excluded), sorted.
    pub fn connected_clients(&self) -> Vec<ClientId> {
        let hub = self.lock();
        hub.endpoints
            .iter()
            .copied()
            .filter(|id| !id.is_server())
            .collect()
    }

    /// True when the endpoint is registered on the hub.
    pub fn is_connected(&self, id: ClientId) -> bool {
        self.lock().endpoints.contains(&id)
    }

    /// Removes an endpoint and drops its queued packets. Returns true if it was connected.
    pub fn disconnect(&self, id: ClientId) -> bool {
        let mut hub = self.lock();
        hub.inboxes.remove(&id);
        hub.endpoints.remove(&id)
    }

    /// Number of packets waiting in an endpoint's inbox.
    pub fn pending_count(&self, id: ClientId) -> usize {
        self.lock().inboxes.get(&id).map(|q| q.len()).unwrap_or(0)
    }
}

impl fmt::Debug for MemoryHub {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let hub = self.lock();
        f.debug_struct("MemoryHub")
            .field("endpoints", &hub.endpoints)
            .field("next_client_id", &hub.next_client_id)
            .finish()
    }
}

/// Endpoint transport backed by a [`MemoryHub`].
pub struct MemoryTransport {
    hub: MemoryHub,
    endpoint: ClientId,
    connected: bool,
}

impl MemoryTransport {
    /// The hub this endpoint belongs to.
    pub fn hub(&self) -> &MemoryHub {
        &self.hub
    }

    /// Packets queued for this endpoint.
    pub fn pending_incoming(&self) -> usize {
        self.hub.pending_count(self.endpoint)
    }
}

impl fmt::Debug for MemoryTransport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MemoryTransport")
            .field("endpoint", &self.endpoint)
            .field("connected", &self.connected)
            .finish()
    }
}

impl NetworkTransport for MemoryTransport {
    fn endpoint(&self) -> ClientId {
        self.endpoint
    }

    fn send(&mut self, to: ClientId, mut packet: NetworkPacket) -> Result<(), String> {
        if !self.connected {
            return Err("transport is disconnected".to_string());
        }
        let mut hub = self.hub.lock();
        if !hub.endpoints.contains(&self.endpoint) {
            return Err(format!(
                "endpoint {} is not connected to the hub",
                self.endpoint
            ));
        }
        if !hub.endpoints.contains(&to) {
            return Err(format!("recipient {to} is not connected"));
        }
        // Authenticate the sender: the endpoint id always wins over whatever the caller set.
        packet.from = self.endpoint;
        packet.to = to;
        hub.inboxes.entry(to).or_default().push_back(packet);
        Ok(())
    }

    fn recv(&mut self) -> Vec<NetworkPacket> {
        if !self.connected {
            return Vec::new();
        }
        let mut hub = self.hub.lock();
        match hub.inboxes.get_mut(&self.endpoint) {
            Some(queue) => queue.drain(..).collect(),
            None => Vec::new(),
        }
    }

    fn disconnect(&mut self) -> Result<(), String> {
        if self.connected {
            self.connected = false;
            self.hub.disconnect(self.endpoint);
        }
        Ok(())
    }

    fn is_connected(&self) -> bool {
        self.connected && self.hub.is_connected(self.endpoint)
    }
}

impl Drop for MemoryTransport {
    fn drop(&mut self) {
        // A dropped client must not linger as a ghost endpoint on the hub.
        if self.connected && !self.endpoint.is_server() {
            self.connected = false;
            self.hub.disconnect(self.endpoint);
        }
    }
}
