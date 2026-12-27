# Runity

**Runity** is a clean-room Rust game engine that ports the feature areas and programming model of Unity into one tested, serializable, dependency-light crate. It includes a `runity` command-line tool, a headless CPU renderer, deterministic physics and audio, and a runnable showcase.

> Runity is not affiliated with or endorsed by Unity Technologies. It does not run C# scripts, `.unity` scenes, Unity assets, or GPU/console backends.

## Quick start

```bash
cargo test                              # run the full test suite
cargo run -- demo --out showcase        # generate the showcase gallery and artifacts
cargo run -- new my_game --template 3d  # scaffold a project
cargo run -- run my_game --frames 120 --render frame.png
cargo run -- edit my_game/Scenes/Main.runity.json
cargo run -- features                   # list feature areas
cargo run --example hello_runity        # minimal API example
cargo run --example ecs_game            # staged ECS systems with linked rendering and physics objects
cargo run --example animated_mesh       # layered imported mesh plus a character walking from ECS-applied root motion, writes target/animated_mesh.png
cargo run -p audio --example audio_core # expanded WAV formats, progressive streaming, mask-aware downmix, audio sources and mixer output
```

Open `showcase/index.html` to view the rendered frames, metrics, and artifact list.

## Audio core crate

The workspace member `audio/` is a deterministic, device-free audio core:

- `AudioClip` stores interleaved float samples with a sample rate and channel count, loads 8, 16, 24 and 32-bit PCM, 32 and 64-bit IEEE float, and WAVE_FORMAT_EXTENSIBLE PCM/float WAV files with 1 to 32 channels, writes 8-bit, 16-bit, 24-bit and 32-bit PCM and 32-bit and 64-bit IEEE float WAV files in plain mono/stereo or WAVE_FORMAT_EXTENSIBLE containers carrying the clip's channel mask (`WavEncoding`, `encode_wav_with`, `write_wav_with`, `AudioClip::to_wav_bytes_with`/`write_wav_with`), and rejects malformed or unsupported headers. Float samples clamp to `-1.0..=1.0` and non-finite values become `0.0`. Clips also carry optional WAVE speaker-position metadata: `decode_wav` fills `channel_mask` from WAVE_FORMAT_EXTENSIBLE headers (and rejects masks with reserved bits or a bit count that differs from the channel count), `channel_mask()` returns `None` when the layout is unspecified, and `with_channel_mask` keeps only valid masks. Runity `AudioClip` keeps the same `channel_mask` field (serde default `0`) and preserves it through `to_core`, `from_core` and its WAV loader, reads 64-bit IEEE float WAV input, and exposes `to_wav_bytes_with`/`save_wav_with` wrappers for every core encoding; the wrappers reject invalid non-zero channel masks and out-of-range sample rates like the core encoder.
- `WavStream` is a shared, cloneable streaming WAV handle built from bytes, shared bytes or a file path (`from_wav_bytes`, `from_shared_wav_bytes`, `from_wav_file`). It parses the header once and decodes frames on demand (`read_frames(start_frame, frames)`, `sample(frame, channel)`, `decoded_frames()`), exposes format metadata (`sample_rate`, `channels`, `frames`, `duration`, `bits_per_sample`, `is_float`, `channel_mask()`), and uses a one-frame decode cache and bounded buffering (`buffered_bytes()`). `from_wav_file` keeps the file open, parses only its header, and reads frames through a 64 KiB read-ahead cache, so long files avoid loading into memory; in-memory constructors keep their raw WAV bytes. `AudioSource::from_stream`, `with_stream` and `set_stream` attach a stream; streaming sources use the same volume, pitch, looping, seek, pause/stop and spatial controls as in-memory clips.
- `AudioSource` is a component with a shared `ClipHandle` or streaming `WavStream`, volume, pitch, loop flag, play state (`Playing`, `Paused`, `Stopped`), a playback cursor, and optional spatial settings (`position`, `spatial_blend`, `min_distance`, `max_distance`).
- `AudioEngine` defines `play`, `pause`, `stop`, `set_volume`, `set_pitch`, and `update(dt)`. `NullAudioEngine` applies these commands in memory, tracks elapsed time, and opens no audio device for headless tests and CI; `AudioMixer` advances playing sources when it renders output.
- `AudioMixer` sums playing sources into one interleaved buffer, applies volume and pitch-based playback rate with linear interpolation, wraps looping clips, converts mono/stereo channels and sample rates, downmixes multi-channel clips (with a speaker mask, stereo averages left-position plus center speakers for the left output and right-position plus center speakers for the right output, low-frequency channels are omitted from stereo and mono folds, mono averages non-low-frequency channels, and a side with no speakers falls back to the overall average; without a mask, mono averages all channels and stereo averages even channels to the left output and odd channels to the right), and clips the final result to `-1.0..=1.0`. `DownmixPlan` exposes the precomputed mask routing and positional fallback for other renderers; Runity's built-in `AudioEngine` and `mix_clips` (`AudioClip::mix`) use it for mono and stereo results. `DownmixOptions` adds left, right and center category gains, an 18-entry per-speaker-bit trim table (`speaker_gains`, `with_speaker_gain(bit, gain)` indexed by WAVE speaker bit, plus `with_front_gain`, `with_side_gain`, `with_back_gain` and `with_surround_gain` group helpers; effective gain is category gain times bit trim), an LFE mix-in level, an LFE one-pole low-pass crossover (`lfe_crossover_hz` in Hz, `0.0` bypasses) and an LFE delay (`lfe_delay_ms` in ms, sanitized to `0..=500`). Defaults keep unity gains and trims, omit LFE, bypass the filter and add no delay. `DownmixPlan::sample` applies gains statelessly; `DownmixProcessor` folds frames with the same routing plus stateful LFE low-pass and delay (filter before delay, at the processor sample rate) and is shared by clip bounces, `mix_clips`, the core mixer and the built-in engine. The core mixer keeps filter and delay state per voice slot across calls while media, options, format and playback cursor continue; the built-in engine keeps state per scene entity and per one-shot. Options work through `DownmixPlan::with_options`, `AudioMixer::with_downmix_options`/`set_downmix_options`, the built-in `AudioEngine` and `SceneAudioEngine`, and `mix_clips_with_options`/`mix_clips_to_with_options`. `AudioClip::downmix_to`/`downmix_to_with_options`, `to_stereo`/`to_mono` and their `_with_options` forms bounce a clip into an explicit target layout through the shared plan and `speaker_lane_map`; `mix_clips_to`/`mix_clips_to_with_options` do the same for mixed clips with a chosen channel count and mask. The `mix_clips` result keeps the widest input channel count, so it folds only when every input is mono or stereo; wider results map clips into the widest speaker layout by matching speaker bits when both masks are valid (a mono clip without a matched mask copies to every channel) and drop source speakers that the layout lacks (including clips with no shared speakers), keep the shared widest mask only when every widest clip carries the same valid mask (folded stereo layouts clear it), and clamp extra channels otherwise. Streaming sources decode only the frames each mix requests. `mix_with_listener` adds linear distance attenuation and stereo panning against a `SpatialListener` (position and right direction): attenuation falls from full volume inside `min_distance` to silence at `max_distance`, panning follows the listener's right axis, and `spatial_blend` mixes between the 2D and spatial results (so silence at `max_distance` applies at full blend). Mono output attenuates without panning, while `mix` without a listener keeps sources centered. The public `spatial_gains` helper exposes the same gain math for other renderers.

