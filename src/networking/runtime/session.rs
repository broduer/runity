//! Runtime lifecycle, transport polling and per-frame stepping.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

use crate::core::{Entity, Scene};
use crate::networking::transport::{
    ClientId, MemoryHub, NetworkPacket, NetworkRole, NetworkTransport,
};

use super::components::NetworkManager;
use super::events::NetworkEvent;
use super::types::{NetworkMessage, RpcCall, RpcTarget};
use super::{ClientInfo, NetworkRuntime};

impl NetworkRuntime {
    /// Creates an offline runtime with a default manager.
    pub fn new() -> Self {
        Self {
            role: NetworkRole::Offline,
            local_client: None,
            connected: false,
            transport: None,
            manager: NetworkManager::default(),
            tick: 0,
            accumulator: 0.0,
            inbox: Vec::new(),
            events: Vec::new(),
            net_entities: BTreeMap::new(),
            entity_nets: HashMap::new(),
            packets_sent: 0,
            packets_received: 0,
            clients: BTreeMap::new(),
            owners: HashMap::new(),
            last_sent: HashMap::new(),
            pending: VecDeque::new(),
            pending_initial: Vec::new(),
            pending_cleanup: Vec::new(),
            server_only_nets: BTreeSet::new(),
            next_net_id: 1,
        }
    }

    /// Creates an offline runtime with the given manager configuration.
    pub fn with_manager(manager: NetworkManager) -> Self {
        Self {
            manager,
            ..Self::new()
        }
    }

    fn reset_session(&mut self) {
        self.local_client = None;
        self.connected = false;
        self.tick = 0;
        self.accumulator = 0.0;
        self.clients.clear();
        self.owners.clear();
        self.last_sent.clear();
        self.pending.clear();
        self.pending_initial.clear();
        self.pending_cleanup.clear();
        self.server_only_nets.clear();
        self.net_entities.clear();
        self.entity_nets.clear();
        self.next_net_id = 1;
    }

    pub(super) fn sender_id(&self) -> ClientId {
        self.local_client.unwrap_or(ClientId::SERVER)
    }

    /// True for a server or host runtime.
    pub fn is_server(&self) -> bool {
        self.role.is_server()
    }

    /// True for a client or host runtime.
    pub fn is_client(&self) -> bool {
        self.role.is_client()
    }

    /// Starts a dedicated server on a memory hub.
    pub fn start_server(&mut self, hub: &MemoryHub) -> Result<(), String> {
        self.start_with_transport(NetworkRole::Server, Box::new(hub.server_transport()))
    }

    /// Starts a host (authoritative server with a local player) on a memory hub.
    pub fn start_host(&mut self, hub: &MemoryHub) -> Result<(), String> {
        self.start_with_transport(NetworkRole::Host, Box::new(hub.server_transport()))
    }

    /// Starts a client on a memory hub with the default player name. The join request is
    /// sent immediately; call [`step_network`] on a server to accept it.
    pub fn start_client(&mut self, hub: &MemoryHub) -> Result<(), String> {
        self.start_client_named(hub, "Player")
    }

    /// Like [`start_client`](Self::start_client) with an explicit player name.
    pub fn start_client_named(
        &mut self,
        hub: &MemoryHub,
        player_name: impl Into<String>,
    ) -> Result<(), String> {
        let (id, transport) = hub.client_transport();
        self.start_with_transport(NetworkRole::Client, Box::new(transport))?;
        self.local_client = Some(id);
        self.connected = false;
        self.transmit(
            ClientId::SERVER,
            NetworkMessage::JoinRequest {
                player_name: player_name.into(),
            },
        );
        Ok(())
    }

    /// Starts with any custom transport. `role` must not be `Offline`.
    pub fn start_with_transport(
        &mut self,
        role: NetworkRole,
        transport: Box<dyn NetworkTransport>,
    ) -> Result<(), String> {
        if role == NetworkRole::Offline {
            return Err("cannot start networking with the Offline role".to_string());
        }
        self.stop();
        self.reset_session();
        let endpoint = transport.endpoint();
        self.role = role;
        self.manager.role = role;
        self.local_client = match role {
            NetworkRole::Server => None,
            NetworkRole::Client => Some(endpoint),
            NetworkRole::Host => Some(ClientId::SERVER),
            NetworkRole::Offline => None,
        };
        self.connected = role.is_server();
        self.transport = Some(transport);
        Ok(())
    }

