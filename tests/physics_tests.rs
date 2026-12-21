use runity::core::*;
use runity::math::*;
use runity::physics::*;
use runity::terrain::*;
use runity::tilemap::*;

fn scene_with_plane() -> (Scene, Entity) {
    let mut scene = Scene::new("physics");
    let floor = scene.create_game_object("Floor");
    scene.get_mut(floor).unwrap().add(Collider::plane());
    (scene, floor)
}

fn add_dynamic_sphere(scene: &mut Scene, name: &str, pos: Vec3, radius: f32, mass: f32) -> Entity {
    let e = scene.create_game_object(name);
    scene.set_position(e, pos);
    let obj = scene.get_mut(e).unwrap();
    obj.add(Rigidbody::dynamic(mass));
    obj.add(Collider::sphere(radius));
    e
}

#[test]
fn falling_sphere_lands_on_plane() {
    let (mut scene, _floor) = scene_with_plane();
    let ball = add_dynamic_sphere(&mut scene, "Ball", Vec3::new(0.0, 3.0, 0.0), 0.5, 1.0);
    let settings = PhysicsSettings::default();
    let mut runtime = PhysicsRuntime::default();
    for _ in 0..300 {
        step_physics(&mut scene, &settings, &mut runtime, 1.0 / 60.0);
    }
    let y = scene.position(ball).y;
    assert!(
        (y - 0.5).abs() < 0.05,
        "sphere should rest at y=0.5, got {y}"
    );
    let rb = scene.get(ball).unwrap().get::<Rigidbody>().unwrap();
    assert!(
        rb.velocity.y.abs() < 0.05,
        "resting velocity {:?}",
        rb.velocity
    );
    assert!(!scene.position(ball).x.is_nan());
}

#[test]
fn sphere_sphere_momentum_conserved() {
    let mut scene = Scene::new("momentum");
    let a = add_dynamic_sphere(&mut scene, "A", Vec3::new(-0.6, 0.0, 0.0), 0.5, 1.0);
    let b = add_dynamic_sphere(&mut scene, "B", Vec3::new(0.6, 0.0, 0.0), 0.5, 2.0);
    scene
        .get_mut(a)
        .unwrap()
        .get_mut::<Rigidbody>()
        .unwrap()
        .velocity = Vec3::new(4.0, 0.0, 0.0);
    for e in [a, b] {
        scene
            .get_mut(e)
            .unwrap()
            .get_mut::<Collider>()
            .unwrap()
            .bounciness = 1.0;
    }
    let mut settings = PhysicsSettings::default();
    settings.gravity = Vec3::ZERO;
    settings.restitution_threshold = 0.0;
    let mut runtime = PhysicsRuntime::default();
    for _ in 0..30 {
        step_physics(&mut scene, &settings, &mut runtime, 1.0 / 60.0);
    }
    let va = scene.get(a).unwrap().get::<Rigidbody>().unwrap().velocity;
    let vb = scene.get(b).unwrap().get::<Rigidbody>().unwrap().velocity;
    let momentum = va * 1.0 + vb * 2.0;
    assert!(
        (momentum.x - 4.0).abs() < 0.15,
        "momentum not conserved: {momentum:?}"
    );
    assert!(vb.x > 2.0, "heavy sphere should move forward, got {vb:?}");
    assert!(va.x < 0.0, "light sphere should rebound, got {va:?}");
    assert!(va.x.is_finite() && vb.x.is_finite());
}

#[test]
fn elastic_bounce_returns_energy() {
    let (mut scene, floor) = scene_with_plane();
    let ball = add_dynamic_sphere(&mut scene, "Ball", Vec3::new(0.0, 2.0, 0.0), 0.5, 1.0);
    scene
        .get_mut(ball)
        .unwrap()
        .get_mut::<Collider>()
        .unwrap()
        .bounciness = 1.0;
    scene
        .get_mut(floor)
        .unwrap()
        .get_mut::<Collider>()
        .unwrap()
        .bounciness = 1.0;
    let mut settings = PhysicsSettings::default();
    settings.restitution_threshold = 0.3;
    let mut runtime = PhysicsRuntime::default();
    let mut max_after_impact = 0.0_f32;
    for i in 0..200 {
        step_physics(&mut scene, &settings, &mut runtime, 1.0 / 60.0);
        if i > 50 {
            max_after_impact = max_after_impact.max(scene.position(ball).y);
        }
    }
    assert!(
        max_after_impact > 1.2,
        "ball should bounce back up, peak after impact = {max_after_impact}"
    );
}

#[test]
fn box_stack_comes_to_rest() {
    let (mut scene, _floor) = scene_with_plane();
    let mut boxes = Vec::new();
    for i in 0..3 {
        let e = scene.create_game_object(format!("Box{i}"));
        scene.set_position(e, Vec3::new(0.0, 0.5 + i as f32, 0.0));
        let obj = scene.get_mut(e).unwrap();
        obj.add(Rigidbody::dynamic(1.0));
        obj.add(Collider::box_collider(Vec3::ONE));
        boxes.push(e);
    }
    let settings = PhysicsSettings::default();
    let mut runtime = PhysicsRuntime::default();
    for _ in 0..300 {
        step_physics(&mut scene, &settings, &mut runtime, 1.0 / 60.0);
    }
    for (i, &e) in boxes.iter().enumerate() {
        let p = scene.position(e);
        let expected = 0.5 + i as f32;
        assert!(
            (p.y - expected).abs() < 0.12,
            "box {i} expected y~{expected}, got {}",
            p.y
        );
        let rb = scene.get(e).unwrap().get::<Rigidbody>().unwrap();
        assert!(
            rb.velocity.y.abs() < 0.15,
            "box {i} still moving: {:?}",
            rb.velocity
        );
    }
}

#[test]
fn trigger_enter_stay_exit() {
    let mut scene = Scene::new("triggers");
    let trigger = scene.create_game_object("Trigger");
    scene
        .get_mut(trigger)
        .unwrap()
        .add(Collider::box_collider(Vec3::splat(2.0)).trigger());
    let ball = add_dynamic_sphere(&mut scene, "Ball", Vec3::new(0.0, 0.0, 0.0), 0.25, 1.0);
    let mut settings = PhysicsSettings::default();
    settings.gravity = Vec3::ZERO;
    let mut runtime = PhysicsRuntime::default();

    let ev1 = step_physics(&mut scene, &settings, &mut runtime, 1.0 / 60.0);
    assert_eq!(ev1.trigger_enters.len(), 1, "first overlap enters");
    assert!(ev1.trigger_enters[0].entity_a == trigger.min(ball));

    let ev2 = step_physics(&mut scene, &settings, &mut runtime, 1.0 / 60.0);
    assert!(ev2.trigger_enters.is_empty());
    assert_eq!(ev2.trigger_stays.len(), 1);

    scene.set_position(ball, Vec3::new(10.0, 0.0, 0.0));
    let ev3 = step_physics(&mut scene, &settings, &mut runtime, 1.0 / 60.0);
    assert_eq!(ev3.trigger_exits.len(), 1);
    assert!(ev3.trigger_enters.is_empty());
}

#[test]
fn collision_enter_and_exit_events() {
    let (mut scene, floor) = scene_with_plane();
    let ball = add_dynamic_sphere(&mut scene, "Ball", Vec3::new(0.0, 0.7, 0.0), 0.5, 1.0);
    let settings = PhysicsSettings::default();
    let mut runtime = PhysicsRuntime::default();
    let mut entered = false;
    for _ in 0..40 {
        let ev = step_physics(&mut scene, &settings, &mut runtime, 1.0 / 60.0);
        if ev
            .collision_enters
            .iter()
            .any(|c| c.entity == floor.min(ball) && c.other == floor.max(ball))
        {
            entered = true;
            let view = ev.collision_enters[0].for_entity(ball);
            assert_eq!(view.other, floor);
            assert_eq!(view.other_name, "Floor");
            assert_eq!(view.entity_name, "Ball");
            assert!(!view.contacts.is_empty());
            let floor_view = ev.collision_enters[0].for_entity(floor);
            assert_eq!(floor_view.other, ball);
            assert_eq!(floor_view.other_name, "Ball");
            assert_eq!(floor_view.entity_name, "Floor");
        }
    }
    assert!(
        entered,
        "falling ball should produce a collision enter event"
    );
    scene.set_position(ball, Vec3::new(0.0, 20.0, 0.0));
    let ev = step_physics(&mut scene, &settings, &mut runtime, 1.0 / 60.0);
    assert!(
        ev.collision_exits
            .iter()
            .any(|c| c.entity == floor.min(ball)),
        "expected collision exit"
    );
}

