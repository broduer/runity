//! RPC relay target mode tests.

use super::*;
use crate::networking::transport::MemoryHub;
use serde_json::json;

#[test]
fn rpc_relay_modes() {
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
    let entity = add_net_object(
        &mut server_scene,
        "Relay",
        Vec3::ZERO,
        "relay",
        ClientId::SERVER,
    );
    let mut se = pump(
        &mut [
            (&mut server_scene, &mut rs),
            (&mut b_scene, &mut rb),
            (&mut c_scene, &mut rc),
        ],
        4,
    )[0]
    .clone();
    let net_id = rs.net_for_entity(entity).unwrap();
    let mut be = Vec::new();
    let mut ce = Vec::new();
    clear(&mut se, &mut rs);
    let _ = rb.take_events();
    let _ = rb.take_inbox();
    let _ = rc.take_events();
    let _ = rc.take_inbox();

    // Client -> All: server handles locally and relays to every client, including the sender.
    rb.send_rpc(
        RpcCall::on(net_id, "Shake").with_arg(json!({"power": 3})),
        RpcTarget::All,
    )
    .unwrap();
    let ev = pump(
        &mut [
            (&mut server_scene, &mut rs),
            (&mut b_scene, &mut rb),
            (&mut c_scene, &mut rc),
        ],
        4,
    );
    se.extend(ev[0].clone());
    be.extend(ev[1].clone());
    ce.extend(ev[2].clone());
    assert!(se.iter().any(|e| matches!(e, NetworkEvent::RpcReceived { sender, call, target: RpcTarget::All } if *sender == b_id && call.name == "Shake" && call.args == vec![json!({"power": 3})])));
    assert!(
        has_rpc(&be, "Shake"),
        "sender receives the All broadcast echo"
    );
    assert!(has_rpc(&ce, "Shake"));
    assert!(rs
        .inbox
        .iter()
        .any(|m| matches!(m, NetworkMessage::Rpc { call, .. } if call.name == "Shake")));
    assert!(rb
        .inbox
        .iter()
        .any(|m| matches!(m, NetworkMessage::Rpc { call, .. } if call.name == "Shake")));
    assert!(rc
        .inbox
        .iter()
        .any(|m| matches!(m, NetworkMessage::Rpc { call, .. } if call.name == "Shake")));
    clear(&mut se, &mut rs);
    clear(&mut be, &mut rb);
    clear(&mut ce, &mut rc);

    // Client -> Server: only the server handles it.
    rb.send_rpc(RpcCall::new("Ping1"), RpcTarget::Server)
        .unwrap();
    let ev = pump(
        &mut [
            (&mut server_scene, &mut rs),
            (&mut b_scene, &mut rb),
            (&mut c_scene, &mut rc),
        ],
        4,
    );
    se.extend(ev[0].clone());
    be.extend(ev[1].clone());
    ce.extend(ev[2].clone());
    assert!(se.iter().any(|e| matches!(e, NetworkEvent::RpcReceived { sender, call, target: RpcTarget::Server } if *sender == b_id && call.name == "Ping1")));
    assert!(!has_rpc(&be, "Ping1") && !has_rpc(&ce, "Ping1"));
    assert_eq!(rs.inbox.len(), 1);
    assert!(rb.inbox.is_empty() && rc.inbox.is_empty());
    clear(&mut se, &mut rs);
    clear(&mut be, &mut rb);
    clear(&mut ce, &mut rc);

    // Client -> Others: every other client, not the sender and not the server.
    rb.send_rpc(RpcCall::new("Whisper"), RpcTarget::Others)
        .unwrap();
    let ev = pump(
        &mut [
            (&mut server_scene, &mut rs),
            (&mut b_scene, &mut rb),
            (&mut c_scene, &mut rc),
        ],
        4,
    );
    se.extend(ev[0].clone());
    be.extend(ev[1].clone());
    ce.extend(ev[2].clone());
    assert!(has_rpc(&ce, "Whisper"));
    assert!(!has_rpc(&be, "Whisper"));
    assert!(!has_rpc(&se, "Whisper"));
    assert!(rs.inbox.is_empty() && rb.inbox.is_empty());
    assert_eq!(rc.inbox.len(), 1);
    clear(&mut se, &mut rs);
    clear(&mut be, &mut rb);
    clear(&mut ce, &mut rc);

    // Server -> All: server and every client handle it.
    rs.send_rpc(RpcCall::on(net_id, "Boom"), RpcTarget::All)
        .unwrap();
    let ev = pump(
        &mut [
            (&mut server_scene, &mut rs),
            (&mut b_scene, &mut rb),
            (&mut c_scene, &mut rc),
        ],
        4,
    );
    se.extend(ev[0].clone());
    be.extend(ev[1].clone());
    ce.extend(ev[2].clone());
    assert!(has_rpc(&se, "Boom") && has_rpc(&be, "Boom") && has_rpc(&ce, "Boom"));
    assert!(se.iter().any(|e| matches!(e, NetworkEvent::RpcReceived { sender, call, .. } if *sender == ClientId::SERVER && call.name == "Boom")));
    clear(&mut se, &mut rs);
    clear(&mut be, &mut rb);
    clear(&mut ce, &mut rc);

    // Ownership change, then Owner-targeted RPCs reach only the owner.
    rs.set_owner(&mut server_scene, net_id, b_id).unwrap();
    let ev = pump(
        &mut [
            (&mut server_scene, &mut rs),
            (&mut b_scene, &mut rb),
            (&mut c_scene, &mut rc),
        ],
        4,
    );
    se.extend(ev[0].clone());
    be.extend(ev[1].clone());
    ce.extend(ev[2].clone());
    assert!(be.iter().any(|e| matches!(e, NetworkEvent::OwnershipChanged { net_id: n, owner } if *n == net_id && *owner == b_id)));
    assert!(ce.iter().any(|e| matches!(e, NetworkEvent::OwnershipChanged { net_id: n, owner } if *n == net_id && *owner == b_id)));
    clear(&mut se, &mut rs);
    clear(&mut be, &mut rb);
    clear(&mut ce, &mut rc);
    rs.send_rpc(RpcCall::on(net_id, "Hint"), RpcTarget::Owner)
        .unwrap();
    let ev = pump(
        &mut [
            (&mut server_scene, &mut rs),
            (&mut b_scene, &mut rb),
            (&mut c_scene, &mut rc),
        ],
        4,
    );
    se.extend(ev[0].clone());
    be.extend(ev[1].clone());
    ce.extend(ev[2].clone());
    assert!(has_rpc(&be, "Hint"));
    assert!(!has_rpc(&ce, "Hint") && !has_rpc(&se, "Hint"));
    clear(&mut se, &mut rs);
    clear(&mut be, &mut rb);
    clear(&mut ce, &mut rc);

    // Client C targets the owner (B) with an Owner RPC: only B receives it.
    rc.send_rpc(RpcCall::on(net_id, "OwnerOnly"), RpcTarget::Owner)
        .unwrap();
    let ev = pump(
        &mut [
            (&mut server_scene, &mut rs),
            (&mut b_scene, &mut rb),
            (&mut c_scene, &mut rc),
        ],
        4,
    );
    se.extend(ev[0].clone());
    be.extend(ev[1].clone());
    ce.extend(ev[2].clone());
    assert!(has_rpc(&be, "OwnerOnly"));
    assert!(!has_rpc(&ce, "OwnerOnly") && !has_rpc(&se, "OwnerOnly"));
    assert!(be
        .iter()
        .any(|e| matches!(e, NetworkEvent::RpcReceived { sender, .. } if *sender == c_id)));
    assert!(rs
        .send_rpc(RpcCall::on(9999, "Nobody"), RpcTarget::Owner)
        .is_err());
}