    /// Stops networking, notifies peers (best effort) and clears transient session state.
    /// Events and inbox entries already queued are kept for the caller to drain.
    pub fn stop(&mut self) {
        if self.transport.is_some() {
            if self.role.is_server() {
                let clients: Vec<ClientId> = self.clients.keys().copied().collect();
                for client in clients {
                    self.transmit(
                        client,
                        NetworkMessage::Disconnect {
                            client_id: ClientId::SERVER,
                            reason: "server stopped".to_string(),
                        },
                    );
                }
            } else if self.role == NetworkRole::Client && self.connected {
                let id = self.local_client.unwrap_or(ClientId::SERVER);
                self.transmit(
                    ClientId::SERVER,
                    NetworkMessage::Disconnect {
                        client_id: id,
                        reason: "client stopped".to_string(),
                    },
                );
            }
            if let Some(mut transport) = self.transport.take() {
                let _ = transport.disconnect();
            }
        }
        self.reset_session();
        self.role = NetworkRole::Offline;
        self.manager.role = NetworkRole::Offline;
    }

    /// Encodes and sends a message to `to` through the transport.
    pub(super) fn transmit(&mut self, to: ClientId, message: NetworkMessage) {
        let payload = match serde_json::to_vec(&message) {
            Ok(payload) => payload,
            Err(error) => {
                self.events.push(NetworkEvent::Warning(format!(
                    "failed to encode message: {error}"
                )));
                return;
            }
        };
        let Some(transport) = self.transport.as_mut() else {
            self.events.push(NetworkEvent::Warning(
                "cannot send: networking is not started".to_string(),
            ));
            return;
        };
        let packet = NetworkPacket::new(self.local_client.unwrap_or(ClientId::SERVER), to, payload);
        match transport.send(to, packet) {
            Ok(()) => self.packets_sent += 1,
            Err(error) => self.events.push(NetworkEvent::Warning(format!(
                "send to {to} failed: {error}"
            ))),
        }
    }

    /// Drains packets from the transport and handles connection-level messages. World
    /// messages are queued for the next [`step`](Self::step) / [`step_network`] call.
    pub fn poll(&mut self) {
        let Some(transport) = self.transport.as_mut() else {
            return;
        };
        let packets = transport.recv();
        self.packets_received += packets.len() as u64;
        for packet in packets {
            let message: NetworkMessage = match packet.decode() {
                Ok(message) => message,
                Err(error) => {
                    self.events.push(NetworkEvent::Warning(format!(
                        "malformed packet ignored: {error}"
                    )));
                    continue;
                }
            };
            if self.role.is_server() {
                self.handle_server_packet(packet.from, message);
            } else if self.role == NetworkRole::Client {
                self.handle_client_packet(packet.from, message);
            }
        }
    }

    fn handle_server_packet(&mut self, from: ClientId, message: NetworkMessage) {
        if from.is_server() {
            self.events.push(NetworkEvent::Warning(
                "ignored packet claiming to come from the server".to_string(),
            ));
            return;
        }
        match message {
            NetworkMessage::JoinRequest { player_name } => {
                if self.clients.contains_key(&from) {
                    self.transmit(
                        from,
                        NetworkMessage::JoinAccepted {
                            client_id: from,
                            tick: self.tick,
                        },
                    );
                    return;
                }
                if self.clients.len() >= self.manager.max_clients as usize {
                    self.transmit(
                        from,
                        NetworkMessage::JoinRejected {
                            reason: "server is full".to_string(),
                        },
                    );
                    return;
                }
                self.clients.insert(
                    from,
                    ClientInfo {
                        player_name: player_name.clone(),
                    },
                );
                self.pending_initial.push(from);
                self.events.push(NetworkEvent::ClientJoined {
                    client: from,
                    player_name,
                });
                self.transmit(
                    from,
                    NetworkMessage::JoinAccepted {
                        client_id: from,
                        tick: self.tick,
                    },
                );
            }
            NetworkMessage::Disconnect { .. } => {
                if self.clients.remove(&from).is_some() {
                    self.pending_cleanup.push(from);
                    self.events.push(NetworkEvent::ClientLeft { client: from });
                }
            }
            NetworkMessage::Ping { time } => {
                self.transmit(from, NetworkMessage::Pong { time });
            }
            other => {
                if self.clients.contains_key(&from) {
                    self.pending.push_back((from, other));
                } else {
                    self.events.push(NetworkEvent::Warning(format!(
                        "ignored message from unjoined client {from}"
                    )));
                }
            }
        }
    }

