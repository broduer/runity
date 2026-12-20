use super::*;
use crate::ai::behavior::*;
use crate::ai::navmesh::{NavMesh, NavMeshBakeSettings};
use crate::core::{Entity, Scene};
use crate::math::{Vec2, Vec3};
use crate::physics::{Collider, ColliderShape};
use crate::render::{Material, Mesh, MeshRenderer};
use crate::terrain::{Terrain, TerrainCollider, TerrainData};
use std::cell::Cell;
use std::rc::Rc;

use super::step::horizontal_dist;

mod agent;
mod behavior;
mod navmesh;

fn flat_surface(scene: &mut Scene, width: usize, depth: usize, radius: f32) -> Entity {
    let mut mesh = NavMesh::new(Vec3::ZERO, 1.0, width, depth);
    mesh.agent_radius = radius;
    let e = scene.create_game_object("NavSurface");
    scene.get_mut(e).unwrap().add(NavMeshSurface::new(mesh));
    e
}

/// Builds an 8 x 1 corridor with a flat ground at y = 0 and a 4 x 1 render-mesh bridge deck
/// spanning x = 2..6 at y = 3 (underside at y = 2), with an auto-baking navmesh surface.
fn overhang_corridor(scene: &mut Scene) -> Entity {
    let terrain_ent = scene.create_game_object("Terrain");
    let data = TerrainData::new(9, 2, Vec2::new(8.0, 1.0));
    {
        let obj = scene.get_mut(terrain_ent).unwrap();
        obj.add(Terrain::new(data));
        obj.add(TerrainCollider::new());
    }
    let bridge = scene.create_game_object("Bridge");
    scene.set_position(bridge, Vec3::new(4.0, 2.5, 0.5));
    scene.set_scale(bridge, Vec3::new(4.0, 1.0, 1.0));
    let (filter, renderer) = MeshRenderer::from_mesh(Mesh::cube(), Material::default());
    {
        let obj = scene.get_mut(bridge).unwrap();
        obj.add(filter);
        obj.add(renderer);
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
    surface_ent
}
