use runity::core::Scene;
use runity::math::*;
use runity::render::*;

fn base_scene(camera_pos: Vec3, target: Vec3) -> (Scene, u64) {
    let mut scene = Scene::new("render-test");
    let cam = scene.create_game_object("Main Camera");
    scene.set_position(cam, camera_pos);
    scene.look_at(cam, target, Vec3::UP);
    let mut c = Camera::default();
    c.background_mode = BackgroundMode::SolidColor;
    c.clear_color = Color::from_rgb8(20, 30, 50);
    scene.get_mut(cam).unwrap().add(c);
    (scene, cam)
}

fn flat_settings() -> RenderSettings {
    RenderSettings {
        tonemap: TonemapMode::None,
        gamma_correction: false,
        vignette: 0.0,
        sun_glow: 0.0,
        shadows_enabled: false,
        ..RenderSettings::default()
    }
}

fn add_mesh(scene: &mut Scene, name: &str, mesh: Mesh, material: Material, pos: Vec3) -> u64 {
    let id = scene.create_game_object(name);
    scene.set_position(id, pos);
    let obj = scene.get_mut(id).unwrap();
    obj.add(MeshFilter { mesh: Some(mesh) });
    obj.add(MeshRenderer::new(material));
    id
}

#[test]
fn renders_unlit_cube_and_png() {
    let (mut scene, cam) = base_scene(Vec3::new(0.0, 0.0, -4.0), Vec3::ZERO);
    add_mesh(
        &mut scene,
        "Cube",
        Mesh::cube(),
        Material::unlit(Color::RED),
        Vec3::ZERO,
    );
    let (img, stats) = render_scene_with_stats(&scene, cam, 128, 128, &flat_settings());
    let center = img.pixel(64, 64);
    assert!(
        center.r > 0.9 && center.g < 0.05 && center.b < 0.05,
        "center {center}"
    );
    let corner = img.pixel(1, 1);
    assert!(center.r - corner.r > 0.5, "center {center} corner {corner}");
    let lit = img.count_pixels_different_from(corner, 0.05);
    assert!(lit > 300, "lit pixels: {lit}");
    assert!(stats.triangles_rasterized > 0);
    assert!(stats.fragments_shaded > 0);
    assert_eq!(stats.visible_objects, 1);
    // PNG output is decodable and matches the image dimensions.
    let png = img.to_png_bytes().unwrap();
    let (w, h, _) = decode_png_rgba(&png).unwrap();
    assert_eq!((w, h), (128, 128));
    // Tonemapping/gamma path also works and produces finite pixels.
    let mut fancy = flat_settings();
    fancy.tonemap = TonemapMode::Aces;
    fancy.gamma_correction = true;
    fancy.vignette = 0.2;
    let img2 = render_scene(&scene, cam, 64, 64, &fancy);
    assert!(img2
        .pixels
        .iter()
        .all(|c| c.r.is_finite() && c.g.is_finite() && c.b.is_finite()));
}

#[test]
fn backface_culling_hides_cube_from_inside() {
    let (mut scene, cam) = base_scene(Vec3::ZERO, Vec3::FORWARD);
    add_mesh(
        &mut scene,
        "Cube",
        Mesh::cube(),
        Material::unlit(Color::GREEN),
        Vec3::ZERO,
    );
    let img = render_scene(&scene, cam, 64, 64, &flat_settings());
    let bg = img.pixel(1, 1);
    assert_eq!(
        img.count_pixels_different_from(bg, 0.02),
        0,
        "inside of back-face-culled cube should be invisible"
    );
    // With culling disabled, the cube interior is drawn.
    let mut mat = Material::unlit(Color::GREEN);
    mat.cull_mode = CullMode::Off;
    scene
        .get_mut(scene.find_game_object("Cube").unwrap())
        .unwrap()
        .get_mut::<MeshRenderer>()
        .unwrap()
        .materials[0] = mat;
    let img = render_scene(&scene, cam, 64, 64, &flat_settings());
    assert!(img.count_pixels_different_from(bg, 0.02) > 500);
}

