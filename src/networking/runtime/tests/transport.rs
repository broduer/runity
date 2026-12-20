//! Memory transport and start/stop edge-case tests.

use super::*;
use crate::networking::transport::{MemoryHub, NetworkPacket, Transport};

#[test]
fn memory_hub_transport_behaviour() {
    let hub = MemoryHub::new();
    assert!(hub.connected_clients().is_empty());
    let mut server = hub.server_transport();
    assert_eq!(server.endpoint(), ClientId::SERVER);
    assert!(server.is_connected());
    let (c1_id, mut c1) = hub.client_transport();
    let (c2_id, mut c2) = hub.client_transport();
    assert_eq!(c1_id, ClientId::new(1));
    assert_eq!(c2_id, ClientId::new(2));
    assert_eq!(hub.connected_clients(), vec![c1_id, c2_id]);
    assert_eq!(hub.pending_count(ClientId::SERVER), 0);
    assert!(hub.connect_client_with_id(ClientId::SERVER).is_err());
    assert!(hub.connect_client_with_id(c1_id).is_err());

    let packet = NetworkPacket::new(
        ClientId::SERVER,
        ClientId::SERVER,
        br#"{"hello":1}"#.to_vec(),
    );
    c1.send(ClientId::SERVER, packet.clone()).unwrap();
    assert_eq!(hub.pending_count(ClientId::SERVER), 1);
    let got = server.recv();
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].from, c1_id, "transport authenticates the sender");
    assert_eq!(got[0].payload, packet.payload);
    assert!(server.recv().is_empty());
    assert_eq!(server.hub().connected_clients(), vec![c1_id, c2_id]);

    assert!(
        c1.send(ClientId::new(99), packet.clone()).is_err(),
        "unknown recipient"
    );
    server
        .send(
            c2_id,
            NetworkPacket::new(ClientId::SERVER, c2_id, b"x".to_vec()),
        )
        .unwrap();
    assert!(c1.recv().is_empty());
    let got2 = c2.recv();
    assert_eq!(got2.len(), 1);
    assert_eq!(got2[0].from, ClientId::SERVER);

    let mut boxed: Box<dyn Transport> = Box::new(hub.server_transport());
    boxed
        .send(
            c1_id,
            NetworkPacket::new(ClientId::SERVER, c1_id, b"y".to_vec()),
        )
        .unwrap();
    assert_eq!(c1.recv().len(), 1);

    drop(c2);
    assert!(
        !hub.is_connected(c2_id),
        "dropping a client transport removes the endpoint"
    );
    assert_eq!(hub.connected_clients(), vec![c1_id]);
    c1.disconnect().unwrap();
    assert!(!c1.is_connected());
    assert!(c1.send(ClientId::SERVER, packet).is_err());
    assert!(c1.recv().is_empty());
    assert!(hub.connected_clients().is_empty());
    assert!(server.is_connected());
}

#[test]
fn start_stop_and_custom_messages_are_safe() {
    let hub = MemoryHub::new();
    let mut scene = Scene::new("solo");
    let mut rt = NetworkRuntime::new();
    assert_eq!(rt.role, NetworkRole::Offline);
    let _ = step_network(&mut scene, &mut rt, 1.0 / 60.0);
    assert!(rt.send_rpc(RpcCall::new("none"), RpcTarget::All).is_err());
    assert!(rt
        .send_message(
            ClientId::SERVER,
            NetworkMessage::Custom {
                kind: "k".into(),
                payload: "p".into()
            }
        )
        .is_err());
    assert!(rt
        .start_with_transport(NetworkRole::Offline, Box::new(hub.server_transport()))
        .is_err());
    rt.stop();
    assert_eq!(rt.role, NetworkRole::Offline);

    // Server + client exchange Custom messages through the inbox; negative dt is safe.
    let mut server_scene = Scene::new("server");
    let mut server = NetworkRuntime::new();
    server.start_server(&hub).unwrap();
    let mut client_scene = Scene::new("client");
    let mut client = NetworkRuntime::new();
    client.start_client(&hub).unwrap();
    let ev = pump(
        &mut [
            (&mut server_scene, &mut server),
            (&mut client_scene, &mut client),
        ],
        3,
    );
    assert!(client.connected);
    let client_id = client.local_client.unwrap();
    assert!(!ev[1].is_empty());
    client
        .send_message(
            ClientId::SERVER,
            NetworkMessage::Custom {
                kind: "chat".into(),
                payload: "hi".into(),
            },
        )
        .unwrap();
    let ev = pump(
        &mut [
            (&mut server_scene, &mut server),
            (&mut client_scene, &mut client),
        ],
        2,
    );
    assert!(ev[0].iter().all(|e| !matches!(e, NetworkEvent::Warning(_))));
    assert!(server.inbox.iter().any(|m| matches!(m, NetworkMessage::Custom { kind, payload } if kind == "chat" && payload == "hi")));
    server
        .send_message(
            client_id,
            NetworkMessage::Custom {
                kind: "chat".into(),
                payload: "yo".into(),
            },
        )
        .unwrap();
    pump(
        &mut [
            (&mut server_scene, &mut server),
            (&mut client_scene, &mut client),
        ],
        2,
    );
    assert!(client.inbox.iter().any(|m| matches!(m, NetworkMessage::Custom { kind, payload } if kind == "chat" && payload == "yo")));
    // Negative, zero and NaN dt never move or break connected state.
    let before = server.tick;
    let _ = step_network(&mut server_scene, &mut server, -1.0);
    let _ = step_network(&mut server_scene, &mut server, 0.0);
    let _ = step_network(&mut server_scene, &mut server, f32::NAN);
    assert_eq!(server.tick, before);
    assert!(server.connected);
    // Server flush snapshot helper validation after stop.
    server.stop();
    assert!(server.flush_snapshot(&server_scene).is_err());
    assert!(server.set_owner(&mut server_scene, 1, client_id).is_err());
}