```rust
use audio::{AudioClip, AudioEngine, AudioMixer, AudioSource, NullAudioEngine};

let clip = AudioClip::mono(vec![0.0, 0.25, 0.5, 0.25], 8_000);
let mut source = AudioSource::new(clip).with_volume(0.5).with_looping(true);
let mut engine = NullAudioEngine::new();
engine.play(&mut source);
let mut mixer = AudioMixer::new(8_000, 1);
let samples = mixer.mix(std::slice::from_mut(&mut source), 6);
```

```rust
use audio::{AudioClip, AudioMixer, AudioSource, SpatialListener};

let clip = AudioClip::mono(vec![0.5; 4], 8_000);
let mut source = AudioSource::new(clip)
    .with_position([6.0, 0.0, 0.0])
    .with_spatial(1.0, 1.0, 11.0);
source.play();
let listener = SpatialListener::new([0.0, 0.0, 0.0], [1.0, 0.0, 0.0]);
let mut mixer = AudioMixer::new(8_000, 2);
let samples = mixer.mix_with_listener(std::slice::from_mut(&mut source), 1, Some(listener));
assert!((samples[0] - 0.125).abs() < 1e-4);
assert!((samples[1] - 0.375).abs() < 1e-4);
```

```rust
use audio::{AudioClip, AudioMixer, AudioSource, WavStream};

let wav = AudioClip::mono(vec![0.25; 32], 8_000).to_wav_bytes().unwrap();
let stream = WavStream::from_wav_bytes(&wav).expect("valid WAV");
let mut source = AudioSource::from_stream(stream.clone()).with_looping(true);
source.play();
let mut mixer = AudioMixer::new(8_000, 2);
let samples = mixer.mix(std::slice::from_mut(&mut source), 32);
assert_eq!(samples.len(), 64);
assert_eq!(stream.decoded_frames(), 32);
```

Run the example with `cargo run -p audio --example audio_core`.

Runity connects this core to scene playback. `SceneAudioEngine` turns each active scene `AudioSource` component into a core `AudioSource` voice with a shared `ClipHandle`, sends `play`, `pause`, `stop`, `set_volume` and `set_pitch` commands through an `AudioEngine` backend (a `NullAudioEngine` by default), and renders with the core `AudioMixer`. Scene `AudioSource` components can also carry a streaming `CoreWavStream` handle (`from_stream`, `with_stream`, `set_stream`, `stream`); when `clip` is `None`, the bridge plays the stream on demand, decoding only the frames each mix requests, with the same transport, cursor write-back, looping, pitch and spatial handling. Offline rendering reads streams from the start, and the built-in backend ignores stream-only sources without changing their playback state. Each mix applies the first active scene `AudioListener` and each source's world position, `spatial_blend`, `min_distance` and `max_distance` for distance attenuation and stereo panning. The backend is a type parameter that defaults to `NullAudioEngine`; `with_backend` installs another `AudioEngine` implementation, and `backend()` or `backend_mut()` expose it. Scene components stay the source of truth: after every mix the bridge writes back the advanced cursor and play state, validates cached clips with a cheap identity (sample-buffer pointer, effective sample count, sample rate, channel count, channel mask and the first, middle and last samples), prunes stale cache entries, and skips inactive, muted and empty sources. Replacing a clip or its sample buffer normally refreshes the cache automatically; after editing samples in place, or when a replacement reuses the old identity, call `refresh_clip` or `refresh_clips`. `play` resumes a paused source from its cursor, while `stop` rewinds to the start. The backend clock advances by the rendered frame count divided by the output sample rate, capped at 30 seconds per mix. Offline rendering (`render_to_buffer`, `render_to_wav_bytes`, `render_to_wav`) bounces a scene through the core mixer without touching scene playback state.