#[test]
fn raycast_hits_shapes_and_respects_layers_and_triggers() {
    let mut scene = Scene::new("raycast");
    let floor = scene.create_game_object("Floor");
    scene.get_mut(floor).unwrap().add(Collider::plane());

    let sphere = scene.create_game_object("Sphere");
    scene.set_position(sphere, Vec3::new(3.0, 0.0, 0.0));
    scene.get_mut(sphere).unwrap().add(Collider::sphere(1.0));

    let box_ent = scene.create_game_object("Box");
    scene.set_position(box_ent, Vec3::new(0.0, 0.0, 6.0));
    scene
        .get_mut(box_ent)
        .unwrap()
        .add(Collider::box_collider(Vec3::splat(2.0)));

    let hits = raycast_all(&scene, Vec3::ZERO, Vec3::FORWARD, 20.0, u32::MAX, false);
    assert_eq!(hits.len(), 1, "expected one hit along +Z, got {hits:?}");
    assert_eq!(hits[0].entity, box_ent);
    assert!(
        (hits[0].distance - 5.0).abs() < 1e-3,
        "distance {}",
        hits[0].distance
    );
    assert!(
        (hits[0].normal - Vec3::new(0.0, 0.0, -1.0)).magnitude() < 1e-3,
        "normal {:?}",
        hits[0].normal
    );

    let hit = raycast(
        &scene,
        Vec3::new(6.0, 0.0, 0.0),
        Vec3::LEFT,
        20.0,
        u32::MAX,
        false,
    )
    .unwrap();
    assert_eq!(hit.entity, sphere);
    assert!(
        (hit.distance - 2.0).abs() < 1e-3,
        "sphere distance {}",
        hit.distance
    );
    assert!((hit.normal - Vec3::RIGHT).magnitude() < 1e-3);

    let down = raycast(
        &scene,
        Vec3::new(0.0, 5.0, 0.0),
        Vec3::DOWN,
        20.0,
        u32::MAX,
        false,
    )
    .unwrap();
    assert_eq!(down.entity, floor);
    assert!((down.distance - 5.0).abs() < 1e-3);
    assert!((down.normal - Vec3::UP).magnitude() < 1e-3);

    assert!(
        raycast(&scene, Vec3::ZERO, Vec3::FORWARD, 20.0, 0, false).is_none(),
        "layer mask 0 must exclude default layer 0"
    );
    assert!(
        raycast(&scene, Vec3::ZERO, Vec3::FORWARD, 2.0, u32::MAX, false).is_none(),
        "max distance respected"
    );

    // Triggers are only hit when requested.
    let trig = scene.create_game_object("Trigger");
    scene.set_position(trig, Vec3::new(0.0, 0.0, 2.0));
    scene
        .get_mut(trig)
        .unwrap()
        .add(Collider::box_collider(Vec3::ONE).trigger());
    let normal_hit = raycast(&scene, Vec3::ZERO, Vec3::FORWARD, 20.0, u32::MAX, false).unwrap();
    assert_eq!(normal_hit.entity, box_ent);
    let trig_hit = raycast(&scene, Vec3::ZERO, Vec3::FORWARD, 20.0, u32::MAX, true).unwrap();
    assert_eq!(trig_hit.entity, trig);
    assert!((trig_hit.distance - 1.5).abs() < 1e-3);

    // Capsule and mesh colliders can be hit directly.
    let capsule = scene.create_game_object("Capsule");
    scene.set_position(capsule, Vec3::new(20.0, 0.0, 0.0));
    scene
        .get_mut(capsule)
        .unwrap()
        .add(Collider::capsule(0.5, 2.0));
    let ch = raycast(
        &scene,
        Vec3::new(25.0, 0.0, 0.0),
        Vec3::LEFT,
        30.0,
        u32::MAX,
        false,
    )
    .unwrap();
    assert_eq!(ch.entity, capsule);
    assert!(
        (ch.distance - 4.5).abs() < 1e-3,
        "capsule hit distance {}",
        ch.distance
    );

    let mesh = scene.create_game_object("Mesh");
    scene.set_position(mesh, Vec3::new(40.0, 0.0, 0.0));
    let verts = vec![
        Vec3::new(-1.0, -1.0, 0.0),
        Vec3::new(1.0, -1.0, 0.0),
        Vec3::new(0.0, 1.0, 0.0),
    ];
    scene
        .get_mut(mesh)
        .unwrap()
        .add(Collider::mesh(verts, vec![0, 1, 2]));
    let mh = raycast(
        &scene,
        Vec3::new(40.0, 0.0, 5.0),
        Vec3::new(0.0, 0.0, -1.0),
        20.0,
        u32::MAX,
        false,
    )
    .unwrap();
    assert_eq!(mh.entity, mesh);
    assert!(
        (mh.distance - 5.0).abs() < 1e-3,
        "mesh hit distance {}",
        mh.distance
    );
}

#[test]
fn sphere_cast_and_overlap() {
    let mut scene = Scene::new("cast");
    let target = scene.create_game_object("Target");
    scene.get_mut(target).unwrap().add(Collider::sphere(1.0));

    let hit = sphere_cast(
        &scene,
        Vec3::new(-5.0, 0.0, 0.0),
        0.5,
        Vec3::RIGHT,
        20.0,
        u32::MAX,
        false,
    )
    .unwrap();
    assert_eq!(hit.entity, target);
    assert!(
        (hit.distance - 3.5).abs() < 1e-3,
        "sweep distance {}",
        hit.distance
    );
    assert!(
        (hit.normal - Vec3::new(-1.0, 0.0, 0.0)).magnitude() < 1e-3,
        "normal {:?}",
        hit.normal
    );
    assert!(
        (hit.point.x + 1.0).abs() < 1e-3,
        "contact point {:?}",
        hit.point
    );

    // Starting inside the target returns a zero-distance hit.
    let inside = sphere_cast(&scene, Vec3::ZERO, 0.25, Vec3::RIGHT, 20.0, u32::MAX, false).unwrap();
    assert!(inside.distance.abs() < 1e-6);
    assert_eq!(inside.entity, target);

    assert!(sphere_cast(
        &scene,
        Vec3::new(-5.0, 0.0, 0.0),
        0.1,
        Vec3::RIGHT,
        2.0,
        u32::MAX,
        false
    )
    .is_none());
    assert!(overlap_sphere(&scene, Vec3::ZERO, 0.5, u32::MAX, false).contains(&target));
    assert!(
        !overlap_sphere(&scene, Vec3::new(5.0, 0.0, 0.0), 0.5, u32::MAX, false).contains(&target)
    );
    assert!(overlap_sphere(&scene, Vec3::ZERO, 0.5, 0, false).is_empty());
}

#[test]
fn distance_joint_and_spring() {
    let mut scene = Scene::new("joints");
    let anchor = scene.create_game_object("Anchor");
    scene.set_position(anchor, Vec3::new(0.0, 3.0, 0.0));
    scene.get_mut(anchor).unwrap().add(Rigidbody::kinematic());
    let bob = add_dynamic_sphere(&mut scene, "Bob", Vec3::new(1.0, 3.0, 0.0), 0.2, 1.0);
    scene
        .get_mut(bob)
        .unwrap()
        .add(Joint::distance(anchor, 1.0));
    let settings = PhysicsSettings::default();
    let mut runtime = PhysicsRuntime::default();
    for _ in 0..180 {
        step_physics(&mut scene, &settings, &mut runtime, 1.0 / 60.0);
        let d = (scene.position(bob) - scene.position(anchor)).magnitude();
        assert!(d.is_finite());
    }
    let p = scene.position(bob);
    let a = scene.position(anchor);
    let d = (p - a).magnitude();
    assert!(
        (d - 1.0).abs() < 0.12,
        "distance joint length should stay near 1, got {d}"
    );
    assert!(
        p.y < a.y - 0.2,
        "pendulum should swing below the anchor, bob at {p:?}"
    );

    // Spring pulls back toward its rest length.
    let mut scene2 = Scene::new("spring");
    let anchor2 = scene2.create_game_object("Anchor");
    scene2.set_position(anchor2, Vec3::new(0.0, 5.0, 0.0));
    scene2.get_mut(anchor2).unwrap().add(Rigidbody::kinematic());
    let bob2 = add_dynamic_sphere(&mut scene2, "Bob", Vec3::new(0.0, 2.0, 0.0), 0.2, 1.0);
    scene2
        .get_mut(bob2)
        .unwrap()
        .add(Joint::spring(anchor2, 40.0, 4.0, 1.5));
    let mut rt2 = PhysicsRuntime::default();
    for _ in 0..240 {
        step_physics(&mut scene2, &settings, &mut rt2, 1.0 / 60.0);
    }
    let d2 = (scene2.position(bob2) - scene2.position(anchor2)).magnitude();
    assert!(
        (d2 - 1.5).abs() < 0.4,
        "spring should settle near rest length 1.5, got {d2}"
    );
}

#[test]
fn limited_spring_does_not_double_stiffness_at_limit() {
    let mut scene = Scene::new("spring-limit");
    let anchor = scene.create_game_object("Anchor");
    scene.set_position(anchor, Vec3::new(0.0, 5.0, 0.0));
    scene.get_mut(anchor).unwrap().add(Rigidbody::kinematic());
    let bob = add_dynamic_sphere(&mut scene, "Bob", Vec3::new(0.0, 1.0, 0.0), 0.2, 1.0);
    scene
        .get_mut(bob)
        .unwrap()
        .add(Joint::spring_limited(anchor, 10.0, 0.0, 4.0, 1.0, 3.0));
    let mut settings = PhysicsSettings::default();
    settings.gravity = Vec3::ZERO;
    settings.sleep_delay = 0.0;
    let mut runtime = PhysicsRuntime::default();
    let dt = 1.0 / 60.0;
    step_physics(&mut scene, &settings, &mut runtime, dt);
    let vy = scene
        .get(bob)
        .unwrap()
        .get::<Rigidbody>()
        .unwrap()
        .velocity
        .y;
    // The clamped rest length (3) pulls with 10 * (4 - 3) = 10 N, not twice that.
    assert!(
        (vy - 10.0 * dt).abs() < 0.02,
        "limited spring applied {vy} instead of {}",
        10.0 * dt
    );
}

#[test]
fn character_controller_walks_and_collides() {
    let (mut scene, _floor) = scene_with_plane();
    let wall = scene.create_game_object("Wall");
    scene.set_position(wall, Vec3::new(1.5, 1.0, 0.0));
    scene
        .get_mut(wall)
        .unwrap()
        .add(Collider::box_collider(Vec3::new(1.0, 2.0, 2.0)));

    let player = scene.create_game_object("Player");
    scene.set_position(player, Vec3::new(0.0, 1.6, 0.0));
    scene
        .get_mut(player)
        .unwrap()
        .add(CharacterController::new(0.5, 2.0));
    let mut res = CharacterMoveResult {
        displacement: Vec3::ZERO,
        grounded: false,
        hit: false,
    };
    for _ in 0..30 {
        res = character_move(
            &mut scene,
            player,
            Vec3::new(0.0, -9.81 / 60.0 / 60.0, 0.0),
            1.0 / 60.0,
        );
    }
    // Let gravity pull the player down until the capsule rests on the floor.
    for _ in 0..60 {
        res = character_move(&mut scene, player, Vec3::new(0.0, -0.05, 0.0), 1.0 / 60.0);
    }
    let y = scene.position(player).y;
    assert!(res.grounded, "player should be grounded, y={y}");
    assert!(
        (y - 1.0).abs() < 0.08,
        "player feet should rest on floor, y={y}"
    );

    // Walk toward the wall: should stop before penetrating it.
    let mut blocked = false;
    for _ in 0..60 {
        let r = character_move(&mut scene, player, Vec3::new(0.05, 0.0, 0.0), 1.0 / 60.0);
        if r.hit {
            blocked = true;
        }
    }
    let x = scene.position(player).x;
    assert!(blocked, "wall should block the player");
    assert!(
        x > 0.2 && x < 0.75,
        "player should stop at wall (x ~0.5), got {x}"
    );
    let cc = scene
        .get(player)
        .unwrap()
        .get::<CharacterController>()
        .unwrap();
    assert!(cc.is_grounded);
}

