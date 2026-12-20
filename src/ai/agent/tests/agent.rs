use super::*;

#[test]
fn agent_reaches_destination_and_stops() {
    let mut scene = Scene::new("agents");
    flat_surface(&mut scene, 9, 5, 0.0);
    let e = scene.create_game_object("Agent");
    scene.set_position(e, Vec3::new(0.5, 0.0, 2.5));
    let mut agent = NavMeshAgent::new(4.0);
    agent.set_destination(Vec3::new(8.5, 0.0, 2.5));
    scene.get_mut(e).unwrap().add(agent);

    let mut max_dist_to_goal = f32::INFINITY;
    for _ in 0..600 {
        step_ai(&mut scene, 1.0 / 60.0);
        let p = scene.position(e);
        max_dist_to_goal = max_dist_to_goal.min((p - Vec3::new(8.5, 0.0, 2.5)).magnitude());
    }
    let a = scene.get(e).unwrap().get::<NavMeshAgent>().unwrap();
    let p = scene.position(e);
    assert!(a.is_path_complete(), "agent should finish its path");
    assert!(
        a.remaining_distance() < 0.15,
        "remaining {}",
        a.remaining_distance()
    );
    assert!(
        a.velocity.magnitude() < 0.05,
        "agent should stop, velocity {:?}",
        a.velocity
    );
    assert!(
        horizontal_dist(p, Vec3::new(8.5, 0.0, 2.5)) <= 0.15,
        "agent at {p:?}"
    );
    assert!(max_dist_to_goal <= 0.15);
    assert!(
        a.rotation.is_finite() && (a.rotation - 90.0).abs() < 2.0,
        "yaw faces +X: {}",
        a.rotation
    );
    let rot = scene.euler_angles(e);
    assert!((rot.y - 90.0).abs() < 2.0, "transform yaw {rot:?}");

    // Disabled / invalid dt are safe.
    let before = scene.position(e);
    step_ai(&mut scene, f32::NAN);
    step_ai(&mut scene, -1.0);
    assert_eq!(scene.position(e), before);
    scene
        .get_mut(e)
        .unwrap()
        .get_mut::<NavMeshAgent>()
        .unwrap()
        .reset_path();
    assert!(scene
        .get(e)
        .unwrap()
        .get::<NavMeshAgent>()
        .unwrap()
        .is_path_complete());
    step_ai(&mut scene, 1.0 / 60.0);
    assert_eq!(scene.position(e), before);
}

#[test]
fn agent_avoids_navmesh_obstacle() {
    let mut scene = Scene::new("obstacles");
    flat_surface(&mut scene, 9, 5, 0.0);
    let obstacle = scene.create_game_object("Obstacle");
    scene.set_position(obstacle, Vec3::new(4.5, 0.0, 2.5));
    scene
        .get_mut(obstacle)
        .unwrap()
        .add(NavMeshObstacle::box_obstacle(Vec3::new(1.0, 1.0, 1.0)));

    let e = scene.create_game_object("Agent");
    scene.set_position(e, Vec3::new(0.5, 0.0, 2.5));
    let mut agent = NavMeshAgent::new(4.0);
    agent.set_destination(Vec3::new(8.5, 0.0, 2.5));
    scene.get_mut(e).unwrap().add(agent);

    let mut min_dist = f32::INFINITY;
    let mut min_pos = Vec3::ZERO;
    let mut entered_footprint = false;
    for _ in 0..900 {
        step_ai(&mut scene, 1.0 / 60.0);
        let p = scene.position(e);
        let dx = p.x - 4.5;
        let dz = p.z - 2.5;
        if dx.abs() < 0.45 && dz.abs() < 0.45 {
            entered_footprint = true;
        }
        let d = Vec2::new(dx, dz).magnitude();
        if d < min_dist {
            min_dist = d;
            min_pos = p;
        }
    }
    let a = scene.get(e).unwrap().get::<NavMeshAgent>().unwrap();
    assert!(
        a.is_path_complete(),
        "agent should reach the far side; pos={:?} remaining={} path={:?} vel={:?} arrived={}",
        scene.position(e),
        a.remaining_distance(),
        a.path(),
        a.velocity,
        a.arrived
    );
    let p = scene.position(e);
    assert!(
        horizontal_dist(p, Vec3::new(8.5, 0.0, 2.5)) <= 0.15,
        "agent at {p:?}"
    );
    assert!(
        !entered_footprint,
        "agent entered the obstacle footprint; closest point {min_pos:?}"
    );
    assert!(
        min_dist > 0.6,
        "agent passed through the obstacle center region: {min_dist} at {min_pos:?}"
    );

    // Carving disabled means the obstacle does not block.
    scene
        .get_mut(obstacle)
        .unwrap()
        .get_mut::<NavMeshObstacle>()
        .unwrap()
        .carving = false;
    scene.set_position(e, Vec3::new(0.5, 0.0, 2.5));
    let a = scene.get_mut(e).unwrap().get_mut::<NavMeshAgent>().unwrap();
    a.reset_path();
    a.set_destination(Vec3::new(8.5, 0.0, 2.5));
    let mut min_dist2 = f32::INFINITY;
    for _ in 0..900 {
        step_ai(&mut scene, 1.0 / 60.0);
        let p = scene.position(e);
        min_dist2 = min_dist2.min(Vec2::new(p.x - 4.5, p.z - 2.5).magnitude());
    }
    assert!(
        min_dist2 < 0.2,
        "uncarved obstacle should not block: {min_dist2}"
    );
}

