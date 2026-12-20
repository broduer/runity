//! Project scaffolding commands (`new`) and starter scene templates.

use std::fs;
use std::path::PathBuf;

use runity::assets::{Asset, AssetDatabase, ProjectSettings};
use runity::math::*;
use runity::physics::RigidbodyConstraints2D;
use runity::prelude::*;
use runity::render::{Sprite, SpriteRenderer};
use runity::tilemap::{Tile, Tilemap, TilemapCollider, TilemapRenderer};

use crate::cli::{flag_value, positional};

fn template_scene(template: &str) -> Scene {
    let mut scene = Scene::new("Main");
    match template {
        "2d" => {
            let cam = scene.create_game_object("Main Camera");
            scene.set_position(cam, Vec3::new(4.5, 3.0, -10.0));
            let mut camera = Camera::default_2d();
            camera.orthographic_size = 5.5;
            camera.clear_color = Color::from_rgb8(20, 28, 44);
            scene.get_mut(cam).unwrap().add(camera);

            let map_entity = scene.create_game_object("Tilemap");
            let mut map = Tilemap::with_cell_size(1.0);
            for x in -5i32..=14 {
                let grass = if x.rem_euclid(2) == 0 {
                    Color::from_rgb8(72, 162, 86)
                } else {
                    Color::from_rgb8(64, 148, 78)
                };
                map.set_tile((x, 0), Tile::solid(grass));
                map.set_tile((x, -1), Tile::solid(Color::from_rgb8(122, 86, 56)));
            }
            for x in 5..=7 {
                map.set_tile((x, 3), Tile::solid(Color::from_rgb8(150, 152, 166)));
            }
            scene.get_mut(map_entity).unwrap().add(map);
            scene
                .get_mut(map_entity)
                .unwrap()
                .add(TilemapRenderer::default());
            scene
                .get_mut(map_entity)
                .unwrap()
                .add(TilemapCollider::new());

            let player = scene.create_game_object("Player");
            scene.set_position(player, Vec3::new(2.5, 2.0, 0.0));
            let tex = Texture2D::new("player", 16, 16, Color::from_rgb8(240, 120, 60));
            let sprite = Sprite::new(tex);
            let obj = scene.get_mut(player).unwrap();
            obj.add(SpriteRenderer::new(sprite));
            let mut body = Rigidbody2D::dynamic(1.0);
            body.constraints = RigidbodyConstraints2D::freeze_rotation();
            obj.add(body);
            obj.add(Collider2D::box_collider(Vec2::new(0.8, 0.8)));
        }
        "empty" => {
            scene.create_game_object("Camera");
            let cam = scene.roots[0];
            scene.get_mut(cam).unwrap().add(Camera::default());
            let light = scene.create_game_object("Directional Light");
            scene.set_euler_angles(light, Vec3::new(50.0, -30.0, 0.0));
            scene
                .get_mut(light)
                .unwrap()
                .add(Light::directional(Color::WHITE, 1.0).with_shadows(true));
        }
        _ => {
            let cam = scene.create_game_object("Main Camera");
            scene.set_position(cam, Vec3::new(4.5, 3.6, -7.5));
            scene.look_at(cam, Vec3::new(0.0, 0.7, 0.0), Vec3::UP);
            let mut camera = Camera::default();
            camera.field_of_view = 50.0;
            scene.get_mut(cam).unwrap().add(camera);

            let light = scene.create_game_object("Directional Light");
            scene.set_euler_angles(light, Vec3::new(50.0, 160.0, 0.0));
            scene
                .get_mut(light)
                .unwrap()
                .add(Light::directional(Color::from_rgb8(255, 242, 220), 2.6).with_shadows(true));

            let ground = scene.create_game_object("Ground");
            let checker = Texture2D::checker(
                "ground",
                64,
                8,
                Color::from_rgb8(205, 210, 220),
                Color::from_rgb8(150, 160, 178),
            );
            let mut plane = Mesh::plane(16.0, 16.0, 1, 1);
            for v in &mut plane.vertices {
                v.uv = v.uv * 8.0;
            }
            let (filter, renderer) = MeshRenderer::from_mesh(
                plane,
                Material::pbr(Color::WHITE, 0.0, 0.25).with_texture(checker),
            );
            let obj = scene.get_mut(ground).unwrap();
            obj.add(filter);
            obj.add(renderer);
            obj.add(Collider::plane());

            let hero = scene.create_game_object("Hero");
            scene.set_position(hero, Vec3::new(0.0, 0.7, 0.0));
            let (filter, renderer) = MeshRenderer::from_mesh(
                Mesh::box_mesh(Vec3::new(1.3, 1.3, 1.3)),
                Material::pbr(Color::from_rgb8(220, 74, 58), 0.15, 0.55),
            );
            let obj = scene.get_mut(hero).unwrap();
            obj.add(filter);
            obj.add(renderer);
            obj.add(Rigidbody::dynamic(1.0));
            obj.add(Collider::box_collider(Vec3::new(1.3, 1.3, 1.3)));

            let orb = scene.create_game_object("Orb");
            scene.set_position(orb, Vec3::new(-1.6, 0.6, 0.6));
            let (filter, renderer) = MeshRenderer::from_mesh(
                Mesh::sphere(0.55),
                Material::pbr(Color::from_rgb8(60, 190, 235), 0.85, 0.92),
            );
            let obj = scene.get_mut(orb).unwrap();
            obj.add(filter);
            obj.add(renderer);
            obj.add(Rigidbody::dynamic(1.0));
            obj.add(Collider::sphere(0.55));
        }
    }
    scene
}

