//! Connection lifecycle, host mode, disconnects and server capacity tests.

use super::*;
use crate::networking::transport::MemoryHub;

#[test]
fn clients_connect_and_receive_snapshots() {
    let hub = MemoryHub::new();
    let mut server_scene = Scene::new("server");
    let entity = add_net_object(
        &mut server_scene,
        "Cube",
        Vec3::new(1.0, 2.0, 3.0),
        "cube",
        ClientId::SERVER,
    );
    let mut rs = NetworkRuntime::new();
    rs.start_server(&hub).unwrap();
    let mut b_scene = Scene::new("client-b");
    let mut rb = NetworkRuntime::new();
    rb.start_client_named(&hub, "Bea").unwrap();
    let mut c_scene = Scene::new("client-c");
    let mut rc = NetworkRuntime::new();
    rc.start_client(&hub).unwrap();
    let b_id = rb.local_client.unwrap();
    let c_id = rc.local_client.unwrap();
    assert!(!b_id.is_server() && !c_id.is_server() && b_id != c_id);
    assert!(!rb.connected && !rc.connected);
    assert_eq!(rs.role, NetworkRole::Server);
    assert!(rs.is_server() && rs.connected && rs.local_client.is_none());

    let ev = pump(
        &mut [
            (&mut server_scene, &mut rs),
            (&mut b_scene, &mut rb),
            (&mut c_scene, &mut rc),
        ],
        4,
    );
    assert!(rb.connected && rc.connected);
    assert!(ev[0].iter().any(|e| matches!(e, NetworkEvent::ClientJoined { client, player_name } if *client == b_id && player_name == "Bea")));
    assert!(ev[0]
        .iter()
        .any(|e| matches!(e, NetworkEvent::ClientJoined { client, .. } if *client == c_id)));
    assert!(ev[1]
        .iter()
        .any(|e| matches!(e, NetworkEvent::Connected { client } if *client == b_id)));
    assert_eq!(rs.client_name(b_id), Some("Bea"));
    assert_eq!(rs.clients.len(), 2);

    let net_id = rs
        .net_for_entity(entity)
        .expect("server registered the object");
    assert_eq!(rs.entity_for_net(net_id), Some(entity));
    assert!(ev[0]
        .iter()
        .any(|e| matches!(e, NetworkEvent::Spawned { net_id: n, .. } if *n == net_id)));
    assert!(ev[1]
        .iter()
        .any(|e| matches!(e, NetworkEvent::Spawned { net_id: n, .. } if *n == net_id)));
    assert!(
        ev[1].iter().any(|e| matches!(e, NetworkEvent::Warning(_))),
        "unregistered prefab falls back with a warning"
    );
    let b_entity = rb.entity_for_net(net_id).unwrap();
    let c_entity = rc.entity_for_net(net_id).unwrap();
    assert_eq!(rb.net_for_entity(b_entity), Some(net_id));
    assert_eq!(b_scene.get(b_entity).unwrap().name, "cube");
    assert!((b_scene.position(b_entity) - Vec3::new(1.0, 2.0, 3.0)).magnitude() < 1e-4);

    // Server moves, rotates and scales the object; both clients receive the replicated transform.
    server_scene.set_position(entity, Vec3::new(4.0, -1.0, 2.5));
    let target_rotation = Quat::from_euler(Vec3::new(0.0, 90.0, 0.0));
    server_scene.set_rotation(entity, target_rotation);
    server_scene.set_scale(entity, Vec3::new(2.0, 2.0, 2.0));
    let ev = pump(
        &mut [
            (&mut server_scene, &mut rs),
            (&mut b_scene, &mut rb),
            (&mut c_scene, &mut rc),
        ],
        6,
    );
    assert!(
        ev[0]
            .iter()
            .all(|e| !matches!(e, NetworkEvent::TransformRejected { .. })),
        "client echo must not be rejected"
    );
    for (scene, replicated) in [(&b_scene, b_entity), (&c_scene, c_entity)] {
        let position = scene.position(replicated);
        assert!(
            (position - Vec3::new(4.0, -1.0, 2.5)).magnitude() < 1e-3,
            "replicated position {position:?}"
        );
        let angle = scene.rotation(replicated).angle(target_rotation);
        assert!(angle < 0.2, "replicated rotation off by {angle} degrees");
        let scale = scene.scale(replicated);
        assert!(
            (scale - Vec3::new(2.0, 2.0, 2.0)).magnitude() < 1e-3,
            "replicated scale {scale:?}"
        );
    }
    assert!(ev[1]
        .iter()
        .any(|e| matches!(e, NetworkEvent::TransformApplied { net_id: n, .. } if *n == net_id)));
    assert!(rs.tick >= 2);
}

