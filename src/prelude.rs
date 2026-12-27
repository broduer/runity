//! Convenience re-exports of the most-used Runity types and every feature module.
//!
//! ```
//! use runity::prelude::*;
//! let mut engine = Engine::new();
//! let cube = engine.create_primitive(Primitive::Cube, "Cube");
//! engine.run_for(0.1, 0.02);
//! assert!(engine.scene.contains(cube));
//! ```

pub use crate::{
    ai, animation, assets, audio, core, ecs, editor, engine, math, networking, particles, physics,
    render, services, terrain, tilemap, ui, video,
};

pub use crate::ai::{
    step_ai, NavLayer, NavMesh, NavMeshAgent, NavMeshBakeSettings, NavMeshObstacle, NavMeshSurface,
};
pub use crate::animation::{
    load_animation_clip, save_animation_clip, AnimationClip, AnimationCommands, AnimationCurve,
    AnimationEvent, AnimationLayer, Animator, AnimatorController, ExternalAnimationClip, Keyframe,
    PlayableDirector, RootMotion, TimelineAsset, TimelineTrack,
};
pub use crate::assets::{
    load_obj, Asset, AssetBundle, AssetDatabase, AssetId, ExternalMesh, ObjModel, ProjectSettings,
};
pub use crate::audio::{
    effective_channel_mask, spatial_lane_gains, AudioClip, AudioCommands, AudioEngine,
    AudioListener, AudioMixer, AudioSource, ChannelMatrix, CrossoverFilter, DownmixOptions,
    DownmixPlan, DownmixPreset, DownmixPresetLibrary, DownmixProcessor, SceneAudioBackend,
    SceneAudioEngine, SpatialListener, WavEncoding, WideDownmixProcessor, CHANNEL_MATRIX_SIZE,
    DOWNMIX_PRESET_VERSION,
};
pub use crate::core::{
    CoroutineAction, CoroutineHandle, Entity, EventBus, GameObject, Input, KeyCode, MouseButton,
    PlayerPrefs, Prefab, PrefabInstance, Scene, Time, Transform, UnityEvent,
};
pub use crate::ecs::{
    EcsEntity, EcsTime, EcsWorld, SceneCommands, SceneLink, SystemStage, STAGE_FIXED_UPDATE,
    STAGE_INIT, STAGE_LATE_UPDATE, STAGE_UPDATE,
};
pub use crate::editor::{Editor, EditorMode};
pub use crate::engine::{Behaviour, Engine, LinkedAssetRefreshReport, Primitive};
pub use crate::math::{Color, Mat4, Quat, Rect, Rng, Vec2, Vec3, Vec4};
pub use crate::networking::{
    NetworkIdentity, NetworkManager, NetworkRole, NetworkRuntime, NetworkTransform,
};
pub use crate::particles::{ParticleBillboard, ParticleSystem};
pub use crate::physics::{
    character_move, raycast, raycast_2d, sphere_cast, step_physics, step_physics2d,
    CharacterController, Collider, Collider2D, ColliderShape, Joint, PhysicsRuntime,
    PhysicsSettings, Rigidbody, Rigidbody2D,
};
pub use crate::render::{
    render_scene, render_scene_frame_with_billboards, step_trails, Camera, CameraClearFlags,
    ImageBuffer, Light, Material, Mesh, MeshFilter, MeshRenderer, RenderFrame, RenderSettings,
    RenderStats, RenderTexture, ShaderKind, SpriteRenderer, Texture2D, TrailRenderer,
};
pub use crate::services::ServiceHub;
pub use crate::terrain::{Terrain, TerrainCollider, TerrainData};
pub use crate::tilemap::{Tile, Tilemap, TilemapCollider, TilemapRenderer};
pub use crate::ui::{
    step_ui, Button, Canvas, CanvasRenderMode, Image, RectTransform, Text, UiEvent, UiEventKind,
    UiLayout, UiState,
};
pub use crate::video::{VideoClip, VideoPlayer};
