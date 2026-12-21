use super::*;
use crate::core::{Entity, GameObject, Scene};
use crate::math::{Color, Quat, Vec2, Vec3};
use crate::render::{Camera, ImageBuffer, RenderStats, Texture2D};

fn cam_entity(scene: &mut Scene) -> Entity {
    let cam = scene.create_game_object("Camera");
    scene.set_position(cam, Vec3::new(0.0, 0.0, -10.0));
    let mut c = Camera::default_2d();
    c.orthographic_size = 5.0;
    c.background_mode = crate::render::BackgroundMode::SolidColor;
    scene.get_mut(cam).unwrap().add(c);
    cam
}

#[test]
fn tilemap_api_clear_fill_and_json_roundtrip() {
    let mut tm = Tilemap::with_cell_size(2.0);
    assert!(tm.is_empty());
    assert!(tm.set_tile((0, 0), Tile::solid(Color::RED)).is_none());
    assert!(tm.set_tile((1, 0), Tile::colored(Color::BLUE)).is_none());
    assert_eq!(tm.get_tile((0, 0)).unwrap().color, Color::RED);
    assert!(tm.get_tile((0, 0)).unwrap().solid);
    assert!(!tm.get_tile((1, 0)).unwrap().solid);
    assert_eq!(tm.tile_count(), 2);
    // Replacing returns the old tile.
    let old = tm.set_tile((1, 0), Tile::solid(Color::GREEN)).unwrap();
    assert_eq!(old.color, Color::BLUE);
    assert!(tm.get_tile((1, 0)).unwrap().solid);

    // fill_rect
    let sprite = Texture2D::from_fn(
        "tile",
        2,
        2,
        |x, _| if x == 0 { Color::RED } else { Color::BLUE },
    );
    let written = tm.fill_rect(
        (-2, -2),
        (3, 2),
        Tile::colored(Color::WHITE).with_sprite(sprite),
    );
    assert_eq!(written, 6);
    assert!(tm.get_tile((-2, -2)).is_some());
    assert!(tm.get_tile((0, -1)).is_some());
    assert!(tm.get_tile((1, -1)).is_none());
    assert_eq!(tm.fill_rect((0, 0), (0, 5), Tile::default()), 0);
    assert_eq!(tm.fill_rect((0, 0), (-3, 5), Tile::default()), 0);
    assert_eq!(
        tm.fill_rect((0, 0), (10_000, 10_000), Tile::default()),
        0,
        "oversized fill refused"
    );
    // Overflow-safe fill near i32::MAX.
    assert_eq!(tm.fill_rect((i32::MAX, 0), (2, 1), Tile::default()), 1);

    assert!(tm.remove_tile((1, 0)).is_some());
    assert!(tm.get_tile((1, 0)).is_none());
    tm.clear();
    assert!(tm.is_empty());

    // Scene JSON round-trip preserves tiles, grid, sprite pixels, solid flags and renderer.
    let mut scene = Scene::new("tile-roundtrip");
    let e = scene.create_game_object("World");
    let mut map = Tilemap::with_grid(Grid::new(Vec2::new(1.5, 2.5), Vec2::new(0.25, -0.5)));
    map.set_tile((0, 0), Tile::solid(Color::RED));
    let tex = Texture2D::from_fn("sprite", 2, 1, |x, _| {
        if x == 0 {
            Color::GREEN
        } else {
            Color::BLUE
        }
    });
    map.set_tile(
        (3, -2),
        Tile::colored(Color::WHITE).with_sprite(tex.clone()),
    );
    scene.get_mut(e).unwrap().add(map);
    scene.get_mut(e).unwrap().add(
        TilemapRenderer::default()
            .with_sorting_order(3)
            .with_color(Color::from_rgb8(200, 200, 200)),
    );
    scene.get_mut(e).unwrap().add(TilemapCollider::default());
    let json = scene.to_json().unwrap();
    let loaded = Scene::from_json(&json).unwrap();
    let obj = loaded.get(e).unwrap();
    let map2 = obj.get::<Tilemap>().unwrap();
    assert_eq!(map2.tile_count(), 2);
    assert_eq!(map2.grid.cell_size, Vec2::new(1.5, 2.5));
    assert!(map2.get_tile((0, 0)).unwrap().solid);
    assert_eq!(
        map2.get_tile((3, -2))
            .unwrap()
            .sprite
            .as_ref()
            .unwrap()
            .get_pixel(1, 0),
        Color::BLUE
    );
    assert_eq!(obj.get::<TilemapRenderer>().unwrap().sorting_order, 3);
    assert!(obj.get::<TilemapCollider>().unwrap().enabled);
}

