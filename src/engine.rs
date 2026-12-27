//! The engine runtime: script host, lifecycle, fixed-step loop, and system orchestration.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::ai;
use crate::animation::commands::AnimationCommand;
use crate::animation::{self, AnimationCommands, AnimationEvent, Animator};
use crate::assets::AssetDatabase;
use crate::audio::commands::AudioCommand;
use crate::audio::{AudioCommands, AudioEngine, SceneAudioBackend, SceneAudioEngine};
use crate::core::{
    CoroutineAction, CoroutineHandle, Entity, EventBus, GameObject, Input, LogBuffer, PlayerPrefs,
    Prefab, PrefabInstance, Scene, Time, Transform,
};
use crate::ecs::{self, EcsEntity, EcsTime, EcsWorld, SceneCommands, SceneLink};
use crate::math::{Color, Mat4, Rng, Vec2, Vec3};
use crate::networking::{self, NetworkEvent, NetworkRuntime, RpcCall};
use crate::particles;
use crate::physics::{
    character_move, step_physics, step_physics2d, CharacterController, ColliderPair, Collision,
    Collision2D, Physics2DRuntime, Physics2DSettings, PhysicsEvents, PhysicsRuntime,
    PhysicsSettings,
};
use crate::render::{
    render_scene_frame_with_billboards, Billboard, Camera, CameraClearFlags, ImageBuffer, Light,
    Material, Mesh, MeshRenderer, RenderSettings, RenderStats, RenderTexture,
};
use crate::services::ServiceHub;
use crate::terrain::{self, Terrain, TerrainCollider, TerrainData};
use crate::tilemap;
use crate::ui::{self, UiEvent, UiState};
use crate::video;

/// Cached world-surface depth from the preferred camera's most recent render, keyed to the
/// camera entity, camera world matrix and target size so stale buffers are never used for picking.
#[derive(Default)]
struct UiDepthCache {
    depth: Vec<f32>,
    size: (usize, usize),
    camera: Option<Entity>,
    camera_world: Option<Mat4>,
}

impl UiDepthCache {
    fn store(&mut self, depth: Vec<f32>, size: (usize, usize), camera: Entity, world: Mat4) {
        self.depth = depth;
        self.size = size;
        self.camera = Some(camera);
        self.camera_world = Some(world);
    }

    fn clear(&mut self) {
        self.depth.clear();
        self.size = (0, 0);
        self.camera = None;
        self.camera_world = None;
    }

    fn depth_for(&self, screen_size: Vec2, camera: Option<(Entity, Mat4)>) -> Option<&[f32]> {
        let w = if screen_size.x.is_finite() {
            screen_size.x.round().max(0.0) as usize
        } else {
            0
        };
        let h = if screen_size.y.is_finite() {
            screen_size.y.round().max(0.0) as usize
        } else {
            0
        };
        if w == 0 || h == 0 || self.size != (w, h) || self.depth.len() != w.saturating_mul(h) {
            return None;
        }
        let (entity, world) = camera?;
        if self.camera != Some(entity) || self.camera_world != Some(world) {
            return None;
        }
        Some(&self.depth)
    }
}

/// Callbacks for a Rust script attached to a scene object (Runity's `MonoBehaviour`).
///
/// Every method has an empty default. Scripts are invoked in creation order for each entity
/// and entities are processed in ascending entity id order, so frame execution is deterministic.
pub trait Behaviour {
    /// Called once when the script first runs on an existing active entity, before
    /// [`Behaviour::on_enable`] and [`Behaviour::start`].
    fn awake(&mut self, _engine: &mut Engine, _entity: Entity) {}
    /// Called when the script becomes enabled, initially just after [`Behaviour::awake`] and
    /// again when its entity becomes active after being inactive.
    fn on_enable(&mut self, _engine: &mut Engine, _entity: Entity) {}
    /// Called once on the first frame the script is active, after [`Behaviour::awake`] and
    /// [`Behaviour::on_enable`] and before [`Behaviour::update`].
    fn start(&mut self, _engine: &mut Engine, _entity: Entity) {}
    /// Called every frame while the entity is active, after [`Behaviour::start`].
    fn update(&mut self, _engine: &mut Engine, _entity: Entity) {}
    /// Called once per fixed physics step while active, before 3D and 2D physics are stepped.
    ///
    /// Read the step length from `engine.time.fixed_delta_time`.
    fn fixed_update(&mut self, _engine: &mut Engine, _entity: Entity) {}
    /// Called every frame after update, physics, animation, AI, particles, video, network,
    /// coroutines and audio mixing, but before deferred destruction.
    fn late_update(&mut self, _engine: &mut Engine, _entity: Entity) {}
    /// Called when the script's entity becomes inactive or is destroyed; not called when the
    /// behaviour is removed with [`Engine::remove_behaviour`].
    fn on_disable(&mut self, _engine: &mut Engine, _entity: Entity) {}
    /// Called when the script's entity is destroyed, after [`Behaviour::on_disable`] when the
    /// script was enabled.
    fn on_destroy(&mut self, _engine: &mut Engine, _entity: Entity) {}
    /// Called for both entities when a 3D solid contact begins.
    ///
    /// `collision` is the view for `_entity`: its contact normals point from this entity
    /// toward the other entity.
    fn on_collision_enter(
        &mut self,
        _engine: &mut Engine,
        _entity: Entity,
        _collision: &Collision,
    ) {
    }
    /// Called for both entities when a 3D solid contact ends.
    ///
    /// `collision` is the view for `_entity` and has no contact points.
    fn on_collision_exit(&mut self, _engine: &mut Engine, _entity: Entity, _collision: &Collision) {
    }
    /// Called for both entities when a 3D trigger overlap begins.
    ///
    /// `pair` holds both entity ids, ordered with `entity_a <= entity_b`.
    fn on_trigger_enter(&mut self, _engine: &mut Engine, _entity: Entity, _pair: &ColliderPair) {}
    /// Called for both entities when a 3D trigger overlap ends.
    ///
    /// `pair` holds both entity ids, ordered with `entity_a <= entity_b`.
    fn on_trigger_exit(&mut self, _engine: &mut Engine, _entity: Entity, _pair: &ColliderPair) {}
    /// Called for both entities when a 2D solid contact begins; `collision` is the view for
    /// `_entity`.
    fn on_collision_enter_2d(
        &mut self,
        _engine: &mut Engine,
        _entity: Entity,
        _collision: &Collision2D,
    ) {
    }
    /// Called for both entities when a 2D solid contact ends; `collision` is the view for
    /// `_entity` and has no contact points.
    fn on_collision_exit_2d(
        &mut self,
        _engine: &mut Engine,
        _entity: Entity,
        _collision: &Collision2D,
    ) {
    }
    /// Called for both entities when a 2D trigger overlap begins.
    ///
    /// `pair` holds both entity ids, ordered with `entity_a <= entity_b`.
    fn on_trigger_enter_2d(&mut self, _engine: &mut Engine, _entity: Entity, _pair: &ColliderPair) {
    }
    /// Called for both entities when a 2D trigger overlap ends.
    ///
    /// `pair` holds both entity ids, ordered with `entity_a <= entity_b`.
    fn on_trigger_exit_2d(&mut self, _engine: &mut Engine, _entity: Entity, _pair: &ColliderPair) {}
    /// Called when an animation event fires: clip events go to the owning entity, and
    /// timeline director events go to every active script.
    fn on_animation_event(
        &mut self,
        _engine: &mut Engine,
        _entity: Entity,
        _event: &AnimationEvent,
    ) {
    }
    /// Called on the event's target entity for each UI event; `event.value` carries the
    /// numeric payload for that event kind.
    fn on_ui_event(&mut self, _engine: &mut Engine, _entity: Entity, _event: &UiEvent) {}
    /// Called for received network RPC calls.
    ///
    /// A call with `net_id == 0` goes to every active script; otherwise only the script on
    /// the entity bound to that network id receives it.
    fn on_rpc(&mut self, _engine: &mut Engine, _entity: Entity, _call: &RpcCall) {}
    /// Called on every active script when [`Engine::quit`] runs.
    fn on_application_quit(&mut self, _engine: &mut Engine, _entity: Entity) {}
}

struct ScriptEntry {
    id: u64,
    behaviour: Box<dyn Behaviour>,
    awakened: bool,
    started: bool,
    enabled: bool,
}

enum CoroutineWait {
    None,
    Seconds(f32),
    Frames(u32),
    Until(Box<dyn FnMut(&Engine) -> bool>),
}

struct CoroutineEntry {
    handle: CoroutineHandle,
    func: Box<dyn FnMut(&mut Engine) -> CoroutineAction>,
    wait: CoroutineWait,
}

/// Built-in primitive shapes that [`Engine::create_primitive`] can spawn.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Primitive {
    /// Unit cube (1x1x1) centered at the origin.
    Cube,
    /// UV sphere of radius 0.5 centered at the origin.
    Sphere,
    /// Capsule of radius 0.5 and total height 2.0, centered at the origin.
    Capsule,
    /// Cylinder of radius 0.5 and height 2.0, centered at the origin.
    Cylinder,
    /// Cone of base radius 0.5 and height 1.0, centered at the origin.
    Cone,
    /// Torus with major radius 1.0 and tube radius 0.35.
    Torus,
    /// Unit quad in the XY plane facing -Z.
    Quad,
    /// Horizontal 10x10 plane in the XZ plane facing +Y, with 10x10 subdivisions.
    Plane,
}

/// Summary of linked assets and presets refreshed by
/// [`Engine::refresh_all_linked_assets`].
///
/// Fields count only items whose stored data actually changed; reloading a file with the same
/// content is not counted. Preset flags are true only when the linked preset library content
/// changed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LinkedAssetRefreshReport {
    /// `true` when the scene's linked downmix preset library content changed.
    pub scene_presets_reloaded: bool,
    /// `true` when the project settings' linked downmix preset library content changed.
    pub project_presets_reloaded: bool,
    /// Number of prefab instances whose linked downmix preset library content changed.
    pub prefab_presets_reloaded: usize,
    /// Number of external mesh references whose loaded mesh or materials changed, including
    /// references inside prefab instances.
    pub external_meshes_reloaded: usize,
    /// Number of animation clip references whose linked clip data or key changed, plus stale
    /// linked clips removed because their reference component was removed, including prefab
    /// instance objects.
    pub animation_clips_reloaded: usize,
    /// Errors from categories that failed. Categories refresh independently, so an error in one
    /// category does not stop the others; a failed category keeps its previous state.
    pub errors: Vec<String>,
}

impl LinkedAssetRefreshReport {
    /// Returns `true` when nothing changed and no error occurred.
    pub fn is_empty(&self) -> bool {
        !self.scene_presets_reloaded
            && !self.project_presets_reloaded
            && self.prefab_presets_reloaded == 0
            && self.external_meshes_reloaded == 0
            && self.animation_clips_reloaded == 0
            && self.errors.is_empty()
    }

    /// Returns `true` when every attempted refresh succeeded.
    pub fn is_complete(&self) -> bool {
        self.errors.is_empty()
    }

