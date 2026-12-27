use super::*;
use crate::assets::{load_prefab, load_scene, resolve_asset_path, save_prefab, save_scene};
use crate::core::{Prefab, Scene};
use crate::engine::Engine;
use crate::math::{Vec2, Vec3};
use crate::render::{MeshFilter, MeshRenderer, ShaderKind};
use std::fs;
use std::path::{Path, PathBuf};

fn fixture(relative: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(relative)
}

fn approx(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-3
}

fn approx_color(actual: Color, expected: [f32; 3]) -> bool {
    let linear = actual.to_linear();
    approx(linear.r, expected[0]) && approx(linear.g, expected[1]) && approx(linear.b, expected[2])
}

#[test]
fn loads_obj_with_materials_submeshes_and_png_texture_links() {
    let model = load_obj(fixture("obj/cube.obj")).unwrap();
    assert_eq!(model.mesh.name, "cube");
    assert_eq!(model.mesh.vertex_count(), 4);
    assert_eq!(model.mesh.triangle_count(), 2);
    assert_eq!(model.mesh.submeshes.len(), 2);
    assert_eq!(model.mesh.submeshes[0].index_start, 0);
    assert_eq!(model.mesh.submeshes[0].index_count, 3);
    assert_eq!(model.mesh.submeshes[1].index_start, 3);
    assert_eq!(model.mesh.submeshes[1].index_count, 3);
    assert_eq!(model.mesh.indices, vec![0, 1, 2, 0, 2, 3]);
    assert!(model.source_path.ends_with("cube.obj"));
    assert_eq!(model.material_libraries.len(), 1);
    assert!(model.material_libraries[0].ends_with("cube.mtl"));
    assert_eq!(model.texture_paths.len(), 1);
    assert!(model.texture_paths[0].ends_with("external_rgb.png"));

    // OBJ texture coordinates use a bottom-left origin; the mesh stores top-left UVs.
    assert_eq!(model.mesh.vertices[0].position, Vec3::ZERO);
    assert_eq!(model.mesh.vertices[0].uv, Vec2::new(0.0, 1.0));
    assert_eq!(model.mesh.vertices[0].normal, Vec3::new(0.0, 0.0, -1.0));
    assert_eq!(model.mesh.vertices[1].position, Vec3::new(0.0, 1.0, 0.0));
    assert_eq!(model.mesh.vertices[1].uv, Vec2::new(0.0, 0.0));
    assert_eq!(model.mesh.vertices[3].position, Vec3::new(1.0, 0.0, 0.0));

    assert_eq!(model.materials.len(), 2);
    let red = &model.materials[0];
    assert_eq!(red.name, "Red");
    assert_eq!(red.shader, ShaderKind::Phong);
    assert!(approx_color(red.albedo, [1.0, 0.25, 0.25]));
    assert!(approx(red.albedo.a, 1.0));
    assert!(approx_color(red.specular_color, [0.5, 0.5, 0.5]));
    assert!(approx_color(red.emission, [0.05, 0.0, 0.0]));
    assert!(approx(red.smoothness, (30.0_f32 / 254.0).sqrt()));
    let texture = red.texture.as_ref().expect("Red must load its PNG texture");
    assert_eq!(texture.name, "external_rgb");
    assert_eq!((texture.width, texture.height), (6, 4));
    assert_eq!(texture.get_pixel(5, 3).to_rgba8(), [200, 180, 160, 255]);

    let blue = &model.materials[1];
    assert_eq!(blue.name, "Blue");
    assert_eq!(blue.shader, ShaderKind::Pbr);
    assert!(approx_color(blue.albedo, [0.2, 0.4, 1.0]));
    assert!(approx(blue.albedo.a, 0.75));
    assert!(approx(blue.metallic, 0.5));
    assert!(approx(blue.smoothness, 0.75));
    assert!(blue.texture.is_none());
}