#[test]
fn grid_world_cell_conversion_and_guards() {
    let grid = Grid::new(Vec2::new(2.0, 2.0), Vec2::new(1.0, 0.0));
    assert_eq!(grid.cell_to_world((0, 0)), Vec2::new(2.0, 1.0));
    assert_eq!(grid.world_to_cell(Vec2::new(2.0, 1.0)), Some((0, 0)));
    assert_eq!(grid.world_to_cell(Vec2::new(3.99, 2.99)), Some((1, 1)));
    assert_eq!(grid.world_to_cell(Vec2::new(0.99, 1.0)), Some((-1, 0)));
    assert_eq!(grid.cell_to_world((-1, 0)), Vec2::new(0.0, 1.0));
    assert_eq!(grid.world_to_cell(Vec2::new(f32::NAN, 1.0)), None);
    assert_eq!(grid.world_to_cell(Vec2::new(1.0, f32::INFINITY)), None);
    assert_eq!(grid.world_to_cell(Vec2::new(1e30, 0.0)), None);
    assert_eq!(grid.world_to_cell(Vec2::new(-1e30, 0.0)), None);
    // NaN / zero / negative sizes are sanitized, never panic or divide by zero.
    let bad = Grid::new(Vec2::new(f32::NAN, -3.0), Vec2::new(f32::INFINITY, 2.0));
    assert!(bad.cell_size.x.is_finite() && bad.cell_size.x > 0.0);
    assert_eq!(bad.cell_size.y, 3.0);
    assert_eq!(bad.origin.x, 0.0);
    assert!(bad.cell_to_world((10, 10)).is_finite());
    let mut tm = Tilemap::new();
    tm.grid.cell_size = Vec2::ZERO;
    assert!(tm.world_to_cell(Vec2::new(1.0, 1.0)).is_some());
    assert!(tm.cell_to_world((1, 1)).is_finite());
}

#[test]
fn render_tilemaps_draws_colored_and_textured_tiles() {
    let mut scene = Scene::new("tile-render");
    let cam = cam_entity(&mut scene);
    let e = scene.create_game_object("Tilemap");
    let mut map = Tilemap::with_cell_size(1.0);
    map.set_tile((0, 0), Tile::solid(Color::RED));
    map.set_tile((1, 0), Tile::colored(Color::BLUE));
    let tex = Texture2D::from_fn("checker", 2, 2, |x, y| {
        if (x + y) % 2 == 0 {
            Color::from_rgb8(0, 255, 0)
        } else {
            Color::from_rgb8(255, 0, 255)
        }
    });
    map.set_tile((2, 0), Tile::colored(Color::WHITE).with_sprite(tex));
    scene.get_mut(e).unwrap().add(map);
    scene.get_mut(e).unwrap().add(TilemapRenderer::default());

    let mut img = ImageBuffer::new(64, 64, Color::BLACK);
    let mut stats = RenderStats::default();
    let drawn = render_tilemaps_for_entity(&scene, cam, &mut img, &mut stats);
    assert_eq!(drawn, 3);
    assert!(stats.triangles_submitted >= 6);
    assert!(img.count_pixels_different_from(Color::BLACK, 0.05) > 100);
    // Pixel centers: viewport is 10 world units wide/tall => 6.4 px per unit, world origin at (32, 32).
    // Cell (0,0): x 0..1, y 0..1 -> pixel (35, 29) is red.
    let red = img.pixel(35, 29);
    assert!(
        red.r > 0.8 && red.g < 0.2 && red.b < 0.2,
        "expected red tile pixel, got {red:?}"
    );
    // Cell (1,0): x 1..2, y 0..1 -> pixel (42, 29) is blue.
    let blue = img.pixel(42, 29);
    assert!(
        blue.b > 0.8 && blue.r < 0.2 && blue.g < 0.2,
        "expected blue tile pixel, got {blue:?}"
    );
    // Cell (2,0): x 2..3 -> pixel 46 is dominated by the magenta texel (left column, bottom
    // row) and pixel 49 is dominated by the green texel (right column, bottom row). Bilinear
    // filtering blends neighboring texels, so only the dominant channel is asserted.
    let tex_left = img.pixel(46, 29);
    assert!(
        tex_left.r > 0.65 && tex_left.b > 0.65 && tex_left.g < 0.35,
        "expected magenta texel, got {tex_left:?}"
    );
    let tex_right = img.pixel(49, 30);
    assert!(
        tex_right.g > tex_right.r && tex_right.g > tex_right.b && tex_right.g > 0.55,
        "expected green-dominant texel, got {tex_right:?}"
    );
    // Outside the tiles stays background.
    assert_eq!(img.pixel(5, 5), Color::BLACK);
    // Rendering again is deterministic.
    let mut img2 = ImageBuffer::new(64, 64, Color::BLACK);
    let mut stats2 = RenderStats::default();
    render_tilemaps_for_entity(&scene, cam, &mut img2, &mut stats2);
    assert_eq!(img.pixels, img2.pixels);

    // Disabled renderer draws nothing.
    scene
        .get_mut(e)
        .unwrap()
        .get_mut::<TilemapRenderer>()
        .unwrap()
        .enabled = false;
    let mut img3 = ImageBuffer::new(64, 64, Color::BLACK);
    let mut stats3 = RenderStats::default();
    assert_eq!(
        render_tilemaps_for_entity(&scene, cam, &mut img3, &mut stats3),
        0
    );
    assert_eq!(
        img3.pixels.iter().filter(|c| **c != Color::BLACK).count(),
        0
    );
    // Re-enable and use a 3D perspective camera looking down the +Z axis.
    scene
        .get_mut(e)
        .unwrap()
        .get_mut::<TilemapRenderer>()
        .unwrap()
        .enabled = true;
    let cam3d = scene.create_game_object("Cam3D");
    scene.set_position(cam3d, Vec3::new(0.5, 2.0, -6.0));
    scene.set_rotation(cam3d, Quat::from_euler(Vec3::new(25.0, 0.0, 0.0)));
    let mut c = Camera::default();
    c.clear_color = Color::BLACK;
    scene.get_mut(cam3d).unwrap().add(c);
    let mut img4 = ImageBuffer::new(64, 64, Color::BLACK);
    let mut stats4 = RenderStats::default();
    let drawn4 = render_tilemaps_for_entity(&scene, cam3d, &mut img4, &mut stats4);
    assert!(
        drawn4 >= 1,
        "perspective render should draw tiles, drew {drawn4}"
    );
    assert!(img4.count_pixels_different_from(Color::BLACK, 0.05) > 20);
}

