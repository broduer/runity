//! Spawn, despawn, ownership, channel flags and serialization tests.

use super::*;
use crate::core::Prefab;
use crate::networking::transport::{MemoryHub, NetworkPacket};
use serde_json::json;

#[test]
fn dynamic_spawn_from_prefab_and_despawn() {
    let prefab = crate_prefab();
    let hub = MemoryHub::new();
    let mut server_scene = Scene::new("server");
    let mut rs = NetworkRuntime::new();
    rs.manager.register_prefab("crate", prefab.clone());
    rs.start_server(&hub).unwrap();
    let mut b_scene = Scene::new("client");
    let mut rb = NetworkRuntime::new();
    rb.manager.register_prefab("crate", prefab.clone());
    rb.start_client(&hub).unwrap();
    pump(
        &mut [(&mut server_scene, &mut rs), (&mut b_scene, &mut rb)],
        3,
    );
    assert!(rb.connected);

    let root = rs
        .manager
        .prefabs
        .get("crate")
        .unwrap()
        .instantiate(&mut server_scene)
        .unwrap();
    server_scene.set_position(root, Vec3::new(3.0, 0.5, -2.0));
    let ev = pump(
        &mut [(&mut server_scene, &mut rs), (&mut b_scene, &mut rb)],
        4,
    );
    let net_id = rs.net_for_entity(root).expect("dynamic object registered");
    let (b_entity, spawned_prefab) = ev[1]
        .iter()
        .find_map(|e| match e {
            NetworkEvent::Spawned {
                net_id: n,
                entity,
                prefab,
                ..
            } if *n == net_id => Some((*entity, prefab.clone())),
            _ => None,
        })
        .expect("client spawn event");
    assert_eq!(spawned_prefab, "crate");
    assert_eq!(rb.entity_for_net(net_id), Some(b_entity));
    assert_eq!(rb.net_for_entity(b_entity), Some(net_id));
    assert!((b_scene.position(b_entity) - Vec3::new(3.0, 0.5, -2.0)).magnitude() < 1e-4);
    let children: Vec<Entity> = b_scene.children(b_entity).to_vec();
    assert_eq!(
        children.len(),
        1,
        "prefab child should be instantiated on the client"
    );
    assert_eq!(b_scene.get(children[0]).unwrap().name, "Lid");
    assert!((b_scene.position(children[0]) - Vec3::new(3.0, 1.1, -2.0)).magnitude() < 1e-4);
    assert!(
        b_scene
            .get(b_entity)
            .unwrap()
            .get::<NetworkIdentity>()
            .unwrap()
            .net_id
            == net_id
    );

    // Server destroys the object; the client removes its copy.
    assert!(server_scene.destroy(root));
    let ev = pump(
        &mut [(&mut server_scene, &mut rs), (&mut b_scene, &mut rb)],
        3,
    );
    assert!(ev[0]
        .iter()
        .any(|e| matches!(e, NetworkEvent::Despawned { net_id: n, .. } if *n == net_id)));
    assert!(ev[1].iter().any(|e| matches!(e, NetworkEvent::Despawned { net_id: n, entity } if *n == net_id && *entity == b_entity)));
    assert!(rb.entity_for_net(net_id).is_none());
    assert!(rb.net_for_entity(b_entity).is_none());
    assert!(b_scene.get(b_entity).is_none());
    assert!(server_scene.get(root).is_none());
}

