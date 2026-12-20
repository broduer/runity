//! Server-side registration, snapshots, ownership and RPC routing.

use std::collections::BTreeSet;

use crate::core::{Entity, Scene};
use crate::networking::transport::ClientId;

use super::components::{NetworkIdentity, NetworkTransform};
use super::events::NetworkEvent;
use super::types::{NetworkMessage, RpcCall, RpcTarget, TransformSnapshot};
use super::{apply_state_to_scene, spawn_message, NetworkRuntime};

impl NetworkRuntime {
    // ---------------------------------------------------------------------------------
    // Server / host
    // ---------------------------------------------------------------------------------

    pub(super) fn step_server(&mut self, scene: &mut Scene, dt: f32) {
        // 1. Remove objects owned by clients that disconnected since the last step.
        let cleanup: Vec<ClientId> = self.pending_cleanup.drain(..).collect();
        for client in cleanup {
            let owned: Vec<(u32, Entity, bool)> = self
                .net_entities
                .iter()
                .filter_map(|(net_id, entity)| {
                    let obj = scene.get(*entity)?;
                    let identity = obj.get::<NetworkIdentity>()?;
                    if identity.owner == client {
                        Some((*net_id, *entity, self.server_only_nets.contains(net_id)))
                    } else {
                        None
                    }
                })
                .collect();
            let recipients: Vec<ClientId> = self.clients.keys().copied().collect();
            for (net_id, entity, hidden) in owned {
                self.net_entities.remove(&net_id);
                self.entity_nets.remove(&entity);
                self.owners.remove(&net_id);
                self.last_sent.remove(&net_id);
                self.server_only_nets.remove(&net_id);
                scene.destroy(entity);
                if !hidden {
                    for recipient in &recipients {
                        self.transmit(*recipient, NetworkMessage::Despawn { net_id });
                    }
                }
                self.events.push(NetworkEvent::Despawned { net_id, entity });
            }
        }

        // 2. Handle queued client messages.
        let pending: Vec<(ClientId, NetworkMessage)> = self.pending.drain(..).collect();
        for (sender, message) in pending {
            match message {
                NetworkMessage::ClientTransform { state } => {
                    self.server_apply_client_transform(scene, sender, state)
                }
                NetworkMessage::Rpc { call, target, .. } => {
                    self.server_route_rpc(sender, call, target)
                }
                NetworkMessage::Ping { time } => {
                    self.transmit(sender, NetworkMessage::Pong { time })
                }
                NetworkMessage::Custom { .. } => self.inbox.push(message),
                _ => self.events.push(NetworkEvent::Warning(format!(
                    "unexpected message from client {sender}"
                ))),
            }
        }

        // 3. Register new NetworkIdentity objects and detect objects removed from the scene.
        let mut active: Vec<(Entity, NetworkIdentity)> = Vec::new();
        scene.walk(|entity, obj| {
            if scene.is_active(entity) {
                if let Some(identity) = obj.get::<NetworkIdentity>() {
                    active.push((entity, identity.clone()));
                }
            }
        });
        let existing: Vec<(u32, Entity)> = self
            .net_entities
            .iter()
            .map(|(net_id, entity)| (*net_id, *entity))
            .collect();
        let recipients: Vec<ClientId> = self.clients.keys().copied().collect();
        for (net_id, entity) in existing {
            let still_registered = scene
                .get(entity)
                .map(|obj| obj.get::<NetworkIdentity>().is_some())
                .unwrap_or(false);
            if !still_registered {
                let hidden = self.server_only_nets.remove(&net_id);
                self.net_entities.remove(&net_id);
                self.entity_nets.remove(&entity);
                self.owners.remove(&net_id);
                self.last_sent.remove(&net_id);
                if !hidden {
                    for recipient in &recipients {
                        self.transmit(*recipient, NetworkMessage::Despawn { net_id });
                    }
                }
                self.events.push(NetworkEvent::Despawned { net_id, entity });
            }
        }

        let mut newly_spawned: Vec<u32> = Vec::new();
        let mut owner_changes: Vec<(u32, ClientId)> = Vec::new();
        for (entity, identity) in active {
            let net_id = match self.entity_nets.get(&entity).copied() {
                Some(existing_id) => existing_id,
                None => {
                    let candidate = identity.net_id;
                    if candidate != 0 && !self.net_entities.contains_key(&candidate) {
                        candidate
                    } else {
                        self.alloc_net_id()
                    }
                }
            };
            if let Some(obj) = scene.get_mut(entity) {
                if let Some(component) = obj.get_mut::<NetworkIdentity>() {
                    if component.net_id != net_id {
                        component.net_id = net_id;
                    }
                }
            }
            if identity.server_only {
                self.server_only_nets.insert(net_id);
            } else {
                self.server_only_nets.remove(&net_id);
            }
            if !self.net_entities.contains_key(&net_id) {
                self.net_entities.insert(net_id, entity);
                self.entity_nets.insert(entity, net_id);
                self.owners.insert(net_id, identity.owner);
                let state = TransformSnapshot::from_scene(scene, net_id, entity);
                if state.is_finite() {
                    self.last_sent.insert(net_id, state);
                }
                newly_spawned.push(net_id);
                self.events.push(NetworkEvent::Spawned {
                    net_id,
                    entity,
                    owner: identity.owner,
                    prefab: identity.prefab.clone(),
                });
            } else {
                let old_owner = self.owners.get(&net_id).copied().unwrap_or(identity.owner);
                if old_owner != identity.owner {
                    self.owners.insert(net_id, identity.owner);
                    owner_changes.push((net_id, identity.owner));
                    self.events.push(NetworkEvent::OwnershipChanged {
                        net_id,
                        owner: identity.owner,
                    });
                }
            }
        }

        // 4. Initial state for newly joined clients, then broadcasts of new spawns/ownership.
        let initializing: Vec<ClientId> = self.pending_initial.drain(..).collect();
        let init_set: BTreeSet<ClientId> = initializing.iter().copied().collect();
        let current: Vec<(u32, Entity)> = self
            .net_entities
            .iter()
            .map(|(net_id, entity)| (*net_id, *entity))
            .collect();
        for client in &initializing {
            if !self.clients.contains_key(client) {
                continue;
            }
            for (net_id, entity) in &current {
                if self.server_only_nets.contains(net_id) {
                    continue;
                }
                if let Some(message) = spawn_message(scene, *net_id, *entity) {
                    self.transmit(*client, message);
                }
            }
        }
        let joined: Vec<ClientId> = self.clients.keys().copied().collect();
        for net_id in &newly_spawned {
            if self.server_only_nets.contains(net_id) {
                continue;
            }
            let Some(&entity) = self.net_entities.get(net_id) else {
                continue;
            };
            if let Some(message) = spawn_message(scene, *net_id, entity) {
                for client in joined.iter().filter(|client| !init_set.contains(*client)) {
                    self.transmit(*client, message.clone());
                }
            }
        }
        for (net_id, owner) in &owner_changes {
            if self.server_only_nets.contains(net_id) {
                continue;
            }
            let message = NetworkMessage::Ownership {
                net_id: *net_id,
                owner: *owner,
            };
            for client in joined.iter().filter(|client| !init_set.contains(*client)) {
                self.transmit(*client, message.clone());
            }
        }

        // 5. Snapshot accumulation (bounded work per step).
        if dt > 0.0 {
            let rate = if self.manager.tick_rate.is_finite() && self.manager.tick_rate > 0.0 {
                self.manager.tick_rate
            } else {
                20.0
            };
            let interval = 1.0 / rate;
            self.accumulator += dt.min(0.25);
            let mut sent = 0;
            while self.accumulator + 1e-9 >= interval && sent < 4 {
                self.accumulator -= interval;
                self.send_snapshot_internal(scene);
                sent += 1;
            }
            if self.accumulator >= interval {
                // Drop excess time instead of spiralling on a huge dt.
                self.accumulator = 0.0;
            }
        }
    }