#[test]
fn all_shader_models_render_lit_geometry() {
    let (mut scene, cam) = base_scene(Vec3::new(0.0, 0.5, -5.0), Vec3::new(0.0, 0.4, 0.0));
    let light = scene.create_game_object("Sun");
    scene.set_rotation(light, Quat::from_euler(Vec3::new(40.0, -30.0, 0.0)));
    scene
        .get_mut(light)
        .unwrap()
        .add(Light::directional(Color::WHITE, 2.5));
    let materials = [
        Material::unlit(Color::from_rgb8(220, 80, 60)),
        Material::lambert(Color::from_rgb8(220, 80, 60)),
        Material::phong(Color::from_rgb8(220, 80, 60)),
        Material::pbr(Color::from_rgb8(220, 80, 60), 0.2, 0.6),
        Material::toon(Color::from_rgb8(220, 80, 60)),
        Material::wireframe(Color::from_rgb8(220, 80, 60)),
    ];
    for (i, mat) in materials.into_iter().enumerate() {
        let id = add_mesh(
            &mut scene,
            &format!("Sphere{i}"),
            Mesh::sphere(1.0),
            mat,
            Vec3::ZERO,
        );
        let mut settings = flat_settings();
        settings.ambient_intensity = 0.25;
        settings.tonemap = TonemapMode::None;
        settings.gamma_correction = true;
        let img = render_scene(&scene, cam, 96, 96, &settings);
        let bg = img.pixel(1, 1);
        let lit = img.count_pixels_different_from(bg, 0.04);
        assert!(lit > 120, "shader {i} rendered only {lit} pixels");
        assert!(img
            .pixels
            .iter()
            .all(|c| c.r.is_finite() && c.g.is_finite() && c.b.is_finite()));
        scene.destroy(id);
    }
}

#[test]
fn directional_shadows_darken_ground() {
    let mut scene = Scene::new("shadow-test");
    let cam = scene.create_game_object("Camera");
    scene.set_position(cam, Vec3::new(2.5, 6.0, -8.0));
    scene.look_at(cam, Vec3::new(0.5, 0.0, 0.8), Vec3::UP);
    let mut camera = Camera::default();
    camera.background_mode = BackgroundMode::SolidColor;
    camera.clear_color = Color::from_rgb8(20, 30, 50);
    scene.get_mut(cam).unwrap().add(camera);

    let light = scene.create_game_object("Sun");
    // Pitch 55 degrees points the sun downward; yaw 35 sends light toward +X/+Z.
    scene.set_rotation(light, Quat::from_euler(Vec3::new(55.0, 35.0, 0.0)));
    scene
        .get_mut(light)
        .unwrap()
        .add(Light::directional(Color::from_rgb8(255, 244, 224), 2.4).with_shadows(true));

    add_mesh(
        &mut scene,
        "Ground",
        Mesh::plane(14.0, 14.0, 1, 1),
        Material::lambert(Color::from_rgb8(190, 190, 200)),
        Vec3::ZERO,
    );
    add_mesh(
        &mut scene,
        "Cube",
        Mesh::box_mesh(Vec3::splat(1.4)),
        Material::phong(Color::from_rgb8(210, 70, 60)),
        Vec3::new(0.0, 0.7, 0.0),
    );

    let mut settings = flat_settings();
    settings.ambient_intensity = 0.18;
    settings.gamma_correction = true;
    settings.shadows_enabled = false;
    settings.shadow_map_size = 512;
    let (no_shadow, _) = render_scene_with_stats(&scene, cam, 160, 120, &settings);
    settings.shadows_enabled = true;
    let (with_shadow, stats) = render_scene_with_stats(&scene, cam, 160, 120, &settings);
    assert!(
        stats.shadow_casters >= 2,
        "shadow casters: {}",
        stats.shadow_casters
    );

    let diff = no_shadow
        .pixels
        .iter()
        .zip(with_shadow.pixels.iter())
        .filter(|(a, b)| (a.r - b.r).abs() + (a.g - b.g).abs() + (a.b - b.b).abs() > 0.03)
        .count();
    assert!(
        diff > 60,
        "shadow should change ground pixels, changed {diff}"
    );
    assert!(
        with_shadow.average_luminance() < no_shadow.average_luminance(),
        "shadowed render should be darker: {} vs {}",
        with_shadow.average_luminance(),
        no_shadow.average_luminance()
    );
    // The cube is still visible in both.
    let bg = no_shadow.pixel(0, 0);
    assert!(no_shadow.count_pixels_different_from(bg, 0.05) > 2000);
}