#[test]
fn ownership_accepts_owner_updates_and_rejects_others() {
    let hub = MemoryHub::new();
    let mut server_scene = Scene::new("server");
    let mut rs = NetworkRuntime::new();
    rs.start_server(&hub).unwrap();
    let mut b_scene = Scene::new("b");
    let mut rb = NetworkRuntime::new();
    rb.start_client(&hub).unwrap();
    let mut c_scene = Scene::new("c");
    let mut rc = NetworkRuntime::new();
    rc.start_client(&hub).unwrap();
    let b_id = rb.local_client.unwrap();
    let c_id = rc.local_client.unwrap();
    let entity = add_net_object(&mut server_scene, "Player", Vec3::ZERO, "player", b_id);
    pump(
        &mut [
            (&mut server_scene, &mut rs),
            (&mut b_scene, &mut rb),
            (&mut c_scene, &mut rc),
        ],
        4,
    );
    let net_id = rs.net_for_entity(entity).unwrap();
    let b_entity = rb.entity_for_net(net_id).unwrap();
    let c_entity = rc.entity_for_net(net_id).unwrap();
    {
        let b_identity = b_scene
            .get(b_entity)
            .unwrap()
            .get::<NetworkIdentity>()
            .unwrap();
        assert_eq!(b_identity.owner, b_id);
        assert!(b_identity.is_local_player);
        let c_identity = c_scene
            .get(c_entity)
            .unwrap()
            .get::<NetworkIdentity>()
            .unwrap();
        assert_eq!(c_identity.owner, b_id);
        assert!(!c_identity.is_local_player);
    }

    // The owner moves its object: the client delta is accepted and replicated to the other client.
    b_scene.set_position(b_entity, Vec3::new(5.0, 0.0, 0.0));
    let ev = pump(
        &mut [
            (&mut server_scene, &mut rs),
            (&mut b_scene, &mut rb),
            (&mut c_scene, &mut rc),
        ],
        8,
    );
    assert!(ev[0]
        .iter()
        .any(|e| matches!(e, NetworkEvent::TransformApplied { net_id: n, .. } if *n == net_id)));
    assert!(ev[0]
        .iter()
        .all(|e| !matches!(e, NetworkEvent::TransformRejected { .. })));
    assert!(
        (server_scene.position(entity).x - 5.0).abs() < 1e-3,
        "server accepted owner update"
    );
    assert!(
        (c_scene.position(c_entity).x - 5.0).abs() < 1e-3,
        "other client sees owner update"
    );
    assert!((b_scene.position(b_entity).x - 5.0).abs() < 1e-3);

    // A non-owner attempts to move the object: rejected, authoritative state restored.
    c_scene.set_position(c_entity, Vec3::new(-7.0, 0.0, 0.0));
    let ev = pump(
        &mut [
            (&mut server_scene, &mut rs),
            (&mut b_scene, &mut rb),
            (&mut c_scene, &mut rc),
        ],
        8,
    );
    assert!(ev[0]
        .iter()
        .any(|e| matches!(e, NetworkEvent::TransformRejected { net_id: n, sender } if *n == net_id && *sender == c_id)));
    assert!(
        (server_scene.position(entity).x - 5.0).abs() < 1e-3,
        "server must reject non-owner update"
    );
    assert!((b_scene.position(b_entity).x - 5.0).abs() < 1e-3);
    assert!(
        (c_scene.position(c_entity).x - 5.0).abs() < 1e-3,
        "rejecting client is restored by snapshots"
    );
    assert_eq!(
        c_scene
            .get(c_entity)
            .unwrap()
            .get::<NetworkIdentity>()
            .unwrap()
            .owner,
        b_id
    );
}

#[test]
fn network_transform_flags_control_replicated_channels() {
    let mut template = Scene::new("template");
    let root = template.create_game_object("Flagger");
    template
        .get_mut(root)
        .unwrap()
        .add(NetworkIdentity::new("flagger"));
    template
        .get_mut(root)
        .unwrap()
        .add(NetworkTransform::default().with_sync(true, false, true));
    let prefab = Prefab::from_scene(&template, root, "flagger").unwrap();
    let hub = MemoryHub::new();
    let mut server_scene = Scene::new("s");
    let mut rs = NetworkRuntime::new();
    rs.manager.register_prefab("flagger", prefab.clone());
    rs.start_server(&hub).unwrap();
    let mut client_scene = Scene::new("c");
    let mut rc = NetworkRuntime::new();
    rc.manager.register_prefab("flagger", prefab.clone());
    rc.start_client(&hub).unwrap();
    let server_entity = rs
        .manager
        .prefabs
        .get("flagger")
        .unwrap()
        .instantiate(&mut server_scene)
        .unwrap();
    server_scene.set_rotation(server_entity, Quat::from_euler(Vec3::new(0.0, 120.0, 0.0)));
    pump(
        &mut [(&mut server_scene, &mut rs), (&mut client_scene, &mut rc)],
        4,
    );
    let net_id = rs.net_for_entity(server_entity).unwrap();
    let client_entity = rc.entity_for_net(net_id).unwrap();
    let angle = client_scene.rotation(client_entity).angle(Quat::IDENTITY);
    assert!(
        angle < 0.5,
        "rotation must not replicate when sync_rotation is false, got {angle}"
    );
    server_scene.set_position(server_entity, Vec3::new(2.0, 0.0, 0.0));
    server_scene.set_rotation(server_entity, Quat::from_euler(Vec3::new(0.0, 45.0, 0.0)));
    pump(
        &mut [(&mut server_scene, &mut rs), (&mut client_scene, &mut rc)],
        6,
    );
    assert!(
        (client_scene.position(client_entity).x - 2.0).abs() < 1e-3,
        "position still replicates"
    );
    assert!(client_scene.rotation(client_entity).angle(Quat::IDENTITY) < 0.5);
    let cfg = client_scene
        .get(client_entity)
        .unwrap()
        .get::<NetworkTransform>()
        .unwrap();
    assert!(!cfg.sync_rotation && cfg.sync_position && cfg.sync_scale);
}

