//! Timelines: activation and animation tracks driven by a [`PlayableDirector`], plus
//! two-bone inverse kinematics.

mod asset;
mod director;
mod ik;
#[cfg(test)]
mod tests;
mod track;

pub use asset::TimelineAsset;
pub use director::{step_director, step_playable_director, PlayableDirector};
pub use ik::solve_two_bone_ik;
pub use track::{TimelineKind, TimelineTrack};
