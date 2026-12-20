use super::*;
use crate::ai::navmesh::NavLayer;

#[test]
fn navmesh_path_avoids_blocked_cells_and_reaches_goal() {
    // Wall at x = 3 for z >= 1 with a gap at z = 0.
    let mut mesh = NavMesh::from_fn(Vec3::ZERO, 1.0, 7, 7, |x, z| (x != 3 || z == 0, 0.0));
    mesh.agent_radius = 0.0;
    let start = Vec3::new(0.5, 0.0, 3.5);
    let goal = Vec3::new(6.5, 0.0, 3.5);
    let path = mesh.find_path(start, goal).expect("path through the gap");
    assert!(
        path.len() >= 3,
        "detour should have intermediate waypoints: {path:?}"
    );
    let mut touched_gap = false;
    for p in &path {
        assert!(p.is_finite());
    }
    // Densely sample every segment: it must never enter a wall cell and must cross the gap.
    for seg in path.windows(2) {
        for i in 0..=64 {
            let t = i as f32 / 64.0;
            let p = seg[0] + (seg[1] - seg[0]) * t;
            if let Some((cx, cz)) = mesh.world_to_cell(p) {
                assert!(
                    cx != 3 || cz == 0,
                    "path segment {seg:?} enters wall cell ({cx},{cz}) at {p:?}"
                );
                if cx == 3 && cz == 0 {
                    touched_gap = true;
                }
            }
        }
    }
    assert!(touched_gap, "path must pass through the gap: {path:?}");
    let last = *path.last().unwrap();
    assert!(horizontal_dist(last, goal) < 1e-4, "last waypoint {last:?}");

    // Fully blocked wall => no path.
    let mut blocked = NavMesh::from_fn(Vec3::ZERO, 1.0, 7, 7, |x, _z| (x != 3, 0.0));
    blocked.agent_radius = 0.0;
    assert!(blocked.find_path(start, goal).is_none());

    // Grid conversions and nearest_walkable.
    assert_eq!(mesh.world_to_cell(Vec3::new(0.1, 0.0, 0.1)), Some((0, 0)));
    assert_eq!(mesh.world_to_cell(Vec3::new(-1.0, 0.0, 0.0)), None);
    assert!((mesh.cell_to_world(2, 2) - Vec3::new(2.5, 0.0, 2.5)).magnitude() < 1e-5);
    let nw = mesh
        .nearest_walkable(Vec3::new(3.5, 0.0, 3.5))
        .expect("nearest walkable");
    assert_ne!(nw, (3, 3));
    assert!(mesh.is_walkable(nw.0, nw.1));
    assert!(!mesh.is_walkable(3, 3));

    // Height climbing rejects steep steps.
    let hilly = NavMesh::from_heights(Vec3::ZERO, 1.0, 3, 1, &[0.0, 5.0, 0.0], 0.5);
    assert!(hilly.world_to_cell(Vec3::new(0.5, 0.0, 0.5)).is_some());
    assert!(hilly
        .find_path(Vec3::new(0.5, 0.0, 0.5), Vec3::new(2.5, 0.0, 0.5))
        .is_none());
    let mut open = hilly.clone();
    open.set_walkable(1, 0, false);
    assert!(open
        .find_path(Vec3::new(0.5, 0.0, 0.5), Vec3::new(2.5, 0.0, 0.5))
        .is_none());
    let _ = NavMesh::default().find_path(Vec3::ZERO, Vec3::ZERO);
}