Set `engine.audio_backend = SceneAudioBackend::Core` to make `Engine::update` fill `engine.scene_audio` instead of the built-in `engine.audio` engine. The built-in backend stays the default and keeps buses, bus effects, spatial mixing and one-shots. `Engine::set_audio_downmix_options` applies one downmix configuration to both backends and `Engine::audio_downmix_options` reads the active backend's options. Both backends apply spatial attenuation and stereo panning, fold masked multichannel clips through the same speaker-mask routing and `DownmixOptions` (including per-speaker trims, LFE crossover and LFE delay state), and share the scene source cursor, so switching between them keeps playback position and mix settings. The core bridge does not apply mixer buses, bus effects or one-shots.

```rust
use runity::prelude::*;

let mut engine = Engine::new();
engine.audio_backend = SceneAudioBackend::Core;
engine.scene_audio = SceneAudioEngine::new(8_000, 1);
let speaker = engine.scene.create_game_object("Speaker");
let clip = AudioClip::from_mono("beep", 8_000, vec![0.0, 0.5, 0.5, 0.0]);
engine.scene.get_mut(speaker).unwrap().add(AudioSource::new(clip));
engine.update(0.0005);
assert_eq!(engine.scene_audio.take_buffer(), vec![0.0, 0.5, 0.5, 0.0]);
```

ECS systems control linked scene `AudioSource` components through the `AudioCommands` resource (`play`, `pause`, `stop`, `set_volume`, `set_pitch`). The engine inserts the resource into every ECS world, applies queued commands right after the stage that queued them, and sends them through the active `Engine::audio_backend`: the built-in `AudioEngine` or the core `SceneAudioEngine`. `play` resumes a paused source from its cursor and starts a stopped source at zero; `pause` keeps the cursor; `stop` rewinds. Volume and pitch are sanitized to match the active backend, and commands for unlinked or dead ECS entities or objects without an `AudioSource` are ignored.

```rust
use runity::prelude::*;

let mut engine = Engine::new();
engine.audio = AudioEngine::new(8_000).with_channels(1);
let speaker = engine.scene.create_game_object("Speaker");
let clip = AudioClip::from_mono("beep", 8_000, vec![0.5; 4]);
engine.scene.get_mut(speaker).unwrap().add(
    AudioSource::new(clip)
        .with_looping(true)
        .with_play_on_awake(false),
);
let linked = engine.ecs.spawn();
assert!(engine.link_ecs_entity(linked, speaker));
engine
    .ecs
    .add_named_system(STAGE_UPDATE, "start_audio", move |world| {
        if let Some(commands) = world.resource_mut::<AudioCommands>() {
            commands.play(linked);
            commands.set_volume(linked, 0.5);
        }
    });
engine.update(0.0005);
assert_eq!(engine.audio.take_buffer(), vec![0.25; 4]);
```

## API example

```rust,no_run
use runity::prelude::*;

fn main() -> Result<(), String> {
    let mut engine = Engine::new();

    let camera = engine.create_camera();
    engine.scene.set_position(camera, Vec3::new(4.0, 3.0, -6.5));
    engine.scene.look_at(camera, Vec3::new(0.0, 0.8, 0.0), Vec3::UP);
    engine.create_light();

    let ground = engine.create_primitive(Primitive::Plane, "Ground");
    engine.scene.set_scale(ground, Vec3::new(1.6, 1.0, 1.6));
    engine.scene.get_mut(ground).unwrap().add(Collider::plane());

    let cube = engine.create_primitive(Primitive::Cube, "Cube");
    engine.scene.set_position(cube, Vec3::new(0.0, 3.0, 0.0));
    {
        let obj = engine.scene.get_mut(cube).unwrap();
        obj.add(Rigidbody::dynamic(1.0));
        obj.add(Collider::box_collider(Vec3::ONE));
    }

    engine.run_for(1.2, 1.0 / 60.0);
    let image = engine.render(640, 400)?;
    image.save_png("frame.png")?;
    Ok(())
}
```

Scripts are Rust types implementing `Behaviour` and attached with `engine.add_behaviour(entity, MyScript)`; the callbacks mirror `MonoBehaviour` (`awake`, `on_enable`, `start`, `update`, `fixed_update`, `late_update`, `on_disable`, `on_destroy`, collision/trigger, animation, UI, RPC, quit).

## Feature map

