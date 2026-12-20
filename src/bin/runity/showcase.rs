//! Showcase scene builders for the 3D, 2D tilemap and particle gallery frames.

use runity::math::*;
use runity::particles::{ColorGradient, ParticleBurst, ParticleShape, ParticleSystem};
use runity::physics::{RigidbodyConstraints, RigidbodyConstraints2D};
use runity::prelude::*;
use runity::render::{Sprite, SpriteRenderer, TonemapMode};
use runity::tilemap::{Tile, Tilemap, TilemapCollider, TilemapRenderer};
use runity::ui::TextAlignment;

fn add_mesh(
    scene: &mut Scene,
    name: &str,
    mesh: Mesh,
    material: Material,
    position: Vec3,
) -> Entity {
    let entity = scene.create_game_object(name);
    scene.set_position(entity, position);
    let (filter, renderer) = MeshRenderer::from_mesh(mesh, material);
    let obj = scene.get_mut(entity).unwrap();
    obj.add(filter);
    obj.add(renderer);
    entity
}

fn add_ui_panel(scene: &mut Scene, canvas: Entity, title: &str, subtitle: &str) {
    let panel = scene.create_child(canvas, "HUD Panel").unwrap();
    {
        let obj = scene.get_mut(panel).unwrap();
        obj.add(RectTransform::top_left(Vec2::new(360.0, 78.0), 16.0));
        obj.add(Image::colored(Color::new(0.05, 0.08, 0.13, 0.84)));
    }
    let accent = scene.create_child(panel, "Accent").unwrap();
    {
        let obj = scene.get_mut(accent).unwrap();
        obj.add(RectTransform::top_left(Vec2::new(6.0, 78.0), 0.0));
        obj.add(Image::colored(Color::from_rgb8(255, 196, 84)));
    }
    let title_entity = scene.create_child(panel, "Title").unwrap();
    {
        let obj = scene.get_mut(title_entity).unwrap();
        obj.add(
            RectTransform::top_left(Vec2::new(340.0, 26.0), 0.0)
                .with_anchored_position(Vec2::new(18.0, -10.0)),
        );
        obj.add(Text::new(title, 20.0).with_color(Color::from_rgb8(238, 244, 252)));
    }
    let subtitle_entity = scene.create_child(panel, "Subtitle").unwrap();
    {
        let obj = scene.get_mut(subtitle_entity).unwrap();
        obj.add(
            RectTransform::top_left(Vec2::new(340.0, 20.0), 0.0)
                .with_anchored_position(Vec2::new(18.0, -40.0)),
        );
        obj.add(Text::new(subtitle, 11.0).with_color(Color::from_rgb8(156, 176, 204)));
    }
}