    /// Total number of changed items: each changed preset library or prefab instance counts
    /// as one, plus the number of changed mesh and animation clip references.
    pub fn total_reloaded(&self) -> usize {
        usize::from(self.scene_presets_reloaded)
            + usize::from(self.project_presets_reloaded)
            + self.prefab_presets_reloaded
            + self.external_meshes_reloaded
            + self.animation_clips_reloaded
    }

    /// Alias for [`LinkedAssetRefreshReport::total_reloaded`] that names the changed-count
    /// meaning explicitly.
    pub fn total_changed(&self) -> usize {
        self.total_reloaded()
    }
}

/// The main engine object. It owns the active [`Scene`] and all runtime services.
pub struct Engine {
    /// The active scene that owns all entities and components.
    pub scene: Scene,
    /// The entity component system world. Systems registered in [`ecs::STAGE_INIT`],
    /// [`ecs::STAGE_UPDATE`], [`ecs::STAGE_FIXED_UPDATE`] and [`ecs::STAGE_LATE_UPDATE`] run
    /// as part of [`Engine::update`] and share the [`EcsTime`] resource. Queued
    /// [`SceneCommands`], [`AnimationCommands`] and [`AudioCommands`] apply right after each
    /// stage.
    pub ecs: EcsWorld,
    /// Frame clock, time scale and fixed-step accumulator.
    pub time: Time,
    /// Keyboard, mouse and touch input state for the current frame.
    pub input: Input,
    /// Asset database used to catalog and load assets by path.
    pub assets: AssetDatabase,
    /// Player preferences stored as key/value entries.
    pub prefs: PlayerPrefs,
    /// Queues of named gameplay events.
    pub events: EventBus,
    /// Engine-owned deterministic random number generator.
    pub rng: Rng,
    /// Built-in offline audio engine with audio sources and mixing state. It renders scene
    /// sources during [`Engine::update`] when [`Engine::audio_backend`] is
    /// [`SceneAudioBackend::Builtin`].
    pub audio: AudioEngine,
    /// Scene playback engine backed by the deterministic `audio` core crate. It renders scene
    /// sources during [`Engine::update`] when [`Engine::audio_backend`] is
    /// [`SceneAudioBackend::Core`].
    pub scene_audio: SceneAudioEngine,
    /// Selects which audio engine renders active scene
    /// [`AudioSource`](crate::audio::AudioSource) components during [`Engine::update`].
    /// Defaults to [`SceneAudioBackend::Builtin`]; set it to [`SceneAudioBackend::Core`] to play
    /// scenes through the `audio` core crate.
    pub audio_backend: SceneAudioBackend,
    /// Lighting, sky, fog, shadow and post-processing settings used by [`Engine::render`].
    pub render_settings: RenderSettings,
    /// Offscreen camera render targets keyed by name. Cameras whose [`Camera::target_texture`]
    /// names a key render into that target instead of the main image; missing keys are created
    /// lazily at the main render size during [`Engine::render`].
    pub render_textures: BTreeMap<String, RenderTexture>,
    /// Settings for fixed-step 3D physics (gravity, solver iterations and sleeping).
    pub physics_settings: PhysicsSettings,
    /// Settings for fixed-step 2D physics.
    pub physics2d_settings: Physics2DSettings,
    /// Persistent UI interaction state (pointer, focus and events) used by the UI step.
    pub ui: UiState,
    /// Network runtime holding the role, transport, RPC queue and replication state.
    pub network: NetworkRuntime,
    /// In-memory buffer of engine log messages.
    pub logs: LogBuffer,
    /// Service hub for platform capabilities: analytics, remote config, cloud save, IAP,
    /// leaderboard and ads.
    pub services: ServiceHub,
    /// Preferred camera for UI input layout and [`Engine::active_camera`]. [`Engine::render`]
    /// renders every active, enabled camera in ascending `Camera::depth` order instead of only
    /// this camera.
    pub primary_camera: Option<Entity>,
    /// Screen size in pixels used for UI layout during [`Engine::update`].
    pub ui_screen_size: Vec2,
    /// Statistics from the most recent [`Engine::render`] call.
    pub last_render_stats: RenderStats,
    /// Whether [`Engine::quit`] has been called.
    pub quit_requested: bool,

    scripts: HashMap<Entity, Vec<ScriptEntry>>,
    next_script_id: u64,
    removed_scripts: HashSet<u64>,
    coroutines: Vec<CoroutineEntry>,
    next_coroutine_id: u64,
    physics_runtime: PhysicsRuntime,
    physics2d_runtime: Physics2DRuntime,
    pending_destroy: Vec<Entity>,
    ecs_initialized: bool,
    ecs_clear_count: u64,
    ecs_links: HashMap<EcsEntity, Entity>,
    /// World-surface depth cache from the most recent render of the preferred camera, used for
    /// depth-aware UI picking in the next update.
    ui_occlusion: UiDepthCache,
}

impl Default for Engine {
    fn default() -> Self {
        Self::new()
    }
}

impl Engine {
    /// Returns the downmix options used by the active audio backend.
    ///
    /// [`SceneAudioBackend::Builtin`] reads [`AudioEngine::downmix_options`] and
    /// [`SceneAudioBackend::Core`] reads
    /// [`SceneAudioEngine::downmix_options`](crate::audio::SceneAudioEngine::downmix_options).
    pub fn audio_downmix_options(&self) -> crate::audio::DownmixOptions {
        match self.audio_backend {
            SceneAudioBackend::Builtin => self.audio.downmix_options(),
            SceneAudioBackend::Core => self.scene_audio.downmix_options(),
        }
    }

    /// Sets downmix options on both audio backends so switching to another
    /// [`SceneAudioBackend`] keeps the same speaker gains and LFE mix-in level.
    pub fn set_audio_downmix_options(&mut self, options: crate::audio::DownmixOptions) {
        self.audio.set_downmix_options(options.clone());
        self.scene_audio.set_downmix_options(options);
    }

    /// Returns the named downmix presets known to the audio backend.
    pub fn audio_downmix_presets(&self) -> &crate::audio::DownmixPresetLibrary {
        self.audio.downmix_presets()
    }

    /// Replaces the named downmix presets on both audio backends.
    pub fn set_audio_downmix_presets(&mut self, presets: crate::audio::DownmixPresetLibrary) {
        self.audio.set_downmix_presets(presets.clone());
        self.scene_audio.set_downmix_presets(presets);
    }

    /// Defines or replaces a named downmix preset on both audio backends and returns the
    /// previous options, if any.
    pub fn define_audio_downmix_preset(
        &mut self,
        name: impl Into<String>,
        options: crate::audio::DownmixOptions,
    ) -> Option<crate::audio::DownmixOptions> {
        let name = name.into();
        let previous = self
            .audio
            .define_downmix_preset(name.clone(), options.clone());
        self.scene_audio.define_downmix_preset(name, options);
        previous
    }

    fn audio_preset_options(&self, name: &str) -> Option<crate::audio::DownmixOptions> {
        self.audio
            .downmix_presets()
            .get(name)
            .or_else(|| self.scene_audio.downmix_presets().get(name))
            .or_else(|| self.scene.audio_downmix_preset_options(name))
    }

    /// Applies a named downmix preset to both audio backends, returning `true` when it exists.
    ///
    /// The preset may be defined on either backend's preset library or in the loaded scene's
    /// embedded definitions; when found, it is copied to both libraries before applying it so
    /// the backend libraries stay in sync.
    pub fn use_audio_downmix_preset(&mut self, name: &str) -> bool {
        let Some(options) = self.audio_preset_options(name) else {
            return false;
        };
        self.define_audio_downmix_preset(name, options.clone());
        self.set_audio_downmix_options(options);
        true
    }

    /// Saves the audio downmix presets to `path` as versioned JSON.
    ///
    /// The saved library is the union of both backend preset libraries, with the built-in
    /// backend's options winning when the same name exists in both.
    pub fn save_audio_downmix_presets(
        &self,
        path: impl AsRef<std::path::Path>,
    ) -> Result<(), String> {
        let mut presets = self.scene_audio.downmix_presets().clone();
        for (name, options) in self.audio.downmix_presets().iter() {
            presets.insert(name, options);
        }
        presets.save(path)
    }

    /// Loads audio downmix presets from `path` and installs them on both backends.
    pub fn load_audio_downmix_presets(
        &mut self,
        path: impl AsRef<std::path::Path>,
    ) -> Result<(), String> {
        let presets = crate::audio::DownmixPresetLibrary::load(path)?;
        self.set_audio_downmix_presets(presets);
        Ok(())
    }

    /// Selects a named preset for the scene, embeds its definition in the scene, mirrors it
    /// to both audio backends and applies it, returning `true` when it exists.
    ///
    /// The name resolves from the scene's embedded definitions first, then linked definitions
    /// resolved on load, then the backend libraries, so a loaded scene can switch between them
    /// without calling [`Engine::apply_scene_audio_downmix_preset`] first. After this call,
    /// saving the scene also embeds and saves the selected preset definition. Older scene files
    /// that store only a preset name still resolve that name from the engine library.
    pub fn set_scene_audio_downmix_preset(&mut self, name: &str) -> bool {
        let Some(options) = self
            .scene
            .audio_downmix_preset_options(name)
            .or_else(|| self.audio_preset_options(name))
        else {
            return false;
        };
        self.define_audio_downmix_preset(name, options.clone());
        self.scene
            .define_audio_downmix_preset(name, options.clone());
        self.scene.set_audio_downmix_preset(name);
        self.set_audio_downmix_options(options);
        true
    }

    /// Selects a named preset for the project settings, embeds its definition in the settings,
    /// mirrors it to both audio backends and applies it, returning `true` when it exists.
    ///
    /// The name resolves from the settings' embedded definitions first, then linked
    /// definitions resolved on load, then the backend libraries, so loaded settings can switch
    /// between them without calling [`Engine::apply_project_audio_downmix_preset`] first.
    /// After this call, saving the settings also embeds and saves the selected preset
    /// definition. Older project files that store only a preset name still resolve that name
    /// from the engine library.
    pub fn set_project_audio_downmix_preset(
        &mut self,
        settings: &mut crate::assets::ProjectSettings,
        name: &str,
    ) -> bool {
        let Some(options) = settings
            .audio_downmix_preset_options(name)
            .or_else(|| self.audio_preset_options(name))
        else {
            return false;
        };
        self.define_audio_downmix_preset(name, options.clone());
        settings.define_audio_downmix_preset(name, options.clone());
        settings.set_audio_downmix_preset(name);
        self.set_audio_downmix_options(options);
        true
    }

    fn import_audio_downmix_presets(&mut self, presets: &crate::audio::DownmixPresetLibrary) {
        let embedded = presets.clone();
        for (name, options) in embedded.iter() {
            self.define_audio_downmix_preset(name, options);
        }
    }