#[test]
fn disconnect_cleanup_and_server_shutdown() {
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
    let owned = add_net_object(&mut server_scene, "PlayerB", Vec3::ZERO, "player", b_id);
    let shared = add_net_object(
        &mut server_scene,
        "Shared",
        Vec3::new(2.0, 0.0, 0.0),
        "shared",
        ClientId::SERVER,
    );
    pump(
        &mut [
            (&mut server_scene, &mut rs),
            (&mut b_scene, &mut rb),
            (&mut c_scene, &mut rc),
        ],
        4,
    );
    let owned_net = rs.net_for_entity(owned).unwrap();
    let shared_net = rs.net_for_entity(shared).unwrap();
    let c_owned = rc.entity_for_net(owned_net).unwrap();
    let c_shared = rc.entity_for_net(shared_net).unwrap();
    assert!(rc.entity_for_net(owned_net).is_some());

    rb.stop();
    assert_eq!(rb.role, NetworkRole::Offline);
    assert!(!rb.connected && rb.transport.is_none());
    let ev = pump(
        &mut [(&mut server_scene, &mut rs), (&mut c_scene, &mut rc)],
        4,
    );
    assert!(ev[0]
        .iter()
        .any(|e| matches!(e, NetworkEvent::ClientLeft { client } if *client == b_id)));
    assert!(!rs.clients.contains_key(&b_id));
    assert!(
        server_scene.get(owned).is_none(),
        "objects owned by the disconnected client are destroyed"
    );
    assert!(rs.entity_for_net(owned_net).is_none());
    assert!(ev[1]
        .iter()
        .any(|e| matches!(e, NetworkEvent::Despawned { net_id, .. } if *net_id == owned_net)));
    assert!(rc.entity_for_net(owned_net).is_none());
    assert!(c_scene.get(c_owned).is_none());
    assert!(rc.entity_for_net(shared_net).is_some());

    // The remaining client still syncs server-owned objects.
    server_scene.set_position(shared, Vec3::new(6.0, 0.0, 0.0));
    let ev = pump(
        &mut [(&mut server_scene, &mut rs), (&mut c_scene, &mut rc)],
        6,
    );
    assert!(ev[1]
        .iter()
        .all(|e| !matches!(e, NetworkEvent::Disconnected { .. })));
    assert!((c_scene.position(c_shared).x - 6.0).abs() < 1e-3);

    // Server stops: remaining clients are notified.
    rs.stop();
    assert_eq!(rs.role, NetworkRole::Offline);
    let ev = tick(&mut c_scene, &mut rc, DT);
    assert!(ev.iter().any(
        |e| matches!(e, NetworkEvent::Disconnected { client, .. } if *client == ClientId::SERVER)
    ));
    assert!(!rc.connected);
}