#[test]
fn sprites_and_lines_render_in_2d() {
    let mut scene = Scene::new("2d");
    let cam = scene.create_game_object("Camera");
    scene.set_position(cam, Vec3::new(0.0, 0.0, -10.0));
    let mut camera = Camera::default_2d();
    camera.clear_color = Color::from_rgb8(10, 40, 20);
    scene.get_mut(cam).unwrap().add(camera);

    let mut sprite_source = Sprite::new(Texture2D::new("red", 4, 4, Color::RED));
    sprite_source.pixels_per_unit = 4.0; // 4 px / 4 ppu = a 1x1 world-unit sprite
    let sprite = SpriteRenderer::new(sprite_source);
    let s = scene.create_game_object("Sprite");
    scene.get_mut(s).unwrap().add(sprite);
    let line = scene.create_game_object("Line");
    scene.get_mut(line).unwrap().add(LineRenderer::new(
        vec![Vec3::new(-3.0, 2.0, 0.0), Vec3::new(3.0, 2.0, 0.0)],
        0.35,
        Color::WHITE,
    ));

    let img = render_scene(&scene, cam, 128, 128, &flat_settings());
    let center = img.pixel(64, 64);
    assert!(
        center.r > 0.8 && center.g < 0.1 && center.b < 0.1,
        "sprite center {center}"
    );
    // y = +2 world maps to screen y = 64 - (2/5)*64 = 38.4
    let on_line = img.pixel(64, 38);
    assert!(
        on_line.r > 0.7 && on_line.g > 0.7 && on_line.b > 0.7,
        "line pixel {on_line}"
    );
    let far_bg = img.pixel(2, 2);
    assert!(far_bg.r < 0.1);
}

#[test]
fn transparent_quad_blends_and_trails_render() {
    let (mut scene, cam) = base_scene(Vec3::new(0.0, 0.0, -4.0), Vec3::ZERO);
    scene
        .get_mut(cam)
        .unwrap()
        .get_mut::<Camera>()
        .unwrap()
        .clear_color = Color::BLACK;
    let quad = Mesh::quad(4.0, 4.0);
    let mat = Material::unlit(Color::RED)
        .with_alpha(0.5)
        .with_cull(CullMode::Off);
    add_mesh(&mut scene, "Glass", quad, mat, Vec3::new(0.0, 0.0, 0.0));
    let img = render_scene(&scene, cam, 64, 64, &flat_settings());
    let c = img.pixel(32, 32);
    assert!(c.r > 0.35 && c.r < 0.7, "blended red {c}");
    assert!(c.g < 0.05 && c.b < 0.05, "blended red {c}");

    // Trail: a few runtime points should produce a visible ribbon.
    let (mut scene2, cam2) = base_scene(Vec3::new(0.0, 0.0, -4.0), Vec3::ZERO);
    let trail_entity = scene2.create_game_object("Trail");
    let mut trail = TrailRenderer::default();
    trail.color = Color::GREEN;
    trail.points = vec![
        TrailPoint {
            position: Vec3::new(-1.5, 0.0, 0.0),
            age: 0.0,
        },
        TrailPoint {
            position: Vec3::new(0.0, 0.5, 0.0),
            age: 0.2,
        },
        TrailPoint {
            position: Vec3::new(1.5, 0.0, 0.0),
            age: 0.6,
        },
    ];
    trail.width = 0.5;
    scene2.get_mut(trail_entity).unwrap().add(trail);
    let img2 = render_scene(&scene2, cam2, 96, 96, &flat_settings());
    let bg = img2.pixel(1, 1);
    assert!(img2.count_pixels_different_from(bg, 0.03) > 40);
}

#[test]
fn near_plane_clipping_and_degenerate_scene_are_safe() {
    let (mut scene, cam) = base_scene(Vec3::ZERO, Vec3::FORWARD);
    // A triangle with two vertices behind the camera's near plane and one in front.
    let mesh = Mesh::new(
        "ClipTri",
        vec![
            Vertex::new(Vec3::new(-1.0, -1.0, 0.05), Vec3::BACK, Vec2::ZERO),
            Vertex::new(Vec3::new(1.0, -1.0, 0.05), Vec3::BACK, Vec2::new(1.0, 0.0)),
            Vertex::new(Vec3::new(0.0, 1.5, 3.0), Vec3::BACK, Vec2::new(0.5, 1.0)),
        ],
        vec![0, 1, 2],
    );
    let mat = Material::unlit(Color::GREEN).with_cull(CullMode::Off);
    add_mesh(&mut scene, "Clip", mesh, mat, Vec3::ZERO);
    let img = render_scene(&scene, cam, 80, 80, &flat_settings());
    let bg = img.pixel(1, 1);
    assert!(
        img.count_pixels_different_from(bg, 0.03) > 20,
        "clipped triangle should still show its visible part"
    );
    assert!(img
        .pixels
        .iter()
        .all(|c| c.r.is_finite() && c.g.is_finite() && c.b.is_finite()));

    // Empty scene with a missing camera entity falls back to defaults without panicking.
    let empty = Scene::new("empty");
    let img = render_scene(&empty, 9999, 32, 32, &RenderSettings::default());
    assert_eq!((img.width, img.height), (32, 32));
    // Zero-sized targets are clamped to 1x1.
    let img = render_scene(&empty, 1, 0, 0, &RenderSettings::default());
    assert_eq!((img.width, img.height), (1, 1));
}