    /// Applies the scene's named downmix preset when one is set, returning `true` when it was
    /// found and applied.
    ///
    /// Preset definitions embedded in the scene are imported into both backend libraries first;
    /// the selected name then resolves from the scene's embedded definitions, linked definitions
    /// resolved on load, or the engine libraries for legacy name-only files. Linked definitions
    /// stay runtime-only and are not embedded by applying them.
    pub fn apply_scene_audio_downmix_preset(&mut self) -> bool {
        let embedded = self.scene.audio_downmix_presets.clone();
        self.import_audio_downmix_presets(&embedded);
        let Some(name) = self.scene.audio_downmix_preset.clone() else {
            return false;
        };
        let Some(options) = self
            .scene
            .audio_downmix_preset_options(&name)
            .or_else(|| self.audio_preset_options(&name))
        else {
            return false;
        };
        self.define_audio_downmix_preset(&name, options.clone());
        self.set_audio_downmix_options(options);
        true
    }

    fn forget_linked_preset_mirror(&mut self, name: &str) {
        self.audio.downmix_presets_mut().remove(name);
        self.scene_audio.downmix_presets_mut().remove(name);
    }

    fn downmix_backends_match(&self, options: &crate::audio::DownmixOptions) -> bool {
        let target = options.sanitized();
        self.audio.downmix_options().sanitized() == target
            && self.scene_audio.downmix_options().sanitized() == target
    }

    /// Reloads the scene's linked downmix preset file from its saved source path without
    /// reopening the scene, then applies the scene's selected preset when its options changed
    /// or when a backend is not already using them.
    ///
    /// Returns `Ok(true)` when a linked library file was loaded, `Ok(false)` when no linked
    /// library was needed (no selection, embedded selection or no link). A reload with the
    /// same linked data and matching backend options skips re-applying the selected preset.
    /// Returns an error when the scene has no source path or the linked file cannot be read;
    /// on error the previous linked cache and backend options stay unchanged. When the
    /// refreshed file no longer defines a selected preset that came from the link, stale copies
    /// are removed from both backend preset libraries and current backend options stay
    /// unchanged.
    pub fn refresh_scene_audio_downmix_preset(&mut self) -> Result<bool, String> {
        let selected = self.scene.audio_downmix_preset().map(str::to_string);
        let was_linked = selected.as_deref().is_some_and(|name| {
            self.scene.audio_downmix_presets.get(name).is_none()
                && self
                    .scene
                    .audio_downmix_linked_presets()
                    .get(name)
                    .is_some()
        });
        let old_options = selected.as_deref().and_then(|name| {
            self.scene
                .audio_downmix_preset_options(name)
                .or_else(|| self.audio_preset_options(name))
        });
        let loaded = self.scene.refresh_linked_audio_downmix_presets()?;
        if let Some(name) = selected {
            let scene_options = self.scene.audio_downmix_preset_options(&name);
            if was_linked && scene_options.is_none() {
                self.forget_linked_preset_mirror(&name);
            } else if let Some(options) = scene_options.or_else(|| self.audio_preset_options(&name))
            {
                let changed =
                    old_options.as_ref().map(|old| old.sanitized()) != Some(options.sanitized());
                if changed || !self.downmix_backends_match(&options) {
                    self.apply_scene_audio_downmix_preset();
                }
            }
        }
        Ok(loaded)
    }

    /// Reloads the project settings' linked downmix preset file from their saved source path
    /// without reopening the project, then applies the selected preset when its options
    /// changed or when a backend is not already using them.
    ///
    /// Returns `Ok(true)` when a linked library file was loaded, `Ok(false)` when no linked
    /// library was needed (no selection, embedded selection or no link). A reload with the
    /// same linked data and matching backend options skips re-applying the selected preset.
    /// Returns an error when the settings have no source path or the linked file cannot be
    /// read; on error the previous linked cache and backend options stay unchanged. When the
    /// refreshed file no longer defines a selected preset that came from the link, stale
    /// copies are removed from both backend preset libraries and current backend options stay
    /// unchanged.
    pub fn refresh_project_audio_downmix_preset(
        &mut self,
        settings: &mut crate::assets::ProjectSettings,
    ) -> Result<bool, String> {
        let selected = settings.audio_downmix_preset().map(str::to_string);
        let was_linked = selected.as_deref().is_some_and(|name| {
            settings.audio_downmix_presets().get(name).is_none()
                && settings.audio_downmix_linked_presets().get(name).is_some()
        });
        let old_options = selected.as_deref().and_then(|name| {
            settings
                .audio_downmix_preset_options(name)
                .or_else(|| self.audio_preset_options(name))
        });
        let loaded = settings.refresh_linked_audio_downmix_presets()?;
        if let Some(name) = selected {
            let preset_options = settings.audio_downmix_preset_options(&name);
            if was_linked && preset_options.is_none() {
                self.forget_linked_preset_mirror(&name);
            } else if let Some(options) =
                preset_options.or_else(|| self.audio_preset_options(&name))
            {
                let changed =
                    old_options.as_ref().map(|old| old.sanitized()) != Some(options.sanitized());
                if changed || !self.downmix_backends_match(&options) {
                    self.apply_project_audio_downmix_preset(settings);
                }
            }
        }
        Ok(loaded)
    }

    /// Applies the prefab's selected downmix preset to both audio backends and returns `true`
    /// when it was found and applied.
    pub fn apply_prefab_audio_downmix_preset(&mut self, prefab: &Prefab) -> bool {
        let embedded = prefab.audio_downmix_presets.clone();
        self.import_audio_downmix_presets(&embedded);
        let Some(name) = prefab.audio_downmix_preset().map(str::to_string) else {
            return false;
        };
        let Some(options) = prefab
            .audio_downmix_preset_options(&name)
            .or_else(|| self.audio_preset_options(&name))
        else {
            return false;
        };
        self.define_audio_downmix_preset(&name, options.clone());
        self.set_audio_downmix_options(options);
        true
    }

    /// Reloads a prefab's linked downmix preset file, then applies its selected preset when its
    /// options changed or a backend is not already using them. Returns the loaded flag from
    /// the prefab preset refresh.
    pub fn refresh_prefab_audio_downmix_preset(
        &mut self,
        prefab: &mut Prefab,
    ) -> Result<bool, String> {
        let selected = prefab.audio_downmix_preset().map(str::to_string);
        let was_linked = selected.as_deref().is_some_and(|name| {
            prefab.audio_downmix_presets.get(name).is_none()
                && prefab.audio_downmix_linked_presets().get(name).is_some()
        });
        let old_options = selected.as_deref().and_then(|name| {
            prefab
                .audio_downmix_preset_options(name)
                .or_else(|| self.audio_preset_options(name))
        });
        let loaded = prefab.refresh_linked_audio_downmix_presets()?;
        if let Some(name) = selected {
            let preset_options = prefab.audio_downmix_preset_options(&name);
            if was_linked && preset_options.is_none() {
                self.forget_linked_preset_mirror(&name);
            } else if let Some(options) =
                preset_options.or_else(|| self.audio_preset_options(&name))
            {
                let changed =
                    old_options.as_ref().map(|old| old.sanitized()) != Some(options.sanitized());
                if changed || !self.downmix_backends_match(&options) {
                    self.apply_prefab_audio_downmix_preset(prefab);
                }
            }
        }
        Ok(loaded)
    }

    /// Applies a prefab instance root's selected downmix preset to both audio backends and
    /// returns `true` when the entity has a [`PrefabInstance`] and the preset was applied.
    pub fn apply_prefab_instance_audio_downmix_preset(&mut self, root: Entity) -> bool {
        let Some(instance) = self
            .scene
            .get(root)
            .and_then(|object| object.get::<PrefabInstance>())
        else {
            return false;
        };
        let embedded = instance.audio_downmix_presets.clone();
        let Some(name) = instance.audio_downmix_preset().map(str::to_string) else {
            return false;
        };
        let options = instance
            .audio_downmix_preset_options(&name)
            .or_else(|| self.audio_preset_options(&name));
        self.import_audio_downmix_presets(&embedded);
        let Some(options) = options else {
            return false;
        };
        self.define_audio_downmix_preset(&name, options.clone());
        self.set_audio_downmix_options(options);
        true
    }

    /// Reloads a prefab instance's linked downmix presets relative to its prefab file (or the
    /// scene file for in-memory prefabs), then applies its selected preset when its options
    /// changed or a backend is not already using them.
    pub fn refresh_prefab_instance_audio_downmix_preset(
        &mut self,
        root: Entity,
    ) -> Result<bool, String> {
        let fallback = self.scene.source_file.clone();
        let Some(instance) = self
            .scene
            .get(root)
            .and_then(|object| object.get::<PrefabInstance>())
        else {
            return Err(format!(
                "cannot refresh prefab instance preset: entity {root} has no PrefabInstance"
            ));
        };
        let selected = instance.audio_downmix_preset().map(str::to_string);
        let was_linked = selected.as_deref().is_some_and(|name| {
            instance.audio_downmix_presets.get(name).is_none()
                && instance.audio_downmix_linked_presets().get(name).is_some()
        });
        let old_options = selected.as_deref().and_then(|name| {
            instance
                .audio_downmix_preset_options(name)
                .or_else(|| self.audio_preset_options(name))
        });
        let loaded = {
            let Some(instance) = self
                .scene
                .get_mut(root)
                .and_then(|object| object.get_mut::<PrefabInstance>())
            else {
                return Err(format!(
                    "cannot refresh prefab instance preset: entity {root} has no PrefabInstance"
                ));
            };
            instance.refresh_linked_audio_downmix_presets_with_fallback(fallback.as_deref())?
        };
        if let Some(name) = selected {
            let preset_options = self
                .scene
                .get(root)
                .and_then(|object| object.get::<PrefabInstance>())
                .and_then(|instance| instance.audio_downmix_preset_options(&name));
            if was_linked && preset_options.is_none() {
                self.forget_linked_preset_mirror(&name);
            } else if let Some(options) =
                preset_options.or_else(|| self.audio_preset_options(&name))
            {
                let changed =
                    old_options.as_ref().map(|old| old.sanitized()) != Some(options.sanitized());
                if changed || !self.downmix_backends_match(&options) {
                    self.apply_prefab_instance_audio_downmix_preset(root);
                }
            }
        }
        Ok(loaded)
    }