    fn handle_client_packet(&mut self, from: ClientId, message: NetworkMessage) {
        match message {
            NetworkMessage::JoinAccepted { client_id, .. } => {
                self.local_client = Some(client_id);
                if !self.connected {
                    self.connected = true;
                    self.events
                        .push(NetworkEvent::Connected { client: client_id });
                }
            }
            NetworkMessage::JoinRejected { reason } => {
                self.connected = false;
                self.events
                    .push(NetworkEvent::ConnectionRejected { reason });
            }
            NetworkMessage::Disconnect { client_id, reason } => {
                self.connected = false;
                self.events.push(NetworkEvent::Disconnected {
                    client: client_id,
                    reason,
                });
            }
            NetworkMessage::Pong { .. } => {}
            other => {
                if self.connected {
                    self.pending.push_back((from, other));
                } else {
                    self.events.push(NetworkEvent::Warning(
                        "ignored message received before JoinAccepted".to_string(),
                    ));
                }
            }
        }
    }

    /// Polls the transport, advances the runtime for one frame and returns the events
    /// produced. This is what [`step_network`] calls.
    pub fn step(&mut self, scene: &mut Scene, dt: f32) -> Vec<NetworkEvent> {
        self.poll();
        let dt = if dt.is_finite() && dt > 0.0 { dt } else { 0.0 };
        match self.role {
            NetworkRole::Server | NetworkRole::Host => self.step_server(scene, dt),
            NetworkRole::Client => self.step_client(scene, dt),
            NetworkRole::Offline => {}
        }
        self.take_events()
    }

    /// Drains and returns accumulated events.
    pub fn take_events(&mut self) -> Vec<NetworkEvent> {
        std::mem::take(&mut self.events)
    }

    /// Drains and returns the inbox.
    pub fn take_inbox(&mut self) -> Vec<NetworkMessage> {
        std::mem::take(&mut self.inbox)
    }

    /// Returns the scene entity for a network id, if replicated here.
    pub fn entity_for_net(&self, net_id: u32) -> Option<Entity> {
        self.net_entities.get(&net_id).copied()
    }

    /// Returns the network id of a scene entity, if registered here.
    pub fn net_for_entity(&self, entity: Entity) -> Option<u32> {
        self.entity_nets.get(&entity).copied()
    }

    /// Player name supplied in the join request for a connected client (server side).
    pub fn client_name(&self, client: ClientId) -> Option<&str> {
        self.clients
            .get(&client)
            .map(|info| info.player_name.as_str())
    }

    /// True when `owner` is this machine's local client. Always false on a dedicated server.
    pub fn is_local_owner(&self, owner: ClientId) -> bool {
        match self.role {
            NetworkRole::Client | NetworkRole::Host => self.local_client == Some(owner),
            _ => false,
        }
    }

    pub(super) fn deliver_local(&mut self, sender: ClientId, call: RpcCall, target: RpcTarget) {
        self.inbox.push(NetworkMessage::Rpc {
            call: call.clone(),
            target,
            sender,
        });
        self.events.push(NetworkEvent::RpcReceived {
            sender,
            call,
            target,
        });
    }

    pub(super) fn alloc_net_id(&mut self) -> u32 {
        for _ in 0..u32::MAX {
            let id = self.next_net_id.max(1);
            self.next_net_id = if id == u32::MAX { 1 } else { id + 1 };
            if !self.net_entities.contains_key(&id) {
                return id;
            }
        }
        u32::MAX
    }
}

/// Advances networking for one frame: polls the transport, replicates state, applies remote
/// messages and returns this frame's events. Call once per frame after physics.
///
/// The engine integrator owns the [`NetworkRuntime`] and should call
/// `start_server`/`start_host`/`start_client` when playback starts and `stop` when it ends.
pub fn step_network(scene: &mut Scene, runtime: &mut NetworkRuntime, dt: f32) -> Vec<NetworkEvent> {
    runtime.step(scene, dt)
}