#[test]
fn auto_bake_surface_builds_from_terrain_and_agent_reaches_goal() {
    use crate::ai::navmesh::NavMeshBakeSettings;
    use crate::terrain::{Terrain, TerrainCollider, TerrainData};

    let mut scene = Scene::new("auto-bake");
    let terrain_ent = scene.create_game_object("Terrain");
    let data = TerrainData::new(9, 9, Vec2::new(9.0, 9.0));
    scene.get_mut(terrain_ent).unwrap().add(Terrain::new(data));
    scene
        .get_mut(terrain_ent)
        .unwrap()
        .add(TerrainCollider::new());
    let surface_ent = scene.create_game_object("Surface");
    let surface = NavMeshSurface::new(NavMesh::default())
        .with_auto_bake(true)
        .with_bake_settings(NavMeshBakeSettings {
            cell_size: 1.0,
            agent_radius: 0.0,
            max_slope_deg: 45.0,
            climb: 0.5,
        });
    scene.get_mut(surface_ent).unwrap().add(surface);
    let agent_ent = scene.create_game_object("Agent");
    scene.set_position(agent_ent, Vec3::new(0.5, 0.0, 0.5));
    let mut agent = NavMeshAgent::new(4.0);
    agent.radius = 0.0;
    agent.set_destination(Vec3::new(8.5, 0.0, 4.5));
    scene.get_mut(agent_ent).unwrap().add(agent);

    for _ in 0..600 {
        step_ai(&mut scene, 1.0 / 60.0);
    }
    let baked = scene
        .get(surface_ent)
        .unwrap()
        .get::<NavMeshSurface>()
        .unwrap();
    assert_eq!(
        (baked.navmesh.width, baked.navmesh.depth),
        (9, 9),
        "auto-bake should cover the terrain"
    );
    assert!(
        baked.navmesh.origin.x.abs() < 1e-4 && baked.navmesh.origin.z.abs() < 1e-4,
        "auto-baked origin {:?}",
        baked.navmesh.origin
    );
    let agent = scene.get(agent_ent).unwrap().get::<NavMeshAgent>().unwrap();
    let pos = scene.position(agent_ent);
    assert!(
        agent.is_path_complete(),
        "agent should finish on auto-baked mesh"
    );
    assert!(
        horizontal_dist(pos, Vec3::new(8.5, 0.0, 4.5)) <= 0.15,
        "agent at {pos:?}"
    );
}

