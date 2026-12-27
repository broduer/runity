# Runity: Unity-to-Rust Engine Port — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement task-by-task. Steps use checkbox (`- [x]`) syntax. This plan is the source of truth for `runity` (crate version `0.1.0`).

**Goal:** Build Runity, a clean-room Rust game engine that ports the feature areas and programming model of Unity (scene graph, components, rendering, physics, animation, audio, AI, particles, UI, tilemap, terrain, ECS, assets/prefabs, networking, video, editor tooling, local service adapters) into one tested, serializable, dependency-light crate with a CLI and runnable showcase.

**Architecture:** A single Rust library crate `runity` plus the `runity` CLI binary. Modules mirror Unity namespaces (`core`, `render`, `physics`, `animation`, `audio`, `ai`, `particles`, `ui`, `tilemap`, `terrain`, `ecs`, `assets`, `networking`, `video`, `services`, `editor`). `Engine` owns the `Scene`, runtime services, script lifecycle, coroutines, physics state, UI state, audio engine, and network runtime. Components are serializable trait objects (`Box<dyn Component>`) attached to `GameObject`s. Rendering and audio are deterministic CPU implementations so tests and the showcase run headless. The CLI exposes project scaffolding, playback/render, feature listing, and a scriptable terminal editor.

**Tech Stack:** Rust 2021 (stable, tested with 1.100.1), `serde` 1 (derive), `serde_json` 1, `typetag` 0.2, and the local workspace `audio` core crate (standard library only). No GPU, windowing, or audio-device dependency. PNG and WAV are encoded by built-in encoders.

**Spec:** This document (the original `plan.md` was empty; this plan is the agreed design and task list).

## Fidelity Contract

Unity is a proprietary C++ engine plus editor, build toolchain, and cloud services. A literal line-for-line port is not possible or verifiable. Runity ports **feature areas and the programming model** with real, tested implementations, and documents the fidelity level of each area. "ALL Unity features" is handled in three tiers:

| Tier | Meaning | Examples |
|---|---|---|
| **Implemented** | Real deterministic implementation with behavior tests | scene graph, components, serialization, prefabs, math, CPU 3D renderer with shadows and post effects, PNG/WAV, rigid bodies/colliders/joints/raycasts (3D + 2D), character controller, animation clips/curves/animator state machines/crossfade/timeline/IK, audio synthesis/mixing/WAV, navmesh A*, agents, behavior trees, steering/perception, particle system, line/trail rendering, sprites, uGUI-style canvas/layout/widgets/events/text, tilemap + tile collision, terrain sculpting/splat/blend/height collision, DOTS-style ECS, asset database/bundles/player prefs, in-memory networked replication/RPC/ownership, frame-sequence video, local services, undo/redo editor, CLI/REPL editor, showcase. |
| **Provider adapter** | Stable local API where a real backend requires an OS or vendor service | audio output (offline mixer + WAV export instead of a device), analytics/remote config/cloud save/IAP/ads/leaderboards (local provider traits and mock/local implementations), networking transport (in-memory; `Transport` trait is the seam for UDP/sockets), video (image-sequence frames, no MP4/WebM codec). |
| **Not ported** | Proprietary, platform-license, or GPU-driver work outside a headless Rust engine | Unity Editor GUI, Unity Hub/licensing, C# / IL2CPP / Asset Store runtime compatibility, DirectX/Metal/Vulkan console graphics backends, PhysX/Xbox/PlayStation/Switch SDKs, Unity Cloud services, real-time GPU shader compiler, GPU audio DSP, real-time MP4 decoding, AR/VR device SDKs. |

No claim is made of binary compatibility with Unity assets, C# scripts, or `.unity` files. Runity scenes and prefabs use its own versioned JSON format.

## Global Constraints

- Crate name `runity`, edition 2021, version `0.1.0`, license MIT.
- Only dependencies: `serde` (derive), `serde_json`, `typetag`, and the local workspace `audio` core crate (standard library only). No `unsafe` code in the crate (`#![forbid(unsafe_code)]`).
- Deterministic behavior for identical inputs: seeded RNG, fixed-step physics, deterministic renderer and audio mixer.
- All built-in components are `Clone + Serialize + Deserialize + Debug`; runtime-only fields use `#[serde(skip)]` and recreate safely after load.
- World math follows Unity conventions: left-handed, Y up, Z forward, degrees for Euler angles, Euler order ZXY (Z, then X, then Y), quaternions stored `(x, y, z, w)`.
- Public items have doc comments. Errors use `Result` with readable messages; no panics on user input, malformed files, missing entities, invalid hierarchy operations, or empty clip lists.
- `cargo test` must pass without network access after dependencies are fetched; the showcase must run with a single CLI command.

## Unity Feature Area Coverage Map

| Unity area | Runity module | Status |
|---|---|---|
| Math (`Vector2/3/4`, `Quaternion`, `Matrix4x4`, `Rect`, `Bounds`, `Ray`, `Color`, `Mathf`, noise) | `math` | Implemented |
| GameObjects, Components, Transform hierarchy, Scene, tags/layers, active state | `core` | Implemented |
| MonoBehaviour lifecycle, coroutines, messages, Time, Input/actions/touches | `engine`, `core` | Implemented |
| Serialization, prefabs, PlayerPrefs, events (`UnityEvent`) | `core` | Implemented |
| AssetDatabase, Resources, Addressables-style labels, AssetBundles, project files | `assets` | Implemented (local, JSON/binary bundle, OBJ/MTL/PNG mesh import, external mesh path resolution for scenes and prefabs) |
| Camera, Mesh, Material, Shader models (Unlit/Lambert/Phong/PBR/Toon/Wireframe), Texture2D, lights, shadows, skybox, fog, post effects, sprites, line/trail | `render` | Implemented (CPU rasterizer; multi-material submeshes, texture wrap/filter, shadow distance, automatic trail stepping, `RenderFrame` world-surface depth output including transparent geometry, per-camera clear flags and offscreen camera render targets) |
| 3D physics: Rigidbody, Sphere/Box/Capsule/Plane/Mesh colliders, triggers, contacts, Spring/Distance/Fixed/Hinge joints, raycast, spherecast, overlap, CharacterController | `physics` | Implemented (deterministic sweep-and-prune broad phase, sequential-impulse solver with angular inertia, 15-axis box SAT, closest-point capsule-box contacts, triangle mesh contacts for primitives and up-to-four-point mesh-mesh contact manifolds, terrain rotated-footprint contact manifolds, breakable/filtered orientation-aligning joints and sleep delay) |
| 2D physics: Rigidbody2D, Circle/Box colliders, triggers, raycast, overlaps, tilemap ground | `physics` | Implemented (deterministic sweep-and-prune broad phase) |
| AnimationCurve, AnimationClip, AnimatorController state machines, parameters, triggers, crossfade, events, Timeline/PlayableDirector, two-bone IK | `animation` | Implemented (PlayableDirector play-on-awake supported) |
| AudioClip, AudioSource, AudioListener, AudioMixer buses/effects, synthesis, spatial attenuation, WAV I/O, scene bridge to the `audio` core crate | `audio` | Implemented (offline mixer and `audio` core bridge with spatial attenuation and stereo panning and streaming scene sources; core crate adds progressive WAV streaming, 24/32-bit PCM, IEEE float, multichannel and extensible WAV decoding with speaker-mask-aware downmix metadata, 24-bit PCM and 32-bit float WAV encoding with WAVE_FORMAT_EXTENSIBLE channel masks, shared `DownmixPlan`/`DownmixProcessor` mask routing, `DownmixOptions` category gains, per-speaker-bit trims, LFE low-pass crossover and delay in the core mixer, built-in engine, `SceneAudioEngine` and `mix_clips`, explicit target downmixes (`mix_clips_to`, `downmix_to`, `to_stereo`/`to_mono`) and 8/16/24/32-bit PCM plus 32/64-bit float WAV encoding) |
| NavMesh, NavMeshSurface, NavMeshAgent, NavMeshObstacle, OffMeshLink, behavior trees, steering, perception | `ai` | Implemented (transform-aware terrain sampling, layered height-aware scene/auto baking with stacked overhang surfaces and headroom, agent-height filtering, vertical-extent-aware rotated carving, per-agent clearance) |
| ParticleSystem, bursts, shapes, gradients, size curves, billboard rendering, LineRenderer, TrailRenderer | `particles`, `render` | Implemented (automatic trail emission/ageing integrated in Engine) |
| Canvas, RectTransform, anchors, layout groups, fitters, Image/RawImage/Text, Button, Toggle, Slider, Scrollbar, ScrollRect, InputField, Dropdown, Mask/RectMask2D, UI events | `ui` | Implemented (overlay, camera-viewport `ScreenSpaceCamera` canvases honoring `plane_distance`, and projected world-space canvases; camera-space and world-space UI are depth-tested and depth-picked against world surfaces, including tilemaps and transparent geometry; overlapping world-space canvases compare depth) |
| Tilemap, Grid, TilemapRenderer, TilemapCollider | `tilemap` | Implemented |
| Terrain heights, brushes, layers/splat painting, mesh generation, terrain raycast/collision | `terrain` | Implemented (triangulated transform-aware raycasts and height sampling) |
| DOTS-style ECS: entities/generations, sparse-set components, resources, systems | `ecs` | Implemented |
| Networking: transport, server/client/host roles, snapshots, spawning, ownership, RPC relay, NetworkTransform | `networking` | Implemented (in-memory transport; `Transport` trait for real sockets) |
| VideoPlayer frame-sequence playback targeting RawImage | `video` | Provider adapter |
| Unity Services: analytics, remote config, cloud save, IAP, ads, leaderboards | `services` | Provider adapter (local/mock providers) |
| Editor: selection, Scene/Game/Inspector models, undo/redo, play/pause/step/stop, prefab/asset commands, terminal REPL | `editor` | Implemented (headless/terminal; no GUI windows) |