pub(crate) fn build_showcase_3d(
    width: usize,
    height: usize,
) -> Result<(Engine, ImageBuffer), String> {
    let mut engine = Engine::new();
    engine.scene = Scene::new("Showcase3D");
    engine.ui_screen_size = Vec2::new(width as f32, height as f32);
    engine.render_settings = RenderSettings {
        shadows_enabled: true,
        shadow_map_size: 1024,
        shadow_distance: 26.0,
        exposure: 0.95,
        ambient_intensity: 0.24,
        tonemap: TonemapMode::Aces,
        gamma_correction: true,
        vignette: 0.28,
        sun_glow: 0.28,
        ..RenderSettings::default()
    };

    let camera = engine.create_camera();
    engine.scene.set_position(camera, Vec3::new(4.6, 3.4, -7.6));
    engine
        .scene
        .look_at(camera, Vec3::new(0.0, 0.95, 0.35), Vec3::UP);
    if let Some(cam) = engine
        .scene
        .get_mut(camera)
        .and_then(|o| o.get_mut::<Camera>())
    {
        cam.field_of_view = 48.0;
    }

    let sun = engine.create_light();
    engine
        .scene
        .set_euler_angles(sun, Vec3::new(50.0, 160.0, 0.0));
    if let Some(light) = engine.scene.get_mut(sun).and_then(|o| o.get_mut::<Light>()) {
        light.color = Color::from_rgb8(255, 240, 214);
        light.intensity = 2.9;
        light.shadows = true;
    }
    let fill = engine.scene.create_game_object("Fill Light");
    engine.scene.set_position(fill, Vec3::new(-4.5, 3.2, -2.5));
    engine
        .scene
        .look_at(fill, Vec3::new(0.0, 0.8, 0.0), Vec3::UP);
    engine.scene.get_mut(fill).unwrap().add(Light::point(
        Color::from_rgb8(110, 165, 255),
        16.0,
        15.0,
    ));

    // Checker ground with collision.
    let checker = Texture2D::checker(
        "showcase_ground",
        64,
        8,
        Color::from_rgb8(206, 212, 224),
        Color::from_rgb8(148, 158, 176),
    );
    let mut ground_mesh = Mesh::plane(20.0, 20.0, 1, 1);
    for v in &mut ground_mesh.vertices {
        v.uv = v.uv * 10.0;
    }
    let ground = add_mesh(
        &mut engine.scene,
        "Ground",
        ground_mesh,
        Material::pbr(Color::WHITE, 0.0, 0.28).with_texture(checker),
        Vec3::ZERO,
    );
    engine.scene.get_mut(ground).unwrap().add(Collider::plane());

    // Dynamic hero cube.
    let hero = add_mesh(
        &mut engine.scene,
        "Hero Cube",
        Mesh::box_mesh(Vec3::new(1.4, 1.4, 1.4)),
        Material::pbr(Color::from_rgb8(222, 68, 54), 0.15, 0.58),
        Vec3::new(-0.35, 1.6, 0.1),
    );
    engine
        .scene
        .set_euler_angles(hero, Vec3::new(0.0, 24.0, 0.0));
    {
        let obj = engine.scene.get_mut(hero).unwrap();
        obj.add(Rigidbody::dynamic(1.2));
        obj.add(Collider::box_collider(Vec3::new(1.4, 1.4, 1.4)));
    }

    // Dynamic chrome ball.
    let orb = add_mesh(
        &mut engine.scene,
        "Chrome Orb",
        Mesh::sphere(0.58),
        Material::pbr(Color::from_rgb8(64, 184, 236), 0.85, 0.92),
        Vec3::new(1.65, 1.9, 0.55),
    );
    {
        let obj = engine.scene.get_mut(orb).unwrap();
        obj.add(Rigidbody::dynamic(1.0).with_velocity(Vec3::new(-0.6, 0.0, 0.0)));
        obj.add(Collider::sphere(0.58).with_bounciness(0.35));
    }

    // Gold torus (static by having no rigidbody).
    add_mesh(
        &mut engine.scene,
        "Gold Torus",
        Mesh::torus(0.62, 0.22, 28, 14),
        Material::pbr(Color::from_rgb8(255, 194, 66), 0.92, 0.82),
        Vec3::new(-2.05, 0.46, 0.65),
    );

    // Toon capsule physics body.
    let capsule = add_mesh(
        &mut engine.scene,
        "Toon Capsule",
        Mesh::capsule(0.34, 1.5, 12, 16),
        Material::toon(Color::from_rgb8(118, 220, 122)),
        Vec3::new(3.25, 1.2, 0.55),
    );
    engine
        .scene
        .set_euler_angles(capsule, Vec3::new(0.0, 0.0, 18.0));
    {
        let obj = engine.scene.get_mut(capsule).unwrap();
        obj.add(Rigidbody::dynamic(1.0).with_constraints(RigidbodyConstraints::freeze_rotation()));
        obj.add(Collider::capsule(0.34, 1.5));
    }

    // Static accents.
    add_mesh(
        &mut engine.scene,
        "Purple Cone",
        Mesh::cone(0.5, 1.2, 22),
        Material::phong(Color::from_rgb8(168, 118, 240)),
        Vec3::new(-0.75, 0.6, -1.55),
    );
    add_mesh(
        &mut engine.scene,
        "Amber Cylinder",
        Mesh::cylinder(0.3, 1.8, 22),
        Material::lambert(Color::from_rgb8(242, 172, 72)),
        Vec3::new(2.85, 0.9, -0.45),
    );
    add_mesh(
        &mut engine.scene,
        "Emerald Donut",
        Mesh::torus(0.42, 0.16, 24, 12),
        Material::pbr(Color::from_rgb8(64, 198, 148), 0.55, 0.7),
        Vec3::new(2.55, 0.32, 1.35),
    );

    // Let the physics settle before rendering.
    engine.run_for(1.15, 1.0 / 60.0);

    // UI HUD layer.
    let canvas = engine.scene.create_game_object("HUD Canvas");
    engine.scene.get_mut(canvas).unwrap().add(Canvas::new());
    add_ui_panel(
        &mut engine.scene,
        canvas,
        "RUNITY // 3D SHOWCASE",
        "PBR - SHADOWS - PHYSICS - UI OVERLAY",
    );
    let footer = engine.scene.create_child(canvas, "Footer").unwrap();
    {
        let obj = engine.scene.get_mut(footer).unwrap();
        obj.add(RectTransform::bottom_right(Vec2::new(292.0, 26.0), 16.0));
        obj.add(Image::colored(Color::new(0.05, 0.08, 0.13, 0.78)));
    }
    let footer_text = engine.scene.create_child(footer, "Footer Text").unwrap();
    {
        let obj = engine.scene.get_mut(footer_text).unwrap();
        obj.add(RectTransform::stretch_full());
        obj.add(
            Text::new("RUST ENGINE - CPU RASTER - SHADOWS", 10.0)
                .with_color(Color::from_rgb8(214, 226, 242))
                .with_alignment(TextAlignment::MiddleRight),
        );
    }

    let image = engine.render(width, height)?;
    Ok((engine, image))
}