#[test]
fn agent_height_controls_passage_under_render_mesh_overhang() {
    let mut scene = Scene::new("agent-height-overhang");
    let surface_ent = overhang_corridor(&mut scene);
    let e = scene.create_game_object("Agent");
    scene.set_position(e, Vec3::new(0.5, 0.0, 0.5));
    let mut agent = NavMeshAgent::new(4.0);
    agent.radius = 0.0;
    agent.height = 2.5;
    agent.set_destination(Vec3::new(7.5, 0.0, 0.5));
    scene.get_mut(e).unwrap().add(agent);

    for _ in 0..120 {
        step_ai(&mut scene, 1.0 / 60.0);
    }
    let p = scene.position(e);
    assert!(
        p.x < 2.0,
        "2.5 m agent must not pass beneath the 2 m clearance overhang; at {p:?}"
    );

    // Lowering the agent height recomputes the path; the same destination is now reachable on
    // the ground layer beneath the bridge.
    scene
        .get_mut(e)
        .unwrap()
        .get_mut::<NavMeshAgent>()
        .unwrap()
        .height = 1.5;
    for _ in 0..600 {
        step_ai(&mut scene, 1.0 / 60.0);
    }
    let a = scene.get(e).unwrap().get::<NavMeshAgent>().unwrap();
    let p = scene.position(e);
    assert!(a.is_path_complete(), "short agent should finish its path");
    assert!(
        horizontal_dist(p, Vec3::new(7.5, 0.0, 0.5)) <= 0.15,
        "1.5 m agent should pass under the bridge, at {p:?}"
    );
    assert!(
        p.y.abs() < 0.05,
        "agent passed beneath the bridge on the ground layer, y={}",
        p.y
    );

    let baked = scene
        .get(surface_ent)
        .unwrap()
        .get::<NavMeshSurface>()
        .unwrap();
    let cell = baked
        .navmesh
        .world_to_cell(Vec3::new(4.5, 0.0, 0.5))
        .expect("cell beneath bridge");
    let layers = baked.navmesh.cell_layers(cell.0, cell.1);
    assert_eq!(layers.len(), 2, "bridge and ground layers: {layers:?}");
    assert!(
        (layers[0].height - 3.0).abs() < 1e-3 && layers[0].headroom.is_infinite(),
        "bridge deck layer: {:?}",
        layers[0]
    );
    assert!(
        layers[1].height.abs() < 1e-3 && (layers[1].headroom - 2.0).abs() < 1e-3,
        "ground layer beneath deck: {:?}",
        layers[1]
    );
}

#[test]
fn auto_bake_geometry_change_recomputes_agent_path() {
    let mut scene = Scene::new("autobake-repath");
    let terrain_ent = scene.create_game_object("Terrain");
    let data = TerrainData::new(9, 2, Vec2::new(8.0, 1.0));
    {
        let obj = scene.get_mut(terrain_ent).unwrap();
        obj.add(Terrain::new(data));
        obj.add(TerrainCollider::new());
    }
    let surface_ent = scene.create_game_object("Surface");
    let surface = NavMeshSurface::new(NavMesh::default())
        .with_auto_bake(true)
        .with_bake_settings(NavMeshBakeSettings {
            cell_size: 1.0,
            agent_radius: 0.0,
            max_slope_deg: 45.0,
            climb: 0.5,
        });
    scene.get_mut(surface_ent).unwrap().add(surface);
    let agent_ent = scene.create_game_object("Agent");
    scene.set_position(agent_ent, Vec3::new(0.5, 0.0, 0.5));
    let mut agent = NavMeshAgent::new(4.0);
    agent.radius = 0.0;
    agent.height = 2.5;
    agent.set_destination(Vec3::new(7.5, 0.0, 0.5));
    scene.get_mut(agent_ent).unwrap().add(agent);

    // The open corridor allows the tall agent to start moving toward the far end.
    for _ in 0..10 {
        step_ai(&mut scene, 1.0 / 60.0);
    }
    let p = scene.position(agent_ent);
    assert!(
        p.x > 0.55 && p.x < 2.0,
        "agent should be moving before the bridge appears: {p:?}"
    );

    // A render-mesh bridge added mid-simulation lowers ground clearance to 2 m; the auto-bake
    // rebuild and the per-agent path signature must invalidate the old open-ground path.
    let bridge = scene.create_game_object("Bridge");
    scene.set_position(bridge, Vec3::new(4.0, 2.5, 0.5));
    scene.set_scale(bridge, Vec3::new(4.0, 1.0, 1.0));
    let (filter, renderer) = MeshRenderer::from_mesh(Mesh::cube(), Material::default());
    {
        let obj = scene.get_mut(bridge).unwrap();
        obj.add(filter);
        obj.add(renderer);
    }
    for _ in 0..120 {
        step_ai(&mut scene, 1.0 / 60.0);
    }
    let p = scene.position(agent_ent);
    assert!(
        p.x < 2.0,
        "new low overhang must invalidate the tall agent's existing path; at {p:?}"
    );
}