#[test]
fn parses_negative_indices_polygons_and_colors_without_mtl() {
    let tmp = TempDir::new("obj-basic");
    let obj = tmp.path().join("colored.obj");
    fs::write(
        &obj,
        "# No material library; one colored quad.\n\
         v 0 0 0 1 0 0\n\
         v 1 0 0 0 1 0\n\
         v 1 1 0 0 0 1\n\
         v 0 1 0\n\
         f -4 -3 -2 -1\n",
    )
    .unwrap();
    let model = load_obj(&obj).unwrap();
    assert_eq!(model.materials.len(), 1);
    assert_eq!(model.materials[0].name, "Default");
    assert_eq!(model.mesh.submeshes.len(), 1);
    assert_eq!(model.mesh.submeshes[0].index_count, 6);
    assert_eq!(model.mesh.indices, vec![0, 1, 2, 0, 2, 3]);
    assert!(approx_color(model.mesh.vertices[0].color, [1.0, 0.0, 0.0]));
    assert!(approx_color(model.mesh.vertices[1].color, [0.0, 1.0, 0.0]));
    assert_eq!(model.mesh.vertices[3].color, Color::WHITE);
    // Normals were not supplied, so they are generated from the face winding.
    assert!(model.mesh.vertices[0].normal.z > 0.99);
    assert!(model.mesh.vertices[0].normal.is_finite());
}

#[test]
fn bad_file_and_missing_paths_return_errors() {
    let bad = load_obj(fixture("obj/bad.obj")).unwrap_err();
    assert!(bad.contains("bad.obj"), "{bad}");
    assert!(bad.contains("out of range"), "{bad}");

    let missing = load_obj(fixture("obj/does_not_exist.obj")).unwrap_err();
    assert!(missing.contains("cannot read OBJ file"), "{missing}");
    assert!(missing.contains("does_not_exist.obj"), "{missing}");
    assert!(load_obj("").is_err());

    let missing_texture = load_obj(fixture("obj/missing_texture.obj")).unwrap_err();
    assert!(
        missing_texture.contains("failed to load texture"),
        "{missing_texture}"
    );
    assert!(missing_texture.contains("nope.png"), "{missing_texture}");

    let tmp = TempDir::new("obj-errors");
    let garbage = tmp.path().join("garbage.obj");
    fs::write(&garbage, "this is not an obj file\n").unwrap();
    let err = load_obj(&garbage).unwrap_err();
    assert!(err.contains("contains no faces"), "{err}");

    let bad_vertex = tmp.path().join("bad_vertex.obj");
    fs::write(&bad_vertex, "v one two three\nf 1 2 3\n").unwrap();
    let err = load_obj(&bad_vertex).unwrap_err();
    assert!(err.contains("line 1"), "{err}");
    assert!(err.contains("invalid vertex position"), "{err}");

    let missing_lib = tmp.path().join("missing_lib.obj");
    fs::write(
        &missing_lib,
        "mtllib nope.mtl\nv 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n",
    )
    .unwrap();
    let err = load_obj(&missing_lib).unwrap_err();
    assert!(err.contains("cannot read material library"), "{err}");
    assert!(err.contains("nope.mtl"), "{err}");

    let missing_material = tmp.path().join("missing_material.obj");
    fs::write(
        &missing_material,
        "v 0 0 0\nv 1 0 0\nv 0 1 0\nusemtl Ghost\nf 1 2 3\n",
    )
    .unwrap();
    let err = load_obj(&missing_material).unwrap_err();
    assert!(err.contains("Ghost"), "{err}");
    assert!(err.contains("no loaded material library"), "{err}");

    // Asset path resolution accepts relative, Windows-style and absolute references.
    let base = Path::new("/tmp/project/scenes/Level.scene.json");
    assert_eq!(
        resolve_asset_path(base, "../models/Cube.obj").unwrap(),
        Path::new("/tmp/project/scenes/../models/Cube.obj")
    );
    assert_eq!(
        resolve_asset_path(base, "..\\models\\Cube.obj").unwrap(),
        Path::new("/tmp/project/scenes/../models/Cube.obj")
    );
    assert_eq!(
        resolve_asset_path(base, "/abs/Cube.obj").unwrap(),
        Path::new("/abs/Cube.obj")
    );
    assert!(resolve_asset_path(base, "   ").is_err());
    assert!(resolve_asset_path(base, "bad\0name.obj").is_err());
}