pub(crate) fn cmd_new(args: &[String]) -> Result<(), String> {
    let Some(dir) = positional(args, &["--template"]) else {
        return Err("usage: runity new <dir> [--template 3d|2d|empty]".to_string());
    };
    let template = flag_value(args, "--template").unwrap_or_else(|| "3d".to_string());
    let template = template.to_ascii_lowercase();
    if !["3d", "2d", "empty"].contains(&template.as_str()) {
        return Err(format!(
            "unknown template '{template}': use 3d, 2d or empty"
        ));
    }
    let dir = PathBuf::from(&dir);
    if dir.exists() {
        let empty = fs::read_dir(&dir)
            .map(|mut it| it.next().is_none())
            .unwrap_or(false);
        if !empty {
            return Err(format!(
                "directory '{}' already exists and is not empty",
                dir.display()
            ));
        }
    }
    fs::create_dir_all(dir.join("Scenes"))
        .map_err(|e| format!("cannot create project directory: {e}"))?;
    fs::create_dir_all(dir.join("Assets"))
        .map_err(|e| format!("cannot create Assets directory: {e}"))?;

    let name = dir
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("RunityProject");
    let mut settings = ProjectSettings::new(name, &template)?;
    settings.default_scene = "Scenes/Main.runity.json".to_string();
    settings.save(dir.join("project.json"))?;

    let default_scene = "Scenes/Main.runity.json";
    let scene = template_scene(&template);
    scene
        .save(dir.join(default_scene))
        .map_err(|e| format!("cannot save starter scene: {e}"))?;

    let mut assets = AssetDatabase::new(dir.join("Assets"));
    assets.create_asset("MainScene", Asset::Scene(scene));
    assets.save(dir.join("Assets/assets.json"))?;

    println!(
        "Created Runity project '{name}' ({template} template) in {}",
        dir.display()
    );
    println!("  project.json");
    println!("  {default_scene}");
    println!("  Assets/assets.json");
    println!("Next:");
    println!(
        "  runity run {} --frames 60 --render preview.png",
        dir.display()
    );
    println!("  runity edit {}", dir.join(default_scene).display());
    Ok(())
}