#[test]
fn terrain_ground_contact_and_raycast() {
    let mut scene = Scene::new("terrain-physics");
    let ground = scene.create_game_object("Terrain");
    scene.set_position(ground, Vec3::new(0.0, 1.0, 0.0));
    let mut data = TerrainData::new(5, 5, Vec2::new(20.0, 20.0));
    for iz in 0..5 {
        for ix in 0..5 {
            data.set_grid_height(ix, iz, 2.0);
        }
    }
    scene.get_mut(ground).unwrap().add(Terrain::new(data));
    scene.get_mut(ground).unwrap().add(TerrainCollider::new());

    let ball = add_dynamic_sphere(&mut scene, "Ball", Vec3::new(10.0, 6.0, 10.0), 0.5, 1.0);
    let settings = PhysicsSettings::default();
    let mut runtime = PhysicsRuntime::default();
    for _ in 0..240 {
        step_physics(&mut scene, &settings, &mut runtime, 1.0 / 60.0);
    }
    let y = scene.position(ball).y;
    assert!(
        (y - 3.5).abs() < 0.08,
        "ball should rest on terrain surface at y=3.5, got {y}"
    );

    // A box dropped on a corner at 45 degrees around Z tips over and settles flat on its
    // 0.4 m thick side: the terrain manifold contact applies torque at the support corner.
    let tilted = scene.create_game_object("TiltedBox");
    scene.set_position(tilted, Vec3::new(0.0, 3.5, 0.0));
    scene.set_euler_angles(tilted, Vec3::new(0.0, 0.0, 45.0));
    scene.get_mut(tilted).unwrap().add(Rigidbody::dynamic(1.0));
    scene
        .get_mut(tilted)
        .unwrap()
        .add(Collider::box_collider(Vec3::new(2.0, 0.4, 2.0)));
    let mut rt_tilted = PhysicsRuntime::default();
    for _ in 0..180 {
        step_physics(&mut scene, &settings, &mut rt_tilted, 1.0 / 60.0);
    }
    let tilted_y = scene.position(tilted).y;
    assert!(
        (tilted_y - 3.2).abs() < 0.08,
        "tipped box should settle flat at y=3.2, got {tilted_y}"
    );

    let hit = raycast(
        &scene,
        Vec3::new(3.0, 10.0, 3.0),
        Vec3::DOWN,
        20.0,
        u32::MAX,
        false,
    )
    .expect("terrain raycast");
    assert_eq!(hit.entity, ground);
    assert!(
        (hit.distance - 7.0).abs() < 0.05,
        "terrain ray distance {}",
        hit.distance
    );
    assert!(hit.normal.y > 0.9, "terrain ray normal {:?}", hit.normal);

    let player = scene.create_game_object("Player");
    scene.set_position(player, Vec3::new(5.0, 5.0, 5.0));
    scene
        .get_mut(player)
        .unwrap()
        .add(CharacterController::new(0.5, 2.0));
    let mut res = CharacterMoveResult {
        displacement: Vec3::ZERO,
        grounded: false,
        hit: false,
    };
    for _ in 0..60 {
        res = character_move(&mut scene, player, Vec3::new(0.0, -0.1, 0.0), 1.0 / 60.0);
    }
    let py = scene.position(player).y;
    assert!(res.grounded, "character should be grounded on terrain");
    assert!(
        (py - 4.0).abs() < 0.1,
        "character feet should stand on terrain surface at y=3 (center 4), got {py}"
    );
}

#[test]
fn physics2d_body_lands_on_solid_tiles() {
    let mut scene = Scene::new("tilemap-physics");
    let map_entity = scene.create_game_object("Tilemap");
    let mut map = Tilemap::with_cell_size(1.0);
    for x in -6..=6 {
        map.set_tile((x, 0), Tile::solid(Color::rgb(0.4, 0.7, 0.3)));
    }
    scene.get_mut(map_entity).unwrap().add(map);
    scene
        .get_mut(map_entity)
        .unwrap()
        .add(TilemapCollider::new());

    let ball = scene.create_game_object("Ball2D");
    scene.set_position(ball, Vec3::new(0.5, 4.0, 0.0));
    scene.get_mut(ball).unwrap().add(Rigidbody2D::dynamic(1.0));
    scene.get_mut(ball).unwrap().add(Collider2D::circle(0.5));
    let settings = Physics2DSettings::default();
    let mut runtime = Physics2DRuntime::default();
    for _ in 0..300 {
        step_physics2d(&mut scene, &settings, &mut runtime, 1.0 / 60.0);
    }
    let p = scene.position(ball);
    // Tile row 0 spans y 0..1, so a radius-0.5 circle rests at y = 1.5.
    assert!(
        (p.y - 1.5).abs() < 0.08,
        "2D ball should rest on solid tiles at y=1.5, got {p:?}"
    );
    assert!(
        p.x > 0.0 && p.x < 1.0,
        "ball should stay over the tile row, x={}",
        p.x
    );

    let hit = raycast_2d(
        &scene,
        Vec2::new(0.5, 5.0),
        Vec2::new(0.0, -5.0),
        20.0,
        u32::MAX,
        false,
    )
    .unwrap();
    assert_eq!(hit.entity, ball, "the ball is above the tilemap");
    let down = raycast_2d(
        &scene,
        Vec2::new(3.5, 5.0),
        Vec2::new(0.0, -1.0),
        20.0,
        u32::MAX,
        false,
    )
    .unwrap();
    assert_eq!(down.entity, map_entity, "raycast_2d should hit solid tiles");
    assert!(
        (down.distance - 4.0).abs() < 1e-3,
        "tile top at y=1, ray distance {}",
        down.distance
    );
}

#[test]
fn zero_and_invalid_dt_does_not_move_or_explode() {
    let (mut scene, _floor) = scene_with_plane();
    let ball = add_dynamic_sphere(&mut scene, "Ball", Vec3::new(0.0, 1.0, 0.0), 0.5, 1.0);
    let settings = PhysicsSettings::default();
    let mut runtime = PhysicsRuntime::default();
    for dt in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        step_physics(&mut scene, &settings, &mut runtime, dt);
        assert_eq!(
            scene.position(ball),
            Vec3::new(0.0, 1.0, 0.0),
            "dt={dt} must not move bodies"
        );
    }
    // Huge timestep is clamped, not allowed to tunnel deterministically to NaN.
    step_physics(&mut scene, &settings, &mut runtime, 1e9);
    let p = scene.position(ball);
    assert!(p.is_finite(), "position must remain finite: {p:?}");
}

#[test]
fn physics2d_falling_circle_lands_and_events_fire() {
    let mut scene = Scene::new("2d");
    let floor = scene.create_game_object("Floor2D");
    scene.set_position(floor, Vec3::new(0.0, -0.5, 0.0));
    scene
        .get_mut(floor)
        .unwrap()
        .add(Collider2D::box_collider(Vec2::new(20.0, 1.0)));

    let trigger = scene.create_game_object("Trigger2D");
    scene.set_position(trigger, Vec3::new(3.0, 0.0, 0.0));
    scene
        .get_mut(trigger)
        .unwrap()
        .add(Collider2D::circle(0.5).trigger());

    let ball = scene.create_game_object("Ball2D");
    scene.set_position(ball, Vec3::new(0.0, 2.0, 0.0));
    scene.get_mut(ball).unwrap().add(Rigidbody2D::dynamic(1.0));
    scene
        .get_mut(ball)
        .unwrap()
        .add(Collider2D::circle(0.5).with_friction(0.5));

    let settings = Physics2DSettings::default();
    let mut runtime = Physics2DRuntime::default();
    let mut entered = false;
    for _ in 0..240 {
        let ev = step_physics2d(&mut scene, &settings, &mut runtime, 1.0 / 60.0);
        if !ev.collision_enters.is_empty() {
            entered = true;
            let floor_view = ev.collision_enters[0].for_entity(floor);
            assert_eq!(floor_view.other, ball);
            assert_eq!(floor_view.other_name, "Ball2D");
            assert_eq!(floor_view.entity_name, "Floor2D");
            let ball_view = ev.collision_enters[0].for_entity(ball);
            assert_eq!(ball_view.other, floor);
            assert_eq!(ball_view.other_name, "Floor2D");
            assert_eq!(ball_view.entity_name, "Ball2D");
        }
    }
    let p = scene.position(ball);
    assert!(
        (p.y - 0.5).abs() < 0.06,
        "2D circle should rest at y=0.5, got {p:?}"
    );
    let rb = scene.get(ball).unwrap().get::<Rigidbody2D>().unwrap();
    assert!(
        rb.velocity.y.abs() < 0.08,
        "2D ball should settle, velocity {:?}",
        rb.velocity
    );
    assert!(entered, "floor collision enter should fire");

    // Raycast 2D and trigger detection.
    let hit = raycast_2d(
        &scene,
        Vec2::new(0.0, 5.0),
        Vec2::new(0.0, -1.0),
        20.0,
        u32::MAX,
        false,
    )
    .unwrap();
    assert_eq!(hit.entity, ball);
    assert!(
        (hit.point.y - (p.y + 0.5)).abs() < 1e-3,
        "top of resting 2D ball at {:?}, hit {:?}",
        p.y + 0.5,
        hit.point
    );
    assert!((hit.normal - Vec2::UP).magnitude() < 1e-3);
    let trig_hit = raycast_2d(
        &scene,
        Vec2::new(3.0, 5.0),
        Vec2::new(0.0, -1.0),
        20.0,
        u32::MAX,
        true,
    )
    .unwrap();
    assert_eq!(trig_hit.entity, trigger);
    assert!(
        raycast_2d(
            &scene,
            Vec2::new(3.0, 5.0),
            Vec2::new(0.0, -1.0),
            20.0,
            u32::MAX,
            false
        )
        .map(|h| h.entity)
            != Some(trigger)
    );
    let overlap = overlap_circle_2d(&scene, Vec2::new(0.0, 0.5), 0.1, u32::MAX, false);
    assert!(overlap.contains(&ball));
}