fn copy_obj_fixture_tree(root: &Path) -> PathBuf {
    let models = root.join("models");
    fs::create_dir_all(&models).unwrap();
    fs::copy(fixture("obj/cube.obj"), models.join("cube.obj")).unwrap();
    fs::copy(fixture("obj/cube.mtl"), models.join("cube.mtl")).unwrap();
    fs::copy(fixture("external_rgb.png"), root.join("external_rgb.png")).unwrap();
    models.join("cube.obj")
}

fn assert_resolved_panel(object: &crate::core::GameObject) {
    let filter = object
        .get::<MeshFilter>()
        .expect("MeshFilter must be added");
    let mesh = filter.mesh.as_ref().expect("mesh must be loaded");
    assert_eq!(mesh.triangle_count(), 2);
    assert_eq!(mesh.submeshes.len(), 2);
    let renderer = object
        .get::<MeshRenderer>()
        .expect("MeshRenderer must be added");
    assert_eq!(renderer.materials.len(), 2);
    assert_eq!(renderer.materials[0].name, "Red");
    let texture = renderer.materials[0]
        .texture
        .as_ref()
        .expect("texture must be loaded");
    assert_eq!((texture.width, texture.height), (6, 4));
    assert_eq!(renderer.materials[1].name, "Blue");
    assert!(
        object.has::<ExternalMesh>(),
        "reference stays for re-saving"
    );
}

#[test]
fn scenes_and_prefabs_resolve_relative_external_mesh_paths() {
    let tmp = TempDir::new("obj-scenes");
    copy_obj_fixture_tree(tmp.path());

    // Scene saved in a sibling folder references ../models/cube.obj (also with backslashes).
    let mut scene = Scene::new("ObjScene");
    let panel = scene.create_game_object("Panel");
    scene
        .get_mut(panel)
        .unwrap()
        .add(ExternalMesh::new("..\\models\\cube.obj"));
    let scene_path = tmp.path().join("scenes/Level.scene.json");
    save_scene(&scene, &scene_path).unwrap();

    let loaded = load_scene(&scene_path).unwrap();
    let loaded_panel = loaded.get(loaded.roots[0]).unwrap();
    assert_resolved_panel(loaded_panel);

    let loaded_via_core = Scene::load(&scene_path).unwrap();
    assert_resolved_panel(loaded_via_core.get(loaded_via_core.roots[0]).unwrap());

    // Prefab saved in its own folder references ../models/cube.obj.
    let prefab = Prefab::from_scene(&scene, panel, "PanelPrefab").unwrap();
    let prefab_path = tmp.path().join("prefabs/Panel.prefab.json");
    save_prefab(&prefab, &prefab_path).unwrap();

    let loaded_prefab = load_prefab(&prefab_path).unwrap();
    assert_resolved_panel(&loaded_prefab.objects[0]);
    let loaded_prefab_core = Prefab::load(&prefab_path).unwrap();
    assert_resolved_panel(&loaded_prefab_core.objects[0]);
    let mut target = Scene::new("Target");
    let instance = loaded_prefab.instantiate(&mut target).unwrap();
    let instance_obj = target.get(instance).unwrap();
    assert_resolved_panel(instance_obj);
    assert_eq!(
        instance_obj
            .get::<MeshFilter>()
            .unwrap()
            .mesh
            .as_ref()
            .unwrap()
            .triangle_count(),
        2
    );
}

#[test]
fn scenes_and_prefabs_fail_on_missing_external_mesh_path() {
    let tmp = TempDir::new("obj-scenes-missing");
    let mut scene = Scene::new("Missing");
    let object = scene.create_game_object("Panel");
    scene
        .get_mut(object)
        .unwrap()
        .add(ExternalMesh::new("../models/does_not_exist.obj"));
    let scene_path = tmp.path().join("scenes/Missing.scene.json");
    save_scene(&scene, &scene_path).unwrap();
    let err = load_scene(&scene_path).unwrap_err();
    assert!(err.contains("failed to resolve external mesh"), "{err}");
    assert!(err.contains("does_not_exist.obj"), "{err}");
    assert!(Scene::load(&scene_path).is_err());

    let prefab = Prefab::from_scene(&scene, object, "MissingPrefab").unwrap();
    let prefab_path = tmp.path().join("prefabs/Missing.prefab.json");
    save_prefab(&prefab, &prefab_path).unwrap();
    let err = load_prefab(&prefab_path).unwrap_err();
    assert!(err.contains("failed to resolve external mesh"), "{err}");
    assert!(err.contains("does_not_exist.obj"), "{err}");
    assert!(Prefab::load(&prefab_path).is_err());
}

