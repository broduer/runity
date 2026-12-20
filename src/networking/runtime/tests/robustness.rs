//! Malformed packet and unjoined-client rejection tests.

use super::*;
use crate::networking::transport::{MemoryHub, NetworkPacket, Transport};

#[test]
fn malformed_packets_are_ignored_and_unjoined_clients_rejected() {
    let hub = MemoryHub::new();
    let mut server_scene = Scene::new("server");
    let mut rs = NetworkRuntime::new();
    rs.start_server(&hub).unwrap();
    let mut b_scene = Scene::new("b");
    let mut rb = NetworkRuntime::new();
    rb.start_client(&hub).unwrap();
    let entity = add_net_object(
        &mut server_scene,
        "Cube",
        Vec3::ZERO,
        "cube",
        ClientId::SERVER,
    );
    pump(
        &mut [(&mut server_scene, &mut rs), (&mut b_scene, &mut rb)],
        4,
    );
    let b_id = rb.local_client.unwrap();
    let net_id = rs.net_for_entity(entity).unwrap();
    let _ = rs.take_events();
    let _ = rb.take_events();

    // Malformed packet from the client to the server.
    let packet = NetworkPacket::new(b_id, ClientId::SERVER, b"not-json".to_vec());
    rb.transport
        .as_mut()
        .unwrap()
        .send(ClientId::SERVER, packet)
        .unwrap();
    let ev = tick(&mut server_scene, &mut rs, DT);
    assert!(ev.iter().any(|e| matches!(e, NetworkEvent::Warning(_))));
    assert!(
        rs.clients.contains_key(&b_id),
        "client stays joined after a malformed packet"
    );

    // Malformed packet from the server to the client.
    let packet = NetworkPacket::new(ClientId::SERVER, b_id, b"{broken".to_vec());
    rs.transport.as_mut().unwrap().send(b_id, packet).unwrap();
    let ev = tick(&mut b_scene, &mut rb, DT);
    assert!(ev.iter().any(|e| matches!(e, NetworkEvent::Warning(_))));
    assert!(rb.connected);

    // Valid traffic still works after malformed packets.
    rb.send_rpc(RpcCall::new("StillAlive"), RpcTarget::Server)
        .unwrap();
    let ev = pump(
        &mut [(&mut server_scene, &mut rs), (&mut b_scene, &mut rb)],
        2,
    );
    assert!(has_rpc(&ev[0], "StillAlive"));

    // A client that has not joined cannot inject transform updates.
    let (raw_id, mut raw) = hub.client_transport();
    let state = TransformSnapshot {
        net_id,
        position: Vec3::new(99.0, 0.0, 0.0),
        rotation: Quat::IDENTITY,
        scale: Vec3::ONE,
    };
    let payload = serde_json::to_vec(&NetworkMessage::ClientTransform { state }).unwrap();
    raw.send(
        ClientId::SERVER,
        NetworkPacket::new(raw_id, ClientId::SERVER, payload),
    )
    .unwrap();
    let ev = tick(&mut server_scene, &mut rs, DT);
    assert!(ev
        .iter()
        .any(|e| matches!(e, NetworkEvent::Warning(message) if message.contains("unjoined"))));
    assert!(
        server_scene.position(entity).x.abs() < 1e-3,
        "unjoined client update must not apply"
    );

    // A joined non-owner using a forged protocol message is rejected too.
    let state = TransformSnapshot {
        net_id,
        position: Vec3::new(42.0, 0.0, 0.0),
        rotation: Quat::IDENTITY,
        scale: Vec3::ONE,
    };
    let payload = serde_json::to_vec(&NetworkMessage::ClientTransform { state }).unwrap();
    rb.transport
        .as_mut()
        .unwrap()
        .send(
            ClientId::SERVER,
            NetworkPacket::new(b_id, ClientId::SERVER, payload),
        )
        .unwrap();
    let ev = tick(&mut server_scene, &mut rs, DT);
    assert!(ev
        .iter()
        .any(|e| matches!(e, NetworkEvent::TransformRejected { sender, .. } if *sender == b_id)));
    assert!(server_scene.position(entity).x.abs() < 1e-3);
    assert!(rs.clients.contains_key(&b_id));
}
