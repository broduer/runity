//! Animation: scalar curves, keyed clips, animator state machines, timelines and IK.

pub mod animator;
pub mod clip;
pub mod curve;
pub mod timeline;

pub use animator::{
    step_animator, step_animators, Animator, AnimatorCondition, AnimatorController,
    AnimatorParameter, AnimatorParameterValue, AnimatorState, AnimatorTransition, ConditionMode,
};
pub use clip::{
    collect_events_advanced, resolve_entity_path, AnimationClip, AnimationEvent, AnimationTrack,
    QuatKey, TrackKind, TrackValue, Vec3Key,
};
pub use curve::{AnimationCurve, Keyframe, TangentMode};
pub use timeline::{
    solve_two_bone_ik, step_director, step_playable_director, PlayableDirector, TimelineAsset,
    TimelineKind, TimelineTrack,
};