#[test]
fn server_only_objects_are_not_replicated() {
    let hub = MemoryHub::new();
    let mut server_scene = Scene::new("server");
    let hidden = server_scene.create_game_object("Secret");
    server_scene
        .get_mut(hidden)
        .unwrap()
        .add(NetworkIdentity::new("secret").with_server_only(true));
    server_scene
        .get_mut(hidden)
        .unwrap()
        .add(NetworkTransform::default());
    let mut rs = NetworkRuntime::new();
    rs.start_server(&hub).unwrap();
    let mut client_scene = Scene::new("client");
    let mut rc = NetworkRuntime::new();
    rc.start_client(&hub).unwrap();
    let ev = pump(
        &mut [(&mut server_scene, &mut rs), (&mut client_scene, &mut rc)],
        4,
    );
    let net_id = rs.net_for_entity(hidden).unwrap();
    assert!(rs.entity_for_net(net_id).is_some());
    assert!(rc.entity_for_net(net_id).is_none());
    assert!(rc.net_entities.is_empty());
    assert!(!ev[1].iter().any(|e| matches!(
        e,
        NetworkEvent::Spawned { .. } | NetworkEvent::TransformApplied { .. }
    )));
    server_scene.set_position(hidden, Vec3::new(7.0, 0.0, 0.0));
    pump(
        &mut [(&mut server_scene, &mut rs), (&mut client_scene, &mut rc)],
        6,
    );
    assert!(rc.net_entities.is_empty());
    // Destroying it must not send a despawn for an object the client never saw.
    server_scene.destroy(hidden);
    let ev = pump(
        &mut [(&mut server_scene, &mut rs), (&mut client_scene, &mut rc)],
        2,
    );
    assert!(ev[0]
        .iter()
        .any(|e| matches!(e, NetworkEvent::Despawned { net_id: n, .. } if *n == net_id)));
    assert!(!ev[1]
        .iter()
        .any(|e| matches!(e, NetworkEvent::Despawned { .. } | NetworkEvent::Warning(_))));
}

#[test]
fn components_round_trip_through_scene_json() {
    let prefab = crate_prefab();
    let mut scene = Scene::new("serialize");
    let root = scene.create_game_object("Root");
    scene.set_position(root, Vec3::new(1.0, 2.0, 3.0));
    {
        let obj = scene.get_mut(root).unwrap();
        obj.add(
            NetworkIdentity::new("crate")
                .with_owner(ClientId::new(7))
                .with_net_id(3)
                .with_local_player(),
        );
        obj.add(
            NetworkTransform::default()
                .with_sync(true, false, true)
                .with_interpolation(0.5),
        );
    }
    let manager_entity = scene.create_game_object("Network");
    let mut manager = NetworkManager::new(NetworkRole::Server)
        .with_tick_rate(30.0)
        .with_max_clients(4)
        .with_prefab("crate", prefab);
    manager.server_port = 9000;
    scene.get_mut(manager_entity).unwrap().add(manager);
    let json = scene.to_json().unwrap();
    let back = Scene::from_json(&json).unwrap();
    let identity = back.get(root).unwrap().get::<NetworkIdentity>().unwrap();
    assert_eq!(identity.net_id, 3);
    assert_eq!(identity.owner, ClientId::new(7));
    assert_eq!(identity.prefab, "crate");
    assert!(identity.is_local_player && !identity.server_only);
    let transform = back.get(root).unwrap().get::<NetworkTransform>().unwrap();
    assert!(
        transform.enabled
            && transform.sync_position
            && !transform.sync_rotation
            && transform.sync_scale
    );
    assert!((transform.interpolation - 0.5).abs() < 1e-6);
    let found = back.find_with_component::<NetworkManager>();
    assert_eq!(found.len(), 1);
    let mgr = back.get(found[0]).unwrap().get::<NetworkManager>().unwrap();
    assert_eq!(mgr.role, NetworkRole::Server);
    assert_eq!(mgr.tick_rate, 30.0);
    assert_eq!(mgr.max_clients, 4);
    assert_eq!(mgr.server_port, 9000);
    assert!(mgr.prefab("crate").is_some());
    // JSON round-trip for messages, RPC calls and invalid interpolation clamping.
    let call = RpcCall::on(3, "Hit").with_arg(json!({"damage": 5}));
    let message = NetworkMessage::Rpc {
        call: call.clone(),
        target: RpcTarget::All,
        sender: ClientId::new(2),
    };
    let encoded = serde_json::to_vec(&message).unwrap();
    let packet = NetworkPacket::new(ClientId::new(2), ClientId::SERVER, encoded);
    assert_eq!(packet.decode::<NetworkMessage>().unwrap(), message);
    let clamped = NetworkTransform::default().with_interpolation(f32::NAN);
    assert_eq!(clamped.interpolation, 0.0);
    assert_eq!(
        NetworkTransform::default()
            .with_interpolation(9.0)
            .interpolation,
        1.0
    );
}
