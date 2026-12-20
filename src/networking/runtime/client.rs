//! Client-side replication handling and outgoing send APIs.

use crate::core::Scene;
use crate::math::{Quat, Vec3};
use crate::networking::transport::{ClientId, NetworkPacket, NetworkRole};

use super::components::{NetworkIdentity, NetworkTransform};
use super::events::NetworkEvent;
use super::types::{NetworkMessage, RpcCall, RpcTarget, TransformSnapshot};
use super::{apply_state_to_scene, state_differs, NetworkRuntime};

impl NetworkRuntime {
    // ---------------------------------------------------------------------------------
    // Client
    // ---------------------------------------------------------------------------------

    pub(super) fn step_client(&mut self, scene: &mut Scene, _dt: f32) {
        let pending: Vec<(ClientId, NetworkMessage)> = self.pending.drain(..).collect();
        for (_from, message) in pending {
            match message {
                NetworkMessage::Spawn {
                    net_id,
                    prefab,
                    owner,
                    position,
                    rotation,
                    scale,
                } => {
                    self.client_handle_spawn(
                        scene, net_id, prefab, owner, position, rotation, scale,
                    );
                }
                NetworkMessage::Despawn { net_id } => {
                    if let Some(entity) = self.net_entities.remove(&net_id) {
                        self.entity_nets.remove(&entity);
                        self.owners.remove(&net_id);
                        self.last_sent.remove(&net_id);
                        scene.destroy(entity);
                        self.events.push(NetworkEvent::Despawned { net_id, entity });
                    }
                }
                NetworkMessage::Snapshot { transforms, .. } => {
                    for state in transforms {
                        self.client_apply_remote_state(scene, state);
                    }
                }
                NetworkMessage::Ownership { net_id, owner } => {
                    self.client_apply_ownership(scene, net_id, owner);
                }
                NetworkMessage::Rpc {
                    call,
                    target,
                    sender,
                } => {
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
                NetworkMessage::Custom { .. } => self.inbox.push(message),
                _ => self.events.push(NetworkEvent::Warning(
                    "unexpected message from server".to_string(),
                )),
            }
        }
        if self.role == NetworkRole::Client && self.connected {
            self.client_send_deltas(scene);
        }
    }

    fn client_handle_spawn(
        &mut self,
        scene: &mut Scene,
        net_id: u32,
        prefab: String,
        owner: ClientId,
        position: Vec3,
        rotation: Quat,
        scale: Vec3,
    ) {
        let state = TransformSnapshot {
            net_id,
            position,
            rotation,
            scale,
        };
        if net_id == 0 || !state.is_finite() {
            self.events.push(NetworkEvent::Warning(
                "ignored spawn with invalid net id or transform".to_string(),
            ));
            return;
        }
        let local = self.local_client;
        if let Some(&entity) = self.net_entities.get(&net_id) {
            if let Some(obj) = scene.get_mut(entity) {
                let mut has_identity = false;
                if let Some(identity) = obj.get_mut::<NetworkIdentity>() {
                    identity.owner = owner;
                    identity.prefab = prefab.clone();
                    if let Some(id) = local {
                        identity.is_local_player = id == owner;
                    }
                    has_identity = true;
                }
                if !has_identity {
                    let mut identity = NetworkIdentity::new(prefab)
                        .with_net_id(net_id)
                        .with_owner(owner);
                    if let Some(id) = local {
                        identity.is_local_player = id == owner;
                    }
                    obj.add(identity);
                }
                if obj.get::<NetworkTransform>().is_none() {
                    obj.add(NetworkTransform::default());
                }
                self.owners.insert(net_id, owner);
                let cfg = scene
                    .get(entity)
                    .and_then(|o| o.get::<NetworkTransform>())
                    .cloned()
                    .unwrap_or_default();
                apply_state_to_scene(scene, entity, &state, &cfg, 0.0);
                let actual = TransformSnapshot::from_scene(scene, net_id, entity);
                self.last_sent.insert(net_id, actual);
            }
            return;
        }
        let entity = match self.manager.prefabs.get(&prefab) {
            Some(registered) => match registered.instantiate(scene) {
                Ok(entity) => entity,
                Err(error) => {
                    self.events.push(NetworkEvent::Warning(format!(
                        "failed to instantiate prefab '{prefab}': {error}"
                    )));
                    return;
                }
            },
            None => {
                self.events.push(NetworkEvent::Warning(format!(
                    "prefab '{prefab}' is not registered; using an empty placeholder object"
                )));
                let name = if prefab.is_empty() {
                    format!("NetworkObject_{net_id}")
                } else {
                    prefab.clone()
                };
                scene.create_game_object(name)
            }
        };
        if let Some(obj) = scene.get_mut(entity) {
            let mut has_identity = false;
            if let Some(identity) = obj.get_mut::<NetworkIdentity>() {
                identity.net_id = net_id;
                identity.owner = owner;
                identity.prefab = prefab.clone();
                if let Some(id) = local {
                    identity.is_local_player = id == owner;
                }
                has_identity = true;
            }
            if !has_identity {
                let mut identity = NetworkIdentity::new(prefab.clone())
                    .with_net_id(net_id)
                    .with_owner(owner);
                if let Some(id) = local {
                    identity.is_local_player = id == owner;
                }
                obj.add(identity);
            }
            if obj.get::<NetworkTransform>().is_none() {
                obj.add(NetworkTransform::default());
            }
        }
        self.net_entities.insert(net_id, entity);
        self.entity_nets.insert(entity, net_id);
        self.owners.insert(net_id, owner);
        let cfg = scene
            .get(entity)
            .and_then(|o| o.get::<NetworkTransform>())
            .cloned()
            .unwrap_or_default();
        apply_state_to_scene(scene, entity, &state, &cfg, 0.0);
        let actual = TransformSnapshot::from_scene(scene, net_id, entity);
        self.last_sent.insert(net_id, actual);
        self.events.push(NetworkEvent::Spawned {
            net_id,
            entity,
            owner,
            prefab,
        });
    }

    fn client_apply_ownership(&mut self, scene: &mut Scene, net_id: u32, owner: ClientId) {
        let Some(&entity) = self.net_entities.get(&net_id) else {
            return;
        };
        let local = self.local_client;
        let mut changed = false;
        if let Some(obj) = scene.get_mut(entity) {
            if let Some(identity) = obj.get_mut::<NetworkIdentity>() {
                if identity.owner != owner {
                    identity.owner = owner;
                    changed = true;
                }
                if let Some(id) = local {
                    identity.is_local_player = id == owner;
                }
            }
        }
        self.owners.insert(net_id, owner);
        if changed {
            self.events
                .push(NetworkEvent::OwnershipChanged { net_id, owner });
        }
    }

    fn client_apply_remote_state(&mut self, scene: &mut Scene, state: TransformSnapshot) {
        if !state.is_finite() || state.rotation.magnitude() <= 1e-6 {
            self.events.push(NetworkEvent::Warning(format!(
                "ignored invalid snapshot transform for net id {}",
                state.net_id
            )));
            return;
        }
        let Some(&entity) = self.net_entities.get(&state.net_id) else {
            return;
        };
        let Some(cfg) = scene
            .get(entity)
            .and_then(|o| o.get::<NetworkTransform>())
            .cloned()
        else {
            return;
        };
        if !cfg.enabled {
            return;
        }
        let blend = if cfg.interpolation.is_finite() {
            cfg.interpolation.clamp(0.0, 1.0)
        } else {
            0.0
        };
        apply_state_to_scene(scene, entity, &state, &cfg, blend);
        let actual = TransformSnapshot::from_scene(scene, state.net_id, entity);
        self.last_sent.insert(state.net_id, actual);
        self.events.push(NetworkEvent::TransformApplied {
            net_id: state.net_id,
            entity,
        });
    }

    fn client_send_deltas(&mut self, scene: &Scene) {
        let mut updates: Vec<TransformSnapshot> = Vec::new();
        scene.walk(|entity, obj| {
            if !scene.is_active(entity) {
                return;
            }
            let Some(identity) = obj.get::<NetworkIdentity>() else {
                return;
            };
            let net_id = identity.net_id;
            if net_id == 0 || self.net_entities.get(&net_id) != Some(&entity) {
                return;
            }
            let Some(cfg) = obj.get::<NetworkTransform>() else {
                return;
            };
            if !cfg.enabled {
                return;
            }
            let current = TransformSnapshot::from_scene(scene, net_id, entity);
            if !current.is_finite() {
                return;
            }
            match self.last_sent.get(&net_id).copied() {
                None => {
                    self.last_sent.insert(net_id, current);
                }
                Some(previous) => {
                    if state_differs(&previous, &current, cfg) {
                        self.last_sent.insert(net_id, current);
                        updates.push(current);
                    }
                }
            }
        });
        for state in updates {
            self.transmit(ClientId::SERVER, NetworkMessage::ClientTransform { state });
        }
    }

    // ---------------------------------------------------------------------------------
    // Public send API
    // ---------------------------------------------------------------------------------

    /// Sends an RPC. Clients send it to the server, which handles and relays it according
    /// to `target`. Servers/hosts handle and relay it directly.
    pub fn send_rpc(&mut self, call: RpcCall, target: RpcTarget) -> Result<(), String> {
        if self.role == NetworkRole::Offline || self.transport.is_none() {
            return Err("networking is not started".to_string());
        }
        if self.role == NetworkRole::Client {
            if !self.connected {
                return Err("client is not connected".to_string());
            }
            let sender = self.sender_id();
            self.transmit(
                ClientId::SERVER,
                NetworkMessage::Rpc {
                    call,
                    target,
                    sender,
                },
            );
            return Ok(());
        }
        let joined: Vec<ClientId> = self.clients.keys().copied().collect();
        match target {
            RpcTarget::Server => self.deliver_local(ClientId::SERVER, call, target),
            RpcTarget::All => {
                self.deliver_local(ClientId::SERVER, call.clone(), target);
                let message = NetworkMessage::Rpc {
                    call,
                    target,
                    sender: ClientId::SERVER,
                };
                for client in joined {
                    self.transmit(client, message.clone());
                }
            }
            RpcTarget::Others => {
                let message = NetworkMessage::Rpc {
                    call,
                    target,
                    sender: ClientId::SERVER,
                };
                for client in joined {
                    self.transmit(client, message.clone());
                }
            }
            RpcTarget::Owner => {
                let owner = if call.net_id == 0 {
                    Some(ClientId::SERVER)
                } else {
                    self.owners.get(&call.net_id).copied()
                };
                match owner {
                    None => {
                        return Err(format!(
                            "unknown network object {} for RPC owner target",
                            call.net_id
                        ))
                    }
                    Some(ClientId::SERVER) => self.deliver_local(ClientId::SERVER, call, target),
                    Some(owner) => {
                        let message = NetworkMessage::Rpc {
                            call,
                            target,
                            sender: ClientId::SERVER,
                        };
                        self.transmit(owner, message);
                    }
                }
            }
        }
        Ok(())
    }

    /// Client helper: sends an explicit transform update for `net_id` to the server. The
    /// server applies it only if this client owns the object. Also updates the delta baseline.
    pub fn send_transform(
        &mut self,
        net_id: u32,
        position: Vec3,
        rotation: Quat,
        scale: Vec3,
    ) -> Result<(), String> {
        if self.role != NetworkRole::Client {
            return Err("only clients send transform updates".to_string());
        }
        if !self.connected {
            return Err("client is not connected".to_string());
        }
        let state = TransformSnapshot {
            net_id,
            position,
            rotation,
            scale,
        };
        if !state.is_finite() || state.rotation.magnitude() <= 1e-6 {
            return Err("transform update contains invalid values".to_string());
        }
        self.last_sent.insert(net_id, state);
        self.transmit(ClientId::SERVER, NetworkMessage::ClientTransform { state });
        Ok(())
    }

    /// Sends an arbitrary protocol message through the transport. Clients may only send
    /// to the server. `Custom` messages arrive in the peer's inbox.
    pub fn send_message(&mut self, to: ClientId, message: NetworkMessage) -> Result<(), String> {
        if self.role == NetworkRole::Offline || self.transport.is_none() {
            return Err("networking is not started".to_string());
        }
        if self.role == NetworkRole::Client {
            if !self.connected {
                return Err("client is not connected".to_string());
            }
            if to != ClientId::SERVER {
                return Err("clients can only send messages to the server".to_string());
            }
        }
        let payload = serde_json::to_vec(&message)
            .map_err(|error| format!("failed to encode message: {error}"))?;
        let packet = NetworkPacket::new(self.sender_id(), to, payload);
        let result = match self.transport.as_mut() {
            Some(transport) => transport.send(to, packet),
            None => Err("networking is not started".to_string()),
        };
        match result {
            Ok(()) => {
                self.packets_sent += 1;
                Ok(())
            }
            Err(error) => {
                let text = format!("send to {to} failed: {error}");
                self.events.push(NetworkEvent::Warning(text.clone()));
                Err(text)
            }
        }
    }
}