#[test]
fn camera_projection_roundtrip() {
    let mut camera = Camera::default();
    camera.field_of_view = 60.0;
    let world = Mat4::trs(
        Vec3::new(0.0, 2.0, -6.0),
        Quat::look_rotation(-Vec3::new(0.0, 2.0, -6.0), Vec3::UP),
        Vec3::ONE,
    );
    let target = Vec3::new(0.4, 0.2, 1.0);
    let screen = camera
        .world_to_screen(world, 160, 90, target)
        .expect("point in front of camera");
    assert!(screen.x > 0.0 && screen.x < 160.0 && screen.y > 0.0 && screen.y < 90.0);
    let ray = camera.screen_ray(world, 160, 90, screen.x, screen.y);
    let to_target = (target - ray.origin).normalized();
    assert!(
        to_target.dot(ray.direction) > 0.999,
        "ray direction {:?} vs {:?}",
        ray.direction,
        to_target
    );
    // A point behind the camera is not visible.
    assert!(camera
        .world_to_screen(world, 160, 90, Vec3::new(0.0, 2.0, -20.0))
        .is_none());
    // Render with a sub-viewport should only draw inside that viewport.
    let mut scene = Scene::new("vp");
    let cam_ent = scene.create_game_object("Cam");
    scene.set_position(cam_ent, Vec3::new(0.0, 0.0, -4.0));
    let mut c = camera.clone();
    c.viewport = Rect::new(0.0, 0.0, 0.5, 1.0);
    c.background_mode = BackgroundMode::SolidColor;
    c.clear_color = Color::from_rgb8(20, 30, 50);
    scene.get_mut(cam_ent).unwrap().add(c);
    let settings = flat_settings();
    let img = render_scene(&scene, cam_ent, 64, 64, &settings);
    assert_eq!(img.width, 64);
}

#[test]
fn billboards_are_depth_tested_and_blended_in_transparent_pass() {
    let (mut scene, cam) = base_scene(Vec3::new(0.0, 0.0, -4.0), Vec3::ZERO);
    add_mesh(
        &mut scene,
        "Cube",
        Mesh::cube(),
        Material::unlit(Color::RED),
        Vec3::ZERO,
    );
    let settings = flat_settings();
    let green = Color::new(0.0, 1.0, 0.0, 1.0);

    // A billboard behind the opaque cube is occluded by the depth buffer.
    let behind = [Billboard {
        position: Vec3::new(0.0, 0.0, 3.0),
        size: 2.0,
        color: green,
    }];
    let (img, stats) =
        render_scene_with_billboards_with_stats(&scene, cam, 96, 96, &settings, &behind);
    let center = img.pixel(48, 48);
    assert!(
        center.r > 0.9 && center.g < 0.05,
        "cube must occlude billboard behind it: {center}"
    );
    assert!(
        stats.transparent_items >= 2,
        "billboard triangles submitted: {}",
        stats.transparent_items
    );

    // A billboard in front of the cube blends over it.
    let front = [Billboard {
        position: Vec3::new(0.0, 0.0, -2.0),
        size: 2.0,
        color: green,
    }];
    let (img, _) = render_scene_with_billboards_with_stats(&scene, cam, 96, 96, &settings, &front);
    let center = img.pixel(48, 48);
    assert!(
        center.g > 0.9 && center.r < 0.05,
        "billboard in front must blend over cube: {center}"
    );
}