#[test]
fn asset_database_resolves_and_finds_relative_paths() {
    let tmp = TempDir::new("obj-db");
    let root = tmp.path().join("assets");
    let mut db = AssetDatabase::new(&root);
    let id = db
        .create_asset_at_path("models/panel.asset.json", text_asset("panel"))
        .unwrap();
    assert_eq!(
        db.resolve_path("models/panel.asset.json").unwrap(),
        root.join("models/panel.asset.json")
    );
    assert_eq!(db.find_by_path("models/panel.asset.json").unwrap().id, id);
    assert!(db.resolve_path("models\\panel.asset.json").is_err());
    assert!(db.find_by_path("models/missing.json").is_none());
    assert!(db.resolve_path("../escape.json").is_err());
    assert!(db.resolve_path("/absolute.json").is_err());
    assert!(db.resolve_path("").is_err());
}

#[test]
fn generated_normals_are_smooth_across_uv_seams() {
    let tmp = TempDir::new("obj-seam-normals");
    let obj = tmp.path().join("seam.obj");
    fs::write(
        &obj,
        "v 0 0 0\n\
         v 1 0 0\n\
         v 0 1 0\n\
         v 0 0 1\n\
         vt 0 0\n\
         vt 1 0\n\
         vt 0 1\n\
         vt 1 1\n\
         f 1/1 2/2 3/3\n\
         f 2/4 1/3 4/2\n",
    )
    .unwrap();
    let model = load_obj(&obj).unwrap();
    assert_eq!(
        model.mesh.vertex_count(),
        6,
        "UVs split both shared positions"
    );
    let mut seam_copies = 0;
    for vertex in &model.mesh.vertices {
        if vertex.position == Vec3::ZERO {
            seam_copies += 1;
            assert!(
                vertex.normal.y > 0.7 && vertex.normal.z > 0.7,
                "shared position must average both face normals: {:?}",
                vertex.normal
            );
            assert!((vertex.normal.magnitude() - 1.0).abs() < 1e-4);
        }
    }
    assert_eq!(seam_copies, 2);
}

#[test]
fn loads_bom_and_multiple_material_libraries() {
    let tmp = TempDir::new("obj-multi-lib");
    fs::write(tmp.path().join("a.mtl"), "newmtl A\nKd 1 0 0\n").unwrap();
    fs::write(tmp.path().join("b.mtl"), "newmtl B\nKd 0 1 0\n").unwrap();
    let obj = tmp.path().join("multi.obj");
    fs::write(
        &obj,
        "\u{feff}mtllib a.mtl b.mtl\n\
         v 0 0 0\n\
         v 1 0 0\n\
         v 0 1 0\n\
         usemtl A\n\
         f 1 2 3\n\
         usemtl B\n\
         f 1 3 2\n",
    )
    .unwrap();
    let model = load_obj(&obj).unwrap();
    assert_eq!(model.material_libraries.len(), 2);
    assert!(model.material_libraries[0].ends_with("a.mtl"));
    assert!(model.material_libraries[1].ends_with("b.mtl"));
    assert_eq!(model.materials.len(), 2);
    assert_eq!(model.materials[0].name, "A");
    assert_eq!(model.materials[1].name, "B");
    assert!(approx_color(model.materials[0].albedo, [1.0, 0.0, 0.0]));
    assert!(approx_color(model.materials[1].albedo, [0.0, 1.0, 0.0]));
    assert_eq!(model.mesh.triangle_count(), 2);
}

