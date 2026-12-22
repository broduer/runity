//! Scene audio commands queued by ECS systems.
//!
//! ECS systems receive `&mut EcsWorld`, so they cannot borrow the scene or its `AudioSource`
//! components directly. Queue commands in [`AudioCommands`] and the engine applies them after
//! the ECS stage that queued them, targeting the scene object linked to each ECS entity through
//! the active [`SceneAudioBackend`](crate::audio::SceneAudioBackend).

use crate::audio::{AudioEngine, CoreAudioEngine, SceneAudioEngine};
use crate::core::{Entity, Scene};
use crate::ecs::EcsEntity;

pub(crate) enum AudioCommand {
    Play { ecs_entity: EcsEntity },
    Pause { ecs_entity: EcsEntity },
    Stop { ecs_entity: EcsEntity },
    SetVolume { ecs_entity: EcsEntity, volume: f32 },
    SetPitch { ecs_entity: EcsEntity, pitch: f32 },
}

/// Queue of scene audio commands submitted by ECS systems.
///
/// The engine inserts this resource into every `Engine` ECS world. Commands target linked
/// scene objects that have an [`AudioSource`](crate::audio::AudioSource) component and are
/// applied through the active [`SceneAudioBackend`](crate::audio::SceneAudioBackend):
/// [`AudioEngine`] for the built-in backend or [`SceneAudioEngine`] for the core backend.
/// Commands for
/// unlinked entities, dead ECS entities, or scene objects without an audio source are ignored.
///
/// Finite volume clamps to `0.0..=8.0` and non-finite volume becomes `0.0`. Finite positive
/// pitch clamps to `0.01..=16.0`; non-positive or non-finite pitch becomes `1.0`. Commands apply
/// right after the stage that queued them: Init, Update and FixedUpdate commands take effect
/// before that frame's audio mix, while LateUpdate commands take effect on the next mix.
#[derive(Default)]
pub struct AudioCommands {
    commands: Vec<AudioCommand>,
}

impl AudioCommands {
    /// Queues playback start or resume on the linked scene audio source.
    ///
    /// A paused source resumes from its cursor; a stopped source starts at zero.
    pub fn play(&mut self, ecs_entity: EcsEntity) {
        self.commands.push(AudioCommand::Play { ecs_entity });
    }

    /// Queues a pause on the linked scene audio source, keeping its cursor.
    pub fn pause(&mut self, ecs_entity: EcsEntity) {
        self.commands.push(AudioCommand::Pause { ecs_entity });
    }

    /// Queues a stop on the linked scene audio source and resets its cursor to zero.
    pub fn stop(&mut self, ecs_entity: EcsEntity) {
        self.commands.push(AudioCommand::Stop { ecs_entity });
    }

    /// Queues a linear volume change on the linked scene audio source.
    pub fn set_volume(&mut self, ecs_entity: EcsEntity, volume: f32) {
        self.commands
            .push(AudioCommand::SetVolume { ecs_entity, volume });
    }

    /// Queues a pitch multiplier change on the linked scene audio source.
    pub fn set_pitch(&mut self, ecs_entity: EcsEntity, pitch: f32) {
        self.commands
            .push(AudioCommand::SetPitch { ecs_entity, pitch });
    }

    /// Number of queued commands not yet applied by the engine.
    pub fn len(&self) -> usize {
        self.commands.len()
    }

    /// Returns true when no commands are queued.
    pub fn is_empty(&self) -> bool {
        self.commands.is_empty()
    }

    pub(crate) fn drain(&mut self) -> Vec<AudioCommand> {
        std::mem::take(&mut self.commands)
    }
}

impl AudioCommand {
    pub(crate) fn ecs_entity(&self) -> EcsEntity {
        match self {
            AudioCommand::Play { ecs_entity }
            | AudioCommand::Pause { ecs_entity }
            | AudioCommand::Stop { ecs_entity }
            | AudioCommand::SetVolume { ecs_entity, .. }
            | AudioCommand::SetPitch { ecs_entity, .. } => *ecs_entity,
        }
    }

    pub(crate) fn apply(
        self,
        backend: &mut impl SceneAudioCommandTarget,
        scene: &mut Scene,
        entity: Entity,
    ) {
        match self {
            AudioCommand::Play { .. } => {
                backend.play(scene, entity);
            }
            AudioCommand::Pause { .. } => {
                backend.pause(scene, entity);
            }
            AudioCommand::Stop { .. } => {
                backend.stop(scene, entity);
            }
            AudioCommand::SetVolume { volume, .. } => {
                backend.set_volume(scene, entity, volume);
            }
            AudioCommand::SetPitch { pitch, .. } => {
                backend.set_pitch(scene, entity, pitch);
            }
        }
    }
}

pub(crate) trait SceneAudioCommandTarget {
    fn play(&mut self, scene: &mut Scene, entity: Entity) -> bool;
    fn pause(&mut self, scene: &mut Scene, entity: Entity) -> bool;
    fn stop(&mut self, scene: &mut Scene, entity: Entity) -> bool;
    fn set_volume(&mut self, scene: &mut Scene, entity: Entity, volume: f32) -> bool;
    fn set_pitch(&mut self, scene: &mut Scene, entity: Entity, pitch: f32) -> bool;
}

impl SceneAudioCommandTarget for AudioEngine {
    fn play(&mut self, scene: &mut Scene, entity: Entity) -> bool {
        AudioEngine::play(self, scene, entity)
    }

    fn pause(&mut self, scene: &mut Scene, entity: Entity) -> bool {
        AudioEngine::pause(self, scene, entity)
    }

    fn stop(&mut self, scene: &mut Scene, entity: Entity) -> bool {
        AudioEngine::stop(self, scene, entity)
    }

    fn set_volume(&mut self, scene: &mut Scene, entity: Entity, volume: f32) -> bool {
        AudioEngine::set_volume(self, scene, entity, volume)
    }

    fn set_pitch(&mut self, scene: &mut Scene, entity: Entity, pitch: f32) -> bool {
        AudioEngine::set_pitch(self, scene, entity, pitch)
    }
}

impl<B: CoreAudioEngine> SceneAudioCommandTarget for SceneAudioEngine<B> {
    fn play(&mut self, scene: &mut Scene, entity: Entity) -> bool {
        SceneAudioEngine::play(self, scene, entity)
    }

    fn pause(&mut self, scene: &mut Scene, entity: Entity) -> bool {
        SceneAudioEngine::pause(self, scene, entity)
    }

    fn stop(&mut self, scene: &mut Scene, entity: Entity) -> bool {
        SceneAudioEngine::stop(self, scene, entity)
    }

    fn set_volume(&mut self, scene: &mut Scene, entity: Entity, volume: f32) -> bool {
        SceneAudioEngine::set_volume(self, scene, entity, volume)
    }

    fn set_pitch(&mut self, scene: &mut Scene, entity: Entity, pitch: f32) -> bool {
        SceneAudioEngine::set_pitch(self, scene, entity, pitch)
    }
}