#[test]
fn physics2d_triggers_and_trigger_events() {
    let mut scene = Scene::new("2d-trigger");
    let zone = scene.create_game_object("Zone");
    scene
        .get_mut(zone)
        .unwrap()
        .add(Collider2D::circle(1.0).trigger());
    let ball = scene.create_game_object("Ball");
    scene.set_position(ball, Vec3::new(0.0, 0.0, 0.0));
    scene.get_mut(ball).unwrap().add(Rigidbody2D::kinematic());
    scene.get_mut(ball).unwrap().add(Collider2D::circle(0.25));
    let mut settings = Physics2DSettings::default();
    settings.gravity = Vec2::ZERO;
    let mut runtime = Physics2DRuntime::default();
    let ev1 = step_physics2d(&mut scene, &settings, &mut runtime, 1.0 / 60.0);
    assert_eq!(ev1.trigger_enters.len(), 1);
    let ev2 = step_physics2d(&mut scene, &settings, &mut runtime, 1.0 / 60.0);
    assert!(ev2.trigger_enters.is_empty());
    assert_eq!(ev2.trigger_stays.len(), 1);
    scene.set_position(ball, Vec3::new(10.0, 0.0, 0.0));
    let ev3 = step_physics2d(&mut scene, &settings, &mut runtime, 1.0 / 60.0);
    assert_eq!(ev3.trigger_exits.len(), 1);
}

#[test]
fn physics2d_box_on_box_stack_rotated() {
    let mut scene = Scene::new("2d-boxes");
    let floor = scene.create_game_object("Floor");
    scene.set_position(floor, Vec3::new(0.0, -0.5, 0.0));
    scene
        .get_mut(floor)
        .unwrap()
        .add(Collider2D::box_collider(Vec2::new(20.0, 1.0)));
    let a = scene.create_game_object("A");
    scene.get_mut(a).unwrap().add(Rigidbody2D::dynamic(1.0));
    scene
        .get_mut(a)
        .unwrap()
        .add(Collider2D::box_collider(Vec2::ONE));
    let b = scene.create_game_object("B");
    scene.set_position(b, Vec3::new(0.2, 1.2, 0.0));
    scene.get_mut(b).unwrap().add(Rigidbody2D::dynamic(1.0));
    scene
        .get_mut(b)
        .unwrap()
        .add(Collider2D::box_collider(Vec2::ONE));
    let settings = Physics2DSettings::default();
    let mut runtime = Physics2DRuntime::default();
    for _ in 0..300 {
        step_physics2d(&mut scene, &settings, &mut runtime, 1.0 / 60.0);
    }
    let pa = scene.position(a);
    let pb = scene.position(b);
    assert!(pa.is_finite() && pb.is_finite());
    assert!(
        pb.y > 1.2 && pb.y < 1.9,
        "top box should rest on lower box, y={}",
        pb.y
    );
    assert!(
        pa.y > 0.35 && pa.y < 0.7,
        "bottom box should rest on floor, y={}",
        pa.y
    );
}

#[test]
fn friction_contact_impulse_spins_sphere_and_reports_surface_point() {
    let (mut scene, _floor) = scene_with_plane();
    let ball = add_dynamic_sphere(&mut scene, "Ball", Vec3::new(0.0, 0.55, 0.0), 0.5, 1.0);
    {
        let obj = scene.get_mut(ball).unwrap();
        let c = obj.get_mut::<Collider>().unwrap();
        c.bounciness = 0.0;
        c.friction = 1.0;
        let rb = obj.get_mut::<Rigidbody>().unwrap();
        rb.velocity = Vec3::new(4.0, -2.0, 0.0);
        rb.angular_drag = 0.0;
    }
    let mut settings = PhysicsSettings::default();
    settings.gravity = Vec3::ZERO;
    settings.sleep_delay = 0.0;
    let mut runtime = PhysicsRuntime::default();
    let mut event_point_y = None;
    for _ in 0..4 {
        let ev = step_physics(&mut scene, &settings, &mut runtime, 1.0 / 60.0);
        if event_point_y.is_none() {
            if let Some(c) = ev.collision_enters.iter().find(|c| {
                c.contacts
                    .iter()
                    .any(|p| p.entity_a == _floor && p.entity_b == ball)
            }) {
                event_point_y = Some(c.contacts[0].point.y);
            }
        }
    }
    let rb = scene.get(ball).unwrap().get::<Rigidbody>().unwrap();
    assert!(
        rb.angular_velocity.z < -20.0,
        "friction at the floor contact must spin the sphere: {:?}",
        rb.angular_velocity
    );
    assert!(
        rb.velocity.x < 3.5,
        "friction must slow the sliding sphere: {:?}",
        rb.velocity
    );
    let py = event_point_y.expect("collision enter event");
    assert!(
        py.abs() < 0.08,
        "contact point should be on the floor surface, got y={py}"
    );
}

#[test]
fn mesh_collider_uses_triangles_for_sphere_capsule_and_plane_contacts() {
    // Sphere against a tilted triangle: bounds would push to the top of the mesh box instead
    // of along the triangle plane.
    let mut scene = Scene::new("mesh-sphere");
    let mesh_ent = scene.create_game_object("Ramp");
    let a = Vec3::new(0.0, 0.0, 0.0);
    let b = Vec3::new(4.0, 0.0, 0.0);
    let c = Vec3::new(0.0, 3.0, 2.0);
    scene
        .get_mut(mesh_ent)
        .unwrap()
        .add(Collider::mesh(vec![a, b, c], vec![0, 1, 2]));
    let normal = (b - a).cross(c - a).normalized();
    let centroid = (a + b + c) / 3.0;
    let ball = scene.create_game_object("Ball");
    let start = centroid + normal * 0.4;
    scene.set_position(ball, start);
    scene.get_mut(ball).unwrap().add(Rigidbody::dynamic(1.0));
    scene.get_mut(ball).unwrap().add(Collider::sphere(0.5));
    let mut settings = PhysicsSettings::default();
    settings.gravity = Vec3::ZERO;
    let mut runtime = PhysicsRuntime::default();
    let ev = step_physics(&mut scene, &settings, &mut runtime, 1.0 / 60.0);
    let moved = scene.position(ball);
    let along_normal = (moved - start).dot(normal);
    assert!(
        along_normal > 0.05 && along_normal < 0.12,
        "sphere should be pushed along the triangle normal, moved {along_normal}"
    );
    assert!(
        moved.z < 1.5,
        "sphere must not jump to the mesh bounds top, moved {moved:?}"
    );
    let contact = ev
        .collision_enters
        .iter()
        .flat_map(|e| e.contacts.iter())
        .next()
        .expect("triangle contact");
    assert!(
        (contact.point - centroid).dot(normal).abs() < 1e-3,
        "contact point lies on triangle plane: {:?}",
        contact.point
    );

    // Capsule against a horizontal triangle floor rests with its bottom cap at the plane.
    let mut scene = Scene::new("mesh-capsule");
    let floor = scene.create_game_object("FloorTri");
    scene.get_mut(floor).unwrap().add(Collider::mesh(
        vec![
            Vec3::new(-5.0, 0.0, -5.0),
            Vec3::new(5.0, 0.0, -5.0),
            Vec3::new(0.0, 0.0, 5.0),
        ],
        vec![0, 1, 2],
    ));
    let capsule = scene.create_game_object("Capsule");
    scene.set_position(capsule, Vec3::new(0.0, 0.95, 0.0));
    scene.get_mut(capsule).unwrap().add(Rigidbody::dynamic(1.0));
    scene
        .get_mut(capsule)
        .unwrap()
        .add(Collider::capsule(0.5, 2.0));
    let mut runtime = PhysicsRuntime::default();
    step_physics(&mut scene, &settings, &mut runtime, 1.0 / 60.0);
    let y = scene.position(capsule).y;
    assert!(
        y > 0.98,
        "capsule should be pushed up out of the triangle floor, y={y}"
    );

    // Box against a horizontal triangle floor uses triangle contacts, not the mesh bounds.
    let mut scene = Scene::new("mesh-box");
    let floor = scene.create_game_object("FloorTri");
    scene.get_mut(floor).unwrap().add(Collider::mesh(
        vec![
            Vec3::new(-5.0, 0.0, -5.0),
            Vec3::new(5.0, 0.0, -5.0),
            Vec3::new(0.0, 0.0, 5.0),
        ],
        vec![0, 1, 2],
    ));
    let box_ent = scene.create_game_object("Box");
    scene.set_position(box_ent, Vec3::new(0.0, 0.45, -1.0));
    scene.get_mut(box_ent).unwrap().add(Rigidbody::dynamic(1.0));
    scene
        .get_mut(box_ent)
        .unwrap()
        .add(Collider::box_collider(Vec3::ONE));
    let mut runtime = PhysicsRuntime::default();
    let ev = step_physics(&mut scene, &settings, &mut runtime, 1.0 / 60.0);
    assert!(
        !ev.collision_enters.is_empty(),
        "box must collide with the triangle floor"
    );
    let y = scene.position(box_ent).y;
    assert!(
        y > 0.46,
        "box should be pushed up out of the triangle floor, y={y}"
    );

    // Plane versus dynamic mesh collider: mesh vertices below the plane are pushed up.
    let mut scene = Scene::new("plane-mesh");
    let plane = scene.create_game_object("Floor");
    scene.get_mut(plane).unwrap().add(Collider::plane());
    let mesh_body = scene.create_game_object("MeshBody");
    scene
        .get_mut(mesh_body)
        .unwrap()
        .add(Rigidbody::dynamic(1.0));
    scene.get_mut(mesh_body).unwrap().add(Collider::mesh(
        vec![
            Vec3::new(0.0, -0.2, 0.0),
            Vec3::new(1.0, -0.2, 0.0),
            Vec3::new(0.0, -0.2, 1.0),
        ],
        vec![0, 1, 2],
    ));
    let mut runtime = PhysicsRuntime::default();
    step_physics(&mut scene, &settings, &mut runtime, 1.0 / 60.0);
    let y = scene.position(mesh_body).y;
    assert!(
        y > -0.1 && y.is_finite(),
        "plane contact should push the dynamic mesh upward, y={y}"
    );
}

