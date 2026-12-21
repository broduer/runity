//! Scene animator commands queued by ECS systems.
//!
//! ECS systems receive `&mut EcsWorld`, so they cannot borrow the scene or its `Animator`
//! components directly. Queue commands in [`AnimationCommands`] and the engine applies them
//! after the ECS stage that queued them, targeting the scene object linked to each ECS entity.

use crate::ecs::EcsEntity;

pub(crate) enum AnimationCommand {
    PlayClip {
        ecs_entity: EcsEntity,
        clip: String,
    },
    CrossfadeToClip {
        ecs_entity: EcsEntity,
        clip: String,
        duration: f32,
    },
    SetSpeed {
        ecs_entity: EcsEntity,
        speed: f32,
    },
    StopClip {
        ecs_entity: EcsEntity,
    },
}

/// Queue of animator commands submitted by ECS systems.
///
/// The engine inserts this resource into every `Engine` ECS world. Commands target linked
/// scene objects that have an `Animator` component; commands for unlinked entities, dead ECS
/// entities, or scene objects without an animator are ignored. Missing clip names leave the
/// current playback state unchanged.
#[derive(Default)]
pub struct AnimationCommands {
    commands: Vec<AnimationCommand>,
}

impl AnimationCommands {
    /// Queues direct playback of the named clip on the animator linked to `ecs_entity`.
    pub fn play(&mut self, ecs_entity: EcsEntity, clip: impl Into<String>) {
        self.commands.push(AnimationCommand::PlayClip {
            ecs_entity,
            clip: clip.into(),
        });
    }

    /// Queues a crossfade to the named clip over `duration` seconds of scaled playback time.
    pub fn crossfade(&mut self, ecs_entity: EcsEntity, clip: impl Into<String>, duration: f32) {
        self.commands.push(AnimationCommand::CrossfadeToClip {
            ecs_entity,
            clip: clip.into(),
            duration,
        });
    }

    /// Queues a playback speed change on the linked animator.
    pub fn set_speed(&mut self, ecs_entity: EcsEntity, speed: f32) {
        self.commands
            .push(AnimationCommand::SetSpeed { ecs_entity, speed });
    }

    /// Queues a stop of direct clip playback on the linked animator.
    pub fn stop(&mut self, ecs_entity: EcsEntity) {
        self.commands
            .push(AnimationCommand::StopClip { ecs_entity });
    }

    /// Number of queued commands not yet applied by the engine.
    pub fn len(&self) -> usize {
        self.commands.len()
    }

    /// Returns true when no commands are queued.
    pub fn is_empty(&self) -> bool {
        self.commands.is_empty()
    }

    pub(crate) fn drain(&mut self) -> Vec<AnimationCommand> {
        std::mem::take(&mut self.commands)
    }
}

impl AnimationCommand {
    pub(crate) fn ecs_entity(&self) -> EcsEntity {
        match self {
            AnimationCommand::PlayClip { ecs_entity, .. }
            | AnimationCommand::CrossfadeToClip { ecs_entity, .. }
            | AnimationCommand::SetSpeed { ecs_entity, .. }
            | AnimationCommand::StopClip { ecs_entity } => *ecs_entity,
        }
    }
}