    /// Refreshes every linked asset and preset loaded in the scene, plus project settings when
    /// supplied, without reopening the scene or project files.
    ///
    /// Reloads the scene's linked downmix preset library, the linked preset library of each
    /// prefab instance root, external meshes and external animation clips (including references
    /// inside prefab instances, resolved relative to each prefab file), and when `settings` is
    /// `Some` reloads the settings' linked preset library. Project presets refresh before scene
    /// presets, so the scene's selected preset is applied last and takes precedence when both
    /// select a preset. Prefab instance preset caches refresh without changing global backend
    /// options; call [`Engine::apply_prefab_instance_audio_downmix_preset`] to apply one.
    /// A reload whose stored data did not change is not counted in the report, and a preset
    /// whose selected options did not change (with matching backends) is not re-applied. Each
    /// category runs independently: a missing or invalid file is recorded in
    /// [`LinkedAssetRefreshReport::errors`] while the other categories still refresh, and a
    /// failed category keeps its previous state. The returned report lists what changed and
    /// any errors.
    pub fn refresh_all_linked_assets(
        &mut self,
        settings: Option<&mut crate::assets::ProjectSettings>,
    ) -> LinkedAssetRefreshReport {
        let mut report = LinkedAssetRefreshReport::default();
        if let Some(settings) = settings {
            let before = settings.audio_downmix_linked_presets().clone();
            match self.refresh_project_audio_downmix_preset(settings) {
                Ok(_) => {
                    report.project_presets_reloaded =
                        before != *settings.audio_downmix_linked_presets();
                }
                Err(error) => report.errors.push(error),
            }
        }
        let before_scene = self.scene.audio_downmix_linked_presets().clone();
        match self.refresh_scene_audio_downmix_preset() {
            Ok(_) => {
                report.scene_presets_reloaded =
                    before_scene != *self.scene.audio_downmix_linked_presets();
            }
            Err(error) => report.errors.push(error),
        }
        let fallback = self.scene.source_file.clone();
        let instances: Vec<(Entity, String, crate::audio::DownmixPresetLibrary)> = self
            .scene
            .objects
            .iter()
            .filter_map(|(&root, object)| {
                object.get::<PrefabInstance>().map(|instance| {
                    (
                        root,
                        instance.prefab_name.clone(),
                        instance.audio_downmix_linked_presets().clone(),
                    )
                })
            })
            .collect();
        for (root, prefab_name, before) in instances {
            let result = match self
                .scene
                .get_mut(root)
                .and_then(|object| object.get_mut::<PrefabInstance>())
            {
                Some(instance) => {
                    instance.refresh_linked_audio_downmix_presets_with_fallback(fallback.as_deref())
                }
                None => continue,
            };
            match result {
                Ok(_) => {
                    let changed = self
                        .scene
                        .get(root)
                        .and_then(|object| object.get::<PrefabInstance>())
                        .map_or(false, |instance| {
                            *instance.audio_downmix_linked_presets() != before
                        });
                    if changed {
                        report.prefab_presets_reloaded += 1;
                    }
                }
                Err(error) => report.errors.push(format!(
                    "prefab instance '{}' (entity {root}): {error}",
                    prefab_name
                )),
            }
        }
        match self.scene.refresh_external_meshes() {
            Ok(count) => report.external_meshes_reloaded = count,
            Err(error) => report.errors.push(error),
        }
        match self.scene.refresh_external_animation_clips() {
            Ok(count) => report.animation_clips_reloaded = count,
            Err(error) => report.errors.push(error),
        }
        report
    }

    /// Applies the project settings' named downmix preset when one is set, returning `true`
    /// when it was found and applied.
    ///
    /// Preset definitions embedded in the settings are imported into both backend libraries
    /// first; the selected name then resolves from the settings' embedded definitions, linked
    /// definitions resolved on load, or the engine libraries for legacy name-only files.
    /// Linked definitions stay runtime-only and are not embedded by applying them.
    pub fn apply_project_audio_downmix_preset(
        &mut self,
        settings: &crate::assets::ProjectSettings,
    ) -> bool {
        let embedded = settings.audio_downmix_presets.clone();
        self.import_audio_downmix_presets(&embedded);
        let Some(name) = settings.audio_downmix_preset().map(str::to_string) else {
            return false;
        };
        let Some(options) = settings
            .audio_downmix_preset_options(&name)
            .or_else(|| self.audio_preset_options(&name))
        else {
            return false;
        };
        self.define_audio_downmix_preset(&name, options.clone());
        self.set_audio_downmix_options(options);
        true
    }

    /// Creates an engine with an empty scene named "Scene" and default services.
    pub fn new() -> Self {
        Self::with_scene(Scene::new("Scene"))
    }

    /// Creates an engine around an existing scene.
    pub fn with_scene(scene: Scene) -> Self {
        let mut ecs = EcsWorld::new();
        ecs.insert_resource(SceneCommands::default());
        ecs.insert_resource(AnimationCommands::default());
        ecs.insert_resource(AudioCommands::default());
        Self {
            scene,
            ecs,
            time: Time::default(),
            input: Input::new(),
            assets: AssetDatabase::new("assets"),
            prefs: PlayerPrefs::default(),
            events: EventBus::new(),
            rng: Rng::new(0x5255_4E49_5459_0001),
            audio: AudioEngine::default(),
            scene_audio: SceneAudioEngine::default(),
            audio_backend: SceneAudioBackend::Builtin,
            render_settings: RenderSettings::default(),
            render_textures: BTreeMap::new(),
            physics_settings: PhysicsSettings::default(),
            physics2d_settings: Physics2DSettings::default(),
            ui: UiState::default(),
            network: NetworkRuntime::new(),
            logs: LogBuffer::default(),
            services: ServiceHub::default(),
            primary_camera: None,
            ui_screen_size: Vec2::new(640.0, 400.0),
            last_render_stats: RenderStats::default(),
            quit_requested: false,
            scripts: HashMap::new(),
            next_script_id: 1,
            removed_scripts: HashSet::new(),
            coroutines: Vec::new(),
            next_coroutine_id: 1,
            physics_runtime: PhysicsRuntime::default(),
            physics2d_runtime: Physics2DRuntime::default(),
            pending_destroy: Vec::new(),
            ecs_initialized: false,
            ecs_clear_count: 0,
            ecs_links: HashMap::new(),
            ui_occlusion: UiDepthCache::default(),
        }
    }

    // ---------------------------------------------------------------- scripts