#[test]
fn capsule_box_contact_uses_the_whole_shaft() {
    let mut scene = Scene::new("capsule-box-shaft");
    let block = scene.create_game_object("Block");
    scene.get_mut(block).unwrap().add(Rigidbody::kinematic());
    scene
        .get_mut(block)
        .unwrap()
        .add(Collider::box_collider(Vec3::ONE));
    let capsule = scene.create_game_object("Capsule");
    scene.set_position(capsule, Vec3::new(0.0, 0.9, 0.0));
    scene.set_euler_angles(capsule, Vec3::new(0.0, 0.0, 90.0));
    scene.get_mut(capsule).unwrap().add(Rigidbody::dynamic(1.0));
    scene
        .get_mut(capsule)
        .unwrap()
        .add(Collider::capsule(0.5, 4.0));
    let mut settings = PhysicsSettings::default();
    settings.gravity = Vec3::ZERO;
    let mut runtime = PhysicsRuntime::default();
    let events = step_physics(&mut scene, &settings, &mut runtime, 1.0 / 60.0);
    let contact = events
        .collision_enters
        .iter()
        .flat_map(|e| e.contacts.iter())
        .next()
        .expect("capsule shaft must contact the box even with endpoints outside it");
    assert!(
        contact.normal.y > 0.9,
        "contact normal should point from box to capsule: {:?}",
        contact.normal
    );
    assert!(
        contact.point.x.abs() < 0.5 && contact.point.y > 0.45 && contact.point.y < 0.55,
        "contact point should be on the box top under the shaft: {:?}",
        contact.point
    );
    let y = scene.position(capsule).y;
    assert!(
        y > 0.96,
        "capsule should be pushed up by the shaft contact, got y={y}"
    );
}

#[test]
fn mesh_mesh_contacts_use_triangle_intersections() {
    let mut settings = PhysicsSettings::default();
    settings.gravity = Vec3::ZERO;

    // Bounds overlap, but the triangles are disjoint: no contact may be reported.
    let mut scene = Scene::new("mesh-mesh-miss");
    let upper = scene.create_game_object("Upper");
    scene.get_mut(upper).unwrap().add(Rigidbody::kinematic());
    scene.get_mut(upper).unwrap().add(Collider::mesh(
        vec![
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(2.0, 0.0, 0.0),
            Vec3::new(0.0, 2.0, 0.0),
        ],
        vec![0, 1, 2],
    ));
    let lower = scene.create_game_object("Lower");
    scene.get_mut(lower).unwrap().add(Rigidbody::dynamic(1.0));
    scene.get_mut(lower).unwrap().add(Collider::mesh(
        vec![
            Vec3::new(1.5, 1.5, 1.0),
            Vec3::new(1.5, 1.5, -1.0),
            Vec3::new(3.0, 1.5, 0.0),
        ],
        vec![0, 1, 2],
    ));
    let mut runtime = PhysicsRuntime::default();
    let events = step_physics(&mut scene, &settings, &mut runtime, 1.0 / 60.0);
    assert!(
        events.collision_enters.is_empty(),
        "disjoint triangles with overlapping bounds must not collide: {:?}",
        events.collision_enters
    );

    // Crossing triangles collide at their intersection line, and the normal impulse stops the
    // moving mesh from passing through the static triangle.
    let mut scene = Scene::new("mesh-mesh-cross");
    let floor = scene.create_game_object("FloorTri");
    scene.get_mut(floor).unwrap().add(Rigidbody::kinematic());
    scene.get_mut(floor).unwrap().add(Collider::mesh(
        vec![
            Vec3::new(-2.0, 0.0, -2.0),
            Vec3::new(2.0, 0.0, -2.0),
            Vec3::new(0.0, 0.0, 2.0),
        ],
        vec![0, 1, 2],
    ));
    let blade = scene.create_game_object("BladeTri");
    scene.set_position(blade, Vec3::new(0.0, 0.2, 0.0));
    scene.get_mut(blade).unwrap().add(Rigidbody::dynamic(1.0));
    scene
        .get_mut(blade)
        .unwrap()
        .get_mut::<Rigidbody>()
        .unwrap()
        .velocity = Vec3::new(0.0, -2.0, 0.0);
    scene.get_mut(blade).unwrap().add(Collider::mesh(
        vec![
            Vec3::new(-1.0, -0.2, 0.0),
            Vec3::new(1.0, -0.2, 0.0),
            Vec3::new(0.0, 2.0, 0.0),
        ],
        vec![0, 1, 2],
    ));
    let mut runtime = PhysicsRuntime::default();
    let events = step_physics(&mut scene, &settings, &mut runtime, 1.0 / 60.0);
    let contact = events
        .collision_enters
        .iter()
        .flat_map(|e| e.contacts.iter())
        .next()
        .expect("crossing mesh triangles must produce a contact");
    assert!(
        contact.point.y.abs() < 1e-2 && contact.point.z.abs() < 1e-2,
        "mesh contact point must lie on the triangle intersection line: {:?}",
        contact.point
    );
    assert!(
        contact.normal.y > 0.9,
        "mesh contact normal should be the floor triangle normal: {:?}",
        contact.normal
    );
    let vy = scene
        .get(blade)
        .unwrap()
        .get::<Rigidbody>()
        .unwrap()
        .velocity
        .y;
    assert!(
        vy > -0.5,
        "mesh contact impulse should cancel downward velocity, got vy={vy}"
    );
}

#[test]
fn parallel_mesh_floor_stops_falling_mesh() {
    let mut scene = Scene::new("mesh-mesh-flat");
    let floor = scene.create_game_object("Floor");
    scene.get_mut(floor).unwrap().add(Rigidbody::kinematic());
    let vertices = vec![
        Vec3::new(-5.0, 0.0, -2.5),
        Vec3::new(0.0, 0.0, 5.0),
        Vec3::new(5.0, 0.0, -2.5),
    ];
    scene
        .get_mut(floor)
        .unwrap()
        .add(Collider::mesh(vertices.clone(), vec![0, 1, 2]));
    let sheet = scene.create_game_object("Sheet");
    scene.set_position(sheet, Vec3::new(0.0, 2.0, 0.0));
    scene.get_mut(sheet).unwrap().add(Rigidbody::dynamic(1.0));
    scene
        .get_mut(sheet)
        .unwrap()
        .add(Collider::mesh(vertices, vec![0, 1, 2]));
    let settings = PhysicsSettings::default();
    let mut runtime = PhysicsRuntime::default();
    let mut saw_contact = false;
    for _ in 0..300 {
        let events = step_physics(&mut scene, &settings, &mut runtime, 1.0 / 60.0);
        saw_contact |= !events.collision_enters.is_empty();
    }
    let y = scene.position(sheet).y;
    assert!(saw_contact, "falling flat mesh must report a floor contact");
    assert!(
        y > -0.08 && y < 0.2,
        "flat mesh must not fall through the flat mesh floor, got y={y}"
    );
}

fn rising_parallel_mesh_case(
    floor_first: bool,
    flip_winding: bool,
    speed: f32,
    initial_y: f32,
) -> (Vec3, Vec3, f32) {
    const DT: f32 = 1.0 / 60.0;
    const STEPS: usize = 5;
    let vertices = vec![
        Vec3::new(-5.0, 0.0, -2.5),
        Vec3::new(0.0, 0.0, 5.0),
        Vec3::new(5.0, 0.0, -2.5),
    ];
    let indices = if flip_winding {
        vec![0, 2, 1]
    } else {
        vec![0, 1, 2]
    };
    let mut scene = Scene::new("mesh-mesh-rising");
    let mut settings = PhysicsSettings::default();
    settings.gravity = Vec3::ZERO;
    let make_floor = |scene: &mut Scene| -> Entity {
        let floor = scene.create_game_object("Floor");
        scene.get_mut(floor).unwrap().add(Rigidbody::kinematic());
        scene
            .get_mut(floor)
            .unwrap()
            .add(Collider::mesh(vertices.clone(), indices.clone()));
        floor
    };
    let make_sheet = |scene: &mut Scene| -> Entity {
        let sheet = scene.create_game_object("Sheet");
        scene.set_position(sheet, Vec3::new(0.0, initial_y, 0.0));
        scene.get_mut(sheet).unwrap().add(Rigidbody::dynamic(1.0));
        scene
            .get_mut(sheet)
            .unwrap()
            .get_mut::<Rigidbody>()
            .unwrap()
            .velocity = Vec3::new(0.0, speed, 0.0);
        scene
            .get_mut(sheet)
            .unwrap()
            .add(Collider::mesh(vertices.clone(), indices.clone()));
        sheet
    };
    let (floor, sheet) = if floor_first {
        let floor = make_floor(&mut scene);
        let sheet = make_sheet(&mut scene);
        (floor, sheet)
    } else {
        let sheet = make_sheet(&mut scene);
        let floor = make_floor(&mut scene);
        (floor, sheet)
    };
    let mut runtime = PhysicsRuntime::default();
    let mut contact_normal = Vec3::ZERO;
    for step in 0..STEPS {
        let events = step_physics(&mut scene, &settings, &mut runtime, DT);
        if step == 0 {
            let collision = events
                .collision_enters
                .iter()
                .find(|e| e.entity == floor || e.other == floor)
                .expect("near parallel mesh faces should report a speculative contact")
                .for_entity(floor);
            contact_normal = collision
                .contacts
                .first()
                .expect("parallel contact data")
                .normal;
        }
    }
    let velocity = scene
        .get(sheet)
        .unwrap()
        .get::<Rigidbody>()
        .unwrap()
        .velocity;
    let y = scene.position(sheet).y;
    (contact_normal, velocity, y)
}