## Review Focus

Inputs/conditions most likely to break and their required behavior (each is pinned by a test in its owning task):

1. Degenerate math: zero-length vectors, zero quaternions/scales, near-plane clipping and triangles behind the camera must not produce NaN, infinite loops, or panics.
2. Hierarchy and prefab integrity: parenting cycles, self-parenting, destroying a parent with children, and instantiating a prefab with internal entity references must keep the scene a valid tree and remap references.
3. Component round-trips: unknown typetag names or missing optional fields in saved scenes must return errors without panicking; every serializable component must survive JSON round-trip.
4. Fixed-step accumulation: frame spikes must run a bounded number of fixed steps without spiral-of-death; zero/negative `dt` and `time_scale` must be safe.
5. Parsing external data: malformed PNG/WAV/asset bundle/project JSON and out-of-range indices in UI/terrain/tilemap APIs must return errors or defaults, never panic.

---

### Task 1: Project scaffold, math, and deterministic RNG

**Files:**
- Create: `Cargo.toml`, `.gitignore`, `src/lib.rs`, `src/math/mod.rs`, `src/math/vec.rs`, `src/math/quat.rs`, `src/math/mat4.rs`, `src/math/geometry.rs`, `src/math/noise.rs`, `src/math/rng.rs`

**Interfaces:**
- Produces: `Vec2/3/4`, `Quat`, `Mat4`, `Bounds`, `Ray`, `Plane`, `Rect`, `Color`, `Mathf` helpers, `perlin2/3`, `fbm2`, `Rng`.
- `Quat::from_euler(Vec3)` uses ZXY order and degrees. `Mat4` is column-major; `Mat4::perspective_lh(fov_y_deg, aspect, near, far)` maps view +Z to NDC z `[0, 1]`. `Mat4::inverse()` returns `Option<Mat4>`.

- [x] **Step 1:** Write math unit tests: yaw +90 sends `forward` to `+X`; pitch +90 sends `forward` to `-Y`; quaternion round-trip Euler; matrix inverse times matrix equals identity; perspective maps near/far to 0/1; ray/sphere and ray/plane intersections; `Rng` determinism and range bounds; zero-length normalize is finite.
- [x] **Step 2:** Implement `vec.rs`, `quat.rs`, `mat4.rs`, `geometry.rs`.
- [x] **Step 3:** Implement deterministic Perlin/value noise and splitmix64/xorshift `Rng`.
- [x] **Step 4:** Verify with `cargo test --lib math`.

### Task 2: Core object model, scene graph, serialization, prefabs, input, time, coroutines

**Files:**
- Create: `src/core/mod.rs`, `component.rs`, `transform.rs`, `gameobject.rs`, `scene.rs`, `prefab.rs`, `time.rs`, `input.rs`, `coroutine.rs`, `events.rs`, `prefs.rs`, `log.rs`

**Interfaces:**
- `Component` (`typetag::serde(tag = "type")`, `as_any`, `as_any_mut`, `clone_box`, default `remap_entities`) with `impl_component!($ty, "Name")`.
- `Transform { local_position, local_rotation, local_scale, parent, children }`; world queries live on `Scene`.
- `Scene { name, objects: BTreeMap<Entity, GameObject>, roots: Vec<Entity>, next_id }` with `create_game_object`, `destroy`, `duplicate`, `set_parent`, `position/set_position/rotation/set_rotation/euler_angles/set_euler_angles/scale/set_scale/local_position/local_rotation/local_scale/set_local_position/set_local_rotation/set_local_scale/parent/children/child/world_matrix/is_active/find_game_object/find_game_objects_with_tag/find_with_component/to_json/from_json/save/load`.
- `Prefab { name, objects }` with `from_scene`, `instantiate`, `to_json/from_json`; internal entity references remapped.
- `Time`, `Input` (keys, mouse, wheel, touch, axes, action bindings), `CoroutineAction`/coroutine scheduler, `UnityEvent`, `EventBus`, `PlayerPrefs`, `LogBuffer`.

- [x] **Step 1:** Write tests for hierarchy transforms (parent move + child local offset, non-uniform scale, keep-world-position reparenting, cycle rejection), duplicate/destroy subtrees, active-in-hierarchy, tags/layers, scene JSON round-trip, prefab instantiate with remapped UI/entity references.
- [x] **Step 2:** Implement component/object/transform/scene/prefab.
- [x] **Step 3:** Implement time, input with action bindings and touch, coroutines (seconds/frames/once, stop), events, prefs, logs.
- [x] **Step 4:** Verify with `cargo test --lib core`.

### Task 3: CPU renderer, meshes, materials, textures, camera, lights, sprites, lines, PNG

**Files:**
- Create: `src/render/mod.rs`, `mesh.rs`, `texture.rs`, `material.rs`, `camera.rs`, `light.rs`, `components.rs`, `image.rs`, `png.rs`, `trail.rs`, `raster/` (submodules)

**Interfaces:**
- `Mesh` + primitives (`cube`, `quad`, `plane`, `uv_sphere`, `cylinder`, `capsule`, `cone`, `torus`, `combine`, `recalc_normals`, `bounds`).
- `Texture2D` (procedural constructors, bilinear sampling, PNG save/load), `Material` (`ShaderKind`, texture, albedo, metallic/smoothness, emission, tiling, cull mode, transparency), `MeshFilter`, `MeshRenderer`, `Camera` (`CameraClearFlags`/legacy `BackgroundMode` with `Skybox`, `SolidColor`, `DepthOnly` and `Nothing`, `clear_flags`/`set_clear_flags`/`with_clear_flags`, `target_texture`/`with_target_texture`), `RenderTexture` (`new`, `image`, `depth`, `width`/`height`/`pixel`, `to_texture`), `Light`, `RenderSettings`, `RenderStats`, `ImageBuffer` (`save_png/ppm`, `pixel/sample`), `render_scene(scene, camera, w, h, settings)`.
- Render pipeline: sky gradient, near-plane clipping, perspective-correct rasterization, z-buffer, backface culling, vertex/texture color, Unlit/Lambert/Phong/PBR/Toon/Wireframe shading, multi-material submeshes, texture wrap/filter settings, directional/point/spot lights, directional shadow map with PCF and shadow distance, linear-space lighting, exposure/tonemapping/gamma, fog, vignette, sprites with sorting order, line/trail ribbons, transparent sorting/blending, optional UI overlay hook.

- [x] **Step 1:** Tests: PNG header/round-trip, texture sampling, primitive bounds/triangle counts, frustum/near clip handling, cube silhouette/gradient renders with no NaN, shadow darkens occluded pixels, Blinn-Phong/Unlit pixel checks, sprite alpha/LineRenderer drawing.
- [x] **Step 2:** Implement meshes, textures, PNG encoder/decoder (stored-deflate encoder, full decoder for our PNGs and common non-interlaced PNGs), materials, camera/light.
- [x] **Step 3:** Implement rasterizer with opaque + transparent passes, lighting models, shadow pass, post-processing.
- [x] **Step 4:** Verify with `cargo test --lib render`; visually inspect a rendered PNG.
- [x] **Step 5:** Add per-camera clear flags and offscreen camera render targets: `CameraClearFlags` with legacy `BackgroundMode` alias, transparent-background coverage for `DepthOnly`/`Nothing`, `RenderTexture` storage and `Engine` target create/lookup helpers, lazy target creation at main render size, shared screen/target depth compositing, README/plan docs, and tests for legacy JSON compatibility, transparent clear flags, cross-camera color/depth rules (including shared-depth UI picking under `Nothing`), translucent camera UI blending, render-target isolation, explicit/lazy target resolution, shared targets with overlay exclusion, target clear behavior and malformed buffer repair. Verify with `cargo test` and strict workspace docs.