fn hero_texture() -> (Texture2D, Sprite) {
    let tex = Texture2D::from_fn("hero_sprite", 20, 24, |x, y| {
        let fx = x as f32;
        let fy = y as f32;
        // Rounded body silhouette.
        if (x == 0 || x == 19) && (y < 3 || y > 20) {
            return Color::new(0.0, 0.0, 0.0, 0.0);
        }
        if y < 7 && x >= 4 && x <= 15 {
            // Visor band.
            return Color::from_rgb8(110, 226, 255);
        }
        if y < 3 || y > 20 {
            return Color::from_rgb8(150, 52, 36);
        }
        if x >= 8 && x <= 11 && y >= 11 && y <= 16 {
            return Color::from_rgb8(255, 214, 120);
        }
        let _ = (fx, fy);
        Color::from_rgb8(238, 110, 62)
    });
    let mut sprite = Sprite::new(tex.clone());
    sprite.pixels_per_unit = 22.0;
    (tex, sprite)
}

pub(crate) fn build_showcase_2d(
    width: usize,
    height: usize,
) -> Result<(Engine, ImageBuffer), String> {
    let mut engine = Engine::new();
    engine.scene = Scene::new("Showcase2D");
    engine.ui_screen_size = Vec2::new(width as f32, height as f32);
    engine.render_settings = RenderSettings {
        shadows_enabled: false,
        tonemap: TonemapMode::None,
        gamma_correction: false,
        vignette: 0.0,
        sun_glow: 0.0,
        ..RenderSettings::default()
    };

    let camera = engine.create_camera();
    engine
        .scene
        .set_position(camera, Vec3::new(4.5, 3.0, -10.0));
    if let Some(cam) = engine
        .scene
        .get_mut(camera)
        .and_then(|o| o.get_mut::<Camera>())
    {
        *cam = Camera::default_2d();
        cam.orthographic_size = 5.6;
        cam.clear_color = Color::from_rgb8(18, 26, 42);
    }

    let map_entity = engine.scene.create_game_object("World Tilemap");
    let mut map = Tilemap::with_cell_size(1.0);
    // Ground layers.
    for x in -6i32..=15 {
        let even = x.rem_euclid(2) == 0;
        let grass = if even {
            Color::from_rgb8(76, 170, 92)
        } else {
            Color::from_rgb8(66, 154, 82)
        };
        map.set_tile((x, 0), Tile::solid(grass));
        let dirt_top = if even {
            Color::from_rgb8(132, 92, 60)
        } else {
            Color::from_rgb8(122, 84, 54)
        };
        map.set_tile((x, -1), Tile::solid(dirt_top));
        map.set_tile((x, -2), Tile::solid(Color::from_rgb8(96, 66, 46)));
        // Grass blade highlight on top edge.
        if even {
            if let Some(tile) = map.get_tile_mut((x, 0)) {
                tile.color = Color::from_rgb8(92, 190, 104);
            }
        }
    }
    // Floating brick platforms.
    for x in 5..=8 {
        map.set_tile((x, 3), Tile::solid(Color::from_rgb8(156, 160, 178)));
        map.set_tile((x, 4), Tile::solid(Color::from_rgb8(142, 146, 164)));
    }
    for x in 10..=12 {
        map.set_tile((x, 5), Tile::solid(Color::from_rgb8(156, 160, 178)));
    }
    // Decorative coin row (non-solid).
    for (i, x) in (5..=9).enumerate() {
        let color = if i % 2 == 0 {
            Color::from_rgb8(250, 204, 64)
        } else {
            Color::from_rgb8(244, 184, 48)
        };
        map.set_tile((x, 6), Tile::colored(color));
    }
    // A pool of water below.
    for x in 10..=15 {
        map.set_tile((x, -1), Tile::colored(Color::from_rgb8(48, 118, 190)));
        map.set_tile((x, -2), Tile::colored(Color::from_rgb8(38, 96, 164)));
    }
    engine.scene.get_mut(map_entity).unwrap().add(map);
    engine
        .scene
        .get_mut(map_entity)
        .unwrap()
        .add(TilemapRenderer::default());
    engine
        .scene
        .get_mut(map_entity)
        .unwrap()
        .add(TilemapCollider::new());

    // Dynamic sprite player (2D physics).
    let player = engine.scene.create_game_object("Player");
    engine.scene.set_position(player, Vec3::new(3.0, 6.2, 0.0));
    let (_, sprite) = hero_texture();
    {
        let obj = engine.scene.get_mut(player).unwrap();
        let mut renderer = SpriteRenderer::new(sprite);
        renderer.billboard = false;
        obj.add(renderer);
        let mut body = Rigidbody2D::dynamic(1.0);
        body.constraints = RigidbodyConstraints2D::freeze_rotation();
        obj.add(body);
        obj.add(Collider2D::box_collider(Vec2::new(0.8, 1.0)).with_friction(0.6));
    }
    engine.run_for(1.2, 1.0 / 60.0);
    let player_pos = engine.scene.position(player);

    // UI overlay.
    let canvas = engine.scene.create_game_object("HUD Canvas");
    engine.scene.get_mut(canvas).unwrap().add(Canvas::new());
    add_ui_panel(
        &mut engine.scene,
        canvas,
        "RUNITY // 2D TILEMAP",
        "TILES - SPRITES - 2D PHYSICS - HUD",
    );
    let hint = engine.scene.create_child(canvas, "Hint").unwrap();
    {
        let obj = engine.scene.get_mut(hint).unwrap();
        obj.add(
            RectTransform::bottom_left(Vec2::new(300.0, 20.0), 16.0)
                .with_anchored_position(Vec2::new(16.0, 16.0)),
        );
        obj.add(
            Text::new("RIGIDBODY2D LANDED ON SOLID TILES", 10.0)
                .with_color(Color::from_rgb8(190, 206, 226)),
        );
    }

    let image = engine.render(width, height)?;
    let _ = player_pos;
    Ok((engine, image))
}