    /// Attaches a behaviour to `entity`. Returns false when the entity does not exist.
    pub fn add_behaviour<B: Behaviour + 'static>(&mut self, entity: Entity, behaviour: B) -> bool {
        self.add_behaviour_boxed(entity, Box::new(behaviour))
    }

    /// Attaches a boxed behaviour to `entity`. Returns false when the entity does not exist.
    pub fn add_behaviour_boxed(&mut self, entity: Entity, behaviour: Box<dyn Behaviour>) -> bool {
        if !self.scene.contains(entity) {
            return false;
        }
        let id = self.next_script_id;
        self.next_script_id = self.next_script_id.wrapping_add(1).max(1);
        self.scripts.entry(entity).or_default().push(ScriptEntry {
            id,
            behaviour,
            awakened: false,
            started: false,
            enabled: false,
        });
        true
    }

    /// Removes the behaviour at `index` on `entity` (creation order). Its `on_disable`/`on_destroy`
    /// callbacks are not invoked.
    pub fn remove_behaviour(&mut self, entity: Entity, index: usize) -> bool {
        let Some(list) = self.scripts.get_mut(&entity) else {
            return false;
        };
        if index >= list.len() {
            return false;
        }
        let entry = list.remove(index);
        self.removed_scripts.insert(entry.id);
        if list.is_empty() {
            self.scripts.remove(&entity);
        }
        true
    }

    /// Number of behaviours attached to `entity`.
    pub fn behaviour_count(&self, entity: Entity) -> usize {
        self.scripts.get(&entity).map(|v| v.len()).unwrap_or(0)
    }

    fn with_entity_scripts<R>(
        &mut self,
        entity: Entity,
        f: impl FnOnce(&mut Engine, Entity, &mut Vec<ScriptEntry>) -> R,
    ) -> R {
        let mut entries = self.scripts.remove(&entity).unwrap_or_default();
        let result = f(self, entity, &mut entries);
        entries.retain(|e| !self.removed_scripts.remove(&e.id));
        if let Some(mut added) = self.scripts.remove(&entity) {
            added.retain(|e| !self.removed_scripts.remove(&e.id));
            entries.append(&mut added);
        }
        if entries.is_empty() {
            self.scripts.remove(&entity);
        } else {
            self.scripts.insert(entity, entries);
        }
        result
    }

    fn script_entities(&self) -> Vec<Entity> {
        let mut entities: Vec<Entity> = self.scripts.keys().copied().collect();
        entities.sort_unstable();
        entities
    }

    /// Dispatches a callback to every awakened behaviour on an active entity.
    fn dispatch_entity(
        &mut self,
        entity: Entity,
        mut f: impl FnMut(&mut dyn Behaviour, &mut Engine, Entity),
    ) {
        if !self.scripts.contains_key(&entity)
            || !self.scene.contains(entity)
            || !self.scene.is_active(entity)
        {
            return;
        }
        self.with_entity_scripts(entity, |eng, e, entries| {
            for entry in entries.iter_mut() {
                if entry.awakened {
                    f(&mut *entry.behaviour, eng, e);
                }
            }
        });
    }

    fn process_lifecycle(&mut self) {
        for entity in self.script_entities() {
            let exists = self.scene.contains(entity);
            let active = exists && self.scene.is_active(entity);
            if !exists {
                self.with_entity_scripts(entity, |eng, e, entries| {
                    for entry in entries.iter_mut() {
                        if !entry.awakened {
                            continue;
                        }
                        if entry.enabled {
                            entry.enabled = false;
                            entry.behaviour.on_disable(eng, e);
                        }
                        entry.behaviour.on_destroy(eng, e);
                    }
                    entries.clear();
                });
                self.scripts.remove(&entity);
                continue;
            }
            self.with_entity_scripts(entity, |eng, e, entries| {
                for entry in entries.iter_mut() {
                    if active {
                        if !entry.awakened {
                            entry.awakened = true;
                            entry.behaviour.awake(eng, e);
                        }
                        if !entry.enabled && entry.awakened {
                            entry.enabled = true;
                            entry.behaviour.on_enable(eng, e);
                        }
                        if !entry.started && entry.enabled {
                            entry.started = true;
                            entry.behaviour.start(eng, e);
                        }
                    } else if entry.enabled {
                        entry.enabled = false;
                        entry.behaviour.on_disable(eng, e);
                    }
                }
            });
        }
    }

    // ------------------------------------------------------------- coroutines

    /// Starts a coroutine. The closure runs on the next frame's coroutine phase and each time its
    /// previous wait finishes, and returns the next [`CoroutineAction`].
    pub fn start_coroutine<F>(&mut self, f: F) -> CoroutineHandle
    where
        F: FnMut(&mut Engine) -> CoroutineAction + 'static,
    {
        let handle = CoroutineHandle(self.next_coroutine_id);
        self.next_coroutine_id = self.next_coroutine_id.wrapping_add(1).max(1);
        self.coroutines.push(CoroutineEntry {
            handle,
            func: Box::new(f),
            wait: CoroutineWait::None,
        });
        handle
    }

    /// Stops and removes a coroutine. Returns true when it was found.
    pub fn stop_coroutine(&mut self, handle: CoroutineHandle) -> bool {
        if let Some(pos) = self.coroutines.iter().position(|c| c.handle == handle) {
            self.coroutines.remove(pos);
            true
        } else {
            false
        }
    }

    /// Number of coroutines currently alive.
    pub fn coroutine_count(&self) -> usize {
        self.coroutines.len()
    }

    fn step_coroutines(&mut self, dt: f32) {
        let mut list = std::mem::take(&mut self.coroutines);
        let mut i = 0usize;
        while i < list.len() {
            let mut ready = false;
            match &mut list[i].wait {
                CoroutineWait::None => ready = true,
                CoroutineWait::Seconds(remaining) => {
                    *remaining -= dt;
                    if *remaining <= 0.0 {
                        ready = true;
                    }
                }
                CoroutineWait::Frames(frames) => {
                    if *frames == 0 {
                        ready = true;
                    } else {
                        *frames -= 1;
                    }
                }
                CoroutineWait::Until(predicate) => {
                    if predicate(self) {
                        ready = true;
                    }
                }
            }
            if !ready {
                i += 1;
                continue;
            }
            let mut entry = list.remove(i);
            entry.wait = CoroutineWait::None;
            let action = (entry.func)(self);
            let stop = match action {
                CoroutineAction::Continue => false,
                CoroutineAction::WaitSeconds(seconds) => {
                    entry.wait = CoroutineWait::Seconds(if seconds.is_finite() {
                        seconds.max(0.0)
                    } else {
                        0.0
                    });
                    false
                }
                CoroutineAction::WaitFrames(frames) => {
                    entry.wait = CoroutineWait::Frames(frames);
                    false
                }
                CoroutineAction::WaitUntil(predicate) => {
                    entry.wait = CoroutineWait::Until(predicate);
                    false
                }
                CoroutineAction::Stop => true,
            };
            if !stop {
                let pos = i.min(list.len());
                list.insert(pos, entry);
                i = pos + 1;
            }
        }
        if !self.coroutines.is_empty() {
            let added = std::mem::take(&mut self.coroutines);
            list.extend(added);
        }
        self.coroutines = list;
    }

    // ----------------------------------------------------------- object helpers

    /// Schedules an entity and its subtree for destruction at the end of the current frame.
    pub fn destroy(&mut self, entity: Entity) {
        if self.scene.contains(entity) && !self.pending_destroy.contains(&entity) {
            self.pending_destroy.push(entity);
        }
    }

    fn collect_subtree(scene: &Scene, entity: Entity, out: &mut Vec<Entity>) {
        out.push(entity);
        for &child in scene.children(entity) {
            Self::collect_subtree(scene, child, out);
        }
    }

    /// Instantly destroys `entity`, invoking `on_disable`/`on_destroy` for its scripts and its
    /// subtree.
    pub fn destroy_immediate(&mut self, entity: Entity) {
        if !self.scene.contains(entity) {
            return;
        }
        let mut all = Vec::new();
        Self::collect_subtree(&self.scene, entity, &mut all);
        for &e in &all {
            self.with_entity_scripts(e, |eng, e, entries| {
                for entry in entries.iter_mut() {
                    if !entry.awakened {
                        continue;
                    }
                    if entry.enabled {
                        entry.enabled = false;
                        entry.behaviour.on_disable(eng, e);
                    }
                    entry.behaviour.on_destroy(eng, e);
                }
                entries.clear();
            });
            self.scripts.remove(&e);
        }
        self.scene.destroy(entity);
        for &destroyed_scene in &all {
            let linked: Vec<EcsEntity> = self
                .ecs_links
                .iter()
                .filter(|(_, &scene_entity)| scene_entity == destroyed_scene)
                .map(|(&ecs_entity, _)| ecs_entity)
                .collect();
            for ecs_entity in linked {
                self.ecs_links.remove(&ecs_entity);
                let active_link = self
                    .ecs
                    .get::<SceneLink>(ecs_entity)
                    .map(|link| link.entity == destroyed_scene)
                    .unwrap_or(false);
                if active_link {
                    self.ecs.despawn(ecs_entity);
                }
            }
        }
        self.pending_destroy.retain(|&e| self.scene.contains(e));
    }

    fn flush_destroyed(&mut self) {
        let pending = std::mem::take(&mut self.pending_destroy);
        for root in pending {
            if self.scene.contains(root) {
                self.destroy_immediate(root);
            }
        }
    }

    /// Instantiates a prefab into the scene. Returns `None` and logs an error on failure.
    pub fn instantiate(&mut self, prefab: &Prefab) -> Option<Entity> {
        match prefab.instantiate(&mut self.scene) {
            Ok(entity) => Some(entity),
            Err(error) => {
                self.logs.error(
                    format!("prefab could not be instantiated: {error}"),
                    self.time.time,
                );
                None
            }
        }
    }

    /// Creates a renderable primitive object with a mesh filter and renderer.
    pub fn create_primitive(&mut self, kind: Primitive, name: impl Into<String>) -> Entity {
        let mesh = match kind {
            Primitive::Cube => Mesh::cube(),
            Primitive::Sphere => Mesh::uv_sphere(0.5, 16, 24),
            Primitive::Capsule => Mesh::capsule(0.5, 2.0, 8, 16),
            Primitive::Cylinder => Mesh::cylinder(0.5, 2.0, 24),
            Primitive::Cone => Mesh::cone(0.5, 1.0, 24),
            Primitive::Torus => Mesh::torus(1.0, 0.35, 24, 12),
            Primitive::Quad => Mesh::quad(1.0, 1.0),
            Primitive::Plane => Mesh::plane(10.0, 10.0, 10, 10),
        };
        let material = match kind {
            Primitive::Torus => Material::pbr(Color::from_rgb8(212, 175, 72), 0.9, 0.65),
            Primitive::Sphere => Material::pbr(Color::from_rgb8(190, 70, 60), 0.4, 0.6),
            Primitive::Cube => Material::pbr(Color::from_rgb8(200, 200, 205), 0.0, 0.35),
            _ => Material::phong(Color::from_rgb8(170, 178, 190)),
        };
        let entity = self.scene.create_game_object(name);
        let (filter, renderer) = MeshRenderer::from_mesh(mesh, material);
        if let Some(obj) = self.scene.get_mut(entity) {
            obj.add(filter);
            obj.add(renderer);
        }
        entity
    }

    /// Creates a camera object and makes it the primary camera.
    pub fn create_camera(&mut self) -> Entity {
        let entity = self.scene.create_game_object("Main Camera");
        if let Some(obj) = self.scene.get_mut(entity) {
            obj.add(Camera::default());
        }
        self.primary_camera = Some(entity);
        entity
    }

    /// Creates a directional light with shadows enabled.
    pub fn create_light(&mut self) -> Entity {
        let entity = self.scene.create_game_object("Directional Light");
        if let Some(obj) = self.scene.get_mut(entity) {
            obj.add(Light::directional(Color::WHITE, 1.0).with_shadows(true));
        }
        self.scene
            .set_euler_angles(entity, Vec3::new(50.0, -30.0, 0.0));
        entity
    }

    /// Creates a terrain object with a generated mesh, renderer and collider.
    pub fn create_terrain(&mut self, name: impl Into<String>, data: TerrainData) -> Entity {
        let mesh = Terrain::build_mesh(&data);
        let entity = self.scene.create_game_object(name);
        if let Some(obj) = self.scene.get_mut(entity) {
            obj.add(Terrain::new(data));
            obj.add(TerrainCollider::new());
            let (filter, renderer) = MeshRenderer::from_mesh(mesh, terrain::terrain_material());
            obj.add(filter);
            obj.add(renderer);
        }
        entity
    }

    // ------------------------------------------------------------- ECS bridge

    /// Creates an ECS entity and a linked scene object named `name`, returning the ECS entity.
    ///
    /// The ECS entity receives [`SceneLink`] and a [`Transform`] copied from the new scene
    /// object. Use [`Engine::ecs_scene_entity`] or [`Engine::ecs_scene_mut`] to add rendering or
    /// physics components to the scene object.
    pub fn spawn_ecs_object(&mut self, name: impl Into<String>) -> EcsEntity {
        self.detect_ecs_clear();
        let scene_entity = self.scene.create_game_object(name);
        let ecs_entity = self.ecs.spawn();
        self.link_ecs_entity(ecs_entity, scene_entity);
        ecs_entity
    }

    /// Links a live ECS entity to an existing scene object and seeds its [`Transform`] from the
    /// object's local transform. Returns `false` when either handle is invalid.
    ///
    /// Links are one-to-one. If the ECS entity was linked before, the old scene object stays
    /// alive and keeps its current pose. If the scene object was linked before, the other ECS
    /// entity is unlinked but stays alive. The ECS entity gets [`SceneLink`] and [`Transform`].
    pub fn link_ecs_entity(&mut self, ecs_entity: EcsEntity, scene_entity: Entity) -> bool {
        self.detect_ecs_clear();
        if !self.ecs.exists(ecs_entity) || !self.scene.contains(scene_entity) {
            return false;
        }
        self.ecs_links.remove(&ecs_entity);
        let previous: Vec<EcsEntity> = self
            .ecs_links
            .iter()
            .filter(|(_, &scene)| scene == scene_entity)
            .map(|(&ecs_entity, _)| ecs_entity)
            .collect();
        for other in previous {
            self.ecs_links.remove(&other);
            let _ = self.ecs.remove::<SceneLink>(other);
        }
        let Some(transform) = self
            .scene
            .get(scene_entity)
            .map(|obj| obj.transform.clone())
        else {
            return false;
        };
        self.ecs_links.insert(ecs_entity, scene_entity);
        self.ecs.insert(
            ecs_entity,
            SceneLink {
                entity: scene_entity,
            },
        );
        self.ecs.insert(ecs_entity, transform);
        true
    }

    /// Despawns an ECS entity and immediately destroys its linked scene object, if any.
    ///
    /// Returns `false` when the ECS entity is not alive. A stale handle does not destroy a
    /// scene object.
    pub fn despawn_ecs_object(&mut self, ecs_entity: EcsEntity) -> bool {
        self.detect_ecs_clear();
        if !self.ecs.exists(ecs_entity) {
            return false;
        }
        let scene_entity = self.ecs_links.remove(&ecs_entity);
        self.ecs.despawn(ecs_entity);
        if let Some(scene_entity) = scene_entity {
            if self.scene.contains(scene_entity) {
                self.destroy_immediate(scene_entity);
            }
        }
        true
    }

    /// Returns the live scene object linked to `ecs_entity`, if the link is still valid.
    pub fn ecs_scene_entity(&self, ecs_entity: EcsEntity) -> Option<Entity> {
        if self.ecs.clear_count() != self.ecs_clear_count {
            return None;
        }
        let scene_entity = *self.ecs_links.get(&ecs_entity)?;
        if !self.ecs.exists(ecs_entity) || !self.scene.contains(scene_entity) {
            return None;
        }
        let link = self.ecs.get::<SceneLink>(ecs_entity)?;
        if link.entity != scene_entity {
            return None;
        }
        Some(scene_entity)
    }

    /// Mutably borrows the scene object linked to `ecs_entity`.
    pub fn ecs_scene_mut(&mut self, ecs_entity: EcsEntity) -> Option<&mut GameObject> {
        let scene_entity = self.ecs_scene_entity(ecs_entity)?;
        self.scene.get_mut(scene_entity)
    }

    /// Returns the live ECS entity linked to `scene_entity`, if any.
    pub fn scene_ecs_entity(&self, scene_entity: Entity) -> Option<EcsEntity> {
        let (&ecs_entity, _) = self
            .ecs_links
            .iter()
            .find(|(_, &scene)| scene == scene_entity)?;
        if self.ecs_scene_entity(ecs_entity) == Some(scene_entity) {
            Some(ecs_entity)
        } else {
            None
        }
    }

    /// Reconciles the link table and applies linked ECS [`Transform`] values to scene objects.
    ///
    /// A despawned ECS entity destroys its linked scene object. A destroyed scene object removes
    /// [`SceneLink`] from its ECS entity and despawns it. Removing [`SceneLink`] from a live ECS
    /// entity unlinks it without destroying its scene object. Linked entities without a
    /// [`Transform`] get one copied from the scene object.
    pub fn sync_ecs_to_scene(&mut self) {
        let entries = self.reconcile_ecs_links();
        for (ecs_entity, scene_entity) in entries {
            let transform = if let Some(transform) = self.ecs.get::<Transform>(ecs_entity).cloned()
            {
                transform
            } else {
                let Some(transform) = self
                    .scene
                    .get(scene_entity)
                    .map(|obj| obj.transform.clone())
                else {
                    continue;
                };
                self.ecs.insert(ecs_entity, transform.clone());
                transform
            };
            self.scene
                .set_local_position(scene_entity, transform.local_position);
            self.scene
                .set_local_rotation(scene_entity, transform.local_rotation);
            self.scene
                .set_local_scale(scene_entity, transform.local_scale);
        }
    }

    /// Reconciles the link table and copies scene object local transforms into linked ECS
    /// [`Transform`] components.
    ///
    /// Use this after moving scene objects or after physics steps so ECS systems see the new
    /// poses. Link cleanup matches [`Engine::sync_ecs_to_scene`].
    pub fn sync_scene_to_ecs(&mut self) {
        let entries = self.reconcile_ecs_links();
        for (ecs_entity, scene_entity) in entries {
            self.copy_scene_transform_to_ecs(ecs_entity, scene_entity);
        }
    }

    fn copy_scene_transform_to_ecs(&mut self, ecs_entity: EcsEntity, scene_entity: Entity) {
        let Some(transform) = self
            .scene
            .get(scene_entity)
            .map(|object| object.transform.clone())
        else {
            return;
        };
        if let Some(slot) = self.ecs.get_mut::<Transform>(ecs_entity) {
            slot.local_position = transform.local_position;
            slot.local_rotation = transform.local_rotation;
            slot.local_scale = transform.local_scale;
        } else {
            self.ecs.insert(ecs_entity, transform);
        }
    }

    fn reconcile_ecs_links(&mut self) -> Vec<(EcsEntity, Entity)> {
        self.detect_ecs_clear();
        let entries: Vec<(EcsEntity, Entity)> = self
            .ecs_links
            .iter()
            .map(|(&ecs_entity, &scene_entity)| (ecs_entity, scene_entity))
            .collect();
        let mut valid = Vec::new();
        for (ecs_entity, scene_entity) in entries {
            if !self.ecs.exists(ecs_entity) {
                self.ecs_links.remove(&ecs_entity);
                if self.scene.contains(scene_entity) {
                    self.destroy_immediate(scene_entity);
                }
                continue;
            }
            if !self.scene.contains(scene_entity) {
                self.ecs_links.remove(&ecs_entity);
                self.ecs.despawn(ecs_entity);
                continue;
            }
            match self.ecs.get::<SceneLink>(ecs_entity).copied() {
                Some(link) if link.entity == scene_entity => {
                    valid.push((ecs_entity, scene_entity));
                }
                _ => {
                    self.ecs_links.remove(&ecs_entity);
                    let _ = self.ecs.remove::<SceneLink>(ecs_entity);
                }
            }
        }
        valid
    }

    fn set_ecs_time(&mut self, delta_time: f32) {
        let time = EcsTime {
            delta_time,
            frame_delta_time: self.time.delta_time,
            time: self.time.time,
            fixed_delta_time: self.time.fixed_delta_time,
            fixed_time: self.time.fixed_time,
        };
        self.ecs.insert_resource(time);
        if self.ecs.resource::<SceneCommands>().is_none() {
            self.ecs.insert_resource(SceneCommands::default());
        }
        if self.ecs.resource::<AnimationCommands>().is_none() {
            self.ecs.insert_resource(AnimationCommands::default());
        }
        if self.ecs.resource::<AudioCommands>().is_none() {
            self.ecs.insert_resource(AudioCommands::default());
        }
    }

    fn detect_ecs_clear(&mut self) {
        if self.ecs.clear_count() != self.ecs_clear_count {
            self.ecs_clear_count = self.ecs.clear_count();
            self.ecs_links.clear();
            self.ecs_initialized = false;
            self.ecs.insert_resource(SceneCommands::default());
            self.ecs.insert_resource(AnimationCommands::default());
            self.ecs.insert_resource(AudioCommands::default());
        }
    }

    fn apply_scene_commands(&mut self) {
        let pending = self
            .ecs
            .resource_mut::<SceneCommands>()
            .map(SceneCommands::drain)
            .unwrap_or_default();
        for command in pending {
            if !self.ecs.exists(command.ecs_entity)
                || self.ecs_links.contains_key(&command.ecs_entity)
            {
                continue;
            }
            let scene_entity = self.scene.create_game_object(command.name);
            if let Some(transform) = self.ecs.get::<Transform>(command.ecs_entity).cloned() {
                self.scene
                    .set_local_position(scene_entity, transform.local_position);
                self.scene
                    .set_local_rotation(scene_entity, transform.local_rotation);
                self.scene
                    .set_local_scale(scene_entity, transform.local_scale);
            }
            if let Some(setup) = command.setup {
                setup(self, scene_entity);
            }
            if !self.scene.contains(scene_entity) {
                continue;
            }
            if !self.link_ecs_entity(command.ecs_entity, scene_entity) {
                self.destroy_immediate(scene_entity);
            }
        }
    }

    fn with_scene_animator(&mut self, scene_entity: Entity, f: impl FnOnce(&mut Animator)) {
        if let Some(animator) = self
            .scene
            .get_mut(scene_entity)
            .and_then(|object| object.get_mut::<Animator>())
        {
            f(animator);
        }
    }

    fn apply_animation_commands(&mut self) {
        let pending = self
            .ecs
            .resource_mut::<AnimationCommands>()
            .map(AnimationCommands::drain)
            .unwrap_or_default();
        for command in pending {
            let Some(scene_entity) = self.ecs_scene_entity(command.ecs_entity()) else {
                continue;
            };
            match command {
                AnimationCommand::PlayClip { clip, .. } => {
                    self.with_scene_animator(scene_entity, |animator| {
                        let _ = animator.play_clip(&clip);
                    });
                }
                AnimationCommand::CrossfadeToClip { clip, duration, .. } => {
                    self.with_scene_animator(scene_entity, |animator| {
                        let _ = animator.crossfade_to_clip(&clip, duration);
                    });
                }
                AnimationCommand::SetSpeed { speed, .. } => {
                    self.with_scene_animator(scene_entity, |animator| {
                        animator.set_speed(speed);
                    });
                }
                AnimationCommand::StopClip { .. } => {
                    self.with_scene_animator(scene_entity, |animator| {
                        animator.stop_clip();
                    });
                }
                AnimationCommand::SetLayerWeight { layer, weight, .. } => {
                    self.with_scene_animator(scene_entity, |animator| {
                        animator.set_layer_weight(&layer, weight);
                    });
                }
                AnimationCommand::SetLayerSpeed { layer, speed, .. } => {
                    self.with_scene_animator(scene_entity, |animator| {
                        animator.set_layer_speed(&layer, speed);
                    });
                }
                AnimationCommand::SetLayerEnabled { layer, enabled, .. } => {
                    self.with_scene_animator(scene_entity, |animator| {
                        animator.set_layer_enabled(&layer, enabled);
                    });
                }
                AnimationCommand::SetRootMotion { enabled, .. } => {
                    self.with_scene_animator(scene_entity, |animator| {
                        animator.set_root_motion(enabled);
                    });
                }
                AnimationCommand::ResetRootMotion { .. } => {
                    self.with_scene_animator(scene_entity, |animator| {
                        animator.reset_root_motion();
                    });
                }
                AnimationCommand::ApplyRootMotion { .. } => {
                    let dt = self
                        .ecs
                        .resource::<EcsTime>()
                        .map(|time| time.delta_time)
                        .unwrap_or(0.0);
                    self.apply_root_motion_to_linked(scene_entity, dt);
                }
            }
        }
    }

    fn apply_audio_commands(&mut self) {
        let pending = self
            .ecs
            .resource_mut::<AudioCommands>()
            .map(AudioCommands::drain)
            .unwrap_or_default();
        for command in pending {
            let Some(scene_entity) = self.ecs_scene_entity(command.ecs_entity()) else {
                continue;
            };
            self.apply_audio_command(scene_entity, command);
        }
    }

    fn apply_audio_command(&mut self, scene_entity: Entity, command: AudioCommand) {
        match self.audio_backend {
            SceneAudioBackend::Builtin => {
                command.apply(&mut self.audio, &mut self.scene, scene_entity);
            }
            SceneAudioBackend::Core => {
                command.apply(&mut self.scene_audio, &mut self.scene, scene_entity);
            }
        }
    }

    /// Applies one linked animator's extracted root motion to its scene object through
    /// `character_move`, then copies the new local pose into the linked ECS transform so the
    /// following ECS-to-scene sync keeps the move.
    fn apply_root_motion_to_linked(&mut self, scene_entity: Entity, dt: f32) {
        if !self.scene.contains(scene_entity) || !self.scene.is_active(scene_entity) {
            return;
        }
        let has_controller = self
            .scene
            .get(scene_entity)
            .and_then(|object| object.get::<CharacterController>())
            .is_some_and(|controller| controller.enabled);
        if !has_controller {
            return;
        }
        let Some(delta) = self
            .scene
            .get_mut(scene_entity)
            .and_then(|object| object.get_mut::<Animator>())
            .map(|animator| animator.take_root_motion_slice(dt))
        else {
            return;
        };
        if !delta.has_motion() {
            return;
        }
        let rotation = self.scene.rotation(scene_entity);
        self.scene
            .set_rotation(scene_entity, (delta.rotation * rotation).normalized());
        let _ = character_move(&mut self.scene, scene_entity, delta.position, dt);
        if let Some(ecs_entity) = self.scene_ecs_entity(scene_entity) {
            self.copy_scene_transform_to_ecs(ecs_entity, scene_entity);
        }
    }

    // ------------------------------------------------------------- frame loop

    /// Requests application quit: calls `on_application_quit` on all active scripts and sets
    /// [`Engine::quit_requested`].
    pub fn quit(&mut self) {
        self.quit_requested = true;
        for entity in self.script_entities() {
            if !self.scene.contains(entity) || !self.scene.is_active(entity) {
                continue;
            }
            self.with_entity_scripts(entity, |eng, e, entries| {
                for entry in entries.iter_mut() {
                    if entry.awakened {
                        entry.behaviour.on_application_quit(eng, e);
                    }
                }
            });
        }
    }

    /// Runs one frame with raw delta time `dt` (seconds).
    ///
    /// Order: UI events -> lifecycle (Awake/OnEnable/Start) -> ECS Init (first frame only) ->
    /// script Update -> ECS Update -> fixed loop (script FixedUpdate, ECS FixedUpdate, physics,
    /// collision callbacks) -> animation/timeline -> AI -> particles -> trails -> video ->
    /// network -> coroutines -> scene audio mix (built-in engine or core bridge) -> script
    /// LateUpdate -> ECS LateUpdate -> deferred
    /// destroy -> input end. Scene transforms and linked ECS [`Transform`] components sync
    /// before and after each ECS stage, and after physics and destruction. Queued
    /// [`SceneCommands`], [`AnimationCommands`] and [`AudioCommands`] apply right after each
    /// ECS stage; audio commands go through the active [`SceneAudioBackend`], so Init, Update
    /// and FixedUpdate commands take effect before that frame's audio mix and LateUpdate commands
    /// take effect on the next mix.
    pub fn update(&mut self, dt: f32) {
        self.time.begin_frame(dt);
        let scaled_dt = self.time.delta_time;

        // UI pointer/keyboard processing and callbacks. Camera-aware layout lets world-space
        // canvases receive pointer and keyboard input.
        let camera_context = self.active_camera().and_then(|entity| {
            let camera = self
                .scene
                .get(entity)
                .and_then(|obj| obj.get::<Camera>())
                .cloned()?;
            let world = self.scene.world_matrix(entity);
            Some((entity, camera, world))
        });
        let layout = match &camera_context {
            Some((entity, camera, world)) => ui::compute_with_camera(
                &self.scene,
                self.ui_screen_size,
                Some((*entity, camera, *world)),
            ),
            None => ui::compute(&self.scene, self.ui_screen_size),
        };
        // Use the last rendered world depth for the same camera and size so hidden canvases do
        // not take pointer events. A camera switch, layout size change or camera render target
        // ignores the stale cache.
        let depth_camera = camera_context.as_ref().and_then(|(entity, camera, world)| {
            if camera.target_texture.is_none() {
                Some((*entity, *world))
            } else {
                None
            }
        });
        let ui_events = match self
            .ui_occlusion
            .depth_for(self.ui_screen_size, depth_camera)
        {
            Some(depth) => ui::step_ui_with_depth(
                &mut self.scene,
                &self.input,
                &layout,
                &mut self.ui,
                scaled_dt,
                depth,
            ),
            None => ui::step_ui(
                &mut self.scene,
                &self.input,
                &layout,
                &mut self.ui,
                scaled_dt,
            ),
        };
        for event in &ui_events {
            let target = event.target;
            self.dispatch_entity(target, |behaviour, eng, e| {
                behaviour.on_ui_event(eng, e, event)
            });
        }

        // Lifecycle: Awake, OnEnable, Start.
        self.process_lifecycle();
        self.detect_ecs_clear();

        // ECS Init runs once per engine, after lifecycle scripts have created any links.
        if !self.ecs_initialized {
            self.ecs_initialized = true;
            self.sync_scene_to_ecs();
            let delta_time = self.time.delta_time;
            self.set_ecs_time(delta_time);
            self.ecs.run_stage(ecs::STAGE_INIT);
            self.apply_scene_commands();
            self.apply_animation_commands();
            self.apply_audio_commands();
            self.sync_ecs_to_scene();
        }

        // Update.
        for entity in self.script_entities() {
            self.dispatch_entity(entity, |behaviour, eng, e| behaviour.update(eng, e));
        }
        self.sync_scene_to_ecs();
        self.set_ecs_time(scaled_dt);
        self.ecs.run_stage(ecs::STAGE_UPDATE);
        self.apply_scene_commands();
        self.apply_animation_commands();
        self.apply_audio_commands();
        self.sync_ecs_to_scene();

        // Fixed timestep loop.
        let mut fixed_steps = 0u32;
        let cap = self.time.max_fixed_steps.max(1).saturating_add(1);
        while let Some(fixed_dt) = self.time.next_fixed() {
            fixed_steps += 1;
            if fixed_steps > cap {
                break;
            }
            for entity in self.script_entities() {
                self.dispatch_entity(entity, |behaviour, eng, e| behaviour.fixed_update(eng, e));
            }
            self.sync_scene_to_ecs();
            self.set_ecs_time(fixed_dt);
            self.ecs.run_stage(ecs::STAGE_FIXED_UPDATE);
            self.apply_scene_commands();
            self.apply_animation_commands();
            self.apply_audio_commands();
            self.sync_ecs_to_scene();
            let events = step_physics(
                &mut self.scene,
                &self.physics_settings,
                &mut self.physics_runtime,
                fixed_dt,
            );
            self.dispatch_physics_events(&events);
            let events2d = step_physics2d(
                &mut self.scene,
                &self.physics2d_settings,
                &mut self.physics2d_runtime,
                fixed_dt,
            );
            self.dispatch_physics2d_events(&events2d);
            self.sync_scene_to_ecs();
        }

        // Animation and timelines.
        let animation_events = animation::step_animators(&mut self.scene, scaled_dt);
        for (entity, event) in &animation_events {
            let entity = *entity;
            self.dispatch_entity(entity, |behaviour, eng, e| {
                behaviour.on_animation_event(eng, e, event)
            });
        }
        let director_events = animation::step_director(&mut self.scene, scaled_dt);
        if !director_events.is_empty() {
            let targets = self.script_entities();
            for event in &director_events {
                for &entity in &targets {
                    self.dispatch_entity(entity, |behaviour, eng, e| {
                        behaviour.on_animation_event(eng, e, event)
                    });
                }
            }
        }

        // AI, particles, trails, video.
        ai::step_ai(&mut self.scene, scaled_dt);
        particles::step_particles(&mut self.scene, scaled_dt);
        crate::render::step_trails(&mut self.scene, scaled_dt);
        video::step_video(&mut self.scene, scaled_dt);

        // Networking.
        let network_events =
            networking::step_network(&mut self.scene, &mut self.network, scaled_dt);
        for event in network_events {
            match event {
                NetworkEvent::RpcReceived { call, .. } => {
                    let targets: Vec<Entity> = if call.net_id == 0 {
                        self.script_entities()
                    } else {
                        self.network
                            .entity_for_net(call.net_id)
                            .into_iter()
                            .collect()
                    };
                    for entity in targets {
                        self.dispatch_entity(entity, |behaviour, eng, e| {
                            behaviour.on_rpc(eng, e, &call)
                        });
                    }
                }
                NetworkEvent::Warning(message) => self.logs.warn(message, self.time.time),
                _ => {}
            }
        }

        // Coroutines.
        self.step_coroutines(scaled_dt);

        // Scene audio mix through the selected backend.
        match self.audio_backend {
            SceneAudioBackend::Builtin => {
                self.audio.mix(&mut self.scene, scaled_dt);
            }
            SceneAudioBackend::Core => {
                self.scene_audio.mix(&mut self.scene, scaled_dt);
            }
        }

        // LateUpdate.
        for entity in self.script_entities() {
            self.dispatch_entity(entity, |behaviour, eng, e| behaviour.late_update(eng, e));
        }
        self.sync_scene_to_ecs();
        self.set_ecs_time(scaled_dt);
        self.ecs.run_stage(ecs::STAGE_LATE_UPDATE);
        self.apply_scene_commands();
        self.apply_animation_commands();
        self.apply_audio_commands();
        self.sync_ecs_to_scene();

        // Deferred destruction and input frame transition.
        self.flush_destroyed();
        self.sync_scene_to_ecs();
        self.input.end_frame();
    }

    /// Calls [`Engine::update`] repeatedly for `seconds` of simulated time in steps of `step`
    /// seconds.
    pub fn run_for(&mut self, seconds: f32, step: f32) {
        if !(seconds.is_finite() && seconds > 0.0 && step.is_finite() && step > 0.0) {
            return;
        }
        let count = ((seconds / step).ceil() as usize).min(1_000_000);
        for _ in 0..count {
            self.update(step);
        }
    }

    fn dispatch_physics_events(&mut self, events: &PhysicsEvents) {
        for collision in &events.collision_enters {
            for entity in [collision.entity, collision.other] {
                let view = collision.for_entity(entity);
                self.dispatch_entity(entity, |behaviour, eng, e| {
                    behaviour.on_collision_enter(eng, e, &view)
                });
            }
        }
        for collision in &events.collision_exits {
            for entity in [collision.entity, collision.other] {
                let view = collision.for_entity(entity);
                self.dispatch_entity(entity, |behaviour, eng, e| {
                    behaviour.on_collision_exit(eng, e, &view)
                });
            }
        }
        for pair in &events.trigger_enters {
            for entity in [pair.entity_a, pair.entity_b] {
                self.dispatch_entity(entity, |behaviour, eng, e| {
                    behaviour.on_trigger_enter(eng, e, pair)
                });
            }
        }
        for pair in &events.trigger_exits {
            for entity in [pair.entity_a, pair.entity_b] {
                self.dispatch_entity(entity, |behaviour, eng, e| {
                    behaviour.on_trigger_exit(eng, e, pair)
                });
            }
        }
    }

    fn dispatch_physics2d_events(&mut self, events: &crate::physics::Physics2DEvents) {
        for collision in &events.collision_enters {
            for entity in [collision.entity, collision.other] {
                let view = collision.for_entity(entity);
                self.dispatch_entity(entity, |behaviour, eng, e| {
                    behaviour.on_collision_enter_2d(eng, e, &view)
                });
            }
        }
        for collision in &events.collision_exits {
            for entity in [collision.entity, collision.other] {
                let view = collision.for_entity(entity);
                self.dispatch_entity(entity, |behaviour, eng, e| {
                    behaviour.on_collision_exit_2d(eng, e, &view)
                });
            }
        }
        for pair in &events.trigger_enters {
            for entity in [pair.entity_a, pair.entity_b] {
                self.dispatch_entity(entity, |behaviour, eng, e| {
                    behaviour.on_trigger_enter_2d(eng, e, pair)
                });
            }
        }
        for pair in &events.trigger_exits {
            for entity in [pair.entity_a, pair.entity_b] {
                self.dispatch_entity(entity, |behaviour, eng, e| {
                    behaviour.on_trigger_exit_2d(eng, e, pair)
                });
            }
        }
    }

    // ---------------------------------------------------------------- render

    /// Returns the preferred camera for UI input layout: the primary camera when valid, else the
    /// first active, enabled camera in the scene. [`Engine::render_cameras`] lists every camera
    /// that [`Engine::render`] draws.
    pub fn active_camera(&self) -> Option<Entity> {
        if let Some(camera) = self.primary_camera {
            if self.scene.contains(camera) && self.scene.is_active(camera) {
                if let Some(c) = self.scene.get(camera).and_then(|o| o.get::<Camera>()) {
                    if c.enabled {
                        return Some(camera);
                    }
                }
            }
        }
        let mut found = None;
        self.scene.walk(|entity, obj| {
            if found.is_none() && self.scene.is_active(entity) {
                if let Some(camera) = obj.get::<Camera>() {
                    if camera.enabled {
                        found = Some(entity);
                    }
                }
            }
        });
        found
    }

    /// Returns every active, enabled camera in ascending [`Camera::depth`] order. Cameras with the
    /// same depth keep scene walk order. These are the cameras rendered by [`Engine::render`].
    pub fn render_cameras(&self) -> Vec<Entity> {
        let mut cameras: Vec<(Entity, i32)> = Vec::new();
        self.scene.walk(|entity, obj| {
            if self.scene.is_active(entity) {
                if let Some(camera) = obj.get::<Camera>() {
                    if camera.enabled {
                        cameras.push((entity, camera.depth));
                    }
                }
            }
        });
        cameras.sort_by_key(|(_, depth)| *depth);
        cameras.into_iter().map(|(entity, _)| entity).collect()
    }

    /// Creates or replaces the offscreen render texture named `name` at `width` × `height`
    /// pixels (clamped to at least 1). Cameras whose [`Camera::target_texture`] matches `name`
    /// render into it on the next [`Engine::render`].
    pub fn create_render_texture(&mut self, name: impl Into<String>, width: usize, height: usize) {
        let texture = RenderTexture::new(name, width, height);
        self.render_textures.insert(texture.name.clone(), texture);
    }

    /// Returns the offscreen render texture named `name`, if it exists.
    pub fn render_texture(&self, name: &str) -> Option<&RenderTexture> {
        self.render_textures.get(name)
    }

    /// Returns the mutable offscreen render texture named `name`, if it exists.
    pub fn render_texture_mut(&mut self, name: &str) -> Option<&mut RenderTexture> {
        self.render_textures.get_mut(name)
    }

    /// Renders the scene through every active, enabled camera in ascending [`Camera::depth`]
    /// order and returns the main image. Returns an error when the scene has no active camera.
    ///
    /// Each camera renders opaque and transparent world geometry (particle billboards join the
    /// depth-tested transparent pass), tilemaps, and depth-tested `WorldSpace` and
    /// `ScreenSpaceCamera` canvases. Cameras without [`Camera::target_texture`] draw into the main
    /// image at the requested size; cameras with a target render into the matching
    /// [`RenderTexture`] at that target's resolution and leave the main image untouched. Unknown
    /// target names are created lazily at the main render size. Camera results composite inside
    /// their viewport in ascending depth order with per-camera clear flags, so higher depth
    /// cameras draw over lower depth cameras where their clear flags keep or clear pixels.
    /// `DepthOnly` keeps color and clears depth; `Nothing` keeps color and depth and depth-tests
    /// geometry and camera-bound UI against earlier or target content. `Skybox` and `SolidColor`
    /// clear both color and depth. `ScreenSpaceOverlay` canvases draw once on the main image after all cameras;
    /// camera-bound UI draws into each camera's destination. [`Camera::depth`] ties keep scene
    /// walk order. The preferred camera's depth buffer feeds depth-aware UI picking when that
    /// camera renders to the main image.
    pub fn render(&mut self, width: usize, height: usize) -> Result<ImageBuffer, String> {
        let cameras = self.render_cameras();
        let first_camera = *cameras
            .first()
            .ok_or_else(|| "cannot render: no active camera in the scene".to_string())?;
        let w = width.max(1);
        let h = height.max(1);
        let billboards: Vec<Billboard> = particles::collect_billboards(&self.scene)
            .into_iter()
            .map(|b| Billboard {
                position: b.position,
                size: b.size,
                color: b.color,
            })
            .collect();
        let mut image = ImageBuffer::new(w, h, Color::new(0.0, 0.0, 0.0, 0.0));
        let mut screen_depth = vec![f32::INFINITY; w * h];
        let mut stats = RenderStats {
            width: w,
            height: h,
            ..RenderStats::default()
        };
        let screen_size = Vec2::new(w as f32, h as f32);
        let preferred_camera = self
            .active_camera()
            .filter(|entity| cameras.contains(entity))
            .unwrap_or(first_camera);

        for &camera_entity in &cameras {
            let camera = self
                .scene
                .get(camera_entity)
                .and_then(|o| o.get::<Camera>())
                .cloned()
                .unwrap_or_default();
            let camera_world = self.scene.world_matrix(camera_entity);
            let clear_flags = camera.clear_flags();
            let target_name = camera.target_texture.clone();
            if let Some(name) = target_name.as_deref() {
                let target = self
                    .render_textures
                    .entry(name.to_string())
                    .or_insert_with(|| RenderTexture::new(name.to_string(), w, h));
                target.normalize();
            }
            let (render_w, render_h) = target_name
                .as_deref()
                .and_then(|name| self.render_textures.get(name))
                .map(|target| (target.width(), target.height()))
                .unwrap_or((w, h));
            let render_size = Vec2::new(render_w as f32, render_h as f32);
            let frame = render_scene_frame_with_billboards(
                &self.scene,
                camera_entity,
                render_w,
                render_h,
                &self.render_settings,
                &billboards,
            );
            let mut cam_image = frame.image;
            let mut depth = frame.depth;
            let mut cam_stats = frame.stats;

            // Composite this camera only inside its viewport; higher depths draw later.
            let (vx, vy, vw, vh) = camera.viewport_pixels(render_w, render_h);
            let x0 = (vx.floor() as i64).clamp(0, render_w as i64) as usize;
            let x1 = ((vx + vw).ceil() as i64).clamp(0, render_w as i64) as usize;
            let y0 = (vy.floor() as i64).clamp(0, render_h as i64) as usize;
            let y1 = ((vy + vh).ceil() as i64).clamp(0, render_h as i64) as usize;

            // Tilemaps are drawn over the world with their own depth pass. Merge tile depths into
            // the world-surface depth buffer so tilemaps occlude UI rendering and picking.
            tilemap::render_tilemaps_with_occlusion(
                &self.scene,
                &camera,
                camera_world,
                &mut cam_image,
                &mut cam_stats,
                &mut depth,
            );

            // With Nothing, camera-bound UI must depth-test against the destination depth that
            // earlier cameras or previous target renders left behind.
            let mut merged_ui_depth: Option<Vec<f32>> = None;
            if clear_flags == CameraClearFlags::Nothing {
                let prior = match target_name.as_deref() {
                    Some(name) => self
                        .render_textures
                        .get(name)
                        .map(|target| target.depth.as_slice()),
                    None => Some(screen_depth.as_slice()),
                };
                if let Some(prior) = prior {
                    let mut merged = depth.clone();
                    for py in y0..y1 {
                        let row = py * render_w;
                        for px in x0..x1 {
                            let idx = row + px;
                            if let Some(&existing) = prior.get(idx) {
                                if existing < merged[idx] {
                                    merged[idx] = existing;
                                }
                            }
                        }
                    }
                    merged_ui_depth = Some(merged);
                }
            }

            // World-space and camera-space canvases are depth-tested against rendered world
            // surfaces, plus preserved destination depth for Nothing.
            let layout = ui::compute_with_camera(
                &self.scene,
                render_size,
                Some((camera_entity, &camera, camera_world)),
            );
            ui::render_ui_camera_layers(
                &self.scene,
                &layout,
                &mut cam_image,
                &mut cam_stats,
                Some(merged_ui_depth.as_deref().unwrap_or(&depth)),
            );

            if let Some(name) = target_name.as_deref() {
                if let Some(target) = self.render_textures.get_mut(name) {
                    target.normalize();
                    composite_camera_frame(
                        &mut target.image,
                        &mut target.depth,
                        &cam_image,
                        &depth,
                        clear_flags,
                        (x0, y0, x1, y1),
                    );
                }
            } else {
                composite_camera_frame(
                    &mut image,
                    &mut screen_depth,
                    &cam_image,
                    &depth,
                    clear_flags,
                    (x0, y0, x1, y1),
                );
            }
            merge_render_stats(&mut stats, &cam_stats);
            if camera_entity == preferred_camera {
                if target_name.is_some() {
                    self.ui_occlusion.clear();
                } else {
                    self.ui_occlusion.store(
                        screen_depth.clone(),
                        (w, h),
                        camera_entity,
                        camera_world,
                    );
                }
            }
        }

        // Overlay canvases draw once, on top of every camera and its viewport.
        let overlay_camera = preferred_camera;
        let camera = self
            .scene
            .get(overlay_camera)
            .and_then(|o| o.get::<Camera>())
            .cloned()
            .unwrap_or_default();
        let camera_world = self.scene.world_matrix(overlay_camera);
        let overlay_layout = ui::compute_with_camera(
            &self.scene,
            screen_size,
            Some((overlay_camera, &camera, camera_world)),
        );
        ui::render_ui_overlay(&self.scene, &overlay_layout, &mut image, &mut stats);

        self.last_render_stats = stats;
        Ok(image)
    }
}

