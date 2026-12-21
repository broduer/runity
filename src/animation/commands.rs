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
    SetLayerWeight {
        ecs_entity: EcsEntity,
        layer: String,
        weight: f32,
    },
    SetLayerSpeed {
        ecs_entity: EcsEntity,
        layer: String,
        speed: f32,
    },
    SetLayerEnabled {
        ecs_entity: EcsEntity,
        layer: String,
        enabled: bool,
    },
    SetRootMotion {
        ecs_entity: EcsEntity,
        enabled: bool,
    },
    ResetRootMotion {
        ecs_entity: EcsEntity,
    },
    ApplyRootMotion {
        ecs_entity: EcsEntity,
    },
}

/// Queue of animator commands submitted by ECS systems.
///
/// The engine inserts this resource into every `Engine` ECS world. Commands target linked
/// scene objects that have an `Animator` component; commands for unlinked entities, dead ECS
/// entities, or scene objects without an animator are ignored. Missing clip names leave the
/// current playback state unchanged. [`AnimationCommands::apply_root_motion`] also needs an
/// enabled `CharacterController` on the linked scene object.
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

    /// Queues a blend-weight change for the named layer on the linked animator.
    ///
    /// The layer name is ignored when no layer has that name. Weights clamp to `0.0..=1.0`.
    pub fn set_layer_weight(
        &mut self,
        ecs_entity: EcsEntity,
        layer: impl Into<String>,
        weight: f32,
    ) {
        self.commands.push(AnimationCommand::SetLayerWeight {
            ecs_entity,
            layer: layer.into(),
            weight,
        });
    }

    /// Queues a playback-speed change for the named layer on the linked animator.
    ///
    /// The layer name is ignored when no layer has that name. Speeds clamp to `>= 0`.
    pub fn set_layer_speed(&mut self, ecs_entity: EcsEntity, layer: impl Into<String>, speed: f32) {
        self.commands.push(AnimationCommand::SetLayerSpeed {
            ecs_entity,
            layer: layer.into(),
            speed,
        });
    }

    /// Queues an enable/disable change for the named layer on the linked animator.
    pub fn set_layer_enabled(
        &mut self,
        ecs_entity: EcsEntity,
        layer: impl Into<String>,
        enabled: bool,
    ) {
        self.commands.push(AnimationCommand::SetLayerEnabled {
            ecs_entity,
            layer: layer.into(),
            enabled,
        });
    }

    /// Queues a root-motion enable/disable change on the linked animator.
    ///
    /// Disabling clears extracted root-motion deltas.
    pub fn set_root_motion(&mut self, ecs_entity: EcsEntity, enabled: bool) {
        self.commands.push(AnimationCommand::SetRootMotion {
            ecs_entity,
            enabled,
        });
    }

    /// Queues a reset of the linked animator's per-step and accumulated root-motion deltas.
    pub fn reset_root_motion(&mut self, ecs_entity: EcsEntity) {
        self.commands
            .push(AnimationCommand::ResetRootMotion { ecs_entity });
    }

    /// Queues application of the linked animator's extracted root motion to its linked scene
    /// transform.
    ///
    /// The engine consumes a slice of the animator's accumulated root motion sized by the
    /// current ECS stage delta time, rotates the linked object by the slice rotation, and moves
    /// it through [`character_move`](crate::physics::character_move) with that delta time, so
    /// collisions, slopes and step offset apply. Queued from `FixedUpdate`, each fixed step in
    /// a frame applies only its own share of the pending motion, and a frame with no fixed
    /// step leaves the pending motion for later steps. The linked scene object must be active
    /// and have an enabled [`CharacterController`](crate::physics::CharacterController);
    /// otherwise the command leaves the extracted motion unchanged. The linked ECS `Transform`
    /// is updated immediately so the following scene sync keeps the new pose.
    pub fn apply_root_motion(&mut self, ecs_entity: EcsEntity) {
        self.commands
            .push(AnimationCommand::ApplyRootMotion { ecs_entity });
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
            | AnimationCommand::StopClip { ecs_entity }
            | AnimationCommand::SetLayerWeight { ecs_entity, .. }
            | AnimationCommand::SetLayerSpeed { ecs_entity, .. }
            | AnimationCommand::SetLayerEnabled { ecs_entity, .. }
            | AnimationCommand::SetRootMotion { ecs_entity, .. }
            | AnimationCommand::ResetRootMotion { ecs_entity }
            | AnimationCommand::ApplyRootMotion { ecs_entity } => *ecs_entity,
        }
    }
}
