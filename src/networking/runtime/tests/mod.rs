//! Unit tests for the network runtime, split by area.

use super::*;
use crate::core::Prefab;

mod replication;
mod robustness;
mod rpc;
mod session;
mod transport;

const DT: f32 = 1.0 / 60.0;

fn add_net_object(
    scene: &mut Scene,
    name: &str,
    pos: Vec3,
    prefab: &str,
    owner: ClientId,
) -> Entity {
    let entity = scene.create_game_object(name);
    scene.set_position(entity, pos);
    let obj = scene.get_mut(entity).unwrap();
    obj.add(NetworkIdentity::new(prefab).with_owner(owner));
    obj.add(NetworkTransform::default());
    entity
}

fn tick(scene: &mut Scene, runtime: &mut NetworkRuntime, dt: f32) -> Vec<NetworkEvent> {
    step_network(scene, runtime, dt)
}

fn pump(pairs: &mut [(&mut Scene, &mut NetworkRuntime)], ticks: usize) -> Vec<Vec<NetworkEvent>> {
    let mut out = vec![Vec::new(); pairs.len()];
    for _ in 0..ticks {
        for (index, (scene, runtime)) in pairs.iter_mut().enumerate() {
            out[index].extend(step_network(scene, runtime, DT));
        }
    }
    out
}

fn has_rpc(events: &[NetworkEvent], name: &str) -> bool {
    events
        .iter()
        .any(|event| matches!(event, NetworkEvent::RpcReceived { call, .. } if call.name == name))
}

fn clear(events: &mut Vec<NetworkEvent>, runtime: &mut NetworkRuntime) {
    events.clear();
    let _ = runtime.take_events();
    let _ = runtime.take_inbox();
}

fn crate_prefab() -> Prefab {
    let mut template = Scene::new("template");
    let root = template.create_game_object("Crate");
    template
        .get_mut(root)
        .unwrap()
        .add(NetworkIdentity::new("crate"));
    template
        .get_mut(root)
        .unwrap()
        .add(NetworkTransform::default());
    let child = template.create_child(root, "Lid").unwrap();
    template.set_local_position(child, Vec3::new(0.0, 0.6, 0.0));
    Prefab::from_scene(&template, root, "crate").unwrap()
}