#[test]
fn imported_obj_renders_and_samples_its_texture() {
    let model = load_obj(fixture("obj/cube.obj")).unwrap();
    assert_eq!(model.materials.len(), 2);
    let mut engine = Engine::new();
    let camera = engine.create_camera();
    engine.scene.set_position(camera, Vec3::new(0.0, 0.0, -3.0));
    engine.scene.look_at(camera, Vec3::ZERO, Vec3::UP);
    let _light = engine.create_light();

    let imported = engine.scene.create_game_object("Imported Cube");
    {
        let object = engine.scene.get_mut(imported).unwrap();
        let (mut filter, mut renderer) =
            MeshRenderer::from_mesh(model.mesh.clone(), model.materials[0].clone());
        filter.mesh = Some(model.mesh.clone());
        renderer.materials = model.materials.clone();
        object.add(filter);
        object.add(renderer);
    }

    let textured = engine.render(96, 96).unwrap();
    assert!(
        engine.last_render_stats.triangles_rasterized > 0
            && engine.last_render_stats.fragments_shaded > 0,
        "imported OBJ must rasterize: {:?}",
        engine.last_render_stats
    );
    let center = textured.pixel(48, 48);
    let corner = textured.pixel(0, 0);
    assert_ne!(center.to_rgba8(), corner.to_rgba8());

    engine
        .scene
        .get_mut(imported)
        .unwrap()
        .get_mut::<MeshRenderer>()
        .unwrap()
        .materials[0]
        .texture = None;
    let plain = engine.render(96, 96).unwrap();
    assert_ne!(
        textured.pixels, plain.pixels,
        "linked PNG texture must affect rendered pixels"
    );
}

#[test]
fn scenes_refresh_external_meshes_live_and_keep_old_components_on_error() {
    let tmp = TempDir::new("obj-refresh");
    let models = tmp.path().join("models");
    fs::create_dir_all(&models).unwrap();
    let obj = models.join("dynamic.obj");
    fs::write(&obj, "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n").unwrap();

    let mut scene = Scene::new("RefreshMeshes");
    let panel = scene.create_game_object("Panel");
    scene
        .get_mut(panel)
        .unwrap()
        .add(ExternalMesh::new("../models/dynamic.obj"));
    let scene_path = tmp.path().join("scenes/Refresh.scene.json");
    save_scene(&scene, &scene_path).unwrap();

    let mut loaded = Scene::load(&scene_path).unwrap();
    let entity = loaded.find_game_object("Panel").unwrap();
    let triangles = |scene: &Scene| {
        scene
            .get(entity)
            .unwrap()
            .get::<MeshFilter>()
            .unwrap()
            .mesh
            .as_ref()
            .unwrap()
            .triangle_count()
    };
    assert_eq!(triangles(&loaded), 1);

    // A scene with references needs a saved source path; a scene without references succeeds.
    let mut orphan = Scene::new("Orphan");
    let orphan_panel = orphan.create_game_object("Panel");
    orphan
        .get_mut(orphan_panel)
        .unwrap()
        .add(ExternalMesh::new("../models/dynamic.obj"));
    let err = orphan.refresh_external_meshes().unwrap_err();
    assert!(err.contains("no source file path"), "{err}");
    assert_eq!(Scene::new("NoMeshes").refresh_external_meshes().unwrap(), 0);

    // Updating the OBJ and refreshing updates the existing filter and renderer without reopening.
    fs::write(&obj, "v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nf 1 2 3 4\n").unwrap();
    assert_eq!(loaded.refresh_external_meshes().unwrap(), 1);
    {
        let object = loaded.get(entity).unwrap();
        assert!(object.has::<ExternalMesh>());
        let mesh = object.get::<MeshFilter>().unwrap().mesh.as_ref().unwrap();
        assert_eq!(mesh.vertex_count(), 4);
        assert_eq!(mesh.triangle_count(), 2);
        assert!(object.get::<MeshRenderer>().is_some());
    }

    // Saving keeps the reference and the next load and refresh still resolve from the scene path.
    loaded.save(&scene_path).unwrap();
    let mut reloaded = load_scene(&scene_path).unwrap();
    let reloaded_entity = reloaded.find_game_object("Panel").unwrap();
    let reloaded_triangles = |scene: &Scene| {
        scene
            .get(reloaded_entity)
            .unwrap()
            .get::<MeshFilter>()
            .unwrap()
            .mesh
            .as_ref()
            .unwrap()
            .triangle_count()
    };
    assert_eq!(reloaded_triangles(&reloaded), 2);
    assert_eq!(reloaded.refresh_external_meshes().unwrap(), 0);
    assert_eq!(reloaded_triangles(&reloaded), 2);

    // A broken model returns an error and leaves the old mesh and renderer in place.
    fs::write(&obj, "v 0 0 0\nf 1 2 3\n").unwrap();
    let err = reloaded.refresh_external_meshes().unwrap_err();
    assert!(err.contains("failed to resolve external mesh"), "{err}");
    assert!(err.contains("dynamic.obj"), "{err}");
    assert_eq!(reloaded_triangles(&reloaded), 2);
    assert!(reloaded.get(reloaded_entity).unwrap().has::<ExternalMesh>());
    assert!(reloaded.get(reloaded_entity).unwrap().has::<MeshRenderer>());

    // Explicit source paths are remembered so later no-argument refreshes work.
    fs::write(&obj, "v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nf 1 2 3 4\n").unwrap();
    assert_eq!(orphan.refresh_external_meshes_from(&scene_path).unwrap(), 1);
    let orphan_triangles = |scene: &Scene| {
        scene
            .get(orphan_panel)
            .unwrap()
            .get::<MeshFilter>()
            .unwrap()
            .mesh
            .as_ref()
            .unwrap()
            .triangle_count()
    };
    assert_eq!(orphan_triangles(&orphan), 2);
    fs::write(&obj, "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n").unwrap();
    assert_eq!(orphan.refresh_external_meshes().unwrap(), 1);
    assert_eq!(orphan_triangles(&orphan), 1);
}

