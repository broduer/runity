//! Feature listing command.

use crate::VERSION;

pub(crate) fn print_features() {
    let lines = [
        ("math", "Vec2/3/4, Quat, Mat4, Bounds, Ray, Plane, Rect, Color, Mathf, Perlin noise, seeded RNG"),
        ("core", "GameObject, Component, Transform hierarchy, Scene, Prefab, JSON save/load, Time, Input, coroutines, events, PlayerPrefs, logs"),
        ("render", "CPU rasterizer: meshes with submeshes, textures with wrap/filter settings, PNG, PBR/Phong/Lambert/Toon/Unlit/Wireframe, directional/point/spot lights, shadow map PCF and distance culling, sky, fog, post effects, sprites with sorting order, auto trails, particles, tilemaps, world-surface depth output for UI occlusion and depth-aware UI picking"),
        ("physics", "Rigid bodies with torque/inertia, sphere/box/capsule/plane/mesh colliders, deterministic sweep-and-prune broad phase, 15-axis box SAT, triangle mesh contacts, sequential impulses, breakable/collision-filtered joints, sleep delay, raycast, sphere cast, overlap, CharacterController step offset, 2D physics on tiles with broad phase"),
        ("animation", "AnimationCurve, clips, hierarchy-path position/rotation/scale tracks, events, Animator clip playback with looping/speed/crossfade, masked weighted animation layers, root-motion extraction with root-track stripping and crossfade blending, named root-track extraction, controller-state root motion with transition blending, per-fixed-step ECS root-motion slices on linked characters, Animator state machines, parameters, crossfade, Timeline, PlayableDirector play-on-awake, two-bone IK, ExternalAnimationClip JSON resolution for scenes and prefabs"),
        ("audio", "Clips and synthesis, WAV encode/decode, mixer buses and effects, spatial falloff, pitch, looping, offline mixer"),
        ("ai", "NavMesh A* with string pulling, transformed terrain sampling, height-aware layered scene/auto baking with stacked overhang surfaces and headroom, NavMeshAgent height and clearance filtering, vertical-extent-aware rotated obstacles, off-mesh links, behavior trees, steering, perception"),
        ("particles", "ParticleSystem shapes, bursts, gradients, size curves, deterministic RNG, billboard rendering, LineRenderer, TrailRenderer"),
        ("ui", "Overlay, camera-viewport ScreenSpaceCamera honoring plane distance, and projected world-space Canvas with depth-tested rendering, depth-aware picking, world-canvas depth ordering, scale factor, RectTransform anchors, layout groups, fitters, widgets, Image/RawImage/Text bitmap font, Mask, RectMask2D, pointer/keyboard events"),
        ("tilemap", "Grid, tile layers, TilemapRenderer, TilemapCollider, solid-tile 2D physics and raycasts"),
        ("terrain", "Heightfields, layers, splat painting, raise/smooth/flatten brushes, mesh generation, transform-aware raycasts, exact height sampling and ground contacts"),
        ("ecs", "DOTS-style entities with generations, sparse-set components, resources, staged systems, engine Init/Update/FixedUpdate/LateUpdate stages, EcsTime, SceneCommands for system scene spawns, AnimationCommands for linked animator clips, layer weights/speed/enabling and root motion, apply_root_motion splitting pending root motion across fixed steps and moving linked characters through character_move, and linked scene transforms for rendering and physics"),
        ("assets", "AssetDatabase, labels, project settings, prefabs, scene helpers, checksummed asset bundles, OBJ/MTL import with BOM/multiple libraries, smooth seam normals, PNG texture links, external mesh and animation clip path resolution for scenes and prefabs"),
        ("networking", "Transport trait, in-memory hub, server/client/host roles, snapshots, prefab spawning, ownership, RPC relay, NetworkTransform"),
        ("video", "Frame-sequence VideoClip and VideoPlayer targeting RawImage"),
        ("services", "Local provider adapters: analytics, remote config, cloud save, IAP, ads, leaderboards"),
        ("engine", "Behaviour script host, lifecycle, fixed-step loop, camera-aware UI, trail stepping, coroutines, offline audio mix, multi-camera depth-order rendering with depth-tested UI and overlay pass"),
        ("editor", "Selection, hierarchy/inspector models, undo/redo, play/pause/step/stop, scene commands, terminal REPL"),
    ];
    println!("Runity {VERSION} feature areas");
    println!("{:<12} {}", "AREA", "CAPABILITIES");
    for (area, description) in lines {
        println!("{area:<12} {description}");
    }
    println!();
    println!("Not ported: Unity Editor GUI, C#/IL2CPP, GPU backends, PhysX/console SDKs, Unity Cloud services, real codecs/sockets/audio devices.");
}