    fn send_snapshot_internal(&mut self, scene: &Scene) {
        self.tick = self.tick.wrapping_add(1);
        let joined: Vec<ClientId> = self.clients.keys().copied().collect();
        if joined.is_empty() {
            return;
        }
        let mut transforms: Vec<TransformSnapshot> = Vec::new();
        for (net_id, entity) in &self.net_entities {
            if self.server_only_nets.contains(net_id) {
                continue;
            }
            let Some(obj) = scene.get(*entity) else {
                continue;
            };
            let Some(cfg) = obj.get::<NetworkTransform>() else {
                continue;
            };
            if !cfg.enabled {
                continue;
            }
            let state = TransformSnapshot::from_scene(scene, *net_id, *entity);
            if state.is_finite() {
                transforms.push(state);
            }
        }
        let message = NetworkMessage::Snapshot {
            tick: self.tick,
            transforms,
        };
        for client in joined {
            self.transmit(client, message.clone());
        }
    }

    /// Server/host helper: broadcasts a snapshot immediately and advances the tick.
    pub fn flush_snapshot(&mut self, scene: &Scene) -> Result<(), String> {
        if !self.role.is_server() {
            return Err("only a server or host can flush snapshots".to_string());
        }
        if self.transport.is_none() {
            return Err("networking is not started".to_string());
        }
        self.send_snapshot_internal(scene);
        Ok(())
    }