#[test]
fn render_tilemaps_merges_tile_depth_into_occlusion_buffer() {
    let mut scene = Scene::new("tile-occlusion");
    let cam = cam_entity(&mut scene);
    let e = scene.create_game_object("Tilemap");
    let mut map = Tilemap::with_cell_size(2.0);
    map.set_tile((0, 0), Tile::colored(Color::RED));
    scene.get_mut(e).unwrap().add(map);
    scene.get_mut(e).unwrap().add(TilemapRenderer::default());
    let camera = scene.get(cam).unwrap().get::<Camera>().unwrap().clone();
    let camera_world = scene.world_matrix(cam);
    let mut img = ImageBuffer::new(32, 32, Color::BLACK);
    let mut stats = RenderStats::default();
    let mut occlusion = vec![f32::INFINITY; 32 * 32];
    let drawn = render_tilemaps_with_occlusion(
        &scene,
        &camera,
        camera_world,
        &mut img,
        &mut stats,
        &mut occlusion,
    );
    assert_eq!(drawn, 1);
    let inside = (18usize, 14usize);
    assert!(
        occlusion[inside.1 * 32 + inside.0].is_finite(),
        "drawn tile must write depth into the occlusion buffer"
    );
    assert!(
        occlusion[0].is_infinite(),
        "pixels outside the tile must stay empty"
    );
}