### Task 4: 3D/2D physics, joints, character controller

**Files:**
- Create: `src/physics/mod.rs`, `components.rs`, `collision.rs`, `world.rs`, `raycast.rs`, `joints.rs`, `character.rs`, `physics2d/` (submodules)

**Interfaces:**
- `Rigidbody`, `Collider { shape, center, is_trigger, enabled, bounciness, friction }`, `ColliderShape::{Sphere, Box, Capsule, Plane, Mesh}`, `RigidbodyConstraints`, `PhysicsSettings { gravity, solver_iterations, position_correction, restitution_threshold, sleep_threshold, sleep_delay }` (fixed-step timing uses `Time { fixed_delta_time, max_fixed_steps }`).
- `Collision`, `Contact`, `PhysicsEvents { collision_enters, collision_exits, trigger_enters, trigger_stays, trigger_exits }`, `PhysicsRuntime`, `step_physics(scene, settings, runtime, dt)`.
- `raycast`, `raycast_all`, `sphere_cast`, `overlap_sphere`, `Joint` (`Spring`, `Distance`, `Fixed`, `Hinge` with connected entity/anchor/parameters), `CharacterController`, `character_move`. Capsule-box contacts use segment-to-oriented-box closest points; mesh-mesh contacts use triangle-triangle intersections and sample up to four spread manifold points from overlap boundaries or intersection segments; terrain contacts sample a rotated footprint manifold (box corners, capsule cap ends, mesh vertices, sphere bottom).
- 2D: `Rigidbody2D`, `Collider2D`, `Collider2DShape::{Circle, Box}`, `Physics2DSettings`, `Physics2DEvents`, `Physics2DRuntime`, `step_physics2d`, `raycast_2d`, `overlap_circle_2d`.

- [x] **Step 1:** Tests: falling sphere rests on plane; two spheres resolve with momentum; elastic bounce restores speed; box stack remains above ground; trigger enter/stay/exit; raycast hits each shape and respects layer mask/triggers; sphere cast; spring/distance joints constrain distance; character slides on slope and reports grounded; 2D circle falls on box, circle-circle and box-box collisions, 2D tilemap ground; zero/negative dt safe.
- [x] **Step 2:** Implement collider/rigidbody components and collision detection.
- [x] **Step 3:** Implement impulse solver, integration, constraints, runtime event tracking, joints, character controller, raycasts/overlaps.
- [x] **Step 4:** Implement 2D physics with tilemap obstacle integration.
- [x] **Step 5:** Verify with `cargo test --lib physics`.

### Task 5: Animation, animator state machines, timeline, IK

**Files:**
- Create: `src/animation/mod.rs`, `curve.rs`, `clip.rs`, `layers.rs`, `root_motion.rs`, `animator/` (`mod.rs`, `parameters.rs`, `controller.rs`, `pose.rs`, `component.rs`, `step.rs`, `tests/clip_playback.rs`, `tests/layers.rs`, `tests/root_motion.rs`), `clip_file.rs`, `commands.rs`, `timeline/` (`mod.rs`, `track.rs`, `asset.rs`, `director.rs`, `ik.rs`)

**Interfaces:**
- `Keyframe`, `AnimationCurve` (linear/smooth/constant tangents, evaluate, add_key, length), `Vec3Key`, `QuatKey`, `TrackKind`, `AnimationTrack`, `AnimationClip` (targets by path relative to root; evaluate; events; loop), `AnimationEvent`.
- `AnimatorParameterValue`, `AnimatorParameter`, `AnimatorCondition`, `ConditionMode`, `AnimatorTransition`, `AnimatorState`, `AnimatorController`, `Animator` component (`set_float/bool/int/trigger`, current state, crossfade runtime; direct clip playback via `clips`, `from_clip`, `from_clips`, `add_clip`, `add_clip_named`, `play_clip`, `crossfade_to_clip`, `stop_clip`, `current_clip`, `current_clip_time`, `is_clip_crossfading`, `set_speed`; layers via `layers`, `add_layer`, `layer`, `layer_mut`, `remove_layer`, `clear_layers`, `set_layer_weight`, `set_layer_speed`, `set_layer_enabled`, `layer_time`; root motion via `root_motion_enabled`, `set_root_motion`, `is_root_motion_enabled`, `root_motion_delta`, `total_root_motion`, `take_root_motion`, `reset_root_motion`) and `step_animator(animator, scene, root_entity, dt) -> Vec<AnimationEvent>`.
- `AnimationLayer { name, clip, weight, mask, speed, enabled }` (masked weighted layers over the base pose; missing mask paths ignored), `RootMotion { position, rotation }` (`is_zero`, `blend`, `then`, `apply_to`), `AnimationClip::has_root_track`, `has_root_track_named`, `extract_root_motion` and `extract_root_motion_named` (looping-aware root-motion delta; root position/rotation/Euler tracks stripped from the posed root for direct clips and controller states while root scale remains; clip and state crossfades blend outgoing and incoming root motion).
- `ExternalAnimationClip { path, name, play_on_load }` component, `save_animation_clip`, `load_animation_clip`, `resolve_scene_animation_clips`, `resolve_prefab_animation_clips`; scene and prefab loaders resolve relative clip paths and attach a playing `Animator`. `AnimationCommands` ECS resource (`play`, `crossfade`, `set_speed`, `stop`, `set_layer_weight`, `set_layer_speed`, `set_layer_enabled`, `set_root_motion`, `reset_root_motion`, `apply_root_motion`).
- `TimelineAsset`, `TimelineTrack`, `TimelineKind`, `PlayableDirector`, `step_director`.
- `solve_two_bone_ik(root_pos, mid_pos, end_pos, target, pole, weight) -> (Vec3, Vec3)`.

- [x] **Step 1:** Tests: curve evaluation/clamping; clip animation of child path and root; looping and finishing; animator transitions on bool/float/trigger with exit time and crossfade; timelines activate objects/play clips; two-bone IK reaches reachable target and clamps unreachable.
- [x] **Step 2:** Implement curves, keys, clips.
- [x] **Step 3:** Implement animator controller/state machine and stepping.
- [x] **Step 4:** Implement timeline, IK.
- [x] **Step 5:** Verify with `cargo test --lib animation`.
- [x] **Step 6:** Add direct clip playback (position/rotation/scale sampling, looping, speed, crossfade), external clip JSON loading for scenes/prefabs, `AnimationCommands` ECS control from engine stages, engine-update animator tests, and the `animated_mesh` example. Verify with `cargo test` and `cargo run --example animated_mesh`.
- [x] **Step 7:** Add masked weighted animation layers, root-motion extraction with root-track stripping, ECS commands for layers and root motion, tests for mask filtering, layer weight blending, looped root-motion offsets, clips without root tracks and missing masked paths, and a layered clip in `examples/animated_mesh.rs`. Verify with `cargo test` and `cargo run --example animated_mesh`.
- [x] **Step 8:** Support root motion in controller states with transition crossfade blending; add `AnimationCommands::apply_root_motion` to move linked characters through `character_move` with ECS transform sync; split pending root motion across fixed steps so each fixed step in a frame uses its own delta and skipped steps keep motion pending; test state-machine root motion, state transitions, several fixed steps in one frame, skipped fixed steps, identical drained totals across frame rates, fixed-step linked movement with collision and root-motion reset; add a walking character to `examples/animated_mesh.rs`. Verify with `cargo test` and `cargo run --example animated_mesh`.

### Task 6: Audio clip synthesis, mixer, runtime, WAV

**Files:**
- Create: `src/audio/mod.rs`, `clip.rs`, `mixer.rs`, `runtime/` (submodules), `scene.rs`