#[test]
fn off_mesh_link_bridges_blocked_wall() {
    let mut scene = Scene::new("links");
    let mut mesh = NavMesh::new(Vec3::ZERO, 1.0, 5, 1);
    mesh.agent_radius = 0.0;
    mesh.set_walkable(2, 0, false);
    let surf = scene.create_game_object("NavSurface");
    scene.get_mut(surf).unwrap().add(NavMeshSurface::new(mesh));
    let link = scene.create_game_object("Link");
    scene.get_mut(link).unwrap().add(OffMeshLink::new(
        Vec3::new(1.5, 0.0, 0.5),
        Vec3::new(3.5, 0.0, 0.5),
    ));

    let e = scene.create_game_object("Agent");
    scene.set_position(e, Vec3::new(0.5, 0.0, 0.5));
    let mut agent = NavMeshAgent::new(4.0);
    agent.set_destination(Vec3::new(4.5, 0.0, 0.5));
    scene.get_mut(e).unwrap().add(agent);
    for _ in 0..300 {
        step_ai(&mut scene, 1.0 / 60.0);
    }
    let a = scene.get(e).unwrap().get::<NavMeshAgent>().unwrap();
    assert!(a.is_path_complete(), "link should make the goal reachable");
    assert!(
        horizontal_dist(scene.position(e), Vec3::new(4.5, 0.0, 0.5)) <= 0.15,
        "agent at {:?}",
        scene.position(e)
    );
}

#[test]
fn navmesh_from_terrain_samples_heightfield_cells() {
    use crate::terrain::{Terrain, TerrainData};
    let mut data = TerrainData::new(9, 9, Vec2::new(9.0, 9.0));
    assert!(data.set_grid_height(4, 4, 0.3));
    let terrain = Terrain::new(data);
    let origin = Vec3::new(10.0, 2.0, -5.0);
    let mesh = NavMesh::from_terrain(&terrain, origin, 1.0, 0.5);
    assert_eq!((mesh.width, mesh.depth), (9, 9));
    assert!((mesh.agent_radius - 0.5).abs() < 1e-6);
    let center = mesh.cell_to_world(4, 4);
    let expected = 2.0 + terrain.height_at(4.5, 4.5);
    assert!(
        expected > 2.05,
        "terrain bump should raise the sampled cell height: {expected}"
    );
    assert!(
        (center.y - expected).abs() < 1e-4,
        "center {} expected {expected}",
        center.y
    );
    let path = mesh
        .find_path(Vec3::new(10.5, 2.0, -4.5), Vec3::new(18.5, 2.0, -4.5))
        .expect("path across terrain navmesh");
    assert!(path.len() >= 2);
    assert!((path.last().unwrap().x - 18.5).abs() < 1e-3);

    // Invalid inputs are sanitized instead of producing NaN cells.
    let fallback = NavMesh::from_terrain(&terrain, Vec3::new(f32::NAN, 1.0, 0.0), 0.0, f32::NAN);
    assert!(fallback.origin.is_finite());
    assert!(fallback.agent_radius.is_finite());
    assert!(fallback.cell_size > 0.0);
}