#[test]
fn tilemap_render_respects_sorting_order_and_transform_guards() {
    let mut scene = Scene::new("tile-order");
    let cam = cam_entity(&mut scene);
    let low = scene.create_game_object("Low");
    let mut m1 = Tilemap::with_cell_size(2.0);
    m1.set_tile((0, 0), Tile::colored(Color::RED));
    scene.get_mut(low).unwrap().add(m1);
    scene
        .get_mut(low)
        .unwrap()
        .add(TilemapRenderer::default().with_sorting_order(0));
    let high = scene.create_game_object("High");
    scene.set_position(high, Vec3::new(0.0, 0.0, 1.0));
    let mut m2 = Tilemap::with_cell_size(2.0);
    m2.set_tile((0, 0), Tile::colored(Color::BLUE));
    scene.get_mut(high).unwrap().add(m2);
    scene
        .get_mut(high)
        .unwrap()
        .add(TilemapRenderer::default().with_sorting_order(5));
    let mut img = ImageBuffer::new(64, 64, Color::BLACK);
    let mut stats = RenderStats::default();
    render_tilemaps_for_entity(&scene, cam, &mut img, &mut stats);
    // Blue map (higher sorting order) covers the red one at the tile center (world ~1,1 -> px 38,26).
    let p = img.pixel(38, 26);
    assert!(
        p.b > 0.8 && p.r < 0.2,
        "higher sorting order should draw on top, got {p:?}"
    );

    // Degenerate transforms never panic or draw NaNs.
    scene.set_scale(low, Vec3::new(0.0, 0.0, 0.0));
    let mut img2 = ImageBuffer::new(16, 16, Color::BLACK);
    let mut stats2 = RenderStats::default();
    let _ = render_tilemaps_for_entity(&scene, cam, &mut img2, &mut stats2);
    let bad_cam = scene.create_game_object("NoCam");
    let mut img3 = ImageBuffer::new(8, 8, Color::BLACK);
    assert_eq!(
        render_tilemaps_for_entity(&scene, bad_cam, &mut img3, &mut stats2),
        0
    );
}

#[test]
fn solid_tile_colliders_cover_solid_tiles_only() {
    let mut scene = Scene::new("tile-colliders");
    let e = scene.create_game_object("Map");
    scene.set_position(e, Vec3::new(10.0, 0.0, 0.0));
    let mut map = Tilemap::with_grid(Grid::new(Vec2::new(2.0, 2.0), Vec2::ZERO));
    map.set_tile((0, 0), Tile::solid(Color::RED));
    map.set_tile((1, 0), Tile::colored(Color::BLUE));
    map.set_tile((0, 1), Tile::solid(Color::GREEN));
    scene.get_mut(e).unwrap().add(map);
    scene.get_mut(e).unwrap().add(TilemapCollider::default());
    let cols = solid_tile_colliders(&scene);
    assert_eq!(cols.len(), 2);
    let c0 = cols.iter().find(|c| c.cell == (0, 0)).unwrap();
    assert_eq!(c0.entity, e);
    assert!(
        (c0.center - Vec2::new(11.0, 1.0)).magnitude() < 1e-4,
        "center {:?}",
        c0.center
    );
    assert_eq!(c0.half, Vec2::new(1.0, 1.0));
    assert_eq!(c0.angle, 0.0);
    let c1 = cols.iter().find(|c| c.cell == (0, 1)).unwrap();
    assert!((c1.center - Vec2::new(11.0, 3.0)).magnitude() < 1e-4);

    // Scale doubles the half extents; collider disabled => none.
    scene.set_scale(e, Vec3::new(2.0, 3.0, 1.0));
    let cols_scaled = solid_tile_colliders(&scene);
    assert_eq!(cols_scaled[0].half, Vec2::new(2.0, 3.0));
    scene
        .get_mut(e)
        .unwrap()
        .get_mut::<TilemapCollider>()
        .unwrap()
        .enabled = false;
    assert!(solid_tile_colliders(&scene).is_empty());
    // Inactive object contributes nothing.
    scene
        .get_mut(e)
        .unwrap()
        .get_mut::<TilemapCollider>()
        .unwrap()
        .enabled = true;
    scene.get_mut(e).unwrap().active_self = false;
    assert!(solid_tile_colliders(&scene).is_empty());
    scene.get_mut(e).unwrap().active_self = true;
    // Zero scale is skipped safely.
    scene.set_scale(e, Vec3::ZERO);
    assert!(solid_tile_colliders(&scene).is_empty());
}