| Unity area | Runity module | What is implemented |
|---|---|---|
| Math | `math` | `Vec2/3/4`, `Quat`, `Mat4`, `Bounds`, `Ray`, `Plane`, `Rect`, `Color`, `Mathf`, Perlin/fBm noise, seeded `Rng`. Left-handed, Y up, Z forward, ZXY Euler degrees, column-major matrices. |
| Core objects | `core` | `GameObject`, `Component` (typetag JSON), `Transform` hierarchy, `Scene` queries/serialization/validation, `Prefab` instantiation with entity remapping, `Time`, `Input` (keys, mouse, wheel, touch, axes, actions), coroutines, `UnityEvent`, `EventBus`, `PlayerPrefs`, `LogBuffer`. |
| Rendering | `render` | CPU rasterizer: meshes and primitives, submeshes with multi-material renderers, textures with wrap/filter settings, PNG encode/decode, materials (Unlit, Lambert, Phong, PBR, Toon, Wireframe), directional/point/spot lights, directional shadow map with PCF and distance culling, sky gradient, fog, transparent pass with sprite sorting order, exposure/tonemapping/gamma, vignette, sun glow, sprites, `LineRenderer`, automatically sampled `TrailRenderer`, `RenderFrame` world-surface depth output (including transparent geometry) for occlusion-tested compositing and UI picking, per-camera clear flags (`CameraClearFlags`: `Skybox`, `SolidColor`, `DepthOnly`, `Nothing`; legacy alias `BackgroundMode`), and offscreen `RenderTexture` camera targets (`Camera::target_texture`, `Engine::render_textures`, `create_render_texture`, `render_texture`, `render_texture_mut`). |
| Physics 3D | `physics` | `Rigidbody` with inertia-based torque and angular impulses, sphere/box/capsule/plane/mesh colliders, deterministic sweep-and-prune broad phase (`PhysicsSettings::broad_phase`, default on), 15-axis SAT for boxes, closest-point capsule-box contacts, triangle contacts for primitive-versus-mesh pairs and up-to-four-point mesh-versus-mesh manifolds, triggers, sequential-impulse solver with friction and restitution, breakable and collision-filtered Spring/Distance/Fixed/Hinge joints (Fixed aligns relative orientation; Hinge removes off-axis orientation error and spin), sleep delay, raycast/raycast-all, sphere cast, overlap, `CharacterController` with step offset, rotated-footprint terrain contact manifolds and rotation-aware terrain raycasts. |
| Physics 2D | `physics` | `Rigidbody2D`, circle/box colliders, triggers, raycasts, circle overlap, solid-tile collision with tilemaps, deterministic sweep-and-prune broad phase (`Physics2DSettings::broad_phase`, default on). |
| Animation | `animation` | Keyframe curves, clips with hierarchy-path position/rotation/scale tracks and events, direct clip playback on `Animator` (looping, speed, crossfade between clips via `play_clip`/`crossfade_to_clip`), weighted `AnimationLayer`s with path masks applied over the base pose (`add_layer`, `set_layer_weight`, `set_layer_enabled`), root-motion extraction for direct clips and controller states (`RootMotion`, `RootMotion::scaled`, `AnimationClip::extract_root_motion`, `has_root_track`, `extract_root_motion_named`, `Animator::set_root_motion`, `root_motion_delta`/`total_root_motion`/`take_root_motion`, with root tracks stripped from the pose and deltas blended across clip and state crossfades, and pending motion split across fixed steps by `apply_root_motion`), Animator state machines with parameters, conditions, exit time, triggers and crossfade, Timeline/PlayableDirector with play-on-awake, two-bone IK, `ExternalAnimationClip` JSON references resolved when scenes and prefabs load, and the `AnimationCommands` ECS resource (`play`, `crossfade`, `set_speed`, `stop`, `set_layer_weight`, `set_layer_speed`, `set_layer_enabled`, `set_root_motion`, `reset_root_motion`, `apply_root_motion`). |
| Audio | `audio` | PCM clips, sine/square/saw/triangle/noise synthesis, ADSR, mixing, WAV encode/decode, mixer buses with dB/mute and low-pass/high-pass/distortion effects, spatial falloff and panning, pitch resampling, loops, one-shots, offline mixer and WAV export. Scene playback can use the standalone `audio` core crate through `SceneAudioEngine` (shared `ClipHandle` voices, core `AudioEngine` trait commands, core `AudioMixer` rendering with spatial attenuation and stereo panning, offline bounce, plus `CoreAudio*` re-exports and `AudioClip::to_core`/`from_core` conversions) and the opt-in `SceneAudioBackend::Core` engine backend, and `AudioCommands` ECS control (`play`, `pause`, `stop`, `set_volume`, `set_pitch`) routed through the active backend, shared `DownmixPlan`/`DownmixProcessor` mask downmix, `DownmixOptions` category gains, per-speaker-bit trims, LFE low-pass crossover and delay in the core mixer, built-in `AudioEngine`, `SceneAudioEngine` and `mix_clips`, explicit target bounces (`mix_clips_to`, `downmix_to`, `to_stereo`/`to_mono`), WAV encoding in 8/16/24/32-bit PCM and 32/64-bit float with WAVE_FORMAT_EXTENSIBLE channel masks. |
| AI | `ai` | Grid NavMesh with A* (8-connected, no corner cutting, string-pulled paths), transform-aware terrain sampling, height-aware layered scene baking with stacked walkable surfaces and headroom under overhangs, optional surface auto-bake, agents using height and per-agent clearance, vertical-extent-aware rotated/scaled carving obstacles, off-mesh links, behavior trees, steering helpers, field-of-view perception with raycast occlusion. |
| Particles | `particles` | Deterministic `ParticleSystem` with rates, bursts, shapes, gravity, colour gradients, size curves, world/local space, looping, plus renderer billboard collection. |
| UI | `ui` | `ScreenSpaceOverlay`, `ScreenSpaceCamera` (fills the camera viewport and honours `plane_distance`) and camera-projected `WorldSpace` canvases with depth-tested rendering and depth-aware picking against rendered world surfaces (opaque and transparent geometry plus tilemaps), Canvas scale factor, RectTransform anchors/pivots, horizontal/vertical/grid layout groups (including `LayoutElement::ignore_layout`), content-size and aspect fitters, Image, RawImage, bitmap-font Text, Button, Toggle, ToggleGroup, Slider, Scrollbar, ScrollRect, InputField, Dropdown, Mask, RectMask2D, pointer/keyboard events, UI rendering and clipping. |
| Tilemap | `tilemap` | Grid, tiles (colour, solid, embedded sprite), `TilemapRenderer`, `TilemapCollider`, solid-tile 2D physics and raycast helpers. |
| Terrain | `terrain` | Heightfield data, layers and splat weights, bilinear sampling, normals, raise/smooth/flatten/paint brushes, terrain mesh generation, JSON round-trip, transform-aware triangulated raycasts, exact world-vertical height sampling for translated/rotated/scaled terrains, and rotated-footprint ground contact manifolds. |
| ECS | `ecs` | DOTS-style `EcsWorld`: generational entities, sparse-set components, resources, 1/2/3-component queries, staged systems, and `Engine` integration (`Engine::ecs`, Init/Update/FixedUpdate/LateUpdate stages, `EcsTime`, `SceneCommands`, `AnimationCommands` for linked animator clips, layers and root motion including `apply_root_motion` for linked characters moved through `character_move`, `AudioCommands` for linked scene audio sources routed through the active audio backend, and scene links that sync transforms both ways for rendering and physics). |
| Assets | `assets` | `AssetDatabase` (all asset kinds, labels, typed access, save/load, directory scan, relative path resolution), checksummed `AssetBundle` build/load/extract, `ProjectSettings`, scene/prefab file helpers, Wavefront OBJ import (`load_obj`) with MTL materials (including multiple libraries and BOM files), smooth position-averaged generated normals across UV seams, PNG `map_Kd` textures, and `ExternalMesh` and `ExternalAnimationClip` path resolution relative to scene/prefab files (including `..` and backslash paths). |
| Networking | `networking` | `NetworkTransport` trait, in-memory hub/transport, server/client/host roles, snapshots, prefab spawning/despawning, ownership checks, RPC relay, `NetworkIdentity`, `NetworkTransform`, `NetworkManager`. |
| Video | `video` | Frame-sequence `VideoClip` and `VideoPlayer` targeting `RawImage` (no MP4/WebM codec). |
| Services | `services` | Local providers for analytics, remote config, cloud save, IAP, leaderboards, and ads, grouped in `ServiceHub`. |
| Engine | `engine` | `Behaviour` host, lifecycle, fixed-step accumulator with spike cap, camera-aware UI event dispatch, physics callbacks, animation/timeline/AI/particle/trail/video/network/coroutine/scene audio stepping (built-in `Engine::audio` or the `audio` core bridge in `Engine::scene_audio`), deferred destruction, input frame end, and a rendering pipeline that composites all active cameras in ascending `Camera::depth` order by viewport with per-camera clear flags, screen or render-texture targets, tilemap, depth-tested UI and final overlay passes; the active camera's world depth buffer feeds depth-aware UI picking on the next update when that camera renders to the main image. |
| Editor | `editor` | Selection, hierarchy and inspector models, undo/redo snapshots, play/pause/step/stop with scene restore, transform/rename/duplicate/delete/create commands, scene open/save, terminal REPL. |