#[test]
fn transformed_terrain_navmesh_handles_translation_yaw_scale_and_tilt() {
    use crate::math::{Mat4, Quat};
    use crate::terrain::{terrain_raycast_data, Terrain, TerrainData};

    let data = TerrainData::new(9, 9, Vec2::new(9.0, 9.0));
    let terrain = Terrain::new(data.clone());
    let world = Mat4::trs(
        Vec3::new(10.0, 2.0, -5.0),
        Quat::from_euler(Vec3::new(0.0, 90.0, 0.0)),
        Vec3::new(2.0, 1.0, 3.0),
    );
    let mesh = NavMesh::from_terrain_transformed(&terrain, world, 1.0, 0.4);
    assert!((mesh.agent_radius - 0.4).abs() < 1e-6);
    assert_eq!(
        (mesh.width, mesh.depth),
        (27, 18),
        "yawed/scaled footprint should span 27 x 18 world units"
    );
    assert!(
        (mesh.origin.x - 10.0).abs() < 1e-4,
        "origin {:?}",
        mesh.origin
    );
    assert!(
        (mesh.origin.z + 23.0).abs() < 1e-4,
        "origin {:?}",
        mesh.origin
    );
    let mut walkable_count = 0;
    for z in 0..mesh.depth as i32 {
        for x in 0..mesh.width as i32 {
            if mesh.is_walkable(x, z) {
                walkable_count += 1;
                let h = mesh.cell_height(x, z).unwrap();
                assert!((h - 2.0).abs() < 1e-3, "cell ({x},{z}) height {h}");
            }
        }
    }
    assert!(
        walkable_count >= 400,
        "transformed footprint should have many walkable cells, got {walkable_count}"
    );
    let goal = Vec3::new(35.2, 2.0, -6.8);
    let path = mesh
        .find_path(Vec3::new(11.2, 2.0, -20.8), goal)
        .expect("path across rotated and scaled terrain");
    assert!(path.len() >= 2);
    assert!(
        (*path.last().unwrap() - goal).magnitude() < 1e-3,
        "last waypoint {:?} should equal goal {goal:?}",
        path.last()
    );

    // A tilted terrain samples world heights through the transformed heightfield.
    let tilt_world = Mat4::trs(
        Vec3::ZERO,
        Quat::from_euler(Vec3::new(20.0, 0.0, 0.0)),
        Vec3::ONE,
    );
    let tilted = NavMesh::from_terrain_transformed(&terrain, tilt_world, 1.0, 0.0);
    assert_eq!(tilted.width, 9);
    assert!(
        (8..=9).contains(&tilted.depth),
        "tilted footprint depth {}",
        tilted.depth
    );
    let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
    let mut any = false;
    for z in 0..tilted.depth as i32 {
        for x in 0..tilted.width as i32 {
            if tilted.is_walkable(x, z) {
                any = true;
                let h = tilted.cell_height(x, z).unwrap();
                lo = lo.min(h);
                hi = hi.max(h);
                let c = tilted.cell_to_world(x, z);
                if let Some((point, _normal, _)) = terrain_raycast_data(
                    &data,
                    &tilt_world,
                    Vec3::new(c.x, 20.0, c.z),
                    Vec3::DOWN,
                    40.0,
                ) {
                    assert!(
                        (point.y - h).abs() < 1e-3,
                        "cell ({x},{z}) height {h} vs ray {}",
                        point.y
                    );
                }
            }
        }
    }
    assert!(any, "tilted terrain should produce walkable cells");
    assert!(hi - lo > 0.5, "tilted heights should vary: {lo}..{hi}");

    // Invalid transforms return an empty, finite mesh instead of panicking.
    let invalid = Mat4::trs(Vec3::new(f32::NAN, 0.0, 0.0), Quat::IDENTITY, Vec3::ONE);
    let empty = NavMesh::from_terrain_transformed(&terrain, invalid, 1.0, 0.5);
    assert_eq!((empty.width, empty.depth), (0, 0));
    assert!(empty.origin.is_finite());
}