#[test]
fn raycast_tilemaps_2d_and_point_solid() {
    let mut scene = Scene::new("tile-raycast");
    let e = scene.create_game_object("Map");
    let mut map = Tilemap::with_cell_size(1.0);
    map.set_tile((0, 0), Tile::solid(Color::RED));
    map.set_tile((2, 0), Tile::solid(Color::RED));
    scene.get_mut(e).unwrap().add(map);
    scene.get_mut(e).unwrap().add(TilemapCollider::default());

    // Straight down through cell (0,0): top edge y=1 → distance 4 from y=5.
    let hit = raycast_tilemaps_2d(
        &scene,
        Vec2::new(0.5, 5.0),
        Vec2::new(0.0, -1.0),
        20.0,
        u32::MAX,
    )
    .unwrap();
    assert!((hit.0 - 4.0).abs() < 1e-3, "distance {}", hit.0);
    assert!(
        (hit.1 - Vec2::new(0.0, 1.0)).magnitude() < 1e-3,
        "normal {:?}",
        hit.1
    );
    assert_eq!(hit.2, e);

    // Diagonal/normalized direction still reports world distance.
    let len = Vec2::new(1.0, -1.0).magnitude();
    let dir = Vec2::new(1.0, -1.0) / len;
    // Ray from (0.5, 2.0) hits tile (0,0) top y=1 at t = 1/sin? It crosses y=1 at x=1.5 → empty cell (1,0).
    // Fire from (0.4, 2.0): crosses y=1 at x=1.4, misses; fire toward x=0.5 y=0.5 instead.
    let target = Vec2::new(0.5, 0.5);
    let origin = Vec2::new(-2.0, 3.0);
    let d = (target - origin).normalized();
    let hit2 = raycast_tilemaps_2d(&scene, origin, d * 3.0, 20.0, u32::MAX).unwrap();
    let world_hit = origin + d * hit2.0;
    assert!(
        (world_hit.x - 0.0).abs() < 1e-3 || (world_hit.y - 1.0).abs() < 1e-3,
        "hit at {world_hit:?}"
    );
    let _ = dir;
    assert!((hit2.0 - (target - origin).dot(d) + 0.0).abs() < 10.0);

    // Gap cell (1,0) has no tile.
    assert!(raycast_tilemaps_2d(
        &scene,
        Vec2::new(1.5, 5.0),
        Vec2::new(0.0, -1.0),
        20.0,
        u32::MAX
    )
    .is_none());
    // Layer mask excludes entity layer 0 when zero.
    assert!(
        raycast_tilemaps_2d(&scene, Vec2::new(0.5, 5.0), Vec2::new(0.0, -1.0), 20.0, 0).is_none()
    );
    // Max distance too short.
    assert!(raycast_tilemaps_2d(
        &scene,
        Vec2::new(0.5, 5.0),
        Vec2::new(0.0, -1.0),
        2.0,
        u32::MAX
    )
    .is_none());
    // Degenerate input.
    assert!(raycast_tilemaps_2d(&scene, Vec2::ZERO, Vec2::ZERO, 10.0, u32::MAX).is_none());
    assert!(raycast_tilemaps_2d(
        &scene,
        Vec2::new(f32::NAN, 0.0),
        Vec2::new(0.0, -1.0),
        10.0,
        u32::MAX
    )
    .is_none());

    // Point-in-solid helper.
    assert!(point_in_solid_tile(&scene, Vec2::new(0.5, 0.5)));
    assert!(!point_in_solid_tile(&scene, Vec2::new(1.5, 0.5)));
    assert!(!point_in_solid_tile(&scene, Vec2::new(0.5, 5.5)));
    assert!(!point_in_solid_tile(&scene, Vec2::new(f32::NAN, 0.5)));
}

#[test]
fn tilemap_render_with_rotation_and_parent_is_finite() {
    let mut scene = Scene::new("tile-rot");
    let cam = cam_entity(&mut scene);
    let parent = scene.create_game_object("Parent");
    scene.set_position(parent, Vec3::new(-1.0, 0.5, 0.0));
    scene.set_rotation(parent, Quat::from_euler(Vec3::new(0.0, 0.0, 30.0)));
    let child = scene.create_game_object("Child");
    scene.set_parent(child, Some(parent), false);
    let mut map = Tilemap::with_cell_size(1.0);
    map.set_tile((0, 0), Tile::colored(Color::YELLOW));
    scene.get_mut(child).unwrap().add(map);
    scene
        .get_mut(child)
        .unwrap()
        .add(TilemapRenderer::default());
    let mut img = ImageBuffer::new(64, 64, Color::BLACK);
    let mut stats = RenderStats::default();
    let drawn = render_tilemaps_for_entity(&scene, cam, &mut img, &mut stats);
    assert_eq!(drawn, 1);
    assert!(img.count_pixels_different_from(Color::BLACK, 0.05) > 10);
    assert!(img
        .pixels
        .iter()
        .all(|c| c.r.is_finite() && c.g.is_finite() && c.b.is_finite() && c.a.is_finite()));
    // No leftover unused-import warning path: GameObject type is referenced through Scene.
    let _ = std::mem::size_of::<GameObject>();
}