#[test]
fn rising_parallel_mesh_is_not_pulled_back_to_mesh_floor() {
    let dt = 1.0 / 60.0;
    let cases = [
        (true, false, 3.0, 0.005, "fast sheet"),
        (true, false, 0.005, 0.0002, "slow sheet"),
        (false, false, 0.005, 0.0002, "sheet created first"),
        (true, true, 0.005, 0.0002, "reversed winding"),
    ];
    for (floor_first, flip_winding, speed, initial_y, label) in cases {
        let (normal, velocity, y) =
            rising_parallel_mesh_case(floor_first, flip_winding, speed, initial_y);
        assert!(
            normal.y > 0.9,
            "{label}: separating contact must keep the floor-to-sheet normal: {normal:?}"
        );
        assert!(
            (velocity.y - speed).abs() < 1e-3,
            "{label}: rising sheet must not be slowed by the floor: {velocity:?}"
        );
        let expected = initial_y + speed * dt * 5.0;
        assert!(
            (y - expected).abs() < 1e-3,
            "{label}: rising sheet must keep moving away, got y={y}, expected {expected}"
        );
    }
}

#[test]
fn resting_mesh_manifold_resists_off_center_com_tilt() {
    let mut scene = Scene::new("mesh-mesh-off-center");
    let floor = scene.create_game_object("Floor");
    scene.get_mut(floor).unwrap().add(Rigidbody::kinematic());
    let floor_vertices = vec![
        Vec3::new(-6.0, 0.0, -6.0),
        Vec3::new(-6.0, 0.0, 6.0),
        Vec3::new(6.0, 0.0, 6.0),
        Vec3::new(6.0, 0.0, -6.0),
    ];
    scene
        .get_mut(floor)
        .unwrap()
        .add(Collider::mesh(floor_vertices, vec![0, 1, 2, 0, 2, 3]));
    let sheet = scene.create_game_object("Sheet");
    scene.set_position(sheet, Vec3::new(0.0, 0.002, 0.0));
    scene.get_mut(sheet).unwrap().add(Rigidbody::dynamic(1.0));
    // The triangle's area centroid is at x = -1/3 while the rigidbody origin (center of
    // mass) stays near x = 0, inside the support polygon but away from a single point.
    scene.get_mut(sheet).unwrap().add(Collider::mesh(
        vec![
            Vec3::new(-2.0, 0.0, -1.0),
            Vec3::new(0.0, 0.0, 2.0),
            Vec3::new(1.0, 0.0, -1.0),
        ],
        vec![0, 1, 2],
    ));
    let settings = PhysicsSettings::default();
    let mut runtime = PhysicsRuntime::default();
    let mut first_contacts = 0usize;
    for step in 0..180 {
        let events = step_physics(&mut scene, &settings, &mut runtime, 1.0 / 60.0);
        if step == 0 {
            first_contacts = events
                .collision_enters
                .iter()
                .flat_map(|e| e.contacts.iter())
                .count();
        }
    }
    assert!(
        (3..=4).contains(&first_contacts),
        "flat mesh contact must be a bounded multi-point manifold, got {first_contacts}"
    );
    let rb = scene.get(sheet).unwrap().get::<Rigidbody>().unwrap();
    let up = scene.rotation(sheet) * Vec3::UP;
    let position = scene.position(sheet);
    assert!(
        up.y > 0.999,
        "off-center resting mesh must not tilt, up={up:?}"
    );
    assert!(
        rb.angular_velocity.magnitude() < 1.0,
        "off-center resting mesh must not spin, angular velocity={:?}",
        rb.angular_velocity
    );
    assert!(
        position.x.abs() < 0.05 && position.z.abs() < 0.05 && position.y.abs() < 0.05,
        "off-center resting mesh must stay put, position={position:?}"
    );
}

#[test]
fn terrain_manifold_supports_capsule_and_mesh_footprints() {
    let mut scene = Scene::new("terrain-footprints");
    let ground = scene.create_game_object("Terrain");
    let mut data = TerrainData::new(5, 5, Vec2::new(20.0, 20.0));
    for iz in 0..5 {
        for ix in 0..5 {
            data.set_grid_height(ix, iz, 2.0);
        }
    }
    scene.set_position(ground, Vec3::new(0.0, 1.0, 0.0));
    scene.get_mut(ground).unwrap().add(Terrain::new(data));
    scene.get_mut(ground).unwrap().add(TerrainCollider::new());

    let capsule = scene.create_game_object("Capsule");
    scene.set_position(capsule, Vec3::new(5.0, 5.0, 5.0));
    scene.set_euler_angles(capsule, Vec3::new(0.0, 0.0, 90.0));
    scene.get_mut(capsule).unwrap().add(Rigidbody::dynamic(1.0));
    scene
        .get_mut(capsule)
        .unwrap()
        .add(Collider::capsule(0.5, 2.0));

    let mesh = scene.create_game_object("Mesh");
    scene.set_position(mesh, Vec3::new(12.0, 5.0, 12.0));
    scene.get_mut(mesh).unwrap().add(Rigidbody::dynamic(1.0));
    scene.get_mut(mesh).unwrap().add(Collider::mesh(
        vec![
            Vec3::new(-0.8, 0.0, -0.8),
            Vec3::new(0.8, 0.0, -0.8),
            Vec3::new(0.0, 0.0, 0.8),
        ],
        vec![0, 1, 2],
    ));

    let settings = PhysicsSettings::default();
    let mut runtime = PhysicsRuntime::default();
    for _ in 0..240 {
        step_physics(&mut scene, &settings, &mut runtime, 1.0 / 60.0);
    }
    let capsule_y = scene.position(capsule).y;
    assert!(
        (capsule_y - 3.5).abs() < 0.1,
        "horizontal capsule should rest one radius above terrain y=3, got {capsule_y}"
    );
    let mesh_y = scene.position(mesh).y;
    assert!(
        (mesh_y - 3.0).abs() < 0.12,
        "mesh footprint should rest on terrain y=3, got {mesh_y}"
    );
}

#[test]
fn terrain_manifold_samples_rotated_footprint_on_slope() {
    let mut scene = Scene::new("terrain-footprint");
    let ground = scene.create_game_object("Terrain");
    let mut data = TerrainData::new(5, 5, Vec2::new(20.0, 20.0));
    for iz in 0..5 {
        for ix in 0..5 {
            data.set_grid_height(ix, iz, ix as f32 * 0.5);
        }
    }
    scene.get_mut(ground).unwrap().add(Terrain::new(data));
    scene.get_mut(ground).unwrap().add(TerrainCollider::new());

    // A 45-degree yaw box has a rotated footprint reaching x = +/-sqrt(2). The slope raises the
    // terrain by about 0.14 m across that footprint, so a single center sample would leave one
    // corner buried; the corner manifold must hold every footprint corner at the surface.
    let box_ent = scene.create_game_object("YawedBox");
    scene.set_position(box_ent, Vec3::new(10.0, 2.25, 10.0));
    scene.set_euler_angles(box_ent, Vec3::new(0.0, 45.0, 0.0));
    scene.get_mut(box_ent).unwrap().add(Rigidbody::dynamic(1.0));
    scene
        .get_mut(box_ent)
        .unwrap()
        .add(Collider::box_collider(Vec3::new(2.0, 0.4, 2.0)).with_friction(1.0));
    let settings = PhysicsSettings::default();
    let mut runtime = PhysicsRuntime::default();
    for _ in 0..240 {
        step_physics(&mut scene, &settings, &mut runtime, 1.0 / 60.0);
    }
    let pos = scene.position(box_ent);
    let rot = scene.rotation(box_ent);
    let mut max_depth = f32::NEG_INFINITY;
    for sx in [-1.0_f32, 1.0] {
        for sy in [-1.0_f32, 1.0] {
            for sz in [-1.0_f32, 1.0] {
                let corner = pos + rot * Vec3::new(sx, sy * 0.2, sz);
                let (_, ground_y, _) = terrain_height_at(&scene, corner.x, corner.z)
                    .expect("terrain below box corner");
                max_depth = max_depth.max(ground_y - corner.y);
            }
        }
    }
    assert!(
        max_depth < 0.04,
        "rotated footprint corner must not stay buried in the slope, max depth {max_depth}"
    );
}