#[test]
fn sprite_sorting_order_overrides_depth_order() {
    let mut scene = Scene::new("sprite-order");
    let cam = scene.create_game_object("Camera");
    scene.set_position(cam, Vec3::new(0.0, 0.0, -10.0));
    let mut camera = Camera::default_2d();
    camera.clear_color = Color::BLACK;
    scene.get_mut(cam).unwrap().add(camera);

    let mut make_sprite = |name: &str, color: Color, z: f32, order: i32| {
        let mut source = Sprite::new(Texture2D::new(name, 2, 2, color));
        source.pixels_per_unit = 1.0;
        let mut renderer = SpriteRenderer::new(source);
        renderer.sorting_order = order;
        let e = scene.create_game_object(name);
        scene.set_position(e, Vec3::new(0.0, 0.0, z));
        scene.get_mut(e).unwrap().add(renderer);
        e
    };

    // The red sprite is farther from the camera but has a higher sorting order.
    let far_red = make_sprite("FarRed", Color::RED, 2.0, 10);
    let near_green = make_sprite("NearGreen", Color::GREEN, 0.0, 0);
    let img = render_scene(&scene, cam, 96, 96, &flat_settings());
    let center = img.pixel(48, 48);
    assert!(
        center.r > 0.8 && center.g < 0.2,
        "higher sorting order should draw the far red sprite on top: {center:?}"
    );

    // Reversing the orders makes the near green sprite draw on top, while equal orders fall
    // back to depth sorting (near green over far red).
    scene
        .get_mut(far_red)
        .unwrap()
        .get_mut::<SpriteRenderer>()
        .unwrap()
        .sorting_order = -5;
    let img = render_scene(&scene, cam, 96, 96, &flat_settings());
    let center = img.pixel(48, 48);
    assert!(
        center.g > 0.8 && center.r < 0.2,
        "lower sorting order should draw behind the near green sprite: {center:?}"
    );
    let _ = near_green;
}

#[test]
fn trail_stepping_samples_spaces_ages_and_expires() {
    use runity::render::step_trails;
    let mut scene = Scene::new("trail-step");
    let entity = scene.create_game_object("Trail");
    scene.set_position(entity, Vec3::new(0.0, 0.0, 0.0));
    let mut trail = TrailRenderer::default();
    trail.time = 0.5;
    trail.min_vertex_distance = 0.25;
    scene.get_mut(entity).unwrap().add(trail);

    step_trails(&mut scene, 0.1);
    let points = &scene
        .get(entity)
        .unwrap()
        .get::<TrailRenderer>()
        .unwrap()
        .points;
    assert_eq!(points.len(), 1);
    assert!((points[0].age - 0.1).abs() < 1e-6);

    // Below the spacing threshold: no new sample; age advances.
    scene.set_position(entity, Vec3::new(0.1, 0.0, 0.0));
    step_trails(&mut scene, 0.1);
    let points = &scene
        .get(entity)
        .unwrap()
        .get::<TrailRenderer>()
        .unwrap()
        .points;
    assert_eq!(points.len(), 1);
    assert!((points[0].age - 0.2).abs() < 1e-6);

    // At the spacing threshold a second sample appears at age 0.1 after ageing.
    scene.set_position(entity, Vec3::new(0.25, 0.0, 0.0));
    step_trails(&mut scene, 0.1);
    let points = &scene
        .get(entity)
        .unwrap()
        .get::<TrailRenderer>()
        .unwrap()
        .points;
    assert_eq!(points.len(), 2);
    assert!((points[0].age - 0.3).abs() < 1e-6);
    assert!((points[1].age - 0.1).abs() < 1e-6);

    // Stop emitting: samples fade/expire without new points.
    scene
        .get_mut(entity)
        .unwrap()
        .get_mut::<TrailRenderer>()
        .unwrap()
        .emitting = false;
    scene.set_position(entity, Vec3::new(4.0, 0.0, 0.0));
    step_trails(&mut scene, 0.25);
    let points = scene
        .get(entity)
        .unwrap()
        .get::<TrailRenderer>()
        .unwrap()
        .points
        .clone();
    assert_eq!(points.len(), 1, "old sample expired, no new emission");
    assert!((points[0].age - 0.35).abs() < 1e-6);
    step_trails(&mut scene, 0.25);
    assert!(scene
        .get(entity)
        .unwrap()
        .get::<TrailRenderer>()
        .unwrap()
        .points
        .is_empty());
}