## Fidelity contract

| Tier | Meaning | Areas |
|---|---|---|
| **Implemented** | Real deterministic implementation with behavior tests | Scene graph, components, serialization, prefabs, math, CPU renderer, PNG/WAV, 3D/2D physics, character controller, animation clips/animator/layers/root motion/timeline/IK/external clips, offline audio, navmesh/agents/behavior trees, particles, UI, tilemap, terrain, ECS, assets/bundles, in-memory networking, frame-sequence video, local services, editor core, CLI, showcase. |
| **Provider adapter** | Stable local API where a real backend needs an OS or vendor service | Audio output (offline mixer + WAV instead of a device), networking transport (`Transport` trait + in-memory hub), video (image sequences), analytics/remote config/cloud save/IAP/ads/leaderboards (local providers and traits). |
| **Not ported** | Proprietary, licensed, or GPU-driver work outside a headless Rust engine | Unity Editor GUI, Unity Hub/licensing, C#/IL2CPP/Asset Store compatibility, DirectX/Metal/Vulkan/console backends, PhysX/console SDKs, Unity Cloud services, real-time GPU shader compiler, real-time MP4 decoding, AR/VR SDKs. |

## CLI

| Command | Purpose |
|---|---|
| `runity new <dir> [--template 3d\|2d\|empty]` | Scaffold `project.json`, a starter scene, and `Assets/`. |
| `runity run <project> [--frames N] [--render <png>] [--width W] [--height H] [--dt S]` | Load the project scene, simulate it, optionally render a PNG. |
| `runity demo [--out <dir>] [--width W] [--height H]` | Generate the showcase images, scene, prefab, WAV, bundle, metrics, and gallery page. |
| `runity features` | Print the feature-area table and fidelity note. |
| `runity edit <scene> [--script <file>]` | Open the terminal editor (interactive or scripted). |
| `runity version`, `runity help` | Version and usage. |

### Editor REPL

`help`, `ls`/`hierarchy`, `select <id|name|none>`, `inspect`, `create <name>`, `move x y z`, `rotate x y z`, `scale x y z`, `rename <name>`, `duplicate`, `delete`, `undo`, `redo`, `play`, `pause`, `resume`, `step [dt]`, `stop`, `save <path>`, `open`/`load <path>`, `stats`, `mode`, `quit`.

## Showcase

`runity demo --out showcase` writes:

- `3d_scene.png` - PBR primitives, shadowed directional light, settled rigid bodies, and a UI HUD.
- `2d_tilemap.png` - tilemap layers, solid tile colliders, a `Rigidbody2D` sprite, and a UI HUD.
- `particles.png` - seeded firework particles with gravity, colour-over-lifetime, and billboard compositing.
- `scenes/showcase_3d.runity.json`, `prefabs/hero_cube.runity.json` - serialized scene and prefab.
- `samples/chime.wav` - synthesized ADSR chord written by the audio module.
- `showcase.runitybundle`, `assets/database.json`, `extracted/database.json` - checksummed asset bundle, source catalog, and the catalog rebuilt by extracting and validating the bundle.
- `metrics.json`, `index.html` - machine-readable metrics and the gallery page.

## Architecture