#[test]
fn prefabs_refresh_external_meshes_with_change_counts_and_error_preservation() {
    let tmp = TempDir::new("obj-prefab-refresh");
    let models = tmp.path().join("models");
    fs::create_dir_all(&models).unwrap();
    let obj = models.join("dynamic.obj");
    fs::write(&obj, "v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nf 1 2 3 4\n").unwrap();

    let mut scene = Scene::new("PrefabSource");
    let root = scene.create_game_object("Panel");
    scene
        .get_mut(root)
        .unwrap()
        .add(ExternalMesh::new("../models/dynamic.obj"));
    let prefab = Prefab::from_scene(&scene, root, "PanelPrefab").unwrap();
    let prefab_path = tmp.path().join("prefabs/Panel.prefab.json");
    save_prefab(&prefab, &prefab_path).unwrap();

    let mut loaded = load_prefab(&prefab_path).unwrap();
    let triangles = |prefab: &Prefab| {
        prefab.objects[0]
            .get::<MeshFilter>()
            .unwrap()
            .mesh
            .as_ref()
            .unwrap()
            .triangle_count()
    };
    assert_eq!(triangles(&loaded), 2);
    assert_eq!(loaded.refresh_external_meshes().unwrap(), 0);

    fs::write(&obj, "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n").unwrap();
    assert_eq!(loaded.refresh_external_meshes().unwrap(), 1);
    assert_eq!(triangles(&loaded), 1);
    assert_eq!(loaded.refresh_external_meshes().unwrap(), 0);

    // A broken model keeps the old prefab mesh and renderer.
    fs::write(&obj, "v 0 0 0\nf 1 2 3\n").unwrap();
    let err = loaded.refresh_external_meshes().unwrap_err();
    assert!(err.contains("failed to resolve external mesh"), "{err}");
    assert_eq!(triangles(&loaded), 1);
    assert!(loaded.objects[0].get::<MeshRenderer>().is_some());

    // An in-memory prefab needs an explicit source path, then remembers it.
    let mut manual = prefab;
    let err = manual.refresh_external_meshes().unwrap_err();
    assert!(err.contains("prefab has no source file path"), "{err}");
    fs::write(&obj, "v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nf 1 2 3 4\n").unwrap();
    assert_eq!(
        manual.refresh_external_meshes_from(&prefab_path).unwrap(),
        1
    );
    assert_eq!(
        manual.objects[0]
            .get::<MeshFilter>()
            .unwrap()
            .mesh
            .as_ref()
            .unwrap()
            .triangle_count(),
        2
    );
    assert_eq!(manual.refresh_external_meshes().unwrap(), 0);
}
