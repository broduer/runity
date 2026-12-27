//! Animation: scalar curves, keyed clips, animator state machines, timelines and IK.

pub mod animator;
pub mod clip;
pub mod clip_file;
pub mod commands;
pub mod curve;
pub mod layers;
pub mod root_motion;
pub mod timeline;

pub use animator::{
    step_animator, step_animators, Animator, AnimatorCondition, AnimatorController,
    AnimatorParameter, AnimatorParameterValue, AnimatorState, AnimatorTransition, ConditionMode,
};
pub use clip::{
    collect_events_advanced, resolve_entity_path, AnimationClip, AnimationEvent, AnimationTrack,
    QuatKey, TrackKind, TrackValue, Vec3Key,
};
pub use clip_file::{
    load_animation_clip, resolve_prefab_animation_clips, resolve_scene_animation_clips,
    save_animation_clip, ExternalAnimationClip,
};
pub(crate) use clip_file::{refresh_prefab_animation_clips, refresh_scene_animation_clips};
pub use commands::AnimationCommands;
pub use curve::{AnimationCurve, Keyframe, TangentMode};
pub use layers::AnimationLayer;
pub use root_motion::RootMotion;
pub use timeline::{
    solve_two_bone_ik, step_director, step_playable_director, PlayableDirector, TimelineAsset,
    TimelineKind, TimelineTrack,
};