- Workspace with the `runity` library and binary (`#![forbid(unsafe_code)]`) and the standalone `audio` core crate.
- `runity` runtime dependencies: `serde`, `serde_json`, `typetag`, and the local workspace `audio` core crate. The `audio` crate uses only the Rust standard library.
- Components are serializable trait objects stored per object; runtime-only fields use `#[serde(skip)]`.
- `Engine` orchestrates a deterministic frame: UI events -> lifecycle -> ECS `Init` (once) -> script `Update` -> ECS `Update` -> fixed loop (script `FixedUpdate`, ECS `FixedUpdate`, 3D/2D physics and callbacks) -> animation/timeline -> AI -> particles -> trails -> video -> networking -> coroutines -> scene audio mix (built-in `Engine::audio`, or the `audio` core bridge in `Engine::scene_audio` when `audio_backend` is `SceneAudioBackend::Core`) -> script `LateUpdate` -> ECS `LateUpdate` -> deferred destroy -> input frame end.
- `Engine::ecs` is linked to scene objects through `SceneLink` and the core `Transform` component. `Engine::spawn_ecs_object`, `Engine::link_ecs_entity` and `Engine::despawn_ecs_object` manage one-to-one links; `sync_ecs_to_scene` and `sync_scene_to_ecs` run around each ECS stage, after physics and after destruction. Linked scene objects carry `MeshFilter`/`MeshRenderer`, `Rigidbody`, and `Collider` components, so ECS transforms drive rendering and physics and physics poses flow back to ECS transforms. Systems get `EcsTime`, `SceneCommands`, `AnimationCommands` and `AudioCommands` resources: a system can spawn an ECS entity and queue `SceneCommands::spawn` to create a linked scene object with a setup closure for rendering/physics components right after that stage, can queue `AnimationCommands::play`, `crossfade`, `set_speed`, `stop`, `set_layer_weight`, `set_layer_speed`, `set_layer_enabled`, `set_root_motion`, `reset_root_motion` and `apply_root_motion` for the `Animator` on a linked scene object, and can queue `AudioCommands::play`, `pause`, `stop`, `set_volume` and `set_pitch` for the `AudioSource` on a linked scene object. The engine applies all queued commands after each ECS stage. Animation commands apply before the matching animation work (Init, Update and FixedUpdate before that frame's animation step, LateUpdate after it). Audio commands go through the active `audio_backend` (built-in `AudioEngine` or core `SceneAudioEngine`); Init, Update and FixedUpdate commands apply before that frame's scene audio mix, while LateUpdate commands apply after the mix and take effect on the next one. `apply_root_motion` consumes the linked animator's accumulated motion, composes its rotation, moves the character through `character_move` with the stage delta time so collisions apply, and updates the linked ECS transform before the following sync. Animation steps evaluate the base clip or controller pose, blend enabled layers in order, and extract/strip root motion when enabled. Despawning a linked ECS entity destroys its scene object, while removing `SceneLink` only unlinks. `EcsWorld::clear` unlinks scene objects without destroying them and lets `Init` run again. `Scene::load`/`Prefab::load` (and `load_scene`/`load_prefab`) resolve `ExternalAnimationClip` JSON paths relative to the scene or prefab file and attach a playing `Animator`; `Engine::update` steps every scene `Animator`.
- Rendering and audio are deterministic CPU implementations, so tests and the showcase run headless.
- Rendering composites screen cameras and `Camera::target_texture` cameras into CPU `ImageBuffer` and `RenderTexture` color and depth buffers. Screen and target buffers keep depth across cameras: `Skybox` and `SolidColor` replace color and depth in the camera viewport, `DepthOnly` keeps color and clears depth, and `Nothing` keeps both and depth-tests new geometry against earlier content. `RenderTexture::to_texture()` produces a CPU `Texture2D` for materials or UI.
- Scene audio bridge: `SceneAudioEngine` converts each active scene `AudioSource` clip into a shared core `ClipHandle`, caches converted clips per entity with a cheap identity check on the sample buffer and format plus first/middle/last sample probes, exposes `refresh_clip`/`refresh_clips` for in-place edits or undetected replacements, builds a core `AudioSource` per playing source with its world position and spatial fields, sends transport commands through the configured core `AudioEngine` trait backend (`NullAudioEngine` by default), and renders through the core `AudioMixer` with the first active scene `AudioListener` for attenuation and stereo panning. Cursors and play state sync back to scene components after each mix, so `Engine::audio_backend` can switch between `SceneAudioBackend::Builtin` and `SceneAudioBackend::Core` without losing position. `SceneAudioEngine::render_to_buffer` and its WAV helpers bounce a scene with fresh runtime state and a temporary engine.

## Known limits

- 3D rigid bodies use contact-point angular impulses with inertia tensors estimated from collider bounds (exact sphere inertia only for a single centered sphere). Capsule-box contacts use exact closest points between the capsule axis segment and the oriented box, plus a separating-axis fallback when the segment crosses the box. Sphere, capsule, plane and box colliders use triangle contacts against meshes, and mesh-mesh contacts test triangle-triangle intersections and build an up-to-four-point manifold from projected overlap boundary points (parallel faces) or intersection segment endpoints (crossing faces). Parallel mesh faces use a motion-based speculative skin so flat meshes do not tunnel between frames, and their contact points lie on the overlap boundary midway between their planes. Fixed joints align relative orientation and Hinge joints remove orientation error perpendicular to their axis; neither has an angular spring motor. Terrain contacts sample terrain below a rotated footprint manifold (box corners, capsule cap bottoms, mesh vertices, sphere bottom) and feed all submerged points to the impulse solver; positional correction still lifts vertically by the deepest contact, and terrain is a heightfield floor rather than a closed solid. Positional correction also uses only the deepest point of each mesh-mesh manifold so multi-point contacts do not over-correct. Mesh-mesh contacts remain surface intersections without solid interior volume, and manifold samples are capped at four spread points per pair.
- The `CharacterController` capsule is upright; terrain contact is a heightfield floor (vertical correction) and 2D physics supports circles, boxes, and axis-aligned/oriented tile boxes.
- `ScreenSpaceCamera` canvases map one layout pixel to one target pixel across the camera viewport and are tested at `Canvas::plane_distance` against the world-surface depth buffer, so closer opaque or transparent geometry and tilemaps occlude them. `WorldSpace` canvases are projected through the camera and depth-tested per fragment the same way; overlapping world-space canvases compare depth and keep the nearest surface (equal depths keep draw order). UI picking uses the same depth buffer: `hit_test_with_depth` and `step_ui_with_depth` skip hidden canvases, dropdown popups, presses, clicks and hover, and `Engine` feeds them the active camera's depth buffer from the most recent render. Before the first render, after changing `ui_screen_size` or the active camera, or while the active camera has a `target_texture`, picking ignores scene depth until the next main-image render of that camera at that size. Render and hit-test classes, lowest to highest, are `WorldSpace`, `ScreenSpaceCamera` and `ScreenSpaceOverlay` regardless of `sorting_order` (higher sorting order wins within a class), and overlay canvases are drawn once after all cameras and ignore scene depth. World offscreen buffers are capped at 2048 pixels per edge and 2,097,152 pixels total, and root canvas `RectTransform` anchors/position are ignored (only size and pivot define the canvas rect).
- NavMesh scene baking samples geometry along a vertical line at each cell center and stores stacked walkable layers with per-layer vertical headroom, so ground beneath overhangs and bridges is baked alongside the upper surface. Pathfinding filters layers by `NavMeshAgent::height`; tall agents cannot use low-clearance underpasses, while short agents can. Because sampling is only at cell centers, thin overhangs or gaps that do not cross a cell center can be missed, and headroom measures vertical clearance only. Infinite plane colliders do not contribute bounds. Carving boxes and capsules use their vertical extents to remove only intersected layers; pitched/rolled box carving still approximates the footprint and vertical span from rotated local extents rather than a full oriented solid test.
- Multiple cameras composite by viewport in ascending `Camera::depth` order (ties keep scene walk order). Cameras with `target_texture` render into named `Engine::render_textures` targets at target resolution instead of the main image; unknown names are created lazily at the main render size. Clear flags (`CameraClearFlags`, legacy alias `BackgroundMode`) are `Skybox` and `SolidColor` (replace color and depth), `DepthOnly` (keeps color, clears depth) and `Nothing` (keeps color and depth and depth-tests geometry and camera-bound UI against earlier or target content). Untouched pixels with transparent-background flags stay transparent, pixels outside every screen camera viewport stay transparent, `ScreenSpaceOverlay` canvases draw once on the main image and not into render targets, and camera-bound UI draws into each camera destination. Transparent geometry with cleared-background flags composites through camera alpha, which approximates blending over preserved color. Render targets are CPU images (`RenderTexture::to_texture()` makes a `Texture2D` to assign manually to materials or UI), not GPU textures. `TextureSettings::aniso_level` is stored metadata because the CPU sampler has no anisotropic filtering.
- ECS links are explicit and one-to-one. ECS systems receive `&mut EcsWorld`: they spawn linked scene objects through `SceneCommands::spawn` (applied after the stage), despawn existing linked entities directly, and control linked scene audio sources through `AudioCommands` (routed through the active audio backend), but they cannot edit arbitrary scene components or `Rigidbody` velocities; scripts or host code apply forces and gameplay setup. ECS transforms synchronize only `local_position`, `local_rotation` and `local_scale`; scene hierarchy (`parent`/`children`) stays owned by the scene. The ECS API has no change detection: each sync copies the linked local pose directly. Removing `SceneLink` takes effect at the next sync, so sync before despawning that entity in the same frame if it must stay unlinked.
- Animation clips target transforms by hierarchy path and drive position, rotation and scale (or Euler) channels. Direct clip playback blends one outgoing clip and one incoming clip during a crossfade, and clip playback and animator-controller state machines share the `Animator` component; direct clip playback takes precedence while a clip is active. Crossfade progress, clip time and layer time advance by `Animator::speed`; layer time also advances by the layer speed. Layers blend in insertion order with override weights in `0.0..=1.0` (weight `0` has no effect, weight `1` replaces the channels its clip drives), not additive or normalized weighted-average blending. An empty layer mask allows all paths in its clip; a non-empty mask resolves paths relative to the animator root, only drives transforms those paths name, and ignores missing paths. Layer clocks reset when a layer is renamed or changes clip, and layer root-motion channels are skipped while root motion is enabled so layers cannot reapply extracted root motion. Root motion is extracted and root position/rotation/Euler tracks are stripped from the pose for direct clip playback and controller states (state transitions with a crossfade blend outgoing and incoming deltas like clip crossfades); root scale tracks remain in the pose. Root-motion translation and rotation deltas accumulate per step and across loops and states, blend between outgoing and incoming clips during a crossfade, and can be read by code or applied through `AnimationCommands::apply_root_motion`. That command requires an active linked scene object with an enabled `CharacterController` (otherwise extracted deltas stay unchanged) and moves it through `character_move` with the current ECS stage delta time, so collisions, slopes and step offset apply. Queue it from FixedUpdate to move before physics, or from LateUpdate to apply fresh per-frame motion immediately. Each call consumes at most the share of accumulated root motion for its ECS stage delta time (`dt / pending time`), so when several fixed steps run in one frame each fixed step uses its own delta and a frame with no fixed step leaves the pending motion for later steps. Translation and rotation are split by the same fraction, pending motion stays queued until applied or reset, and draining the pending amount gives the same total displacement and rotation regardless of frame rate. A short frame followed by a longer fixed step applies the remaining pending motion in that step when its fixed delta covers all pending time. If skipped steps build a backlog, one later call consumes only its stage-time share and the rest stays queued; queue from LateUpdate when each frame's motion must be applied immediately and no backlog exists. The clip-level `extract_root_motion` and `has_root_track` methods use canonical root paths (`""`, `"."`, `"/"`); `extract_root_motion_named` and `has_root_track_named` also recognize tracks that use the root object's name. `ExternalAnimationClip` paths resolve relative to the scene or prefab file; a missing or malformed clip file fails scene/prefab loading with a readable error.
- The `audio` core WAV loader supports uncompressed PCM, IEEE float and WAVE_FORMAT_EXTENSIBLE as documented above but not compressed codecs. The encoders (`encode_wav`/`encode_wav_with`, `write_wav`/`write_wav_with`, core `AudioClip::to_wav_bytes_with`/`write_wav_with`, Runity `to_wav_bytes_with`/`save_wav_with`, which reject invalid non-zero masks before delegating) write 8-bit, 16-bit, 24-bit and 32-bit PCM and 32-bit and 64-bit float for 1 to 32 channels and sample rates from 1 to 1_536_000 Hz (the loader and Runity loader use the same sample-rate range); plain 16-byte headers are used for mono/stereo clips without a mask, and WAVE_FORMAT_EXTENSIBLE with the clip's mask is used for multichannel clips or any clip with a non-zero mask. Compressed codecs, arbitrary per-channel gain matrices and non-LFE channel delay are not supported. Bass management uses per-speaker-bit trims, a one-pole LFE low-pass crossover (cutoffs at or above half the processor sample rate bypass it) and a whole-frame LFE delay clamped to 500 ms; it does not split bass from non-LFE channels, use higher-order filters or delay individual non-LFE speakers. Clip bounces and `mix_clips` run the filter at the clip's sample rate; mixer and engine playback run it at the output sample rate. `WavStream::from_wav_file` reads audio data through a 64 KiB read-ahead cache without loading the whole file, while in-memory `WavStream` constructors keep their raw bytes. Clips with a WAVE channel mask (any channel count) downmix by speaker position in the core mixer, the Runity built-in `AudioEngine` (mono/stereo output) and `mix_clips` (mono/stereo results); each side averages its speakers with equal weight after applying `DownmixOptions` category gains and per-speaker-bit trims, and the default options omit low-frequency channels (`lfe_gain` `0.0`) with unity category gains and trims, no filter and no delay. Options apply only to masked folds; positional folds keep equal weight and ignore them. The core mixer keeps filter and delay state per voice slot while media identity, options, output format and playback cursor continue; reordering the source list, seeking, changing media/options or stopping playback resets that voice's state. The built-in engine keys scene filter state by entity id and one-shot state per voice, resetting on seek, media/options/format changes or finished playback. Multichannel clips without a mask (including old scenes) use even/odd channel averaging (all channels for mono). Built-in output wider than stereo keeps the clip's speaker order and clamps extra output channels to the last source channel; options and LFE processing apply to mono/stereo targets only. `mix_clips` keeps the widest input channel count (use `mix_clips_to` or the clip bounce helpers for an explicit target), maps clips into the widest speaker lanes by matching speaker bits when both masks are valid, drops source speakers missing from the target layout (including clips with no shared speakers), and keeps the shared widest mask only when every widest clip has the same valid mask (folded stereo layouts clear the mask). `mix_clips_to` and `AudioClip::downmix_to` target any channel count from 1 to 32: mono and stereo targets fold through `DownmixProcessor`, while wider targets map matching speaker bits or copy channels by index (mono duplicates to every channel, extra output channels duplicate the last source channel, and extra source channels are dropped). Both `mix_clips` and the built-in engine clamp fractional source interpolation to the last frame at the clip end and wrap to frame zero while looping, matching the core mixer.
- Scene playback through the `audio` core bridge (`SceneAudioEngine`, selected with `SceneAudioBackend::Core`) applies volume, pitch resampling, looping, mono/stereo conversion, spatial attenuation and stereo panning from the first active `AudioListener` and each source's world position and spatial fields, but not mixer buses, bus effects or one-shot voices; use the built-in backend for those. The first active listener in scene walk order supplies position and right direction. `AudioListener::volume` does not scale output (the built-in engine also ignores it). The bridge uses the first `AudioSource` component on each active object, renders at most 30 seconds per `mix` call, and bounces at most 600 seconds offline. Both backends read and write the shared scene `AudioSource` runtime cursor and play flag, so switching backend between frames keeps playback position. Changing the core bridge mixer's output format while frames are buffered keeps reporting the buffered frame count in the old format until the next mix clears those frames and starts a new-format buffer. Cached core clips are validated by sample-buffer pointer, effective sample length, sample rate, channel count, channel mask and the first, middle and last samples. Edits to other samples, or a replacement that reuses the old address and probe values, need `SceneAudioEngine::refresh_clip` or `SceneAudioEngine::refresh_clips` (the built-in backend reads scene clips each mix and sees in-place edits directly). `Engine::scene_audio` is a `SceneAudioEngine<NullAudioEngine>`, so Engine-level core playback and ECS audio commands use the null engine's in-memory transport; install a custom core backend on a standalone `SceneAudioEngine` with `with_backend`. Scene stream-only sources (`clip` is `None` and `stream` is set) play on demand through the core bridge; the built-in backend does not decode streams and leaves stream-only sources silent without changing their playback state. Stream handles are runtime-only and are not serialized with the scene.
- OBJ import handles positions (optional linear vertex colors), `vt`, `vn`, polygonal faces (fan-triangulated), negative indices, `usemtl`, `mtllib` (quoted paths, existing paths with spaces, or multiple space-separated libraries), UTF-8 BOM, and MTL `Kd`, `Ke`, `Ks`, `Ns`, `d`, `Tr`, `Pm`, `Pr`, `illum` and `map_Kd` PNG links. Concave n-gons may triangulate incorrectly because triangulation is a triangle fan; smoothing groups and bump/normal/specular map directives are ignored.
- `cargo fmt --check` passes. Clippy is not installed in the build environment and was not run.

## License

MIT