fn composite_camera_frame(
    destination: &mut ImageBuffer,
    dest_depth: &mut Vec<f32>,
    source: &ImageBuffer,
    source_depth: &[f32],
    clear_flags: CameraClearFlags,
    bounds: (usize, usize, usize, usize),
) {
    let w = destination.width;
    let h = destination.height;
    if w == 0 || h == 0 || source.width != w || source.height != h {
        return;
    }
    let len = w.saturating_mul(h);
    if destination.pixels.len() < len || source.pixels.len() < len {
        return;
    }
    if dest_depth.len() != len {
        dest_depth.resize(len, f32::INFINITY);
    }
    let (x0, y0, x1, y1) = bounds;
    let x0 = x0.min(w);
    let x1 = x1.min(w);
    let y0 = y0.min(h);
    let y1 = y1.min(h);
    for py in y0..y1 {
        let row = py * w;
        for px in x0..x1 {
            let idx = row + px;
            let src_color = source.pixels.get(idx).copied().unwrap_or(Color::CLEAR);
            let src_z = source_depth.get(idx).copied().unwrap_or(f32::INFINITY);
            match clear_flags {
                CameraClearFlags::Skybox | CameraClearFlags::SolidColor => {
                    destination.pixels[idx] = src_color;
                    dest_depth[idx] = src_z;
                }
                CameraClearFlags::DepthOnly => {
                    // Fresh camera depth overwrites old depth inside the viewport.
                    dest_depth[idx] = src_z;
                    if src_color.a.is_finite() {
                        destination.blend_pixel(px as i32, py as i32, src_color);
                    }
                }
                CameraClearFlags::Nothing => {
                    if src_z.is_finite() {
                        if src_z <= dest_depth[idx] + 1e-6 {
                            if src_color.a.is_finite() {
                                destination.blend_pixel(px as i32, py as i32, src_color);
                            }
                            dest_depth[idx] = src_z;
                        }
                    } else if src_color.a.is_finite() {
                        // Pixels with only camera-bound UI have no world depth; keep old depth.
                        destination.blend_pixel(px as i32, py as i32, src_color);
                    }
                }
            }
        }
    }
}

fn merge_render_stats(total: &mut RenderStats, add: &RenderStats) {
    total.visible_objects += add.visible_objects;
    total.draw_calls += add.draw_calls;
    total.triangles_submitted += add.triangles_submitted;
    total.triangles_rasterized += add.triangles_rasterized;
    total.fragments_shaded += add.fragments_shaded;
    total.lights += add.lights;
    total.shadow_casters += add.shadow_casters;
    total.transparent_items += add.transparent_items;
    total.ui_elements += add.ui_elements;
}
