use runity::core::Scene;
use runity::math::*;
use runity::render::*;

fn main() {
    let mut scene = Scene::new("Preview");
    let cam = scene.create_game_object("Main Camera");
    scene.set_position(cam, Vec3::new(4.5, 3.6, -7.5));
    scene.look_at(cam, Vec3::new(0.0, 0.9, 0.5), Vec3::UP);
    let mut camera = Camera::default();
    camera.field_of_view = 50.0;
    scene.get_mut(cam).unwrap().add(camera);

    let sun = scene.create_game_object("Sun");
    scene.set_rotation(sun, Quat::from_euler(Vec3::new(50.0, 160.0, 0.0)));
    scene
        .get_mut(sun)
        .unwrap()
        .add(Light::directional(Color::from_rgb8(255, 242, 220), 2.8).with_shadows(true));

    let fill = scene.create_game_object("Fill");
    scene.set_position(fill, Vec3::new(-4.0, 3.0, -2.0));
    scene.look_at(fill, Vec3::ZERO, Vec3::UP);
    scene
        .get_mut(fill)
        .unwrap()
        .add(Light::point(Color::from_rgb8(120, 170, 255), 18.0, 14.0));

    let add = |scene: &mut Scene, name: &str, mesh: Mesh, mat: Material, pos: Vec3| {
        let id = scene.create_game_object(name);
        scene.set_position(id, pos);
        let o = scene.get_mut(id).unwrap();
        o.add(MeshFilter { mesh: Some(mesh) });
        o.add(MeshRenderer::new(mat));
        id
    };

    // Checker ground.
    let checker = Texture2D::checker(
        "ground",
        64,
        8,
        Color::from_rgb8(205, 210, 220),
        Color::from_rgb8(150, 160, 178),
    );
    let ground_mat = Material::pbr(Color::WHITE, 0.0, 0.25).with_texture(checker);
    let mut ground = Mesh::plane(16.0, 16.0, 1, 1);
    for v in &mut ground.vertices {
        v.uv = v.uv * 8.0;
    }
    add(&mut scene, "Ground", ground, ground_mat, Vec3::ZERO);

    add(
        &mut scene,
        "Hero",
        Mesh::box_mesh(Vec3::new(1.3, 1.3, 1.3)),
        Material::pbr(Color::from_rgb8(220, 74, 58), 0.15, 0.55),
        Vec3::new(0.0, 0.65, 0.0),
    );
    add(
        &mut scene,
        "Glass",
        Mesh::sphere(0.55),
        Material::pbr(Color::from_rgb8(60, 190, 235), 0.85, 0.92),
        Vec3::new(-1.5, 0.55, 0.7),
    );
    add(
        &mut scene,
        "Gold",
        Mesh::torus(0.6, 0.22, 28, 14),
        Material::pbr(Color::from_rgb8(255, 196, 64), 0.9, 0.8),
        Vec3::new(1.55, 0.45, 0.6),
    );
    add(
        &mut scene,
        "Toon",
        Mesh::capsule(0.35, 1.5, 12, 16),
        Material::toon(Color::from_rgb8(120, 220, 120)),
        Vec3::new(1.0, 0.75, -1.3),
    );
    add(
        &mut scene,
        "Cone",
        Mesh::cone(0.5, 1.2, 20),
        Material::phong(Color::from_rgb8(170, 120, 240)),
        Vec3::new(-0.8, 0.6, -1.5),
    );
    add(
        &mut scene,
        "Cylinder",
        Mesh::cylinder(0.3, 1.8, 20),
        Material::lambert(Color::from_rgb8(240, 170, 70)),
        Vec3::new(2.8, 0.9, -0.4),
    );

    let settings = RenderSettings::default();
    let img = render_scene(&scene, cam, 640, 400, &settings);
    img.save_png("target/render_check.png").unwrap();
    println!("wrote target/render_check.png");
}