#[test]
fn joints_break_and_configure_collision() {
    // A stiff spring stretched far past its rest length breaks when force exceeds break_force.
    let mut scene = Scene::new("joint-break");
    let anchor = scene.create_game_object("Anchor");
    scene.set_position(anchor, Vec3::new(0.0, 5.0, 0.0));
    scene.get_mut(anchor).unwrap().add(Rigidbody::kinematic());
    let bob = add_dynamic_sphere(&mut scene, "Bob", Vec3::new(0.0, 2.0, 0.0), 0.2, 1.0);
    scene
        .get_mut(bob)
        .unwrap()
        .add(Joint::spring(anchor, 100.0, 0.0, 1.0).with_break_force(50.0));
    let mut settings = PhysicsSettings::default();
    settings.gravity = Vec3::ZERO;
    let mut runtime = PhysicsRuntime::default();
    step_physics(&mut scene, &settings, &mut runtime, 1.0 / 60.0);
    assert!(
        !scene.get(bob).unwrap().has::<Joint>(),
        "joint should be removed when its force exceeds break_force"
    );
    assert!(
        scene.position(bob).y.abs() > 1.9,
        "broken spring should not pull the bob"
    );

    // Zero break_force means unbreakable even when the spring force is large.
    let anchor2 = scene.create_game_object("Anchor2");
    scene.set_position(anchor2, Vec3::new(5.0, 5.0, 0.0));
    scene.get_mut(anchor2).unwrap().add(Rigidbody::kinematic());
    let bob2 = add_dynamic_sphere(&mut scene, "Bob2", Vec3::new(5.0, 2.0, 0.0), 0.2, 1.0);
    scene
        .get_mut(bob2)
        .unwrap()
        .add(Joint::spring(anchor2, 100.0, 0.0, 1.0));
    step_physics(&mut scene, &settings, &mut runtime, 1.0 / 60.0);
    assert!(
        scene.get(bob2).unwrap().has::<Joint>(),
        "break_force 0 must never break the joint"
    );

    // enable_collision controls contacts between the connected bodies.
    for allow in [false, true] {
        let mut scene = Scene::new("joint-collision");
        let a = add_dynamic_sphere(&mut scene, "A", Vec3::ZERO, 1.0, 1.0);
        let b = add_dynamic_sphere(&mut scene, "B", Vec3::ZERO, 1.0, 1.0);
        scene
            .get_mut(a)
            .unwrap()
            .add(Joint::fixed(b).with_collision(allow));
        let mut settings = PhysicsSettings::default();
        settings.gravity = Vec3::ZERO;
        let mut runtime = PhysicsRuntime::default();
        let ev = step_physics(&mut scene, &settings, &mut runtime, 1.0 / 60.0);
        if allow {
            assert!(
                !ev.collision_enters.is_empty(),
                "enable_collision=true should report the overlap"
            );
        } else {
            assert!(
                ev.collision_enters.is_empty() && runtime.prev_collisions.is_empty(),
                "enable_collision=false must skip solid contacts"
            );
        }
    }
}

#[test]
fn hinge_and_fixed_joints_constrain_rotation() {
    let mut settings = PhysicsSettings::default();
    settings.gravity = Vec3::ZERO;
    // Hinge about +Y keeps only the Y angular velocity component.
    let mut scene = Scene::new("hinge");
    let anchor = scene.create_game_object("Anchor");
    scene.get_mut(anchor).unwrap().add(Rigidbody::kinematic());
    let body = scene.create_game_object("Body");
    {
        let obj = scene.get_mut(body).unwrap();
        let mut rb = Rigidbody::dynamic(1.0);
        rb.angular_velocity = Vec3::new(200.0, 60.0, 120.0);
        rb.angular_drag = 0.0;
        obj.add(rb);
        obj.add(Joint::hinge(anchor, Vec3::UP));
    }
    let mut runtime = PhysicsRuntime::default();
    for _ in 0..3 {
        step_physics(&mut scene, &settings, &mut runtime, 1.0 / 60.0);
    }
    let w = scene
        .get(body)
        .unwrap()
        .get::<Rigidbody>()
        .unwrap()
        .angular_velocity;
    let hinge_axis = scene.rotation(body) * Vec3::UP;
    let perpendicular = w.cross(hinge_axis).magnitude();
    assert!(
        perpendicular < 1.0,
        "hinge must cancel perpendicular angular velocity: w={w:?} axis={hinge_axis:?}"
    );
    assert!(
        (w.magnitude() - 60.0).abs() < 2.0,
        "hinge must preserve spin magnitude around its axis: {w:?}"
    );

    // Fixed joint cancels all relative angular velocity.
    let mut scene = Scene::new("fixed-angular");
    let anchor = scene.create_game_object("Anchor");
    scene.get_mut(anchor).unwrap().add(Rigidbody::kinematic());
    let body = scene.create_game_object("Body");
    {
        let obj = scene.get_mut(body).unwrap();
        let mut rb = Rigidbody::dynamic(1.0);
        rb.angular_velocity = Vec3::new(200.0, 60.0, 120.0);
        rb.angular_drag = 0.0;
        obj.add(rb);
        obj.add(Joint::fixed(anchor));
    }
    let mut runtime = PhysicsRuntime::default();
    for _ in 0..3 {
        step_physics(&mut scene, &settings, &mut runtime, 1.0 / 60.0);
    }
    let w = scene
        .get(body)
        .unwrap()
        .get::<Rigidbody>()
        .unwrap()
        .angular_velocity;
    assert!(
        w.magnitude() < 1.0,
        "fixed joint must cancel relative rotation: {w:?}"
    );

    // Fixed joint aligns relative orientation, not just angular velocity.
    let mut scene = Scene::new("fixed-orientation");
    let anchor = scene.create_game_object("Anchor");
    scene.set_euler_angles(anchor, Vec3::new(0.0, 90.0, 0.0));
    scene.get_mut(anchor).unwrap().add(Rigidbody::kinematic());
    let body = scene.create_game_object("Body");
    scene.set_euler_angles(body, Vec3::new(40.0, 0.0, 25.0));
    scene.get_mut(body).unwrap().add(Rigidbody::dynamic(1.0));
    scene.get_mut(body).unwrap().add(Joint::fixed(anchor));
    let mut runtime = PhysicsRuntime::default();
    step_physics(&mut scene, &settings, &mut runtime, 1.0 / 60.0);
    let anchor_rot = scene.rotation(anchor);
    let body_rot = scene.rotation(body);
    assert!(
        body_rot.angle(anchor_rot) < 0.5,
        "fixed joint must align orientations: {} degrees",
        body_rot.angle(anchor_rot)
    );

    // Hinge removes orientation error perpendicular to its axis.
    let mut scene = Scene::new("hinge-orientation");
    let anchor = scene.create_game_object("Anchor");
    scene.get_mut(anchor).unwrap().add(Rigidbody::kinematic());
    let body = scene.create_game_object("Body");
    scene.set_euler_angles(body, Vec3::new(90.0, 0.0, 0.0));
    scene.get_mut(body).unwrap().add(Rigidbody::dynamic(1.0));
    scene
        .get_mut(body)
        .unwrap()
        .add(Joint::hinge(anchor, Vec3::UP));
    let mut runtime = PhysicsRuntime::default();
    for _ in 0..3 {
        step_physics(&mut scene, &settings, &mut runtime, 1.0 / 60.0);
    }
    let body_rot = scene.rotation(body);
    let up_error = (body_rot * Vec3::UP).cross(Vec3::UP).magnitude();
    assert!(
        up_error < 0.02,
        "hinge must align its axis with the anchor: up error {up_error}"
    );
}

#[test]
fn sleep_delay_puts_resting_body_to_sleep_and_velocity_wakes_it() {
    let (mut scene, _floor) = scene_with_plane();
    let ball = add_dynamic_sphere(&mut scene, "Ball", Vec3::new(0.0, 1.5, 0.0), 0.5, 1.0);
    let mut settings = PhysicsSettings::default();
    settings.sleep_delay = 0.2;
    settings.sleep_threshold = 0.05;
    let mut runtime = PhysicsRuntime::default();
    for _ in 0..240 {
        step_physics(&mut scene, &settings, &mut runtime, 1.0 / 60.0);
    }
    let rb = scene.get(ball).unwrap().get::<Rigidbody>().unwrap();
    assert!(
        rb.is_sleeping,
        "resting ball should sleep after sleep_delay"
    );
    assert!(runtime.sleeping.contains(&ball));
    assert_eq!(rb.velocity, Vec3::ZERO);
    let y_asleep = scene.position(ball).y;
    step_physics(&mut scene, &settings, &mut runtime, 1.0 / 60.0);
    assert!((scene.position(ball).y - y_asleep).abs() < 1e-5);

    scene
        .get_mut(ball)
        .unwrap()
        .get_mut::<Rigidbody>()
        .unwrap()
        .velocity = Vec3::new(2.0, 0.0, 0.0);
    step_physics(&mut scene, &settings, &mut runtime, 1.0 / 60.0);
    let rb = scene.get(ball).unwrap().get::<Rigidbody>().unwrap();
    assert!(!rb.is_sleeping, "a velocity change must wake the body");
    assert!(
        scene.position(ball).x > 0.02,
        "woken body must move: {:?}",
        scene.position(ball)
    );
}

#[test]
fn impact_from_moving_body_wakes_sleeping_body() {
    let (mut scene, _floor) = scene_with_plane();
    let sleeper = add_dynamic_sphere(&mut scene, "Sleeper", Vec3::new(0.0, 0.5, 0.0), 0.5, 1.0);
    let mut settings = PhysicsSettings::default();
    settings.gravity = Vec3::ZERO;
    let mut runtime = PhysicsRuntime::default();
    {
        let rb = scene
            .get_mut(sleeper)
            .unwrap()
            .get_mut::<Rigidbody>()
            .unwrap();
        rb.is_sleeping = true;
    }
    step_physics(&mut scene, &settings, &mut runtime, 1.0 / 60.0);
    assert!(
        scene
            .get(sleeper)
            .unwrap()
            .get::<Rigidbody>()
            .unwrap()
            .is_sleeping,
        "body should stay asleep until touched"
    );
    let striker = add_dynamic_sphere(&mut scene, "Striker", Vec3::new(-1.2, 0.5, 0.0), 0.5, 1.0);
    {
        let obj = scene.get_mut(striker).unwrap();
        let rb = obj.get_mut::<Rigidbody>().unwrap();
        rb.use_gravity = false;
        rb.velocity = Vec3::new(5.0, 0.0, 0.0);
        let c = obj.get_mut::<Collider>().unwrap();
        c.friction = 0.0;
    }
    for _ in 0..20 {
        step_physics(&mut scene, &settings, &mut runtime, 1.0 / 60.0);
    }
    assert!(
        !scene
            .get(sleeper)
            .unwrap()
            .get::<Rigidbody>()
            .unwrap()
            .is_sleeping,
        "moving body impact must wake the sleeping body"
    );
    assert!(
        scene.position(sleeper).x > 0.02,
        "woken body should move from the impact: {:?}",
        scene.position(sleeper)
    );
}

