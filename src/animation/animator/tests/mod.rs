use super::*;
use crate::animation::clip::{AnimationClip, AnimationEvent, AnimationTrack, Vec3Key};
use crate::core::{Entity, Scene};
use crate::math::Vec3;

mod clip_playback;
mod layers;
mod playback;
mod root_motion;
mod transitions;

fn move_clip(name: &str, distance: f32, duration: f32, looped: bool) -> AnimationClip {
    let mut clip = AnimationClip::new(name).with_looped(looped);
    clip.tracks.push(AnimationTrack::position(
        "",
        vec![
            Vec3Key::linear(0.0, Vec3::ZERO),
            Vec3Key::linear(duration, Vec3::new(distance, 0.0, 0.0)),
        ],
    ));
    clip
}

fn animate_jump_crossfade(animator: &mut Animator, scene: &mut Scene, root: Entity) {
    // 0.05 + 0.05 = 0.10 -> half of 0.2s crossfade
    step_animator(animator, scene, root, 0.05);
    assert!(animator.is_transitioning(), "still mid crossfade");
    let x_mid = scene.position(root).x;
    assert!(x_mid.is_finite());
    // Completing the crossfade ends the transition.
    step_animator(animator, scene, root, 0.2);
    assert!(!animator.is_transitioning(), "crossfade should finish");
}