#[test]
fn host_role_and_full_server_rejection() {
    // A full server rejects the join request.
    let hub = MemoryHub::new();
    let mut full_scene = Scene::new("full");
    let mut rs = NetworkRuntime::new();
    rs.manager.max_clients = 0;
    rs.start_server(&hub).unwrap();
    let mut rejected_scene = Scene::new("rejected");
    let mut rr = NetworkRuntime::new();
    rr.start_client(&hub).unwrap();
    let ev = pump(
        &mut [(&mut full_scene, &mut rs), (&mut rejected_scene, &mut rr)],
        3,
    );
    assert!(!ev[0]
        .iter()
        .any(|e| matches!(e, NetworkEvent::ClientJoined { .. })));
    assert!(ev[1].iter().any(
        |e| matches!(e, NetworkEvent::ConnectionRejected { reason } if reason.contains("full"))
    ));
    assert!(!rr.connected);
    assert_eq!(rr.role, NetworkRole::Client);
    assert!(
        rr.send_rpc(RpcCall::new("x"), RpcTarget::Server).is_err(),
        "not connected"
    );

    // Host is authoritative and also handles its own RPCs and local player.
    let hub = MemoryHub::new();
    let mut host_scene = Scene::new("host");
    let entity = add_net_object(
        &mut host_scene,
        "Flag",
        Vec3::ZERO,
        "flag",
        ClientId::SERVER,
    );
    let mut rh = NetworkRuntime::new();
    rh.start_host(&hub).unwrap();
    assert_eq!(rh.role, NetworkRole::Host);
    assert_eq!(rh.local_client, Some(ClientId::SERVER));
    assert!(
        rh.connected && rh.is_server() && rh.is_client() && rh.is_local_owner(ClientId::SERVER)
    );
    let mut client_scene = Scene::new("client");
    let mut rcl = NetworkRuntime::new();
    rcl.start_client_named(&hub, "Guest").unwrap();
    let client_id = rcl.local_client.unwrap();
    let ev = pump(
        &mut [(&mut host_scene, &mut rh), (&mut client_scene, &mut rcl)],
        4,
    );
    assert!(ev[0].iter().any(|e| matches!(e, NetworkEvent::ClientJoined { client, player_name } if *client == client_id && player_name == "Guest")));
    assert!(rcl.connected);
    let net_id = rh.net_for_entity(entity).unwrap();
    let client_entity = rcl.entity_for_net(net_id).expect("host replicated object");
    host_scene.set_position(entity, Vec3::new(0.0, 3.0, 0.0));
    let ev = pump(
        &mut [(&mut host_scene, &mut rh), (&mut client_scene, &mut rcl)],
        6,
    );
    assert!((client_scene.position(client_entity).y - 3.0).abs() < 1e-3);
    assert!(ev[0]
        .iter()
        .all(|e| !matches!(e, NetworkEvent::TransformRejected { .. })));

    rh.send_rpc(RpcCall::on(net_id, "HostCall"), RpcTarget::All)
        .unwrap();
    let ev = pump(
        &mut [(&mut host_scene, &mut rh), (&mut client_scene, &mut rcl)],
        3,
    );
    assert!(has_rpc(&ev[0], "HostCall"), "host handles its own All RPC");
    assert!(has_rpc(&ev[1], "HostCall"), "client receives the host RPC");

    rcl.send_rpc(RpcCall::new("ToHost"), RpcTarget::Server)
        .unwrap();
    let ev = pump(
        &mut [(&mut host_scene, &mut rh), (&mut client_scene, &mut rcl)],
        3,
    );
    assert!(ev[0].iter().any(|e| matches!(e, NetworkEvent::RpcReceived { sender, call, target: RpcTarget::Server } if *sender == client_id && call.name == "ToHost")));

    // The client cannot move server-owned objects on a host.
    client_scene.set_position(client_entity, Vec3::new(30.0, 0.0, 0.0));
    let ev = pump(
        &mut [(&mut host_scene, &mut rh), (&mut client_scene, &mut rcl)],
        8,
    );
    assert!(ev[0].iter().any(
        |e| matches!(e, NetworkEvent::TransformRejected { sender, .. } if *sender == client_id)
    ));
    assert!(
        host_scene.position(entity).x.abs() < 1e-3
            && (host_scene.position(entity).y - 3.0).abs() < 1e-3
    );
    assert!((client_scene.position(client_entity).x).abs() < 1e-3);
}