**Interfaces:**
- `AudioClip` (PCM f32 interleaved, duration, sample, synth generators: sine/square/saw/triangle/noise/ADSR, mix, WAV encode/decode, `to_core`/`from_core`), `AudioSource` component, `AudioListener` component, `AudioMixer`/`MixerBus`/`BusEffect` (low-pass, high-pass, distortion, mute/volume dB), `AudioEngine` (`mix(scene, dt)`, `take_buffer`, `render_to_wav`, one-shots, spatial attenuation from listener, loop, pitch resampling, and scene source `play`/`pause`/`stop`/`set_volume`/`set_pitch` commands), `SceneAudioEngine`/`SceneAudioBackend` scene playback bridge over the `audio` core crate (`mix`, `play`/`pause`/`stop`/`set_volume`/`set_pitch` through the core `AudioEngine` trait backend, core `AudioMixer` rendering with spatial attenuation and stereo panning from the first active scene `AudioListener` and each source's world position and spatial fields, offline `render_to_buffer`/WAV bounce, streaming scene `AudioSource::from_stream`/`with_stream`/`set_stream`/`stream` voices, `CoreAudio*` re-exports), `audio` core spatial API (`SpatialListener { position, right }`, `spatial_gains` gain helper shared by the built-in renderer and core mixer, core `AudioSource` `position`/`spatial_blend`/`min_distance`/`max_distance` fields with `with_position`/`set_position`/`clear_position`/`with_spatial`/`set_spatial`, and `AudioMixer::mix_with_listener`/`mix_for_with_listener`/`mix_into_with_listener`).
- `WavStream` (shared streaming WAV handle built from bytes, shared bytes or a file path with a 64 KiB read-ahead cache; header parsed once; on-demand `read_frames`, `sample`, `decoded_frames`, `buffered_bytes`, `duration`, format metadata including `channel_mask()`; one-frame decode cache; progressive bounded-memory decode without a full float buffer), expanded `audio` core WAV decoding (8/16/24/32-bit PCM, 32/64-bit IEEE float, 1..=32 channels, WAVE_FORMAT_EXTENSIBLE PCM/float with validated speaker mask), `AudioClip::channel_mask`/`channel_mask()`/`with_channel_mask` with `is_valid_channel_mask`, Runity `AudioClip` mask metadata through `to_core`/`from_core`/WAV load, `AudioSource::from_stream`/`with_stream`/`set_stream`/`stream`/`is_streaming`, mixer speaker-mask-aware downmix (left/center to left, right/center to right, low-frequency omitted, positional even/odd fallback) and on-demand streaming frame decode, scene `AudioSource::from_stream`/`with_stream`/`set_stream`/`stream` streaming voices in `SceneAudioEngine`, and `CoreWavStream` re-export, shared public `DownmixPlan` (precomputed mask routing with `is_masked`/`sample`) used by the core mixer, Runity built-in `AudioEngine` mono/stereo rendering and `mix_clips`, Runity `mix_clips` speaker-lane mapping for narrower masked clips and shared-mask propagation, and `audio` core WAV encoding (`WavEncoding::{Pcm16, Pcm24, Float32}`, `encode_wav_with`, `write_wav_with`, `AudioClip::to_wav_bytes_with`/`write_wav_with`) for 16-bit/24-bit PCM and 32-bit float in plain mono/stereo or WAVE_FORMAT_EXTENSIBLE headers with channel masks for multichannel or masked clips, explicit target downmixes (`DownmixPlan` + `speaker_lane_map` + `AudioClip::downmix_to`/`downmix_to_with_options`, `to_mono`/`to_stereo` and Runity `mix_clips_to`/`mix_clips_to_with_options`), shared `DownmixOptions` left/right/center gains and LFE mix-in on `DownmixPlan::with_options`, the core mixer, built-in engine, scene bridge and clip mixes, `WavEncoding::{Pcm8, Pcm32}`, Runity `AudioClip::to_wav_bytes_with`/`save_wav_with` encoder wrappers and 64-bit IEEE float WAV loading, shared `1..=1_536_000` Hz WAV sample-rate limit across core encoder/decoder and the Runity loader, `Engine::set_audio_downmix_options`/`audio_downmix_options` shared across audio backends, Runity clip mixing reusing core target routing, per-speaker-bit trims (`speaker_gains`, `with_speaker_gain`, `with_front_gain`, `with_side_gain`, `with_back_gain`, `with_surround_gain`), LFE low-pass crossover (`lfe_crossover_hz`) and delay (`lfe_delay_ms`, clamped to 500 ms) implemented by stateful public `DownmixProcessor` and persisted per voice in the core mixer and built-in engine, Runity re-exports of `DownmixPlan`/`DownmixProcessor`, and `WavEncoding::Float64` 64-bit IEEE float encoding, plus stable voice keys (`AudioSource::with_voice_key`/`set_voice_key`/`voice_key`), `AudioMixer::clear_voice_state`, playback epochs, engine-owned one-shot state, bass redirection (`bass_redirect_hz`/`bass_redirect_gain`/`bass_redirect_filter`/`bass_redirect_highpass` default `true`, per-speaker low-pass with default complementary high-pass removal from non-LFE main speakers or additive mode, weighted average added to the LFE path), per-speaker delays (`speaker_delays_ms`, `with_speaker_delay_ms`, `with_speaker_delays_ms`, clamped to 500 ms, sharing a 524,288-frame per-processor budget with the LFE delay), second-order Linkwitz-Riley filters (`CrossoverFilter::{OnePole, LinkwitzRiley2}`, `lfe_crossover_filter`, `bass_redirect_filter`), and named saveable presets (`DownmixPreset`, `DownmixPresetLibrary`, `DOWNMIX_PRESET_VERSION`, `Scene::audio_downmix_preset`, `ProjectSettings::audio_downmix_preset`, engine preset methods, `save_downmix_presets`/`load_downmix_presets`, top-level Engine mirroring presets from either backend and saving the union).
- `AudioCommands` (`play`, `pause`, `stop`, `set_volume`, `set_pitch`, `len`, `is_empty`) for ECS systems.

- [x] **Step 1:** Tests: WAV round-trip and malformed header rejection; sine peak/frequency sanity; source plays, loops, stops; mixer dB/mute; spatial falloff; offline render to WAV; pitch changes duration.
- [x] **Step 2:** Implement clip synth and WAV.
- [x] **Step 3:** Implement mixer + runtime + engine-facing mix.
- [x] **Step 4:** Verify with `cargo test --lib audio`.
- [x] **Step 5:** Add the workspace `audio` crate with `AudioClip` and 8/16-bit mono/stereo WAV load/save, `AudioSource` clip handles and play state, the `AudioEngine` trait with `NullAudioEngine`, an offline `AudioMixer`, tests for malformed headers, looping, pitch, volume, pause/resume, stop and two-source mixing, a README section and the `audio_core` example. Verify with `cargo test -p audio` and `cargo run -p audio --example audio_core`.
- [x] **Step 6:** Connect the `audio` crate to `runity` scene playback with `SceneAudioEngine`, core clip conversions and `CoreAudio*` re-exports, scene command methods through a core `AudioEngine` trait backend, core `AudioMixer` rendering and offline bounce, the opt-in `SceneAudioBackend::Core` backend in `Engine::update`, README and plan docs, and tests for clip conversion, scene mixing and clipping, looping, pitch/volume, skipped sources, transport commands, finish/restart, cheap clip identity with sample probes, in-place refresh paths, offline rendering, backend telemetry, buffer format changes, capped mix clock and engine integration. Verify with `cargo test` and strict workspace docs.
- [x] **Step 7:** Add ECS scene audio commands: `AudioCommands` resource and queued `play`, `pause`, `stop`, `set_volume` and `set_pitch`; matching built-in `AudioEngine` transport methods; engine application after Init, Update, FixedUpdate and LateUpdate through the active `SceneAudioBackend`; README/plan docs and doctest; tests for built-in commands, cursor sanitization, backend routing and switching, all ECS stages with ramp timing, same-stage `SceneCommands` spawn targeting, invalid targets, resource restore and clear-reset. Verify with `cargo test` and strict workspace docs.
- [x] **Step 8:** Add spatial attenuation and stereo panning to the `audio` core mixer (`SpatialListener`, `AudioSource` position/spatial fields and `mix_with_listener`/`mix_for_with_listener`/`mix_into_with_listener`), apply scene `AudioSource` spatial fields and the first active `AudioListener` in `SceneAudioEngine` mixes and offline renders, update README/plan docs and the `audio_core` example, and test core attenuation/panning/blend/mono/stereo-clip/summing/invalid inputs and scene listener selection, rotation, translation, inactive listeners, mono output, offline rendering, cross-backend spatial parity and Engine core-backend integration. Verify with `cargo test` and strict workspace docs.
- [x] **Step 9:** Add progressive WAV streaming (`WavStream` from bytes, shared bytes or a file-backed source with header parsed once, bounded 64 KiB read-ahead cache, one-frame decode cache and on-demand frame decoding; `read_frames`, `sample`, `decoded_frames`, `buffered_bytes`, `strong_count`; `AudioSource::from_stream`/`with_stream`/`set_stream` integrated into `AudioMixer` with seeking, looping, fractional pitch, pause/resume, spatial panning and mixed clip/stream playback), expand WAV decoding to 24/32-bit PCM, 32/64-bit IEEE float, 1..=32 channels and WAVE_FORMAT_EXTENSIBLE PCM/float with strict header/GUID/alignment validation and IEEE float sanitizing, add even/odd multichannel downmixing, export `CoreWavStream`, update README/plan docs and the `audio_core` example, and test formats, extensible headers, malformed rejection, progressive decode counters, cached frame reuse, long-clip bounded decode work, file-backed streaming with bounded read-ahead memory and seek/loop across the file end, stream/clip playback parity, loop seam, multichannel downmix, empty streams and file loading. Verify with `cargo test`, strict workspace docs and `cargo run -p audio --example audio_core`.
- [x] **Step 10:** Add channel-mask-aware downmix metadata: parse and validate WAVE_FORMAT_EXTENSIBLE speaker masks (`is_valid_channel_mask`, `WavHeader`/`WavFormat` mask, `AudioClip` `channel_mask`/`channel_mask()`/`with_channel_mask`, `WavStream::channel_mask()`), carry the mask from `decode_wav`, decode frames and streams into the mixer, downmix multichannel frames by speaker position (left/center to left, right/center to right, LFE omitted, mono over non-LFE channels, overall-average fallback, positional even/odd fallback for unspecified or invalid masks), propagate Runity `AudioClip` mask metadata through serialization, `to_core`/`from_core` and the Runity WAV loader, update README/plan docs and the `audio_core` example, and test 5.1 and 2.1 mask downmix, mono fold, streaming and in-memory parity, center/single-side/LFE-only masks, zero-mask fallback, invalid mask rejection and sanitizing, and Runity conversion/loader/scene-bridge mask handling. Verify with `cargo test -p audio`, `cargo test --test scene_audio_tests`, `cargo run -p audio --example audio_core` and strict workspace docs.
- [x] **Step 11:** Add streaming WAV support to scene playback: scene `AudioSource` `stream` handle with `from_stream`/`with_stream`/`set_stream`, `SceneAudioEngine` on-demand stream voices with play-on-awake, transport, cursor write-back, looping, pitch, spatial fields, offline rendering, empty-stream stop and clip precedence, built-in backend leaving stream-only sources untouched and silent, README/plan docs, and tests for progressive decode counts, pause/resume, looping, clip and stream mixing, stop/restart, finished streams, empty streams, stream/clip replacement, pitch and spatial mixing, backend switches, empty clip precedence, offline rendering, Engine integration and built-in silence. Verify with `cargo test` and strict workspace docs.
- [x] **Step 12:** Add speaker-mask-aware downmix to the built-in `AudioEngine` and `mix_clips`: make `DownmixPlan` public in the shared mask module and reuse it in the core mixer, built-in mono/stereo clip rendering and Runity `mix_clips`; add speaker-bit layout mapping into the widest layout (dropping speakers missing from the result, including zero-overlap clips), shared-mask propagation with folded stereo layouts cleared, and clamping fallback only for unspecified or invalid masks; align built-in interpolation clamping and loop wrap with the core mixer; update README/plan docs and the `audio_core` example; test `DownmixPlan` routing and fallbacks, `mix_clips` mask propagation, layout mapping, partial and zero overlap, conflicting masks, resampling clamp and core-mixer fold parity, built-in versus core backend parity on the same masked 2.1/5.1 and unmasked quad clips for mono and stereo output, resampled/fractional and loop-seam masked parity, and cursor parity. Verify with `cargo test --test scene_audio_tests`, `cargo test --lib audio`, `cargo test -p audio`, `cargo run -p audio --example audio_core` and strict workspace docs.
- [x] **Step 13:** Extend `audio` core WAV encoding to 24-bit PCM, 32-bit float and multichannel WAVE_FORMAT_EXTENSIBLE with channel-mask output: add `WavEncoding`, `encode_wav_with`, `write_wav_with`, `AudioClip::to_wav_bytes_with`/`write_wav_with`; keep `encode_wav`/`write_wav` as 16-bit PCM with identical plain mono/stereo output; validate 1..=32 channels, sample rate, whole frames, masks and RIFF size and pad odd data chunks per RIFF; update README/plan docs and the `audio_core` example; test 24-bit and float round trips, odd data chunk padding, extensible header fields and GUID, 5.1 mask round trip and fold parity with the original clip, zero-mask multichannel and masked mono/stereo extensible output, and error rejection. Verify with `cargo test -p audio`, `cargo test --lib audio`, `cargo run -p audio --example audio_core` and strict workspace docs.
- [x] **Step 14:** Add explicit target-format downmix helpers: public `speaker_lane_map` for speaker-bit lane mapping; core `AudioClip::downmix_to`/`downmix_to_with_options`, `to_mono`/`to_stereo` and their `_with_options` forms targeting 1..=32 channels with mask validation, mono/stereo `DownmixPlan` folds, speaker-lane mapping for wider targets, positional index copy/duplicate/drop fallback, and sample sanitizing; Runity `AudioClip::downmix_to`/`to_mono`/`to_stereo` wrappers that keep the clip name, plus `mix_clips_to`/`mix_clips_to_with_options` for mixed clips in a chosen target format; update README/plan docs and the `audio_core` example; test target layouts, mask validation, channel clamping, empty input format, masked mono lane mapping, unmasked positional fallback, resampling clamp and mono/stereo fold parity. Verify with `cargo test -p audio`, `cargo test --lib audio`, `cargo test --test scene_audio_tests`, `cargo run -p audio --example audio_core` and strict workspace docs.
- [x] **Step 15:** Add `DownmixOptions` per-speaker gains and LFE mix-in level (left, right, center and low-frequency gains, defaults unity/omit LFE, sanitizing, positional-fold independence, LFE-only fallback) on `DownmixPlan::with_options`; wire options through the core `AudioMixer` (`with_downmix_options`/`set_downmix_options`/`downmix_options`), Runity built-in `AudioEngine` and `PlaybackParams`, `SceneAudioEngine` forwarding and offline renders, `mix_clips_with_options` and `mix_clips_to_with_options`, and clip bounce `_with_options` helpers; update README/plan docs and the `audio_core` example; test option math, sanitizing, mixer and engine plumbing, clip bounces, scene backend parity and offline render parity. Verify with `cargo test`, `cargo run -p audio --example audio_core` and strict workspace docs.
- [x] **Step 16:** Close the WAV format gap: add `WavEncoding::{Pcm8, Pcm32}` with unsigned 8-bit and signed 32-bit little-endian PCM encoding and RIFF/EXTENSIBLE headers; delegate Runity `AudioClip::to_wav_bytes` to the core encoder and add `to_wav_bytes_with`/`save_wav_with` wrappers for every encoding; add 64-bit IEEE float decoding to the Runity WAV loader; update README/plan docs and the `audio_core` example; test 8/32-bit round trips, byte patterns, padding, extensible bits/subformat and mask preservation, Runity encoder wrappers and 64-bit float sanitizing. Verify with `cargo test -p audio`, `cargo test --lib audio`, `cargo run -p audio --example audio_core` and strict workspace docs.
- [x] **Step 17:** Apply audit fixes: validate raw channel masks and channel counts in Runity `AudioClip::to_wav_bytes_with` before converting to the core clip; share a `1..=1_536_000` Hz sample-rate limit between core WAV encode/decode and the Runity loader; add `Engine::set_audio_downmix_options`/`audio_downmix_options` so both audio backends and one-shots share one configuration; reuse core `AudioClip::downmix_to_with_options` routing inside Runity `mix_clips*` and delete the duplicate `ClipRoute`, dead linear sampler helpers and redundant mask check; add streaming, one-shot, wide-output, sample-rate, invalid-mask and 64-bit extensible tests; update README/plan docs. Verify with full checks and the `audio_core` example.
- [x] **Step 18:** Add per-speaker-bit downmix gains: `DownmixOptions` `speaker_gains` 18-entry trim table indexed by WAVE speaker bit, `with_speaker_gain`, `with_front_gain`, `with_side_gain`, `with_back_gain`, `with_surround_gain`, sanitizing and out-of-range bit ignoring; apply category gain times bit trim for every speaker in `DownmixPlan::sample` and `DownmixProcessor`, with LFE trim scaling the low-frequency signal; share through the core mixer, both engines, `mix_clips` and clip bounces; export `DownmixPlan`/`DownmixProcessor` from Runity audio and prelude; update README/plan docs and the `audio_core` example; test front/surround/back differentiation, group helpers, per-bit overrides, LFE trim, sanitizing and Runity `mix_clips` parity. Verify with full checks and the `audio_core` example.
- [x] **Step 19:** Add 64-bit float WAV encoding: `WavEncoding::Float64` with 64 bits per sample, IEEE float format tag and subformat, sanitized/widened f64 sample output, plain mono/stereo and WAVE_FORMAT_EXTENSIBLE multichannel headers with valid bits and channel masks; support through Runity `AudioClip` encoder wrappers, docs/example and tests for headers, round trips, non-finite sanitizing and mask preservation. Verify with full checks and the `audio_core` example.
- [x] **Step 20:** Add LFE low-pass crossover and delay bass management: `DownmixOptions` `lfe_crossover_hz` (one-pole filter, cutoff at or above Nyquist bypasses) and `lfe_delay_ms` (whole-frame delay, clamped to 500 ms), built by stateful public `DownmixProcessor` (plan routing plus filter-before-delay at the processor sample rate, matches/reset/getters, positional folds ignore options); use it in clip bounces, Runity `mix_clips`, core `AudioMixer` with per-voice filter state validated by media, options, format and expected cursor, and Runity built-in `AudioEngine` with per-entity scene state and per-one-shot state; keep offline renders fresh; update README/plan docs and the `audio_core` example; test filter math, delay, reset, chunk consistency, stop/restart, streaming, mixer/clip parity, backend and offline parity, one-shot state and Runity `mix_clips` parity. Verify with full checks and the `audio_core` example.
- [x] **Step 21:** Apply audit fixes: keep core mixer filter state in a `BTreeMap` keyed by stable voice tag or slice slot, prune missing keys, add `AudioSource` voice keys and playback epoch plus `AudioMixer::clear_voice_state`; validate state with `DownmixProcessor::matches`; add silent paused/stopped placeholders keyed by entity in `SceneAudioEngine` so pausing or reordering does not drop or swap state, and clear state on stop/restart/play-from-stop in both engines; move one-shot filter state out of public `OneShot` into an engine-owned aligned list to restore the public struct surface; share one `MaskedSums` fold between plan and processor; share `clip_probe` between clip cache and playback key; document LFE-only processed fallback and add tests for LFE-only delay, looped stop/restart reset, keyed state continuity, pause/resume backend parity, and long offline chunk renders across backends. Verify with full checks and the `audio_core` example.
- [x] **Step 22:** Add bass redirection: `DownmixOptions` `bass_redirect_hz`/`bass_redirect_gain`/`bass_redirect_filter` with builders, sanitizing and default off; `DownmixProcessor` low-passes the weighted average of delayed non-LFE speakers and adds it to the LFE path before the LFE crossover, delay and mix-in; works for layouts with and without an LFE channel and for every masked speaker layout; share through core mixer, built-in engine, scene bridge, clip bounces and `mix_clips` targets; update example, README/plan docs and test exact stereo/mono results for 5.1, 5.0, stereo, center, LFE-only and 7.1 layouts plus combined redirect/crossover/delay order, mixer chunk consistency and Runity `mix_clips` parity.
- [x] **Step 23:** Add second-order Linkwitz-Riley crossover filters and per-speaker delays: public `CrossoverFilter` enum (`OnePole`, `LinkwitzRiley2`), `lfe_crossover_filter`/`bass_redirect_filter` fields and builders; `DownmixOptions` `speaker_delays_ms` table and `with_speaker_delay_ms`/`with_speaker_delays_ms` builders clamped to 500 ms; stateful two-section low-pass filters and per-speaker whole-frame delay lines in `DownmixProcessor` with `reset`/`matches` coverage; persist across chunks and calls in core mixer, both engines and clip bounces; test LR2 math, bypass at half sample rate, reset, speaker bit delays, LFE speaker plus global delay stacking, combined filter order and backend/offline parity. Verify with full checks and the `audio_core` example.
- [x] **Step 24:** Add named saveable downmix presets: core `DownmixPreset`/`DownmixPresetLibrary`/`DOWNMIX_PRESET_VERSION`, built-in `Stereo`/`Bass Managed Stereo`/`Cinema` profiles, sanitized insert/get/remove/names/iter, versioned JSON round-trip, duplicate/empty/version validation, file save/load; serde derives and backward-compatible defaults on `DownmixOptions` and `CrossoverFilter`; preset methods on built-in `AudioEngine` and `SceneAudioEngine`, top-level `Engine` preset methods, `Scene::audio_downmix_preset`, `ProjectSettings::audio_downmix_preset`, and asset helpers `save_downmix_presets`/`load_downmix_presets`; update exports, example, README/plan docs and test library validation/file round-trip, engine and scene-bridge preset application, scene/project serialization and Engine application. Verify with full checks and the `audio_core` example.
- [x] **Step 25:** Apply bass-management follow-up fixes: add `DownmixOptions::bass_redirect_highpass` (default `true`) and `with_bass_redirect_highpass`; in `DownmixProcessor`, low-pass each delayed non-LFE speaker and either remove that bass with a complementary high-pass (one-pole `x - low` or two cascaded one-pole high-pass sections for Linkwitz-Riley) so bass moves to the LFE path, or keep additive behavior when disabled; keep exact mono reconstruction for one-pole high-pass with unity LFE gain; bound delay-line memory with a shared 524,288-frame per-processor budget that scales all delays proportionally; make top-level `Engine::use_audio_downmix_preset` mirror presets found on either backend and `save_audio_downmix_presets` save the union, preventing backend library divergence; deduplicate the scene bass-management test fixture; update README/plan docs and test high-pass math, LR2 high-pass, additive compatibility, preset sync, save union and high-rate memory budget. Verify with full checks and the `audio_core` example.

### Task 7: AI — navmesh, agents, obstacles, off-mesh links, behavior trees, steering, perception

**Files:**
- Create: `src/ai/mod.rs`, `navmesh.rs`, `agent/` (`mod.rs`, `components.rs`, `step.rs`), `behavior.rs`

**Interfaces:**
- `NavMesh` grid-of-cells (origin, cell_size, width, depth, walkable, heights, agent_radius, climb) with stacked `NavLayer { height, headroom }` surfaces accessible via `cell_layers`/`set_cell_layers`, built via `from_fn`/`from_terrain`; layered A* `find_path`/`find_path_for_agent`/`find_path_with_links_and_height` (8-connected, no corner cutting, string-pulled, headroom-filtered by agent height), `nearest_walkable`, `is_walkable`, `world_to_cell`, `cell_to_world`.
- `NavMeshSurface` (manual navmesh plus optional layered scene auto-bake), `NavMesh::from_terrain_transformed`, `NavMesh::bake_from_scene` (samples terrain, colliders and render meshes along each vertical cell line to bake stacked layers with headroom beneath overhangs), `NavMeshBakeSettings`, `NavMeshAgent` (`set_destination`, `remaining_distance`, `is_path_complete`, velocity, rotation, per-agent clearance and `height` headroom filtering), `NavMeshObstacle` (box/capsule vertical extents carve only intersected layers), `OffMeshLink`; `step_ai(scene, dt)`.
- `BehaviorStatus`, `Blackboard`, `AiValue`, `BehaviorNode` (Sequence, Selector, Inverter, Repeat, Succeeder, Failer, Condition, Action via `AiAction` trait, Wait), `BehaviorTree`; `Steering` helpers (seek, flee, arrive, wander, separate); `can_see(scene, eye, target, range_deg, fov_deg)`.

- [x] **Step 1:** Tests: paths avoid blocked cells and reach goal; nearest_walkable on obstacle; agent reaches destination and stops; obstacle avoidance; behavior tree selector/sequence/running/wait; steering; perception with raycast occlusion.
- [x] **Step 2:** Implement navmesh + A* + agents.
- [x] **Step 3:** Implement behavior trees, steering, perception.
- [x] **Step 4:** Verify with `cargo test --lib ai`.

### Task 8: Particles, line and trail components

**Files:**
- Create: `src/particles/mod.rs`; add `LineRenderer`, `TrailRenderer` and `src/render/trail.rs` (`step_trails`, `MAX_TRAIL_POINTS`)

**Interfaces:**
- `ParticleSystem` component with config (`max_particles`, `looping`, `duration`, `play_on_awake`, `emission_rate`, `bursts`, `start_lifetime`, `start_speed`, `start_size`, `start_color`, `gravity_modifier`, `shape`, `color_over_lifetime`, `size_over_lifetime`, `simulation_space`, `playing`), runtime `particles`; `step_particles(scene, dt, rng) -> Vec<ParticleEvent>` (optional).
- `LineRenderer { points, width, start_color, end_color, loop, enabled }`, `TrailRenderer { time, min_vertex_distance, width, color, emitting, enabled, runtime points }`, automatically sampled and aged by `step_trails` in Engine and rendered by the rasterizer.

- [x] **Step 1:** Tests: emission count, bursts, deterministic seeded directions, lifetime expiry, gravity, size/color over lifetime, looping restart; line ribbon visible.
- [x] **Step 2:** Implement particle simulation and components.
- [x] **Step 3:** Integrate billboard/ribbon drawing in renderer and engine stepping.
- [x] **Step 4:** Verify with `cargo test --lib particles`.

### Task 9: UI (uGUI-style) — layout, events, widgets, rendering

**Files:**
- Create: `src/ui/mod.rs`, `components/` (submodules), `layout/` (submodules), `events.rs` + `events/` (submodules), `render.rs`, `font.rs`

**Interfaces:**
- `Canvas`, `RectTransform` (anchor_min/max, anchored_position, size_delta, pivot; presets; rect computation), `GraphicRaycaster`, `Image`, `RawImage`, `Text`, `Button`, `Toggle`, `ToggleGroup`, `Slider`, `Scrollbar`, `ScrollRect`, `InputField`, `Dropdown`, `Mask`, `RectMask2D`, `LayoutElement`, `HorizontalLayoutGroup`, `VerticalLayoutGroup`, `GridLayoutGroup`, `ContentSizeFitter`, `AspectRatioFitter`.
- `CanvasRenderMode::{ScreenSpaceOverlay, ScreenSpaceCamera, WorldSpace}`, `Canvas::plane_distance`, `UiRect`, `UiLayout::compute(scene, screen_size)`, `UiLayout::compute_with_camera(scene, screen_size, camera)`, `UiCamera` (including `plane_ndc_z` and `viewport_ui_rect`), `UiEvent { kind, target, value }`, `UiEventKind`, `UiState { events, hovered, pressed, focused, pointer }`, `step_ui(scene, input, layout, state, dt)`; `render_ui(scene, layout, target, &mut stats)`, `render_ui_with_depth(...)`, `render_ui_camera_layers(...)`, `render_ui_overlay(...)`, and `render_ui_with_camera(...)` (`WorldSpace` and `ScreenSpaceCamera` canvases project through the camera and depth-test against rendered world surfaces, including transparent geometry and tilemaps; overlapping world-space canvases compare depth in rendering and picking; `hit_test_with_depth` and `step_ui_with_depth` pick through the same depth buffer; Engine uses camera-aware layout for update and renders overlay canvases once after all cameras).

- [x] **Step 1:** Tests: anchor stretch/pivot math; horizontal/vertical/grid layout + content size fitter; click selects topmost interactable and fires Button; toggle/slider/input field/dropdown update state; text render non-empty pixels; RectMask2D clips; image with texture.
- [x] **Step 2:** Implement components and layout.
- [x] **Step 3:** Bitmap font and UI renderer (images, 9-slice optional, text wrap/alignment, widget visuals, clipping).
- [x] **Step 4:** Implement pointer/drag/keyboard events and widget logic.
- [x] **Step 5:** Verify with `cargo test --lib ui`.

### Task 10: Tilemap and terrain

**Files:**
- Create: `src/tilemap/mod.rs`, `src/terrain/mod.rs`, `src/terrain/data/` (`mod.rs`, `layer.rs`, `core.rs`, `sampling.rs`, `edit.rs`, `splat.rs`)

**Interfaces:**
- Tilemap: `Grid`, `Tile { color, solid, sprite }`, `Tilemap` (`set_tile/get_tile/clear/fill_rect/world_to_cell/cell_to_world`), `TilemapRenderer`, `TilemapCollider`.
- Terrain: `TerrainLayer`, `TerrainData` (heights, layers, splatmaps; `height_at`, `normal_at`, `set_height`, `raise`, `smooth`, `flatten`, `paint_layer`, bounds, JSON), `Terrain` (build mesh: positions/normals/uv/colors from layers or dominant splat), `TerrainCollider`; `terrain_raycast` and `terrain_raycast_data` use the transformed triangulated heightfield, and exact `terrain_height_at` sampling covers translation, rotation and scale; physics functions recognize terrain for raycast and ground contacts.

- [x] **Step 1:** Tests: tilemap round-trip, render pixels, 2D body lands on solid tile; terrain bilinear height, raise/smooth/flatten, paint layer, mesh bounds, raycast/ground collision.
- [x] **Step 2:** Implement tilemap + renderer + 2D physics integration.
- [x] **Step 3:** Implement terrain data/brushes/mesh; integrate renderer and physics.
- [x] **Step 4:** Verify with `cargo test --lib tilemap` and `cargo test --lib terrain`.

### Task 11: Assets, prefabs in asset database, bundles

**Files:**
- Create: `src/assets/mod.rs`, `src/assets/id.rs`, `src/assets/asset.rs`, `src/assets/record.rs`, `src/assets/database.rs`, `src/assets/storage.rs`, `src/assets/settings.rs`, `src/assets/files.rs`, `src/assets/bundle.rs`, `src/assets/obj.rs`

**Interfaces:**
- `Asset { Mesh, Texture, Material, AudioClip, AnimationClip, AnimatorController, Prefab, Scene, NavMesh, Timeline, Bytes, Text }`, `AssetId(String GUID)`, `AssetDatabase` (`create_asset`, `create_asset_at_path`, `get`, `get_mut`, `get_typed`, `remove`, `find_by_type`, `find_by_name`, `set_labels/find_by_label`, `save`, `load`, `scan_dir`, `resolve_path`, `find_by_path`), `AssetBundle` (`build(entries, path)`, `load(path)`, `extract_into(db)`), `ProjectSettings` (`save/load`), scene/prefab save helpers (`save_scene`, `load_scene`, `save_prefab`, `load_prefab`).
- `load_obj` / `ObjModel` (Wavefront OBJ geometry, `usemtl` submeshes, `mtllib` MTL parsing with multiple libraries/BOM, `map_Kd` PNG textures, generated normals averaged per OBJ position across UV seams), `ExternalMesh { path }` component, `resolve_asset_path`, `resolve_scene_assets`, `resolve_prefab_assets`; scene and prefab file loaders resolve relative external mesh paths from the containing file. `ExternalAnimationClip` uses the same relative path resolution for animation clip JSON files.

- [x] **Step 1:** Tests: CRUD, typed getters, persistence round-trip, labels, scan directory, bundle build/load with checksum, corrupted bundle/asset JSON errors, scene/prefab files, OBJ/MTL/PNG fixtures, bad OBJ, missing OBJ/MTL/texture paths, scene/prefab relative external mesh resolution.
- [x] **Step 2:** Implement asset enum/database and file IO.
- [x] **Step 3:** Implement bundle container and project settings.
- [x] **Step 4:** Verify with `cargo test --lib assets`.

### Task 12: DOTS-style ECS

**Files:**
- Create: `src/ecs/mod.rs`

**Interfaces:**
- `EcsEntity { index, generation }`, `EcsWorld` (`spawn`, `spawn_batch`, `despawn`, `exists`, `alive_count`, `insert`, `remove`, `get`, `get_mut`, `has`, `for_each_mut`, `for_each`, `for_each2_mut`, `for_each2`, `for_each3_mut`, `insert_resource`, `resource`, `resource_mut`, `add_system`, `add_named_system`, `run_systems`, `run_stage`, `clear`, `clear_count`), `SystemStage` alias, stage constants `STAGE_INIT`, `STAGE_UPDATE`, `STAGE_FIXED_UPDATE`, `STAGE_LATE_UPDATE`, `SceneLink { entity }`, `EcsTime { delta_time, frame_delta_time, time, fixed_delta_time, fixed_time }`, `SceneCommands` (`spawn`, `len`, `is_empty`), `AnimationCommands` (`play`, `crossfade`, `set_speed`, `stop`, `set_layer_weight`, `set_layer_speed`, `set_layer_enabled`, `set_root_motion`, `reset_root_motion`, `apply_root_motion`, `len`, `is_empty`), `AudioCommands` (`play`, `pause`, `stop`, `set_volume`, `set_pitch`, `len`, `is_empty`); stale entity handles never access reused slots.
- `Engine` integration: `Engine::ecs`, `spawn_ecs_object`, `link_ecs_entity`, `despawn_ecs_object`, `ecs_scene_entity`, `ecs_scene_mut`, `scene_ecs_entity`, `sync_ecs_to_scene`, `sync_scene_to_ecs`; linked entities use core `Transform` for local TRS and scene objects keep rendering/physics components.

- [x] **Step 1:** Tests: spawn/despawn generations, stale handles, components/resources, query callbacks visit exactly matching entities, systems run in order and share resources, remove last component; engine stage order with `EcsTime`, transform bridge to scene and rendering, physics pose sync back to ECS, link cleanup both directions, relinking and plain system-spawned entities, `SceneCommands` spawning linked renderable/physics objects from systems, `AnimationCommands` controlling linked animator clips, layer weights/enabling and root motion across ECS stages, `apply_root_motion` moving a linked `CharacterController` character over fixed steps with collision and ECS transform sync, splitting pending motion across several fixed steps in one frame, skipped-step carry-over, identical drained totals across frame rates, root-motion reset clearing pending linked movement, `AudioCommands` controlling linked `AudioSource` components through the built-in and core backends with play/pause/play/stop, volume/pitch sanitization, backend switching, all ECS stages, invalid targets, resource restore, clear-reset unlinking and Init rerun.
- [x] **Step 2:** Implement storage/query engine and scheduler.
- [x] **Step 3:** Verify with `cargo test --lib ecs`.

### Task 13: Networking, video, services

**Files:**
- Create: `src/networking/mod.rs`, `transport.rs`, `runtime/`; `src/video/mod.rs` (`clip.rs`, `player.rs`, `step.rs`); `src/services/mod.rs` (split into per-service submodules)

**Interfaces:**
- Networking: `ClientId`, `NetworkRole::{Offline, Server, Client, Host}`, `NetworkTransport` trait, `MemoryHub`/`MemoryTransport`, `Transport` re-export, `NetworkMessage`/`NetworkPacket`, `NetworkIdentity`, `NetworkTransform`, `NetworkManager`, `NetworkRuntime` (`start_server`, `start_client`, `poll`, `send_rpc`, inbox), `RpcTarget`, `RpcCall`, `step_network(engine, dt)` server snapshots + client apply/spawn, ownership checks, RPC relay.
- Video: `VideoClip { fps, frames: Vec<Texture2D>, loop }`, `VideoPlayer` component (`play`, `pause`, `stop`, `current_frame`, target RawImage), `step_video(scene, dt)`.
- Services: `Analytics` (log/flush JSON), `RemoteConfig` (defaults, apply JSON), `CloudSave` (file-backed key/value with namespaces), `IapProvider` trait + `LocalIapProvider` (products, purchase, restore, receipts), `Leaderboard` local, `AdProvider` + `LocalAdProvider`, `ServiceHub`.

- [x] **Step 1:** Tests: two engines connect over memory transport; snapshot syncs transform; dynamic spawn from prefab; ownership client update accepted/rejected; RPC relay to all/server; video playback with loop and target texture; services persistence and mock purchases.
- [x] **Step 2:** Implement transport/messages/components.
- [x] **Step 3:** Implement runtime protocol and engine step.
- [x] **Step 4:** Implement video and services.
- [x] **Step 5:** Verify with `cargo test --lib networking`, `video`, `services`.

### Task 14: Engine loop and script host

**Files:**
- Create: `src/engine.rs`, `src/prelude.rs`, update `src/lib.rs`

**Interfaces:**
- `Behaviour` trait callbacks: `awake`, `on_enable`, `start`, `update`, `fixed_update`, `late_update`, `on_disable`, `on_destroy`, `on_collision_enter/exit`, `on_trigger_enter/exit`, `on_collision_enter_2d/on_trigger_enter_2d`, `on_animation_event`, `on_ui_event`, `on_rpc`, `on_application_quit`.
- `Engine { scene, ecs, time, input, assets, prefs, events, rng, audio, scene_audio, audio_backend, render_settings, render_textures, physics_settings, physics2d_settings, ui, network, logs }` with private `scripts`, `coroutines`, runtimes, ECS link table; constructors `new`, `with_scene`; `add_behaviour`, `remove_behaviour`, `start_coroutine`, `stop_coroutine`, `destroy`, `instantiate`, `create_primitive`, `create_camera`, `create_light`, `create_render_texture`, `render_texture`, `render_texture_mut`, `spawn_ecs_object`, `link_ecs_entity`, `despawn_ecs_object`, `ecs_scene_entity`, `ecs_scene_mut`, `scene_ecs_entity`, `sync_ecs_to_scene`, `sync_scene_to_ecs`, `active_camera`, `render_cameras`, `render` (all active enabled cameras in ascending `Camera::depth` order, composited by viewport with per-camera clear flags, screen or render-texture targets, depth-tested UI and a final overlay pass; active-camera depth feeds depth-aware UI picking when that camera renders to the main image), `update(dt)`, `run_for(seconds, step)`, `quit`.
- Fixed-step accumulator capped at `max_fixed_steps`; deterministic order: UI events → lifecycle → ECS Init (first frame) → script Update → ECS Update → fixed loop (script FixedUpdate → ECS FixedUpdate → physics + callbacks → scene-to-ECS sync) → animation/timeline/AI/particles/trails/video/network/coroutines/offline audio mix → script LateUpdate → ECS LateUpdate → deferred destroy → scene-to-ECS sync → input frame end. Scene and ECS transforms sync before and after each ECS stage, and queued `SceneCommands`, `AnimationCommands` and `AudioCommands` apply right after each ECS stage before the ECS-to-scene sync; audio commands go through the active audio backend, so Init, Update and FixedUpdate commands apply before that frame's audio mix while LateUpdate commands apply after the mix and take effect on the next frame. `apply_root_motion` moves the linked scene character with `character_move`, consumes pending root motion in slices proportional to the ECS stage delta time so several fixed steps in one frame each use their own delta, and updates its linked ECS transform immediately.
- Prelude re-exports all public modules without name collisions.

- [x] **Step 1:** Tests: lifecycle order on first tick and enable/disable; inactive object scripts wait; fixed update count for given time and frame-spike cap; script-driven movement and destroy; coroutine wait; UI click callback; collision callback via falling body; quit calls `on_application_quit`; engine render produces image.
- [x] **Step 2:** Implement script host, lifecycle, fixed loop, system orchestration.
- [x] **Step 3:** Implement prelude and convenience constructors.
- [x] **Step 4:** Verify with `cargo test --lib engine`.

### Task 15: Editor core, CLI, showcase, docs

**Files:**
- Create: `src/editor/` (submodules), `src/bin/runity/main.rs` (+ submodules), `README.md`, `examples/hello_runity.rs`, `examples/ecs_game.rs`; update `Cargo.toml` bin section; generate `showcase/` artifacts.

**Interfaces:**
- `Editor { engine, mode, selected, undo/redo stacks }` with `new`, `select`, `edit_scene(label, f)` (undoable snapshot diff), `undo`, `redo`, `play`, `pause`, `resume`, `step`, `stop`, `move_selected`, `rotate_selected`, `scale_selected`, `rename_selected`, `duplicate_selected`, `delete_selected`, `create_object`, `hierarchy`, `inspector`, `save_scene`, `open_scene`; `EditorMode::{Edit, Playing, Paused}`, `HierarchyNode`, `InspectorModel`.
- CLI: `runity new <dir> [--template 3d|2d|empty]`, `runity run <project> [--frames N] [--render <png>]`, `runity demo [--out <dir>] [--width W] [--height H]`, `runity features`, `runity edit <scene> [--script <file>]`, `runity version`.
- Showcase: 3D physics/render frames with shadows/UI HUD, 2D tilemap/platform frame, particle/audio sample metrics, `index.html` gallery, scene/prefab/bundle artifacts, metrics JSON.

- [x] **Step 1:** Tests: editor play/stop restores scene, undo/redo transforms/rename/delete, selection inspector, REPL command parser (via editor methods), CLI smoke tests in `tests/cli.rs` using `CARGO_BIN_EXE_runity`.
- [x] **Step 2:** Implement editor state and REPL command processing (`Editor::run_command`).
- [x] **Step 3:** Implement CLI commands and demo showcase generator.
- [x] **Step 4:** Write README with feature map, fidelity contract, quick start, API example, and known limits.
- [x] **Step 5:** Run `cargo fmt --check` (if rustfmt available), `cargo test`, `cargo run --release -- demo --out showcase`, and inspect generated images/gallery.

### Task 16: Final verification and audit

- [x] **Step 1:** Run full `cargo test` and fix all failures.
- [x] **Step 2:** Run `runity demo` and inspect rendered showcase images visually.
- [x] **Step 3:** Spawn one independent audit, fix every worthwhile finding, and rerun affected checks.
- [x] **Step 4:** Mark checked steps and report what was verified and what could not be verified.