pub(crate) fn build_showcase_particles(
    width: usize,
    height: usize,
) -> Result<(Engine, ImageBuffer, usize), String> {
    let mut engine = Engine::new();
    engine.scene = Scene::new("ShowcaseParticles");
    engine.ui_screen_size = Vec2::new(width as f32, height as f32);
    engine.render_settings = RenderSettings {
        shadows_enabled: true,
        shadow_map_size: 512,
        exposure: 1.0,
        tonemap: TonemapMode::Aces,
        gamma_correction: true,
        vignette: 0.3,
        sun_glow: 0.45,
        ..RenderSettings::default()
    };
    let camera = engine.create_camera();
    engine.scene.set_position(camera, Vec3::new(0.0, 2.6, -9.5));
    engine
        .scene
        .look_at(camera, Vec3::new(0.0, 2.4, 0.0), Vec3::UP);
    if let Some(cam) = engine
        .scene
        .get_mut(camera)
        .and_then(|o| o.get_mut::<Camera>())
    {
        cam.field_of_view = 52.0;
    }
    let sun = engine.create_light();
    engine
        .scene
        .set_euler_angles(sun, Vec3::new(48.0, 150.0, 0.0));
    if let Some(light) = engine.scene.get_mut(sun).and_then(|o| o.get_mut::<Light>()) {
        light.intensity = 2.2;
        light.color = Color::from_rgb8(255, 236, 208);
        light.shadows = true;
    }
    let checker = Texture2D::checker(
        "floor",
        64,
        8,
        Color::from_rgb8(70, 82, 108),
        Color::from_rgb8(44, 54, 74),
    );
    let mut plane = Mesh::plane(18.0, 18.0, 1, 1);
    for v in &mut plane.vertices {
        v.uv = v.uv * 9.0;
    }
    add_mesh(
        &mut engine.scene,
        "Floor",
        plane,
        Material::pbr(Color::WHITE, 0.1, 0.35).with_texture(checker),
        Vec3::new(0.0, 0.0, 0.0),
    );
    add_mesh(
        &mut engine.scene,
        "Pedestal",
        Mesh::cylinder(0.7, 0.25, 28),
        Material::pbr(Color::from_rgb8(90, 100, 130), 0.5, 0.6),
        Vec3::new(0.0, 0.125, 0.0),
    );

    let emitter = engine.scene.create_game_object("Firework Fountain");
    engine.scene.set_position(emitter, Vec3::new(0.0, 1.3, 0.0));
    let mut ps = ParticleSystem::default();
    ps.max_particles = 900;
    ps.looping = true;
    ps.duration = 2.4;
    ps.play_on_awake = true;
    ps.emission_rate = 120.0;
    ps.bursts = vec![
        ParticleBurst::new(0.0, 160),
        ParticleBurst::new(0.55, 90),
        ParticleBurst::new(1.2, 120),
    ];
    ps.start_lifetime = 1.45;
    ps.start_speed = 4.2;
    ps.start_size = 0.19;
    ps.start_color = Color::from_rgb8(255, 186, 84);
    ps.gravity_modifier = 1.0;
    ps.shape = ParticleShape::sphere(0.16);
    ps.color_over_lifetime = ColorGradient::two(
        Color::new(1.0, 0.78, 0.36, 1.0),
        Color::new(0.36, 0.56, 1.0, 0.0),
    );
    ps.seed = 0xC0FF_EE12_3456_789A;
    engine.scene.get_mut(emitter).unwrap().add(ps);
    engine.run_for(0.86, 1.0 / 60.0);
    let count = engine
        .scene
        .get(emitter)
        .and_then(|o| o.get::<ParticleSystem>())
        .map(|p| p.particles.len())
        .unwrap_or(0);

    let canvas = engine.scene.create_game_object("HUD Canvas");
    engine.scene.get_mut(canvas).unwrap().add(Canvas::new());
    add_ui_panel(
        &mut engine.scene,
        canvas,
        "RUNITY // PARTICLES",
        "SEEDED BURSTS - GRADIENTS - BILLBOARDS",
    );
    let image = engine.render(width, height)?;
    Ok((engine, image, count))
}