#[test]
fn character_controller_steps_onto_low_ledge_but_not_tall_wall() {
    let (mut scene, _floor) = scene_with_plane();
    let ledge = scene.create_game_object("Ledge");
    scene.set_position(ledge, Vec3::new(1.0, 0.15, 0.0));
    scene
        .get_mut(ledge)
        .unwrap()
        .add(Collider::box_collider(Vec3::new(1.0, 0.3, 2.0)));
    let player = scene.create_game_object("Player");
    scene.set_position(player, Vec3::new(0.0, 1.0, 0.0));
    let mut cc = CharacterController::new(0.5, 2.0);
    cc.step_offset = 0.3;
    scene.get_mut(player).unwrap().add(cc);
    for _ in 0..30 {
        character_move(&mut scene, player, Vec3::new(0.04, -0.03, 0.0), 1.0 / 60.0);
    }
    let p = scene.position(player);
    assert!(
        p.x > 0.55 && p.x < 1.45,
        "player should walk onto the low ledge, at {p:?}"
    );
    assert!(
        (p.y - 1.3).abs() < 0.12,
        "player feet should rest on the 0.3 ledge top (center ~1.3), at {p:?}"
    );

    // The same 0.3 step offset must not climb a 2-unit wall.
    let (mut scene, _floor) = scene_with_plane();
    let wall = scene.create_game_object("Wall");
    scene.set_position(wall, Vec3::new(1.5, 1.0, 0.0));
    scene
        .get_mut(wall)
        .unwrap()
        .add(Collider::box_collider(Vec3::new(1.0, 2.0, 2.0)));
    let player = scene.create_game_object("Player");
    scene.set_position(player, Vec3::new(0.0, 1.0, 0.0));
    let mut cc = CharacterController::new(0.5, 2.0);
    cc.step_offset = 0.3;
    scene.get_mut(player).unwrap().add(cc);
    for _ in 0..60 {
        character_move(&mut scene, player, Vec3::new(0.05, 0.0, 0.0), 1.0 / 60.0);
    }
    let p = scene.position(player);
    assert!(
        p.x < 0.8 && p.y < 1.3,
        "tall wall must still block stepping, at {p:?}"
    );
}

fn broad_phase_scene_3d() -> (Scene, Vec<Entity>) {
    let (mut scene, _floor) = scene_with_plane();
    let sphere = add_dynamic_sphere(&mut scene, "Sphere", Vec3::new(0.0, 2.0, 0.0), 0.5, 1.0);
    let capsule = scene.create_game_object("Capsule");
    scene.set_position(capsule, Vec3::new(1.4, 4.0, 0.0));
    scene.get_mut(capsule).unwrap().add(Rigidbody::dynamic(1.0));
    scene
        .get_mut(capsule)
        .unwrap()
        .add(Collider::capsule(0.3, 1.2));
    let box_ent = scene.create_game_object("Box");
    scene.set_position(box_ent, Vec3::new(-1.2, 4.5, 0.0));
    scene.get_mut(box_ent).unwrap().add(Rigidbody::dynamic(1.0));
    scene
        .get_mut(box_ent)
        .unwrap()
        .add(Collider::box_collider(Vec3::ONE));
    let trigger = scene.create_game_object("Trigger");
    scene.set_position(trigger, Vec3::new(0.5, 1.0, 0.0));
    scene
        .get_mut(trigger)
        .unwrap()
        .add(Collider::box_collider(Vec3::splat(2.5)).trigger());
    let platform = scene.create_game_object("Platform");
    scene.set_position(platform, Vec3::new(2.2, 0.5, -1.0));
    scene
        .get_mut(platform)
        .unwrap()
        .add(Collider::box_collider(Vec3::new(2.0, 1.0, 2.0)));
    let far = add_dynamic_sphere(
        &mut scene,
        "FarSphere",
        Vec3::new(50.0, 2.0, -20.0),
        0.4,
        1.0,
    );
    (scene, vec![sphere, capsule, box_ent, far])
}

#[test]
fn broad_phase_matches_all_pairs_in_3d_and_still_hits_infinite_plane() {
    let (mut fast_scene, fast_bodies) = broad_phase_scene_3d();
    let (mut slow_scene, slow_bodies) = broad_phase_scene_3d();
    let fast_settings = PhysicsSettings::default();
    assert!(fast_settings.broad_phase, "broad phase is on by default");
    let mut slow_settings = fast_settings.clone();
    slow_settings.broad_phase = false;
    let mut fast_runtime = PhysicsRuntime::default();
    let mut slow_runtime = PhysicsRuntime::default();
    for _ in 0..180 {
        let fast_events = step_physics(
            &mut fast_scene,
            &fast_settings,
            &mut fast_runtime,
            1.0 / 60.0,
        );
        let slow_events = step_physics(
            &mut slow_scene,
            &slow_settings,
            &mut slow_runtime,
            1.0 / 60.0,
        );
        assert_eq!(
            fast_events.collision_enters.len(),
            slow_events.collision_enters.len()
        );
        assert_eq!(
            fast_events.trigger_enters.len(),
            slow_events.trigger_enters.len()
        );
    }
    for (&fast, &slow) in fast_bodies.iter().zip(&slow_bodies) {
        let fp = fast_scene.position(fast);
        let sp = slow_scene.position(slow);
        assert!(
            (fp - sp).magnitude() < 1e-4,
            "broad-phase moved {fast:?} to {fp:?} but all-pairs gave {sp:?}"
        );
        let fv = fast_scene
            .get(fast)
            .unwrap()
            .get::<Rigidbody>()
            .unwrap()
            .velocity;
        let sv = slow_scene
            .get(slow)
            .unwrap()
            .get::<Rigidbody>()
            .unwrap()
            .velocity;
        assert!(
            (fv - sv).magnitude() < 1e-4,
            "broad-phase velocity {fv:?} differs from all-pairs {sv:?}"
        );
    }
    // The far sphere is far from every other collider, but the infinite plane must still catch it.
    let far = *fast_bodies.last().unwrap();
    let y = fast_scene.position(far).y;
    assert!(
        (y - 0.4).abs() < 0.05,
        "far sphere should rest on the unbounded plane at y=0.4, got {y}"
    );
}

fn broad_phase_scene_2d() -> (Scene, Vec<Entity>) {
    let mut scene = Scene::new("broadphase2d");
    let floor = scene.create_game_object("Floor2D");
    scene.set_position(floor, Vec3::new(0.0, -0.5, 0.0));
    scene
        .get_mut(floor)
        .unwrap()
        .add(Collider2D::box_collider(Vec2::new(200.0, 1.0)));
    let ball = scene.create_game_object("Ball2D");
    scene.set_position(ball, Vec3::new(0.0, 2.0, 0.0));
    scene.get_mut(ball).unwrap().add(Rigidbody2D::dynamic(1.0));
    scene
        .get_mut(ball)
        .unwrap()
        .add(Collider2D::circle(0.5).with_friction(0.5));
    let crate_ent = scene.create_game_object("Crate2D");
    scene.set_position(crate_ent, Vec3::new(0.5, 4.0, 0.0));
    scene
        .get_mut(crate_ent)
        .unwrap()
        .add(Rigidbody2D::dynamic(1.0));
    scene
        .get_mut(crate_ent)
        .unwrap()
        .add(Collider2D::box_collider(Vec2::new(1.0, 1.0)));
    let trigger = scene.create_game_object("Trigger2D");
    scene.set_position(trigger, Vec3::new(0.0, 0.6, 0.0));
    scene
        .get_mut(trigger)
        .unwrap()
        .add(Collider2D::circle(0.75).trigger());
    let far = scene.create_game_object("Far2D");
    scene.set_position(far, Vec3::new(40.0, 1.0, 0.0));
    scene.get_mut(far).unwrap().add(Rigidbody2D::dynamic(1.0));
    scene.get_mut(far).unwrap().add(Collider2D::circle(0.4));
    (scene, vec![ball, crate_ent, far])
}

#[test]
fn broad_phase_matches_all_pairs_in_2d() {
    let (mut fast_scene, fast_bodies) = broad_phase_scene_2d();
    let (mut slow_scene, slow_bodies) = broad_phase_scene_2d();
    let fast_settings = Physics2DSettings::default();
    assert!(fast_settings.broad_phase, "2D broad phase is on by default");
    let mut slow_settings = fast_settings.clone();
    slow_settings.broad_phase = false;
    let mut fast_runtime = Physics2DRuntime::default();
    let mut slow_runtime = Physics2DRuntime::default();
    for _ in 0..180 {
        let fast_events = step_physics2d(
            &mut fast_scene,
            &fast_settings,
            &mut fast_runtime,
            1.0 / 60.0,
        );
        let slow_events = step_physics2d(
            &mut slow_scene,
            &slow_settings,
            &mut slow_runtime,
            1.0 / 60.0,
        );
        assert_eq!(
            fast_events.collision_enters.len(),
            slow_events.collision_enters.len()
        );
        assert_eq!(
            fast_events.trigger_enters.len(),
            slow_events.trigger_enters.len()
        );
    }
    for (&fast, &slow) in fast_bodies.iter().zip(&slow_bodies) {
        let fp = fast_scene.position(fast);
        let sp = slow_scene.position(slow);
        assert!(
            (fp - sp).magnitude() < 1e-4,
            "2D broad-phase moved {fast:?} to {fp:?} but all-pairs gave {sp:?}"
        );
        let fa = fast_scene.euler_angles(fast).z;
        let sa = slow_scene.euler_angles(slow).z;
        assert!(
            (fa - sa).abs() < 1e-3,
            "2D broad-phase angle {fa} differs from all-pairs {sa}"
        );
        let fv = fast_scene
            .get(fast)
            .unwrap()
            .get::<Rigidbody2D>()
            .unwrap()
            .velocity;
        let sv = slow_scene
            .get(slow)
            .unwrap()
            .get::<Rigidbody2D>()
            .unwrap()
            .velocity;
        assert!(
            (fv - sv).magnitude() < 1e-4,
            "2D broad-phase velocity {fv:?} differs from all-pairs {sv:?}"
        );
    }
}