#[test]
fn bake_from_scene_samples_terrain_colliders_and_render_meshes() {
    use crate::math::Quat;
    use crate::render::{Material, Mesh, MeshRenderer};
    use crate::terrain::{Terrain, TerrainCollider, TerrainData};

    let mut scene = Scene::new("bake");
    let terrain_ent = scene.create_game_object("Terrain");
    let data = TerrainData::new(21, 21, Vec2::new(20.0, 20.0));
    scene.get_mut(terrain_ent).unwrap().add(Terrain::new(data));
    scene
        .get_mut(terrain_ent)
        .unwrap()
        .add(TerrainCollider::new());

    // Render-mesh-only platform: unit cube scaled (4, 2, 4) centered at y=-0.5 -> top 0.5.
    let mesh_platform = scene.create_game_object("MeshPlatform");
    scene.set_position(mesh_platform, Vec3::new(15.0, -0.5, 5.0));
    scene.set_scale(mesh_platform, Vec3::new(4.0, 2.0, 4.0));
    let (filter, renderer) = MeshRenderer::from_mesh(Mesh::cube(), Material::default());
    {
        let obj = scene.get_mut(mesh_platform).unwrap();
        obj.add(filter);
        obj.add(renderer);
    }

    // Collider-only platform: box size (4, 2, 4) centered at y=-0.5 -> top 0.5.
    let collider_platform = scene.create_game_object("ColliderPlatform");
    scene.set_position(collider_platform, Vec3::new(5.0, -0.5, 15.0));
    scene
        .get_mut(collider_platform)
        .unwrap()
        .add(Collider::box_collider(Vec3::new(4.0, 2.0, 4.0)));

    let mesh = NavMesh::bake_from_scene(&scene, 1.0, 0.0, 45.0, 1.0);
    assert_eq!((mesh.width, mesh.depth), (20, 20), "bake bounds 20x20");
    let terrain_cell = mesh
        .world_to_cell(Vec3::new(2.5, 0.0, 2.5))
        .expect("terrain cell");
    assert!(
        (mesh.cell_height(terrain_cell.0, terrain_cell.1).unwrap() - 0.0).abs() < 1e-3,
        "terrain height at {terrain_cell:?}: {:?}",
        mesh.cell_height(terrain_cell.0, terrain_cell.1)
    );
    let mesh_cell = mesh
        .world_to_cell(Vec3::new(15.5, 0.0, 5.5))
        .expect("mesh platform cell");
    assert!(
        (mesh.cell_height(mesh_cell.0, mesh_cell.1).unwrap() - 0.5).abs() < 1e-3,
        "render mesh platform height at {mesh_cell:?}: {:?}",
        mesh.cell_height(mesh_cell.0, mesh_cell.1)
    );
    let collider_cell = mesh
        .world_to_cell(Vec3::new(5.5, 0.0, 15.5))
        .expect("collider platform cell");
    assert!(
        (mesh.cell_height(collider_cell.0, collider_cell.1).unwrap() - 0.5).abs() < 1e-3,
        "collider platform height at {collider_cell:?}: {:?}",
        mesh.cell_height(collider_cell.0, collider_cell.1)
    );
    let path = mesh
        .find_path(Vec3::new(2.5, 0.0, 2.5), Vec3::new(15.5, 0.5, 5.5))
        .expect("baked path across terrain and mesh platform");
    assert!(path.len() >= 2);
    assert!((path.last().unwrap().y - 0.5).abs() < 1e-3);

    // Steep surfaces are excluded: a 60-degree tilted render quad is not walkable.
    let mut steep_scene = Scene::new("steep");
    let ramp = steep_scene.create_game_object("Ramp");
    steep_scene.set_position(ramp, Vec3::new(0.0, 0.0, 0.0));
    steep_scene.set_rotation(ramp, Quat::from_euler(Vec3::new(0.0, 0.0, 60.0)));
    let (filter, renderer) =
        MeshRenderer::from_mesh(Mesh::plane(4.0, 4.0, 2, 2), Material::default());
    {
        let obj = steep_scene.get_mut(ramp).unwrap();
        obj.add(filter);
        obj.add(renderer);
    }
    let steep = NavMesh::bake_from_scene(&steep_scene, 1.0, 0.0, 45.0, 0.5);
    assert!(
        steep.walkable.iter().all(|w| !*w),
        "60-degree ramp should be excluded at 45-degree slope limit"
    );

    // Empty scenes produce an empty, finite mesh.
    let empty_scene = Scene::new("empty");
    let empty = NavMesh::bake_from_scene(&empty_scene, 0.0, f32::NAN, f32::NAN, f32::NAN);
    assert_eq!((empty.width, empty.depth), (0, 0));
    assert!(empty.cell_size > 0.0 && empty.agent_radius.is_finite());
}