#[test]
fn capsule_obstacle_height_carves_only_intersected_layers() {
    let mut scene = Scene::new("capsule-height-carve");
    overhang_corridor(&mut scene);
    let obstacle = scene.create_game_object("Capsule");
    scene.set_position(obstacle, Vec3::new(4.5, 0.5, 0.5));
    scene
        .get_mut(obstacle)
        .unwrap()
        .add(NavMeshObstacle::capsule(0.8, 2.0));

    let ground_agent = scene.create_game_object("GroundAgent");
    scene.set_position(ground_agent, Vec3::new(0.5, 0.0, 0.5));
    let mut ground = NavMeshAgent::new(4.0);
    ground.radius = 0.0;
    ground.height = 1.5;
    ground.set_destination(Vec3::new(7.5, 0.0, 0.5));
    scene.get_mut(ground_agent).unwrap().add(ground);

    let deck_agent = scene.create_game_object("DeckAgent");
    scene.set_position(deck_agent, Vec3::new(2.5, 3.0, 0.5));
    let mut deck = NavMeshAgent::new(4.0);
    deck.radius = 0.0;
    deck.height = 1.5;
    deck.set_destination(Vec3::new(5.5, 3.0, 0.5));
    scene.get_mut(deck_agent).unwrap().add(deck);

    for _ in 0..300 {
        step_ai(&mut scene, 1.0 / 60.0);
    }
    let gp = scene.position(ground_agent);
    assert!(
        horizontal_dist(gp, Vec3::new(0.5, 0.0, 0.5)) < 0.2,
        "capsule centered near the ground must block the ground layer; at {gp:?}"
    );
    let dp = scene.position(deck_agent);
    let deck_reached = scene
        .get(deck_agent)
        .unwrap()
        .get::<NavMeshAgent>()
        .unwrap()
        .is_path_complete();
    assert!(
        deck_reached && horizontal_dist(dp, Vec3::new(5.5, 3.0, 0.5)) <= 0.15,
        "2 m capsule must not reach the 3 m deck layer; deck agent at {dp:?}, complete={deck_reached}"
    );

    // A taller capsule centered at the same XZ now spans the deck too and carves both layers.
    scene.set_position(obstacle, Vec3::new(4.5, 1.5, 0.5));
    scene
        .get_mut(obstacle)
        .unwrap()
        .get_mut::<NavMeshObstacle>()
        .unwrap()
        .shape = NavMeshObstacle::capsule(0.8, 4.0).shape;
    for (agent_ent, start, goal) in [
        (
            ground_agent,
            Vec3::new(0.5, 0.0, 0.5),
            Vec3::new(7.5, 0.0, 0.5),
        ),
        (
            deck_agent,
            Vec3::new(2.5, 3.0, 0.5),
            Vec3::new(5.5, 3.0, 0.5),
        ),
    ] {
        scene.set_position(agent_ent, start);
        let a = scene
            .get_mut(agent_ent)
            .unwrap()
            .get_mut::<NavMeshAgent>()
            .unwrap();
        a.reset_path();
        a.set_destination(goal);
    }
    for _ in 0..300 {
        step_ai(&mut scene, 1.0 / 60.0);
    }
    let gp = scene.position(ground_agent);
    assert!(
        horizontal_dist(gp, Vec3::new(0.5, 0.0, 0.5)) < 0.2,
        "tall capsule still blocks the ground layer; at {gp:?}"
    );
    let dp = scene.position(deck_agent);
    assert!(
        horizontal_dist(dp, Vec3::new(2.5, 3.0, 0.5)) < 0.2,
        "4 m capsule must block the deck layer as well; deck agent at {dp:?}"
    );
}

