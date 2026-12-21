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
    apply_blended_pose_with(
        scene, root, from_clip, from_time, to_clip, to_time, alpha, false,
    );
}

/// Blends two clips while skipping root-motion tracks (root position, rotation and Euler), so
/// extracted root motion does not also move the posed root. Root scale tracks still blend.
pub(super) fn apply_blended_pose_stripping_root(
    scene: &mut Scene,
    root: Entity,
    from_clip: &AnimationClip,
    from_time: f32,
    to_clip: &AnimationClip,
    to_time: f32,
    alpha: f32,
) {
    apply_blended_pose_with(
        scene, root, from_clip, from_time, to_clip, to_time, alpha, true,
    );
}

fn apply_blended_pose_with(
    scene: &mut Scene,
    root: Entity,
    from_clip: &AnimationClip,
    from_time: f32,
    to_clip: &AnimationClip,
    to_time: f32,
    alpha: f32,
    strip_root: bool,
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
    from_clip.evaluate_filtered(scene, root, from_time, None, strip_root);
    let mut from_poses: HashMap<Entity, LocalPose> = HashMap::new();
    for &e in &entities {
        if scene.contains(e) {
            from_poses.insert(e, read_pose(scene, e));
        }
    }
    // Sample the incoming state on top of the outgoing pose.
    to_clip.evaluate_filtered(scene, root, to_time, None, strip_root);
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

/// Samples `clip` at `time` only for entities selected by `mask` (all when `None`), then blends
/// the sampled channels over the current pose using `weight`. Channels not driven by the clip
/// stay equal to the incoming pose. When `strip_root_motion` is true, root-motion channels on
/// the root entity are skipped so layers cannot reapply motion that the base clip extracted.
pub(super) fn apply_layer_pose(
    scene: &mut Scene,
    root: Entity,
    clip: &AnimationClip,
    time: f32,
    mask: Option<&BTreeSet<Entity>>,
    weight: f32,
    strip_root_motion: bool,
) {
    let a = if weight.is_finite() {
        weight.clamp(0.0, 1.0)
    } else {
        0.0
    };
    if a <= 0.0 {
        return;
    }
    let mut entities: BTreeSet<Entity> = BTreeSet::new();
    for e in clip.affected_entities(scene, root) {
        if let Some(mask) = mask {
            if !mask.contains(&e) {
                continue;
            }
        }
        entities.insert(e);
    }
    if entities.is_empty() {
        return;
    }
    let mut from_poses: HashMap<Entity, LocalPose> = HashMap::new();
    for &e in &entities {
        if scene.contains(e) {
            from_poses.insert(e, read_pose(scene, e));
        }
    }
    clip.evaluate_filtered(scene, root, time, mask, strip_root_motion);
    for &e in &entities {
        if !scene.contains(e) {
            continue;
        }
        let to = read_pose(scene, e);
        let Some(from) = from_poses.get(&e) else {
            continue;
        };
        write_pose(scene, e, blend_pose(*from, to, a));
    }
}