#[test]
fn bake_from_scene_stacks_ground_below_overhang_with_headroom() {
    use crate::terrain::{Terrain, TerrainCollider, TerrainData};

    let mut scene = Scene::new("overhang-bake");
    let terrain_ent = scene.create_game_object("Terrain");
    let data = TerrainData::new(9, 9, Vec2::new(8.0, 8.0));
    {
        let obj = scene.get_mut(terrain_ent).unwrap();
        obj.add(Terrain::new(data));
        obj.add(TerrainCollider::new());
    }
    // Solid overhang slab spanning the full depth: bottom at y = 2, top at y = 3.
    let overhang = scene.create_game_object("Overhang");
    scene.set_position(overhang, Vec3::new(4.0, 2.5, 4.0));
    scene
        .get_mut(overhang)
        .unwrap()
        .add(Collider::box_collider(Vec3::new(3.0, 1.0, 8.0)));

    let mesh = NavMesh::bake_from_scene(&scene, 1.0, 0.0, 45.0, 0.5);
    assert_eq!((mesh.width, mesh.depth), (8, 8));
    let under = mesh
        .world_to_cell(Vec3::new(4.5, 0.0, 4.5))
        .expect("cell beneath overhang");
    let layers = mesh.cell_layers(under.0, under.1);
    assert_eq!(layers.len(), 2, "ground and deck layers: {layers:?}");
    assert!(
        (layers[0].height - 3.0).abs() < 1e-3 && layers[0].headroom.is_infinite(),
        "deck layer: {:?}",
        layers[0]
    );
    assert!(
        layers[1].height.abs() < 1e-3 && (layers[1].headroom - 2.0).abs() < 1e-3,
        "ground layer beneath 2 m clearance: {:?}",
        layers[1]
    );
    assert!((mesh.cell_height(under.0, under.1).unwrap() - 3.0).abs() < 1e-3);
    let outside = mesh
        .world_to_cell(Vec3::new(1.5, 0.0, 4.5))
        .expect("open cell");
    let open_layers = mesh.cell_layers(outside.0, outside.1);
    assert_eq!(open_layers.len(), 1, "open cell layers: {open_layers:?}");
    assert!(
        open_layers[0].height.abs() < 1e-3 && open_layers[0].headroom.is_infinite(),
        "open cell layer: {:?}",
        open_layers[0]
    );

    // Agents shorter than the 2 m clearance route beneath the slab on the ground layer.
    let start = Vec3::new(0.5, 0.0, 4.5);
    let goal = Vec3::new(7.5, 0.0, 4.5);
    let short = mesh
        .find_path_for_agent(start, goal, 1.5)
        .expect("short agent passes under overhang");
    assert!(short.len() >= 2);
    assert!(
        short.iter().all(|p| p.y.abs() < 1e-3),
        "short path must stay on ground: {short:?}"
    );
    let last = *short.last().unwrap();
    assert!((last.x - 7.5).abs() < 1e-3 && (last.z - 4.5).abs() < 1e-3);
    assert!(
        mesh.find_path_for_agent(start, goal, 1.9).is_some(),
        "1.9 m agent fits 2 m headroom"
    );
    assert!(
        mesh.find_path_for_agent(start, goal, 2.5).is_none(),
        "tall agent cannot cross the low underpass or climb to the 3 m deck"
    );
    assert!(
        mesh.find_path_for_agent(Vec3::new(4.5, 0.0, 4.5), goal, 2.5)
            .is_none(),
        "a tall agent starting beneath the overhang must not snap up onto its roof"
    );
    // Without a height filter the closest layer to the start/goal height is still the ground.
    let unfiltered = mesh
        .find_path(start, goal)
        .expect("unfiltered layered path");
    assert!(unfiltered.iter().all(|p| p.y.abs() < 1e-3));
    // A path between points on the deck stays there and is unaffected by the low clearance.
    let deck_start = Vec3::new(2.5, 3.0, 4.5);
    let deck_goal = Vec3::new(5.5, 3.0, 4.5);
    let deck = mesh
        .find_path_for_agent(deck_start, deck_goal, 2.5)
        .expect("deck path");
    assert!(
        deck.iter().all(|p| (p.y - 3.0).abs() < 1e-3),
        "deck path must stay on deck: {deck:?}"
    );
}