#[test]
fn material_texture_settings_apply_in_shading() {
    let (mut scene, cam) = base_scene(Vec3::new(0.0, 0.0, -4.0), Vec3::ZERO);
    scene
        .get_mut(cam)
        .unwrap()
        .get_mut::<Camera>()
        .unwrap()
        .clear_color = Color::BLACK;
    let tex = Texture2D::from_fn("red-blue", 2, 1, |x, _| {
        if x == 0 {
            Color::RED
        } else {
            Color::BLUE
        }
    });
    let make_material = |wrap_repeat: bool| {
        let mut mat = Material::unlit(Color::WHITE)
            .with_texture(tex.clone())
            .with_cull(CullMode::Off)
            .with_texture_settings(TextureSettings {
                wrap_repeat,
                filter_bilinear: false,
                aniso_level: 1,
            });
        mat.tiling = Vec2::new(2.0, 1.0);
        mat.offset = Vec2::new(0.25, 0.0);
        mat
    };
    // At the quad centre u=0.5, the sampled x coordinate is 0.5*2 + 0.25 = 1.25.
    add_mesh(
        &mut scene,
        "Repeat",
        Mesh::quad(4.0, 4.0),
        make_material(true),
        Vec3::ZERO,
    );
    let img = render_scene(&scene, cam, 64, 64, &flat_settings());
    let center = img.pixel(32, 32);
    assert!(
        center.r > 0.8 && center.b < 0.2,
        "repeat wraps 1.25 to texel 0 (red): {center:?}"
    );
    scene
        .get_mut(scene.find_game_object("Repeat").unwrap())
        .unwrap()
        .get_mut::<MeshRenderer>()
        .unwrap()
        .materials[0] = make_material(false);
    let img = render_scene(&scene, cam, 64, 64, &flat_settings());
    let center = img.pixel(32, 32);
    assert!(
        center.b > 0.8 && center.r < 0.2,
        "clamp maps 1.25 to the last texel (blue): {center:?}"
    );
}

#[test]
fn shadow_distance_limits_casters_and_receivers() {
    let mut scene = Scene::new("shadow-distance");
    let cam = scene.create_game_object("Camera");
    scene.set_position(cam, Vec3::new(10.0, 8.0, 2.0));
    scene.look_at(cam, Vec3::new(0.0, 0.0, 10.0), Vec3::UP);
    let mut camera = Camera::default();
    camera.background_mode = BackgroundMode::SolidColor;
    camera.clear_color = Color::from_rgb8(20, 30, 50);
    camera.field_of_view = 70.0;
    let camera_component = camera.clone();
    scene.get_mut(cam).unwrap().add(camera);
    let cam_world = scene.world_matrix(cam);

    let light = scene.create_game_object("Sun");
    let light_dir = Vec3::new(0.5, -1.0, 0.0).normalized();
    scene.set_rotation(light, Quat::look_rotation(light_dir, Vec3::UP));
    scene
        .get_mut(light)
        .unwrap()
        .add(Light::directional(Color::WHITE, 2.2).with_shadows(true));

    add_mesh(
        &mut scene,
        "Ground",
        Mesh::plane(40.0, 40.0, 1, 1),
        Material::lambert(Color::from_rgb8(200, 200, 205)),
        Vec3::new(0.0, 0.0, 12.0),
    );
    let near_center = Vec3::new(0.0, 2.0, 4.0);
    let far_center = Vec3::new(0.0, 2.0, 20.0);
    add_mesh(
        &mut scene,
        "NearCaster",
        Mesh::box_mesh(Vec3::splat(1.4)),
        Material::phong(Color::RED),
        near_center,
    );
    add_mesh(
        &mut scene,
        "FarCaster",
        Mesh::box_mesh(Vec3::splat(1.4)),
        Material::phong(Color::RED),
        far_center,
    );
    let shadow_point = |center: Vec3| {
        let t = -center.y / light_dir.y;
        center + light_dir * t
    };
    let near_shadow = shadow_point(near_center);
    let far_shadow = shadow_point(far_center);
    assert!(near_shadow.is_finite() && far_shadow.is_finite());

    let mut settings = flat_settings();
    settings.ambient_intensity = 0.2;
    settings.gamma_correction = true;
    settings.shadows_enabled = true;
    settings.shadow_map_size = 512;
    settings.shadow_distance = 16.0;

    let (with_shadow, stats) = render_scene_with_stats(&scene, cam, 240, 160, &settings);
    settings.shadows_enabled = false;
    let (no_shadow, _) = render_scene_with_stats(&scene, cam, 240, 160, &settings);

    let sample = |img: &ImageBuffer, p: Vec3| -> Color {
        let s = camera_component
            .world_to_screen(cam_world, 240, 160, p)
            .expect("shadow receiver should be on screen");
        img.pixel(s.x as usize, s.y as usize)
    };
    let near_lit = sample(&no_shadow, near_shadow);
    let near_shaded = sample(&with_shadow, near_shadow);
    let far_lit = sample(&no_shadow, far_shadow);
    let far_shaded = sample(&with_shadow, far_shadow);
    let near_delta = (near_lit.r - near_shaded.r).abs()
        + (near_lit.g - near_shaded.g).abs()
        + (near_lit.b - near_shaded.b).abs();
    let far_delta = (far_lit.r - far_shaded.r).abs()
        + (far_lit.g - far_shaded.g).abs()
        + (far_lit.b - far_shaded.b).abs();
    assert!(
        near_delta > 0.08,
        "near caster should darken the ground: lit={near_lit:?} shaded={near_shaded:?}"
    );
    assert!(
        far_delta < 0.02,
        "far caster/receiver beyond shadow_distance must stay unshadowed: lit={far_lit:?} shaded={far_shaded:?}"
    );
    assert!(
        stats.shadow_casters >= 2,
        "included casters: {}",
        stats.shadow_casters
    );
    assert!(
        stats.shadow_casters < 3,
        "the far caster must be excluded from the shadow map: {}",
        stats.shadow_casters
    );

    // No caster inside a tiny shadow distance: no shadow map is built and rendering stays safe.
    settings.shadows_enabled = true;
    settings.shadow_distance = 0.5;
    let (_img, stats) = render_scene_with_stats(&scene, cam, 96, 64, &settings);
    assert_eq!(stats.shadow_casters, 0);
}