    /// Server/host helper: changes the owner of a networked object and tells clients.
    pub fn set_owner(
        &mut self,
        scene: &mut Scene,
        net_id: u32,
        owner: ClientId,
    ) -> Result<(), String> {
        if !self.role.is_server() {
            return Err("only a server or host can change ownership".to_string());
        }
        let Some(&entity) = self.net_entities.get(&net_id) else {
            return Err(format!("unknown network object {net_id}"));
        };
        let server_only = match scene
            .get_mut(entity)
            .and_then(|obj| obj.get_mut::<NetworkIdentity>())
        {
            Some(identity) => {
                identity.owner = owner;
                identity.server_only
            }
            None => return Err(format!("network object {net_id} has no NetworkIdentity")),
        };
        self.owners.insert(net_id, owner);
        self.events
            .push(NetworkEvent::OwnershipChanged { net_id, owner });
        if !server_only {
            let message = NetworkMessage::Ownership { net_id, owner };
            let joined: Vec<ClientId> = self.clients.keys().copied().collect();
            for client in joined {
                self.transmit(client, message.clone());
            }
        }
        Ok(())
    }

    fn server_apply_client_transform(
        &mut self,
        scene: &mut Scene,
        sender: ClientId,
        state: TransformSnapshot,
    ) {
        if !state.is_finite() || state.rotation.magnitude() <= 1e-6 {
            self.events.push(NetworkEvent::Warning(format!(
                "ignored non-finite transform update for net id {}",
                state.net_id
            )));
            return;
        }
        let Some(&entity) = self.net_entities.get(&state.net_id) else {
            self.events.push(NetworkEvent::Warning(format!(
                "ignored transform update for unknown net id {}",
                state.net_id
            )));
            return;
        };
        let Some(obj) = scene.get(entity) else {
            self.events.push(NetworkEvent::Warning(format!(
                "network object {} is missing from the scene",
                state.net_id
            )));
            return;
        };
        let Some(identity) = obj.get::<NetworkIdentity>() else {
            self.events.push(NetworkEvent::Warning(format!(
                "network object {} has no NetworkIdentity",
                state.net_id
            )));
            return;
        };
        let owner = identity.owner;
        let cfg = obj.get::<NetworkTransform>().cloned();
        if owner != sender {
            self.events.push(NetworkEvent::TransformRejected {
                net_id: state.net_id,
                sender,
            });
            return;
        }
        let Some(cfg) = cfg else { return };
        if !cfg.enabled {
            return;
        }
        apply_state_to_scene(scene, entity, &state, &cfg, 0.0);
        let actual = TransformSnapshot::from_scene(scene, state.net_id, entity);
        self.last_sent.insert(state.net_id, actual);
        self.events.push(NetworkEvent::TransformApplied {
            net_id: state.net_id,
            entity,
        });
    }

    fn server_route_rpc(&mut self, sender: ClientId, call: RpcCall, target: RpcTarget) {
        let joined: Vec<ClientId> = self.clients.keys().copied().collect();
        match target {
            RpcTarget::Server => self.deliver_local(sender, call, target),
            RpcTarget::All => {
                self.deliver_local(sender, call.clone(), target);
                let message = NetworkMessage::Rpc {
                    call,
                    target,
                    sender,
                };
                for client in joined {
                    self.transmit(client, message.clone());
                }
            }
            RpcTarget::Others => {
                let message = NetworkMessage::Rpc {
                    call,
                    target,
                    sender,
                };
                for client in joined {
                    if client != sender {
                        self.transmit(client, message.clone());
                    }
                }
            }
            RpcTarget::Owner => {
                let owner = if call.net_id == 0 {
                    Some(sender)
                } else {
                    self.owners.get(&call.net_id).copied()
                };
                match owner {
                    Some(ClientId::SERVER) => self.deliver_local(sender, call, target),
                    Some(owner) => {
                        let message = NetworkMessage::Rpc {
                            call,
                            target,
                            sender,
                        };
                        self.transmit(owner, message);
                    }
                    None => self.events.push(NetworkEvent::Warning(format!(
                        "RPC '{}' targets unknown network object {}",
                        call.name, call.net_id
                    ))),
                }
            }
        }
    }
}