#[test]
fn rotated_obstacle_carves_rotated_footprint() {
    let mut scene = Scene::new("rotated-obstacle");
    flat_surface(&mut scene, 9, 5, 0.0);
    let obstacle = scene.create_game_object("Obstacle");
    scene.set_position(obstacle, Vec3::new(4.5, 0.0, 2.5));
    scene.set_euler_angles(obstacle, Vec3::new(0.0, 90.0, 0.0));
    scene
        .get_mut(obstacle)
        .unwrap()
        .add(NavMeshObstacle::box_obstacle(Vec3::new(4.0, 1.0, 1.0)));

    let e = scene.create_game_object("Agent");
    scene.set_position(e, Vec3::new(0.5, 0.0, 2.5));
    let mut agent = NavMeshAgent::new(4.0);
    agent.radius = 0.0;
    agent.set_destination(Vec3::new(8.5, 0.0, 2.5));
    scene.get_mut(e).unwrap().add(agent);
    for _ in 0..600 {
        step_ai(&mut scene, 1.0 / 60.0);
    }
    let p = scene.position(e);
    assert!(
        horizontal_dist(p, Vec3::new(8.5, 0.0, 2.5)) > 1.0,
        "rotated obstacle should span the whole depth and block the route; agent at {p:?}"
    );

    // With no rotation the long box leaves open rows, so the agent can go around it.
    scene.set_euler_angles(obstacle, Vec3::ZERO);
    scene.set_position(e, Vec3::new(0.5, 0.0, 2.5));
    let a = scene.get_mut(e).unwrap().get_mut::<NavMeshAgent>().unwrap();
    a.radius = 0.0;
    a.reset_path();
    a.set_destination(Vec3::new(8.5, 0.0, 2.5));
    for _ in 0..900 {
        step_ai(&mut scene, 1.0 / 60.0);
    }
    let a = scene.get(e).unwrap().get::<NavMeshAgent>().unwrap();
    let p = scene.position(e);
    assert!(
        a.is_path_complete(),
        "unrotated obstacle should be passable"
    );
    assert!(
        horizontal_dist(p, Vec3::new(8.5, 0.0, 2.5)) <= 0.15,
        "agent should go around unrotated obstacle, at {p:?}"
    );
}

#[test]
fn agent_radius_changes_pathfinding_clearance() {
    let mut scene = Scene::new("agent-radius");
    let mut mesh = NavMesh::new(Vec3::ZERO, 1.0, 5, 3);
    mesh.agent_radius = 0.0;
    assert!(mesh.set_walkable(2, 0, false));
    assert!(mesh.set_walkable(2, 2, false));
    let surface = scene.create_game_object("Surface");
    scene
        .get_mut(surface)
        .unwrap()
        .add(NavMeshSurface::new(mesh));

    let wide = scene.create_game_object("WideAgent");
    scene.set_position(wide, Vec3::new(0.5, 0.0, 1.5));
    let mut wide_agent = NavMeshAgent::new(6.0);
    wide_agent.radius = 1.1;
    wide_agent.set_destination(Vec3::new(4.5, 0.0, 1.5));
    scene.get_mut(wide).unwrap().add(wide_agent);
    for _ in 0..300 {
        step_ai(&mut scene, 1.0 / 60.0);
    }
    let p = scene.position(wide);
    assert!(
        horizontal_dist(p, Vec3::new(4.5, 0.0, 1.5)) > 1.0,
        "wide agent should not fit through the one-cell gap; at {p:?}"
    );

    let narrow = scene.create_game_object("NarrowAgent");
    scene.set_position(narrow, Vec3::new(0.5, 0.0, 1.5));
    let mut narrow_agent = NavMeshAgent::new(6.0);
    narrow_agent.radius = 0.25;
    narrow_agent.set_destination(Vec3::new(4.5, 0.0, 1.5));
    scene.get_mut(narrow).unwrap().add(narrow_agent);
    for _ in 0..600 {
        step_ai(&mut scene, 1.0 / 60.0);
    }
    let a = scene.get(narrow).unwrap().get::<NavMeshAgent>().unwrap();
    let p = scene.position(narrow);
    assert!(a.is_path_complete(), "narrow agent should have a path");
    assert!(
        horizontal_dist(p, Vec3::new(4.5, 0.0, 1.5)) <= 0.15,
        "narrow agent should pass the gap, at {p:?}"
    );
}