#[test]
fn bake_from_scene_samples_sphere_and_capsule_collider_extents() {
    use crate::terrain::{Terrain, TerrainCollider, TerrainData};

    let mut scene = Scene::new("collider-overhang-bake");
    let terrain_ent = scene.create_game_object("Terrain");
    let data = TerrainData::new(9, 9, Vec2::new(8.0, 8.0));
    {
        let obj = scene.get_mut(terrain_ent).unwrap();
        obj.add(Terrain::new(data));
        obj.add(TerrainCollider::new());
    }
    let sphere = scene.create_game_object("Sphere");
    scene.set_position(sphere, Vec3::new(1.5, 4.0, 1.5));
    scene.get_mut(sphere).unwrap().add(Collider::sphere(0.4));
    let capsule = scene.create_game_object("Capsule");
    scene.set_position(capsule, Vec3::new(5.5, 3.5, 5.5));
    scene
        .get_mut(capsule)
        .unwrap()
        .add(Collider::capsule(0.4, 2.0));

    let mesh = NavMesh::bake_from_scene(&scene, 1.0, 0.0, 45.0, 0.5);
    let sphere_cell = mesh
        .world_to_cell(Vec3::new(1.5, 0.0, 1.5))
        .expect("cell under sphere");
    let sphere_layers = mesh.cell_layers(sphere_cell.0, sphere_cell.1);
    assert_eq!(sphere_layers.len(), 2, "sphere layers: {sphere_layers:?}");
    assert!(
        (sphere_layers[0].height - 4.4).abs() < 1e-2 && sphere_layers[0].headroom.is_infinite(),
        "sphere top layer: {:?}",
        sphere_layers[0]
    );
    assert!(
        sphere_layers[1].height.abs() < 1e-3 && (sphere_layers[1].headroom - 3.6).abs() < 1e-2,
        "ground headroom below sphere: {:?}",
        sphere_layers[1]
    );
    let capsule_cell = mesh
        .world_to_cell(Vec3::new(5.5, 0.0, 5.5))
        .expect("cell under capsule");
    let capsule_layers = mesh.cell_layers(capsule_cell.0, capsule_cell.1);
    assert_eq!(
        capsule_layers.len(),
        2,
        "capsule layers: {capsule_layers:?}"
    );
    assert!(
        (capsule_layers[0].height - 4.5).abs() < 1e-2 && capsule_layers[0].headroom.is_infinite(),
        "capsule top layer: {:?}",
        capsule_layers[0]
    );
    assert!(
        capsule_layers[1].height.abs() < 1e-3 && (capsule_layers[1].headroom - 2.5).abs() < 1e-2,
        "ground headroom below capsule: {:?}",
        capsule_layers[1]
    );
}

#[test]
fn manual_layers_public_api_and_walkable_sync() {
    let mut mesh = NavMesh::new(Vec3::ZERO, 1.0, 3, 1);
    mesh.agent_radius = 0.0;
    mesh.climb = 0.5;
    assert!(mesh.set_cell_layers(
        1,
        0,
        &[
            NavLayer {
                height: 0.0,
                headroom: 1.5,
            },
            NavLayer {
                height: 3.0,
                headroom: f32::INFINITY,
            },
        ]
    ));
    let middle = mesh.cell_layers(1, 0);
    assert_eq!(middle.len(), 2, "manual layers: {middle:?}");
    assert!((middle[0].height - 3.0).abs() < 1e-3);
    assert!((middle[1].headroom - 1.5).abs() < 1e-3);
    assert!((mesh.cell_height(1, 0).unwrap() - 3.0).abs() < 1e-3);

    // A 1 m agent fits the ground layer beneath the middle cell; a 2 m agent does not, and the
    // 3 m upper layer is too high to climb from the ground.
    let start = Vec3::new(0.5, 0.0, 0.5);
    let goal = Vec3::new(2.5, 0.0, 0.5);
    assert!(mesh.find_path_for_agent(start, goal, 1.0).is_some());
    assert!(mesh.find_path_for_agent(start, goal, 2.0).is_none());

    // Direct writes to the public walkable array still control layered pathfinding.
    let mut blocked = mesh.clone();
    blocked.walkable[1] = false;
    assert!(blocked.cell_layers(1, 0).is_empty());
    assert!(blocked.find_path_for_agent(start, goal, 1.0).is_none());

    // Changing a surface height keeps its ceiling fixed, adjusting headroom.
    assert!(mesh.set_cell_layers(
        0,
        0,
        &[NavLayer {
            height: 0.0,
            headroom: 2.0,
        }]
    ));
    assert!(mesh.set_height(0, 0, 0.5));
    let raised = mesh.cell_layers(0, 0);
    assert_eq!(raised.len(), 1);
    assert!((raised[0].height - 0.5).abs() < 1e-4);
    assert!((raised[0].headroom - 1.5).abs() < 1e-4);
}
