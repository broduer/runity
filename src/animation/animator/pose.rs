use std::collections::{BTreeSet, HashMap};

use crate::animation::clip::AnimationClip;
use crate::core::{Entity, Scene};
use crate::math::{Quat, Vec3};

#[derive(Clone, Debug)]
pub(super) struct Crossfade {
    pub(super) from_state: String,
    pub(super) from_time: f32,
    pub(super) elapsed: f32,
    pub(super) duration: f32,
}

#[derive(Clone, Debug)]
pub(super) struct ClipCrossfade {
    pub(super) from_clip: String,
    pub(super) from_time: f32,
    pub(super) elapsed: f32,
    pub(super) duration: f32,
}

#[derive(Copy, Clone, Debug)]
struct LocalPose {
    position: Vec3,
    rotation: Quat,
    scale: Vec3,
}

fn read_pose(scene: &Scene, entity: Entity) -> LocalPose {
    LocalPose {
        position: scene.local_position(entity),
        rotation: scene.local_rotation(entity),
        scale: scene.local_scale(entity),
    }
}

fn write_pose(scene: &mut Scene, entity: Entity, pose: LocalPose) {
    let _ = scene.set_local_position(entity, pose.position);
    let _ = scene.set_local_rotation(entity, pose.rotation);
    let _ = scene.set_local_scale(entity, pose.scale);
}

fn blend_pose(from: LocalPose, to: LocalPose, alpha: f32) -> LocalPose {
    let a = alpha.clamp(0.0, 1.0);
    LocalPose {
        position: Vec3::lerp(from.position, to.position, a),
        rotation: Quat::slerp(from.rotation, to.rotation, a),
        scale: Vec3::lerp(from.scale, to.scale, a),
    }
}

pub(super) fn apply_blended_pose(
    scene: &mut Scene,
    root: Entity,
    from_clip: &AnimationClip,
    from_time: f32,
    to_clip: &AnimationClip,
    to_time: f32,
    alpha: f32,
) {
    let mut entities: BTreeSet<Entity> = BTreeSet::new();
    for e in from_clip.affected_entities(scene, root) {
        entities.insert(e);
    }
    for e in to_clip.affected_entities(scene, root) {
        entities.insert(e);
    }
    if entities.is_empty() {
        return;
    }
    // Sample the outgoing state.
    from_clip.evaluate(scene, root, from_time);
    let mut from_poses: HashMap<Entity, LocalPose> = HashMap::new();
    for &e in &entities {
        if scene.contains(e) {
            from_poses.insert(e, read_pose(scene, e));
        }
    }
    // Sample the incoming state on top of the outgoing pose.
    to_clip.evaluate(scene, root, to_time);
    let a = alpha.clamp(0.0, 1.0);
    for &e in &entities {
        if !scene.contains(e) {
            continue;
        }
        let to = read_pose(scene, e);
        let blended = match from_poses.get(&e) {
            Some(from) => blend_pose(*from, to, a),
            None => to,
        };
        write_pose(scene, e, blended);
    }
}
