//! End-to-end ECS example: staged systems drive linked scene objects through rendering and physics.
//!
//! Run with: `cargo run --example ecs_game`

use runity::prelude::*;

#[derive(Default)]
struct GameStats {
    frames: u32,
    fixed_updates: u32,
    cube_position: Vec3,
    spark_despawned: bool,
    crate_spawned: bool,
}

fn main() -> Result<(), String> {
    let mut engine = Engine::new();

    // Camera and sun.
    let camera = engine.create_camera();
    engine.scene.set_position(camera, Vec3::new(5.0, 3.4, -7.5));
    engine
        .scene
        .look_at(camera, Vec3::new(0.0, 0.9, 0.0), Vec3::UP);
    let sun = engine.create_light();
    engine
        .scene
        .set_euler_angles(sun, Vec3::new(52.0, 150.0, 0.0));

    // Ground renderer and plane collider.
    let ground = engine.create_primitive(Primitive::Plane, "Ground");
    engine.scene.set_scale(ground, Vec3::new(1.6, 1.0, 1.6));
    engine.scene.get_mut(ground).unwrap().add(Collider::plane());

    // Linked dynamic cube: spawn_ecs_object creates both sides; rendering and physics components
    // live on the scene object, while systems read and write the ECS Transform.
    let cube = engine.spawn_ecs_object("ECS Falling Cube");
    let cube_scene = engine
        .ecs_scene_entity(cube)
        .ok_or_else(|| "cube scene link was not created".to_string())?;
    {
        let object = engine
            .scene
            .get_mut(cube_scene)
            .ok_or_else(|| "cube scene object is missing".to_string())?;
        let (filter, renderer) = MeshRenderer::from_mesh(
            Mesh::cube(),
            Material::pbr(Color::from_rgb8(220, 92, 64), 0.3, 0.6),
        );
        object.add(filter);
        object.add(renderer);
        object.add(Rigidbody::dynamic(1.0));
        object.add(Collider::box_collider(Vec3::ONE));
    }
    engine
        .scene
        .set_local_position(cube_scene, Vec3::new(0.0, 3.2, 0.0));
    engine.sync_scene_to_ecs();

    // Linked torus moved by ECS FixedUpdate and rotated by ECS Update.
    let mover_scene = engine.create_primitive(Primitive::Torus, "ECS Patrol");
    engine
        .scene
        .set_local_position(mover_scene, Vec3::new(1.9, 1.1, 0.8));
    engine.scene.set_local_scale(mover_scene, Vec3::splat(0.42));
    let mover = engine.ecs.spawn();
    engine.link_ecs_entity(mover, mover_scene);

    // Linked spark that an ECS system despawns after 0.75 s; the bridge removes its scene object.
    let spark_scene = engine.create_primitive(Primitive::Cube, "ECS Spark");
    engine
        .scene
        .set_local_position(spark_scene, Vec3::new(-1.8, 0.35, 0.8));
    engine.scene.set_local_scale(spark_scene, Vec3::splat(0.35));
    let spark = engine.ecs.spawn();
    engine.link_ecs_entity(spark, spark_scene);

    // Init stage runs once and installs the shared stats resource.
    engine
        .ecs
        .add_named_system(STAGE_INIT, "init_stats", |world| {
            world.insert_resource(GameStats::default());
        });

    // Update stage: spin the mover and record linked poses.
    let mut spin_angle = 0.0f32;
    engine
        .ecs
        .add_named_system(STAGE_UPDATE, "patrol_spin", move |world| {
            let delta = world
                .resource::<EcsTime>()
                .map(|time| time.delta_time)
                .unwrap_or(0.0);
            spin_angle += 120.0 * delta;
            if let Some(transform) = world.get_mut::<Transform>(mover) {
                transform.local_rotation = Quat::from_euler(Vec3::new(20.0, spin_angle, 0.0));
            }
        });
    engine
        .ecs
        .add_named_system(STAGE_UPDATE, "spark_lifetime", move |world| {
            let time = world
                .resource::<EcsTime>()
                .map(|time| time.time)
                .unwrap_or(0.0);
            if time >= 0.75 && world.despawn(spark) {
                if let Some(stats) = world.resource_mut::<GameStats>() {
                    stats.spark_despawned = true;
                }
            }
        });
    engine
        .ecs
        .add_named_system(STAGE_UPDATE, "record_poses", move |world| {
            let cube_position = world
                .get::<Transform>(cube)
                .map(|transform| transform.local_position)
                .unwrap_or(Vec3::ZERO);
            if let Some(stats) = world.resource_mut::<GameStats>() {
                stats.frames += 1;
                stats.cube_position = cube_position;
            }
        });

    // Systems can also create linked scene objects: spawn an ECS entity and queue a scene
    // command with a setup closure that adds rendering or physics components.
    engine
        .ecs
        .add_named_system(STAGE_UPDATE, "spawn_crate", |world| {
            let time = world
                .resource::<EcsTime>()
                .map(|time| time.time)
                .unwrap_or(0.0);
            let already_spawned = world
                .resource::<GameStats>()
                .map(|stats| stats.crate_spawned)
                .unwrap_or(true);
            if time < 0.45 || already_spawned {
                return;
            }
            let ecs_entity = world.spawn();
            world.insert(
                ecs_entity,
                Transform::with_position(Vec3::new(1.7, 0.35, 0.7)),
            );
            if let Some(commands) = world.resource_mut::<SceneCommands>() {
                commands.spawn(ecs_entity, "ECS Spawned Crate", |engine, scene_entity| {
                    let (filter, renderer) = MeshRenderer::from_mesh(
                        Mesh::cube(),
                        Material::pbr(Color::from_rgb8(72, 150, 235), 0.2, 0.5),
                    );
                    if let Some(object) = engine.scene.get_mut(scene_entity) {
                        object.add(filter);
                        object.add(renderer);
                    }
                    if let Some(stats) = engine.ecs.resource_mut::<GameStats>() {
                        stats.crate_spawned = true;
                    }
                });
            }
        });

    // FixedUpdate stage: move the mover along a path at the fixed timestep, before physics runs.
    engine
        .ecs
        .add_named_system(STAGE_FIXED_UPDATE, "patrol_path", move |world| {
            let fixed_time = world
                .resource::<EcsTime>()
                .map(|time| time.fixed_time)
                .unwrap_or(0.0);
            let x = (fixed_time * 2.2).cos() * 1.9;
            let z = 0.8 + (fixed_time * 3.0).sin() * 0.35;
            if let Some(transform) = world.get_mut::<Transform>(mover) {
                transform.local_position = Vec3::new(x, 1.1, z);
            }
            if let Some(stats) = world.resource_mut::<GameStats>() {
                stats.fixed_updates += 1;
            }
        });

    // LateUpdate stage: settle the mover's height offset after physics without moving its path.
    engine
        .ecs
        .add_named_system(STAGE_LATE_UPDATE, "settle_height", move |world| {
            let time = world
                .resource::<EcsTime>()
                .map(|time| time.time)
                .unwrap_or(0.0);
            if let Some(transform) = world.get_mut::<Transform>(mover) {
                transform.local_position.y = 1.1 + (time * 4.0).sin() * 0.12;
            }
        });

    // Simulate 1.3 s at 60 FPS: the cube falls and rests, the mover follows fixed steps, and the
    // spark is despawned from the Update stage.
    engine.run_for(1.3, 1.0 / 60.0);

    let (frames, fixed_updates, cube_position, spark_despawned, crate_spawned) = {
        let stats = engine
            .ecs
            .resource::<GameStats>()
            .ok_or_else(|| "Init stage did not install GameStats".to_string())?;
        (
            stats.frames,
            stats.fixed_updates,
            stats.cube_position,
            stats.spark_despawned,
            stats.crate_spawned,
        )
    };
    let scene_cube = engine.scene.local_position(cube_scene);
    let mover_ecs = engine
        .ecs
        .get::<Transform>(mover)
        .map(|transform| transform.local_position)
        .unwrap_or(Vec3::ZERO);
    let mover_scene_pos = engine.scene.local_position(mover_scene);

    println!("stages: {frames} Update frames, {fixed_updates} FixedUpdate steps, Init once");
    println!(
        "cube ECS pose = ({:.3}, {:.3}, {:.3}), scene pose = ({:.3}, {:.3}, {:.3})",
        cube_position.x, cube_position.y, cube_position.z, scene_cube.x, scene_cube.y, scene_cube.z
    );
    println!(
        "mover ECS pose = ({:.3}, {:.3}, {:.3}), scene pose = ({:.3}, {:.3}, {:.3})",
        mover_ecs.x,
        mover_ecs.y,
        mover_ecs.z,
        mover_scene_pos.x,
        mover_scene_pos.y,
        mover_scene_pos.z
    );
    println!(
        "spark despawned = {spark_despawned}, crate spawned by system = {crate_spawned}, ECS alive = {}, scene objects = {}",
        engine.ecs.alive_count(),
        engine.scene.object_count()
    );

    if frames == 0 || fixed_updates == 0 {
        return Err("ECS stages did not run".to_string());
    }
    if !spark_despawned || engine.ecs.exists(spark) || engine.scene.contains(spark_scene) {
        return Err("despawned ECS spark still has a scene object".to_string());
    }
    if !crate_spawned || engine.scene.find_game_object("ECS Spawned Crate").is_none() {
        return Err("system scene command did not spawn a linked crate".to_string());
    }
    if cube_position.y >= 3.2 {
        return Err("physics did not sync the cube fall back to ECS".to_string());
    }
    if (scene_cube.x - cube_position.x).abs() > 1e-4
        || (scene_cube.y - cube_position.y).abs() > 1e-4
        || (scene_cube.z - cube_position.z).abs() > 1e-4
    {
        return Err("cube ECS and scene transforms are out of sync".to_string());
    }
    if (mover_scene_pos.x - mover_ecs.x).abs() > 1e-4
        || (mover_scene_pos.y - mover_ecs.y).abs() > 1e-4
        || (mover_scene_pos.z - mover_ecs.z).abs() > 1e-4
    {
        return Err("mover ECS and scene transforms are out of sync".to_string());
    }

    let image = engine.render(640, 400)?;
    image.save_png("target/ecs_game.png")?;
    println!("wrote target/ecs_game.png");
    Ok(())
}
