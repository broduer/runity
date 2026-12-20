use super::*;
use crate::animation::clip::{AnimationClip, AnimationEvent, AnimationTrack, Vec3Key};
use crate::animation::curve::TangentMode;
use crate::core::Scene;
use crate::math::Vec3;

mod director;
mod ik;

fn moving_clip(name: &str, distance: f32, duration: f32, looped: bool) -> AnimationClip {
    let mut clip = AnimationClip::new(name).with_looped(looped);
    clip.tracks.push(AnimationTrack::position(
        "",
        vec![
            Vec3Key::new(0.0, Vec3::ZERO, TangentMode::Linear),
            Vec3Key::new(duration, Vec3::new(distance, 0.0, 0.0), TangentMode::Linear),
        ],
    ));
    clip
}