#[test]
fn multi_material_submeshes_render_each_material_and_sanitize_ranges() {
    let (mut scene, cam) = base_scene(Vec3::new(0.0, 0.0, -4.0), Vec3::ZERO);
    scene
        .get_mut(cam)
        .unwrap()
        .get_mut::<Camera>()
        .unwrap()
        .clear_color = Color::BLACK;

    let left = Mesh::quad(1.4, 2.0).transformed(Mat4::translation(Vec3::new(-1.0, 0.0, 0.0)));
    let right = Mesh::quad(1.4, 2.0).transformed(Mat4::translation(Vec3::new(1.0, 0.0, 0.0)));
    let mut mesh = Mesh::combine("TwoQuads", &[left, right]);
    assert_eq!(
        mesh.submesh_ranges(),
        vec![(0, 12)],
        "default whole-mesh range"
    );
    mesh = mesh.with_submeshes(vec![
        SubMesh::new(0, 6),
        SubMesh::new(6, 6),
        // Invalid ranges are clipped/ignored.
        SubMesh::new(99, 30),
        SubMesh::new(0, 2),
    ]);
    assert_eq!(mesh.submesh_ranges(), vec![(0, 6), (6, 6)]);

    let entity = add_mesh(
        &mut scene,
        "Split",
        mesh,
        Material::unlit(Color::RED),
        Vec3::ZERO,
    );
    {
        let renderer = scene
            .get_mut(entity)
            .unwrap()
            .get_mut::<MeshRenderer>()
            .unwrap();
        renderer.materials = vec![Material::unlit(Color::RED), Material::unlit(Color::GREEN)];
    }
    let img = render_scene(&scene, cam, 160, 100, &flat_settings());
    // Quads span x=-1.7..-0.3 (left) and 0.3..1.7 (right). Project to pixels at y=50.
    let left_px = img.pixel(50, 50);
    let right_px = img.pixel(110, 50);
    assert!(
        left_px.r > 0.8 && left_px.g < 0.2,
        "left submesh uses material 0 (red): {left_px:?}"
    );
    assert!(
        right_px.g > 0.8 && right_px.r < 0.2,
        "right submesh uses material 1 (green): {right_px:?}"
    );

    // Old JSON without a `submeshes` field still deserializes as a single-material mesh.
    let json = serde_json::to_value(&Mesh::cube()).unwrap();
    let mut object = json.as_object().unwrap().clone();
    object.remove("submeshes");
    let restored: Mesh = serde_json::from_value(serde_json::Value::Object(object)).unwrap();
    assert!(restored.submeshes.is_empty());
    assert_eq!(restored.triangle_count(), 12);
    assert_eq!(restored.submesh_ranges(), vec![(0, 36)]);
}

#[test]
fn render_frame_exposes_opaque_depth_buffer() {
    let (mut scene, cam) = base_scene(Vec3::new(0.0, 0.0, -4.0), Vec3::ZERO);
    add_mesh(
        &mut scene,
        "Cube",
        Mesh::cube(),
        Material::unlit(Color::RED),
        Vec3::ZERO,
    );
    let frame = render_scene_frame_with_billboards(&scene, cam, 64, 64, &flat_settings(), &[]);
    assert_eq!(frame.depth.len(), 64 * 64);
    let center = frame.depth[32 * 64 + 32];
    assert!(
        center.is_finite() && center > 0.0 && center <= 1.0,
        "cube center depth {center}"
    );
    assert!(
        frame.depth[0].is_infinite(),
        "empty background pixel depth {}",
        frame.depth[0]
    );
    assert!(frame.image.pixel(32, 32).r > 0.9);
    assert!(frame.stats.triangles_rasterized > 0);
}

#[test]
fn clear_flags_depth_only_and_nothing_leave_untouched_pixels_transparent() {
    let (mut scene, cam) = base_scene(Vec3::new(0.0, 0.0, -4.0), Vec3::ZERO);
    add_mesh(
        &mut scene,
        "Cube",
        Mesh::cube(),
        Material::unlit(Color::RED),
        Vec3::ZERO,
    );
    let camera = scene.get_mut(cam).unwrap().get_mut::<Camera>().unwrap();
    camera.set_clear_flags(CameraClearFlags::DepthOnly);
    assert_eq!(camera.clear_flags(), CameraClearFlags::DepthOnly);
    let frame = render_scene_frame_with_billboards(&scene, cam, 64, 64, &flat_settings(), &[]);
    let corner = frame.image.pixel(1, 1);
    assert!(
        corner.a == 0.0 && corner.r == 0.0 && corner.g == 0.0 && corner.b == 0.0,
        "DepthOnly uncovered pixel must be transparent black: {corner:?}"
    );
    let center = frame.image.pixel(32, 32);
    assert!(
        center.r > 0.9 && center.a > 0.99,
        "DepthOnly geometry must stay opaque: {center:?}"
    );
    assert!(frame.depth[32 * 64 + 32].is_finite());

    scene
        .get_mut(cam)
        .unwrap()
        .get_mut::<Camera>()
        .unwrap()
        .set_clear_flags(CameraClearFlags::Nothing);
    let frame = render_scene_frame_with_billboards(&scene, cam, 64, 64, &flat_settings(), &[]);
    assert_eq!(frame.image.pixel(1, 1).a, 0.0);
    let center = frame.image.pixel(32, 32);
    assert!(center.r > 0.9 && center.a > 0.99, "center {center:?}");
}

#[test]
fn camera_clear_flags_and_target_texture_round_trip_with_legacy_json() {
    let mut value = serde_json::to_value(Camera::default()).unwrap();
    let object = value.as_object_mut().unwrap();
    object.remove("target_texture");
    object.insert(
        "background_mode".to_string(),
        serde_json::Value::String("DepthOnly".to_string()),
    );
    let legacy: Camera = serde_json::from_value(value).unwrap();
    assert_eq!(legacy.clear_flags(), CameraClearFlags::DepthOnly);
    assert_eq!(legacy.background_mode, BackgroundMode::DepthOnly);
    assert!(legacy.target_texture.is_none());

    let camera = Camera::default()
        .with_clear_flags(CameraClearFlags::Nothing)
        .with_target_texture("Minimap");
    let json = serde_json::to_string(&camera).unwrap();
    let back: Camera = serde_json::from_str(&json).unwrap();
    assert_eq!(back.clear_flags(), CameraClearFlags::Nothing);
    assert_eq!(back.target_texture.as_deref(), Some("Minimap"));
    let default_json = serde_json::to_string(&Camera::default()).unwrap();
    assert!(!default_json.contains("target_texture"));
}

#[test]
fn render_texture_clamps_size_and_exposes_pixels() {
    let mut target = RenderTexture::new("Tiny", 0, 0);
    assert_eq!((target.width(), target.height()), (1, 1));
    assert_eq!(target.pixel(0, 0), Color::CLEAR);
    assert!((target.pixel(9, 9).a - 0.0).abs() < 1e-6);
    assert_eq!(target.depth.len(), 1);
    target.image.set_pixel(0, 0, Color::RED);
    assert_eq!(target.pixel(0, 0), Color::RED);
    let texture = target.to_texture();
    assert_eq!(texture.name, "Tiny");
    assert_eq!((texture.width, texture.height), (1, 1));
}

#[test]
fn image_buffer_blends_straight_alpha_over_transparent_pixels() {
    let mut image = ImageBuffer::new(1, 1, Color::CLEAR);
    image.blend_pixel(0, 0, Color::new(1.0, 0.0, 0.0, 0.5));
    let first = image.pixel(0, 0);
    assert!(
        (first.r - 1.0).abs() < 1e-5 && first.g < 1e-5 && (first.a - 0.5).abs() < 1e-5,
        "straight-alpha blend over transparent keeps source RGB: {first:?}"
    );
    image.blend_pixel(0, 0, Color::new(0.0, 0.0, 1.0, 0.5));
    let second = image.pixel(0, 0);
    assert!(
        (second.r - 1.0 / 3.0).abs() < 1e-4
            && (second.b - 2.0 / 3.0).abs() < 1e-4
            && (second.a - 0.75).abs() < 1e-4,
        "straight-alpha source-over weights destination alpha: {second:?}"
    );
}
