//! Tests for ScreenSpaceCamera and WorldSpace canvases: layout, projection, rendering and
//! pointer events.

use super::*;
use crate::core::{Entity, Input, MouseButton, Scene};
use crate::math::{Color, Vec2, Vec3};
use crate::render::{Camera, ImageBuffer, RenderStats};

const SCREEN: Vec2 = Vec2::new(400.0, 300.0);

fn add_camera(scene: &mut Scene) -> Entity {
    let e = scene.create_game_object("Camera");
    scene.set_position(e, Vec3::new(0.0, 0.0, -5.0));
    scene.get_mut(e).unwrap().add(Camera::default());
    e
}

fn layout_with(scene: &Scene, camera_entity: Entity, camera: &Camera, screen: Vec2) -> UiLayout {
    let world = scene.world_matrix(camera_entity);
    compute_with_camera(scene, screen, Some((camera_entity, camera, world)))
}

fn add_overlay_canvas(scene: &mut Scene) -> Entity {
    let e = scene.create_game_object("Overlay");
    scene.get_mut(e).unwrap().add(Canvas::new());
    e
}

/// Adds a world-space canvas scaled to 0.01 world units per local unit, so a 200 x 100 local
/// canvas is 2 x 1 world units and fits comfortably in front of the default test camera.
fn add_world_canvas(scene: &mut Scene, size: Vec2) -> Entity {
    let e = scene.create_game_object("WorldCanvas");
    scene.set_scale(e, Vec3::splat(0.01));
    let obj = scene.get_mut(e).unwrap();
    obj.add(Canvas::with_render_mode(CanvasRenderMode::WorldSpace));
    obj.add(RectTransform::center(size));
    e
}

fn add_rect(
    scene: &mut Scene,
    parent: Entity,
    name: &str,
    rt: RectTransform,
    color: Color,
) -> Entity {
    let e = scene.create_child(parent, name).unwrap();
    let obj = scene.get_mut(e).unwrap();
    obj.add(rt);
    obj.add(Image::colored(color));
    e
}

fn add_button(
    scene: &mut Scene,
    parent: Entity,
    name: &str,
    rt: RectTransform,
    color: Color,
) -> Entity {
    let e = add_rect(scene, parent, name, rt, color);
    scene.get_mut(e).unwrap().add(Button::new());
    e
}

fn pixel_at_ui(image: &ImageBuffer, ui_point: Vec2) -> Color {
    let px = ui_point.x.floor().clamp(0.0, (image.width - 1) as f32) as usize;
    let py = (image.height as f32 - ui_point.y)
        .floor()
        .clamp(0.0, (image.height - 1) as f32) as usize;
    image.pixel(px, py)
}

fn render(layout: &UiLayout, scene: &Scene) -> (ImageBuffer, RenderStats) {
    let mut image = ImageBuffer::new(400, 300, Color::BLACK);
    let mut stats = RenderStats::default();
    render_ui(scene, layout, &mut image, &mut stats);
    (image, stats)
}

fn click_at(
    scene: &mut Scene,
    layout: &UiLayout,
    input: &mut Input,
    state: &mut UiState,
    screen_point: Vec2,
) -> Vec<UiEvent> {
    input.set_mouse_position(screen_point);
    input.mouse_press(MouseButton::Left);
    let mut events = step_ui(scene, input, layout, state, 1.0 / 60.0);
    input.end_frame();
    input.mouse_release(MouseButton::Left);
    events.extend(step_ui(scene, input, layout, state, 1.0 / 60.0));
    input.end_frame();
    events
}

#[test]
fn screen_space_camera_canvas_renders_and_clicks() {
    let mut scene = Scene::new("ui-camera-space");
    let camera_entity = add_camera(&mut scene);
    let camera = scene
        .get(camera_entity)
        .unwrap()
        .get::<Camera>()
        .unwrap()
        .clone();
    let canvas = scene.create_game_object("CameraCanvas");
    scene.get_mut(canvas).unwrap().add(Canvas::with_render_mode(
        CanvasRenderMode::ScreenSpaceCamera,
    ));
    let button = add_button(
        &mut scene,
        canvas,
        "Go",
        RectTransform::top_left(Vec2::new(120.0, 40.0), 20.0),
        Color::RED,
    );
    let layout = layout_with(&scene, camera_entity, &camera, SCREEN);
    assert_eq!(
        layout.canvas_mode(canvas),
        Some(CanvasRenderMode::ScreenSpaceCamera)
    );
    assert!(layout.contains(button));
    let rect = layout.rect(button).unwrap();
    assert_eq!(rect, UiRect::new(20.0, 240.0, 120.0, 40.0));

    let (image, stats) = render(&layout, &scene);
    assert!(stats.ui_elements >= 1);
    let center = pixel_at_ui(&image, rect.center());
    assert!(
        center.r > 0.8 && center.g < 0.3 && center.b < 0.3,
        "camera-space canvas should render red button, got {center:?}"
    );

    assert_eq!(hit_test(&scene, &layout, rect.center()), Some(button));
    let mut input = Input::new();
    let mut state = UiState::new();
    input.set_mouse_position(rect.center());
    input.mouse_press(MouseButton::Left);
    step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);
    input.end_frame();
    input.mouse_release(MouseButton::Left);
    let events = step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);
    assert!(
        events
            .iter()
            .any(|e| e.kind == UiEventKind::Click && e.target == button),
        "camera-space button should click: {events:?}"
    );
}

#[test]
fn world_canvas_renders_through_perspective_camera_and_layout_exists_without_camera() {
    let mut scene = Scene::new("ui-world");
    let camera_entity = add_camera(&mut scene);
    let camera = scene
        .get(camera_entity)
        .unwrap()
        .get::<Camera>()
        .unwrap()
        .clone();
    let canvas = add_world_canvas(&mut scene, Vec2::new(200.0, 100.0));
    let button = add_button(
        &mut scene,
        canvas,
        "WorldButton",
        RectTransform::center(Vec2::new(80.0, 40.0)),
        Color::RED,
    );

    // World-space layout is available without a camera; its rects are canvas-local units.
    let no_camera = compute(&scene, SCREEN);
    let local_rect = no_camera.rect(button).expect("world layout exists");
    assert!(
        (local_rect.x + 40.0).abs() < 1e-4
            && (local_rect.y + 20.0).abs() < 1e-4
            && (local_rect.width - 80.0).abs() < 1e-4
            && (local_rect.height - 40.0).abs() < 1e-4,
        "world local rect: {local_rect:?}"
    );
    let mut black = ImageBuffer::new(400, 300, Color::BLACK);
    let mut no_cam_stats = RenderStats::default();
    render_ui(&scene, &no_camera, &mut black, &mut no_cam_stats);
    assert_eq!(
        black.count_pixels_different_from(Color::BLACK, 0.05),
        0,
        "without camera context world canvases are laid out but not drawn"
    );
    assert_eq!(hit_test(&scene, &no_camera, Vec2::new(200.0, 150.0)), None);

    // With camera context the canvas projects, renders and picks.
    let layout = layout_with(&scene, camera_entity, &camera, SCREEN);
    assert_eq!(
        layout.canvas_mode(canvas),
        Some(CanvasRenderMode::WorldSpace)
    );
    assert_eq!(layout.rect(button), Some(local_rect));
    let projected_center = layout
        .local_to_screen(&scene, button, Vec2::ZERO)
        .expect("button center projects");
    assert!(
        (projected_center - Vec2::new(200.0, 150.0)).magnitude() < 0.75,
        "projected center {projected_center:?}"
    );
    let round_trip = layout
        .pointer_to_local(&scene, button, projected_center)
        .expect("screen center projects back to the plane");
    assert!(
        round_trip.magnitude() < 0.5,
        "round trip local point {round_trip:?}"
    );

    let (image, stats) = render(&layout, &scene);
    assert!(stats.ui_elements >= 1, "world UI should count elements");
    assert!(stats.draw_calls > 0 && stats.fragments_shaded > 0);
    let center = pixel_at_ui(&image, projected_center);
    assert!(
        center.r > 0.8 && center.g < 0.3 && center.b < 0.3,
        "world canvas center should be red, got {center:?}"
    );
    assert_eq!(hit_test(&scene, &layout, projected_center), Some(button));

    // render_ui_with_camera can activate a layout computed without camera context.
    let mut from_scratch = ImageBuffer::new(400, 300, Color::BLACK);
    let mut stats2 = RenderStats::default();
    render_ui_with_camera(
        &scene,
        &no_camera,
        &mut from_scratch,
        &mut stats2,
        camera_entity,
        &camera,
        scene.world_matrix(camera_entity),
    );
    assert!(stats2.ui_elements >= 1);
    assert!(pixel_at_ui(&from_scratch, projected_center).r > 0.8);
}

#[test]
fn rotated_world_canvas_projects_and_clicks_and_behind_or_near_camera_is_safe() {
    let mut scene = Scene::new("ui-world-rotated");
    let camera_entity = add_camera(&mut scene);
    let camera = scene
        .get(camera_entity)
        .unwrap()
        .get::<Camera>()
        .unwrap()
        .clone();
    let canvas = add_world_canvas(&mut scene, Vec2::new(200.0, 100.0));
    // Yaw the canvas so one side is farther from the camera.
    scene.set_euler_angles(canvas, Vec3::new(0.0, 30.0, 0.0));
    let button = add_button(
        &mut scene,
        canvas,
        "Rotated",
        RectTransform::center(Vec2::new(80.0, 40.0)),
        Color::RED,
    );
    let layout = layout_with(&scene, camera_entity, &camera, SCREEN);
    let left = layout.local_to_screen(&scene, button, Vec2::new(-40.0, 0.0));
    let right = layout.local_to_screen(&scene, button, Vec2::new(40.0, 0.0));
    let (Some(left), Some(right)) = (left, right) else {
        panic!("rotated canvas corners should project");
    };
    let center = layout.local_to_screen(&scene, button, Vec2::ZERO).unwrap();
    assert!(
        center.x.is_finite() && center.y.is_finite(),
        "rotated center {center:?}"
    );
    assert!(
        (right.x - 200.0) > (200.0 - left.x) + 1.0,
        "perspective should make the nearer side project wider: left={left:?} right={right:?}"
    );
    let (image, _) = render(&layout, &scene);
    let px = pixel_at_ui(&image, center);
    assert!(
        px.r > 0.7 && px.g < 0.4 && px.b < 0.4,
        "rotated world button should render near projected center: {px:?}"
    );
    assert_eq!(hit_test(&scene, &layout, center), Some(button));

    // Behind the camera: layout stays finite, rendering writes nothing and picking misses.
    scene.set_position(canvas, Vec3::new(0.0, 0.0, -10.0));
    let behind = layout_with(&scene, camera_entity, &camera, SCREEN);
    assert!(behind.contains(button));
    let (behind_image, behind_stats) = render(&behind, &scene);
    assert_eq!(behind_stats.ui_elements, 0);
    assert_eq!(
        behind_image.count_pixels_different_from(Color::BLACK, 0.05),
        0
    );
    assert_eq!(hit_test(&scene, &behind, Vec2::new(200.0, 150.0)), None);
    assert!(behind.local_to_screen(&scene, button, Vec2::ZERO).is_none());

    // Intersecting the near plane must clip safely without panics or non-finite pixels.
    scene.set_position(canvas, Vec3::new(0.0, 0.0, -4.9));
    scene.set_euler_angles(canvas, Vec3::new(0.0, 60.0, 0.0));
    scene.set_scale(canvas, Vec3::splat(0.05));
    let crossing = layout_with(&scene, camera_entity, &camera, SCREEN);
    let (crossing_image, _) = render(&crossing, &scene);
    assert!(crossing_image
        .pixels
        .iter()
        .all(|c| c.r.is_finite() && c.g.is_finite() && c.b.is_finite() && c.a.is_finite()));
}

#[test]
fn world_buttons_click_and_sliders_drag_through_screen_pointer() {
    let mut scene = Scene::new("ui-world-events");
    let camera_entity = add_camera(&mut scene);
    let camera = scene
        .get(camera_entity)
        .unwrap()
        .get::<Camera>()
        .unwrap()
        .clone();
    let canvas = add_world_canvas(&mut scene, Vec2::new(200.0, 100.0));
    let button = add_button(
        &mut scene,
        canvas,
        "Btn",
        RectTransform::center(Vec2::new(80.0, 30.0)),
        Color::RED,
    );
    scene
        .get_mut(button)
        .unwrap()
        .get_mut::<RectTransform>()
        .unwrap()
        .anchored_position = Vec2::new(0.0, 25.0);
    let slider_ent = scene.create_child(canvas, "Slider").unwrap();
    {
        let obj = scene.get_mut(slider_ent).unwrap();
        let mut rt = RectTransform::center(Vec2::new(160.0, 20.0));
        rt.anchored_position = Vec2::new(0.0, -25.0);
        obj.add(rt);
        obj.add(Slider::new(0.0, 100.0, 0.0));
    }
    let layout = layout_with(&scene, camera_entity, &camera, SCREEN);
    let mut input = Input::new();
    let mut state = UiState::new();

    // Click the world button through its projected screen center.
    let button_center = layout.rect(button).unwrap().center();
    let button_screen = layout
        .local_to_screen(&scene, button, button_center)
        .unwrap();
    input.set_mouse_position(button_screen);
    input.mouse_press(MouseButton::Left);
    step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);
    input.end_frame();
    input.mouse_release(MouseButton::Left);
    let events = step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);
    assert!(
        events
            .iter()
            .any(|e| e.kind == UiEventKind::Click && e.target == button),
        "world button click: {events:?}"
    );
    input.end_frame();

    // Press the world slider at 25%, drag to 75%.
    let srect = layout.rect(slider_ent).unwrap();
    let p25 = Vec2::new(srect.x + srect.width * 0.25, srect.center().y);
    let p75 = Vec2::new(srect.x + srect.width * 0.75, srect.center().y);
    let s25 = layout.local_to_screen(&scene, slider_ent, p25).unwrap();
    let s75 = layout.local_to_screen(&scene, slider_ent, p75).unwrap();
    input.set_mouse_position(s25);
    input.mouse_press(MouseButton::Left);
    step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);
    let v = scene
        .get(slider_ent)
        .unwrap()
        .get::<Slider>()
        .unwrap()
        .value;
    assert!((v - 25.0).abs() < 1.0, "world slider press value {v}");
    assert_eq!(state.drag, Some(slider_ent));
    input.end_frame();
    input.set_mouse_position(s75);
    step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);
    let v = scene
        .get(slider_ent)
        .unwrap()
        .get::<Slider>()
        .unwrap()
        .value;
    assert!((v - 75.0).abs() < 1.0, "world slider drag value {v}");
    input.end_frame();
    input.mouse_release(MouseButton::Left);
    step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);
    assert_eq!(state.drag, None);
}

#[test]
fn overlay_canvas_draws_and_hits_above_world_canvas_and_sorts_within_classes() {
    let mut scene = Scene::new("ui-world-overlay");
    let camera_entity = add_camera(&mut scene);
    let camera = scene
        .get(camera_entity)
        .unwrap()
        .get::<Camera>()
        .unwrap()
        .clone();
    let world = add_world_canvas(&mut scene, Vec2::new(200.0, 100.0));
    let world_btn = add_button(
        &mut scene,
        world,
        "World",
        RectTransform::center(Vec2::new(80.0, 40.0)),
        Color::RED,
    );
    // Give the world canvas the higher sorting order: screen-space canvases must still win.
    scene
        .get_mut(world)
        .unwrap()
        .get_mut::<Canvas>()
        .unwrap()
        .sorting_order = 50;
    let overlay = add_overlay_canvas(&mut scene);
    let overlay_btn = add_button(
        &mut scene,
        overlay,
        "Overlay",
        RectTransform::center(Vec2::new(100.0, 60.0)),
        Color::BLUE,
    );
    let layout = layout_with(&scene, camera_entity, &camera, SCREEN);
    assert_eq!(layout.canvases.first(), Some(&world));
    assert_eq!(layout.canvases.last(), Some(&overlay));
    let order_pos = |e: Entity| layout.order.iter().position(|x| *x == e).unwrap();
    assert!(order_pos(world_btn) < order_pos(overlay_btn));

    let (image, _) = render(&layout, &scene);
    let center = pixel_at_ui(&image, Vec2::new(200.0, 150.0));
    assert!(
        center.b > 0.8 && center.r < 0.2,
        "overlay should cover world canvas: {center:?}"
    );
    assert_eq!(
        hit_test(&scene, &layout, Vec2::new(200.0, 150.0)),
        Some(overlay_btn)
    );

    // Within world-space canvases, sorting order decides which one is on top.
    let world_high = add_world_canvas(&mut scene, Vec2::new(200.0, 100.0));
    let high_btn = add_button(
        &mut scene,
        world_high,
        "HighWorld",
        RectTransform::center(Vec2::new(80.0, 40.0)),
        Color::GREEN,
    );
    scene
        .get_mut(world_high)
        .unwrap()
        .get_mut::<Canvas>()
        .unwrap()
        .sorting_order = 100;
    let layout = layout_with(&scene, camera_entity, &camera, SCREEN);
    let world_order: Vec<Entity> = layout
        .canvases
        .iter()
        .copied()
        .filter(|c| layout.canvas_mode(*c) == Some(CanvasRenderMode::WorldSpace))
        .collect();
    let lower = world_order.iter().position(|c| *c == world).unwrap();
    let higher = world_order.iter().position(|c| *c == world_high).unwrap();
    assert!(
        lower < higher,
        "higher sorting order world canvas draws later"
    );
    // Remove the overlay so picking falls through to the world canvases.
    scene.destroy(overlay);
    let layout = layout_with(&scene, camera_entity, &camera, SCREEN);
    assert_eq!(
        hit_test(&scene, &layout, Vec2::new(200.0, 150.0)),
        Some(high_btn),
        "higher sorting order world button is picked first"
    );
}

#[test]
fn world_text_renders_and_world_masks_clip_render_and_hits() {
    let mut scene = Scene::new("ui-world-text-mask");
    let camera_entity = add_camera(&mut scene);
    let camera = scene
        .get(camera_entity)
        .unwrap()
        .get::<Camera>()
        .unwrap()
        .clone();
    let canvas = add_world_canvas(&mut scene, Vec2::new(200.0, 100.0));
    let label = scene.create_child(canvas, "Label").unwrap();
    {
        let obj = scene.get_mut(label).unwrap();
        obj.add(RectTransform::center(Vec2::new(160.0, 40.0)));
        obj.add(
            Text::new("HI", 16.0)
                .with_color(Color::WHITE)
                .with_alignment(TextAlignment::MiddleCenter),
        );
    }
    let layout = layout_with(&scene, camera_entity, &camera, SCREEN);
    let (text_image, text_stats) = render(&layout, &scene);
    assert!(text_stats.ui_elements >= 1);
    assert!(
        text_image.count_pixels_different_from(Color::BLACK, 0.1) > 5,
        "world bitmap text should paint visible pixels"
    );

    // Add a masked parent with a child that overflows it.
    let mask = add_rect(
        &mut scene,
        canvas,
        "Mask",
        RectTransform::center(Vec2::new(40.0, 40.0)),
        Color::BLUE,
    );
    scene.get_mut(mask).unwrap().add(RectMask2D::new());
    let child = add_rect(
        &mut scene,
        mask,
        "Overflow",
        RectTransform::center(Vec2::new(80.0, 80.0)),
        Color::RED,
    );
    scene
        .get_mut(child)
        .unwrap()
        .get_mut::<RectTransform>()
        .unwrap()
        .anchored_position = Vec2::new(20.0, 20.0);
    let layout = layout_with(&scene, camera_entity, &camera, SCREEN);
    let inside = layout
        .local_to_screen(&scene, child, Vec2::new(-5.0, -5.0))
        .unwrap();
    let outside = layout
        .local_to_screen(&scene, child, Vec2::new(35.0, 50.0))
        .unwrap();
    let (image, _) = render(&layout, &scene);
    let inside_px = pixel_at_ui(&image, inside);
    let outside_px = pixel_at_ui(&image, outside);
    assert!(
        inside_px.r > 0.7 && inside_px.b < 0.3,
        "child should render red inside mask: {inside_px:?}"
    );
    assert!(
        outside_px.r < 0.1 && outside_px.g < 0.1 && outside_px.b < 0.1,
        "child outside mask should be clipped: {outside_px:?}"
    );
    assert_eq!(hit_test(&scene, &layout, inside), Some(child));
    assert_eq!(
        hit_test(&scene, &layout, outside),
        None,
        "clipped overflow must not receive hits"
    );
}

#[test]
fn world_input_field_dropdown_and_scrollbar_work_with_projected_pointer() {
    let mut scene = Scene::new("ui-world-controls");
    let camera_entity = add_camera(&mut scene);
    let camera = scene
        .get(camera_entity)
        .unwrap()
        .get::<Camera>()
        .unwrap()
        .clone();
    let canvas = add_world_canvas(&mut scene, Vec2::new(200.0, 100.0));

    // Input field: click focuses, typing edits.
    let field_e = scene.create_child(canvas, "Field").unwrap();
    {
        let obj = scene.get_mut(field_e).unwrap();
        let mut rt = RectTransform::center(Vec2::new(100.0, 24.0));
        rt.anchored_position = Vec2::new(-40.0, 25.0);
        obj.add(rt);
        obj.add(InputField::new("ab"));
    }
    // Dropdown: open, then choose option 1.
    let dd_e = scene.create_child(canvas, "Dropdown").unwrap();
    {
        let obj = scene.get_mut(dd_e).unwrap();
        let mut rt = RectTransform::center(Vec2::new(70.0, 24.0));
        rt.anchored_position = Vec2::new(50.0, 25.0);
        obj.add(rt);
        obj.add(Dropdown::with_options(["One", "Two", "Three"]));
    }
    // Scrollbar along the bottom.
    let sb_e = scene.create_child(canvas, "Scrollbar").unwrap();
    {
        let obj = scene.get_mut(sb_e).unwrap();
        let mut rt = RectTransform::center(Vec2::new(160.0, 12.0));
        rt.anchored_position = Vec2::new(0.0, -30.0);
        obj.add(rt);
        obj.add(Scrollbar::new(0.25));
    }

    let layout = layout_with(&scene, camera_entity, &camera, SCREEN);
    let mut input = Input::new();
    let mut state = UiState::new();

    // Focus the input field and type one character.
    let field_point = layout.rect(field_e).unwrap().center();
    let field_screen = layout
        .local_to_screen(&scene, field_e, field_point)
        .unwrap();
    click_at(&mut scene, &layout, &mut input, &mut state, field_screen);
    assert_eq!(state.focused, Some(field_e));
    input.press_key(crate::core::KeyCode::C);
    step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);
    input.end_frame();
    input.release_key(crate::core::KeyCode::C);
    let text = scene
        .get(field_e)
        .unwrap()
        .get::<InputField>()
        .unwrap()
        .text
        .clone();
    assert_eq!(text, "abc", "world input field should accept typed text");

    // Open the dropdown with a projected header click.
    let dd_rect = layout.rect(dd_e).unwrap();
    let dd_screen = layout
        .local_to_screen(&scene, dd_e, dd_rect.center())
        .unwrap();
    let events = click_at(&mut scene, &layout, &mut input, &mut state, dd_screen);
    assert!(
        events
            .iter()
            .any(|e| e.kind == UiEventKind::Open && e.target == dd_e),
        "world dropdown open: {events:?}"
    );
    assert!(scene.get(dd_e).unwrap().get::<Dropdown>().unwrap().is_open);

    // Recompute layout so the popup is inside the canvas bounds, then click option 1.
    let layout_open = layout_with(&scene, camera_entity, &camera, SCREEN);
    let options = layout::dropdown_option_rects(dd_rect, 3, 24.0);
    let option_screen = layout_open
        .local_to_screen(&scene, dd_e, options[1].center())
        .unwrap();
    let events = click_at(
        &mut scene,
        &layout_open,
        &mut input,
        &mut state,
        option_screen,
    );
    assert!(
        events
            .iter()
            .any(|e| e.kind == UiEventKind::ValueChanged && e.target == dd_e && e.value == 1.0),
        "world dropdown selection: {events:?}"
    );
    let dd = scene.get(dd_e).unwrap().get::<Dropdown>().unwrap();
    assert_eq!(dd.selected_index, 1);
    assert!(!dd.is_open);

    // Scrollbar: click at 50% of the track.
    let layout = layout_with(&scene, camera_entity, &camera, SCREEN);
    let sb_rect = layout.rect(sb_e).unwrap();
    let sb_point = Vec2::new(sb_rect.x + sb_rect.width * 0.5, sb_rect.center().y);
    let sb_screen = layout.local_to_screen(&scene, sb_e, sb_point).unwrap();
    input.set_mouse_position(sb_screen);
    input.mouse_press(MouseButton::Left);
    step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);
    let value = scene.get(sb_e).unwrap().get::<Scrollbar>().unwrap().value;
    assert!((value - 0.5).abs() < 0.05, "world scrollbar value {value}");
    input.end_frame();
    input.mouse_release(MouseButton::Left);
    step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);
}

#[test]
fn world_canvas_alpha_blending_does_not_darken_translucent_graphics() {
    let mut scene = Scene::new("ui-world-alpha");
    let camera_entity = add_camera(&mut scene);
    let camera = scene
        .get(camera_entity)
        .unwrap()
        .get::<Camera>()
        .unwrap()
        .clone();
    let canvas = add_world_canvas(&mut scene, Vec2::new(200.0, 100.0));
    let panel = add_rect(
        &mut scene,
        canvas,
        "HalfRed",
        RectTransform::center(Vec2::new(100.0, 50.0)),
        Color::new(1.0, 0.0, 0.0, 0.5),
    );
    let layout = layout_with(&scene, camera_entity, &camera, SCREEN);
    let point = layout.local_to_screen(&scene, panel, Vec2::ZERO).unwrap();
    let (image, _) = render(&layout, &scene);
    let px = pixel_at_ui(&image, point);
    assert!(
        (px.r - 0.5).abs() < 0.08 && px.g < 0.05 && px.b < 0.05,
        "half-alpha red over black should be about 0.5 red, got {px:?}"
    );
}

#[test]
fn canvas_scale_factor_scales_layout_for_overlay_and_world_canvases() {
    let mut scene = Scene::new("ui-scale");
    let canvas = scene.create_game_object("Scaled");
    scene
        .get_mut(canvas)
        .unwrap()
        .add(Canvas::new().with_scale_factor(2.0));
    let child = add_rect(
        &mut scene,
        canvas,
        "Child",
        RectTransform::center(Vec2::new(100.0, 50.0)),
        Color::RED,
    );
    let layout = compute(&scene, Vec2::new(400.0, 300.0));
    let r = layout.rect(child).unwrap();
    assert!(
        (r.width - 200.0).abs() < 1e-4
            && (r.height - 100.0).abs() < 1e-4
            && (r.center() - Vec2::new(200.0, 150.0)).magnitude() < 1e-4,
        "scaled overlay rect: {r:?}"
    );
    assert_eq!(layout.canvas_scale_for(child), 2.0);

    // Non-finite or non-positive scale falls back to 1.0.
    scene
        .get_mut(canvas)
        .unwrap()
        .get_mut::<Canvas>()
        .unwrap()
        .scale_factor = f32::NAN;
    let fallback = compute(&scene, Vec2::new(400.0, 300.0));
    assert_eq!(fallback.canvas_scale_for(child), 1.0);
    assert!((fallback.rect(child).unwrap().width - 100.0).abs() < 1e-4);

    // World-space canvas root follows its RectTransform size and pivot in local units; fixed-size
    // children scale relative to those local units.
    scene
        .get_mut(canvas)
        .unwrap()
        .get_mut::<Canvas>()
        .unwrap()
        .render_mode = CanvasRenderMode::WorldSpace;
    scene
        .get_mut(canvas)
        .unwrap()
        .get_mut::<Canvas>()
        .unwrap()
        .scale_factor = 2.0;
    let rt = RectTransform::center(Vec2::new(200.0, 100.0));
    scene.get_mut(canvas).unwrap().add(rt);
    let world_layout = compute(&scene, SCREEN);
    assert_eq!(
        world_layout.canvas_rect(canvas),
        Some(UiRect::new(-100.0, -50.0, 200.0, 100.0))
    );
    let wr = world_layout.rect(child).unwrap();
    assert!(
        (wr.width - 200.0).abs() < 1e-4
            && (wr.height - 100.0).abs() < 1e-4
            && wr.center().magnitude() < 1e-4,
        "scaled world child rect: {wr:?}"
    );
}

#[test]
fn world_canvas_without_rect_transform_uses_fallback_and_nonfinite_inputs_are_safe() {
    let mut scene = Scene::new("ui-fallback");
    let canvas = scene.create_game_object("NoRect");
    scene
        .get_mut(canvas)
        .unwrap()
        .add(Canvas::with_render_mode(CanvasRenderMode::WorldSpace));
    let child = add_rect(
        &mut scene,
        canvas,
        "Child",
        RectTransform::center(Vec2::new(100.0, 50.0)),
        Color::RED,
    );
    let layout = compute(&scene, Vec2::new(f32::NAN, -10.0));
    assert!(layout.screen_size.x.is_finite() && layout.screen_size.y.is_finite());
    assert_eq!(
        layout.canvas_rect(canvas),
        Some(UiRect::new(-320.0, -240.0, 640.0, 480.0)),
        "fallback world canvas is 640 x 480 centered on its transform"
    );
    let r = layout.rect(child).unwrap();
    assert!(r.x.is_finite() && r.y.is_finite() && r.width == 100.0 && r.height == 50.0);
    // Rendering without a camera and with zero screen size is a safe no-op.
    let mut image = ImageBuffer::new(10, 10, Color::BLACK);
    let mut stats = RenderStats::default();
    render_ui(&scene, &layout, &mut image, &mut stats);
    assert_eq!(stats.ui_elements, 0);
    assert_eq!(hit_test(&scene, &layout, Vec2::ZERO), None);
}

#[test]
fn world_canvas_beyond_camera_far_plane_does_not_render_or_pick() {
    let mut scene = Scene::new("ui-world-far");
    let camera_entity = add_camera(&mut scene);
    let mut camera = scene
        .get(camera_entity)
        .unwrap()
        .get::<Camera>()
        .unwrap()
        .clone();
    camera.far_clip_plane = 6.0;
    let canvas = add_world_canvas(&mut scene, Vec2::new(200.0, 100.0));
    let button = add_button(
        &mut scene,
        canvas,
        "Far",
        RectTransform::center(Vec2::new(80.0, 40.0)),
        Color::RED,
    );
    // Camera sits at z = -5, so z = 5 is 10 units away, past the far plane at 6.
    scene.set_position(canvas, Vec3::new(0.0, 0.0, 5.0));
    let layout = layout_with(&scene, camera_entity, &camera, SCREEN);
    let (image, stats) = render(&layout, &scene);
    assert_eq!(stats.ui_elements, 0, "far-plane canvas must not draw");
    assert_eq!(image.count_pixels_different_from(Color::BLACK, 0.05), 0);
    assert_eq!(hit_test(&scene, &layout, Vec2::new(200.0, 150.0)), None);
    assert!(layout
        .pointer_to_local(&scene, button, Vec2::new(200.0, 150.0))
        .is_none());
    assert!(layout.local_to_screen(&scene, button, Vec2::ZERO).is_none());

    // The same canvas inside the far plane renders and picks normally.
    scene.set_position(canvas, Vec3::ZERO);
    let near_layout = layout_with(&scene, camera_entity, &camera, SCREEN);
    let (_near_image, near_stats) = render(&near_layout, &scene);
    assert!(near_stats.ui_elements > 0);
    assert_eq!(
        hit_test(&scene, &near_layout, Vec2::new(200.0, 150.0)),
        Some(button)
    );
}

#[test]
fn clipped_dropdown_options_do_not_respond_to_clicks() {
    let mut scene = Scene::new("ui-dropdown-clip");
    let canvas = add_overlay_canvas(&mut scene);
    let mask = scene.create_child(canvas, "Mask").unwrap();
    {
        let obj = scene.get_mut(mask).unwrap();
        obj.add(RectTransform::center(Vec2::new(120.0, 100.0)));
        obj.add(Image::colored(Color::WHITE));
        obj.add(RectMask2D::new());
    }
    let dd = scene.create_child(mask, "Dropdown").unwrap();
    {
        let obj = scene.get_mut(dd).unwrap();
        let mut rt = RectTransform::center(Vec2::new(100.0, 24.0));
        rt.anchored_position = Vec2::new(0.0, -35.0);
        obj.add(rt);
        obj.add(Dropdown::with_options(["A", "B", "C"]));
    }
    let _layout = compute(&scene, SCREEN);
    scene
        .get_mut(dd)
        .unwrap()
        .get_mut::<Dropdown>()
        .unwrap()
        .is_open = true;
    let layout = compute(&scene, SCREEN);
    let rect = layout.rect(dd).unwrap();
    let scale = layout.canvas_scale_for(dd);
    let dd_item_height = scene
        .get(dd)
        .unwrap()
        .get::<Dropdown>()
        .unwrap()
        .item_height;
    let options = layout::dropdown_option_rects(rect, 3, dd_item_height * scale);
    let outside_point = options[1].center();
    assert!(
        !layout.clip_rect(&scene, dd).contains(outside_point),
        "test option must lie outside the mask clip"
    );
    let mut input = Input::new();
    let mut state = UiState::new();
    input.set_mouse_position(outside_point);
    input.mouse_press(MouseButton::Left);
    let events = step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);
    assert!(
        !events
            .iter()
            .any(|e| e.kind == UiEventKind::ValueChanged && e.target == dd),
        "clipped option must not be selected: {events:?}"
    );
    let d = scene.get(dd).unwrap().get::<Dropdown>().unwrap();
    assert_eq!(d.selected_index, 0);
    assert!(!d.is_open);
}

#[test]
fn screen_space_camera_canvas_fills_viewport_and_clips_outside_it() {
    let mut scene = Scene::new("ui-camera-viewport");
    let camera_entity = add_camera(&mut scene);
    let mut camera = scene
        .get(camera_entity)
        .unwrap()
        .get::<Camera>()
        .unwrap()
        .clone();
    camera.viewport = crate::math::Rect::new(0.25, 0.25, 0.5, 0.5);
    let canvas = scene.create_game_object("CameraCanvas");
    scene.get_mut(canvas).unwrap().add(Canvas::with_render_mode(
        CanvasRenderMode::ScreenSpaceCamera,
    ));
    let button = add_button(
        &mut scene,
        canvas,
        "Wide",
        RectTransform::center(Vec2::new(400.0, 40.0)),
        Color::RED,
    );
    let camera_world = scene.world_matrix(camera_entity);
    let layout = compute_with_camera(&scene, SCREEN, Some((camera_entity, &camera, camera_world)));
    // Viewport pixels: x 100..300, top-left y 75..225 => UI bottom-left rect (100, 75, 200, 150).
    assert_eq!(
        layout.canvas_rect(canvas),
        Some(UiRect::new(100.0, 75.0, 200.0, 150.0))
    );
    assert_eq!(
        layout.rect(button),
        Some(UiRect::new(0.0, 130.0, 400.0, 40.0))
    );
    let (image, _) = render(&layout, &scene);
    let inside = pixel_at_ui(&image, Vec2::new(150.0, 150.0));
    assert!(
        inside.r > 0.8 && inside.g < 0.3,
        "pixel inside the camera viewport should be red: {inside:?}"
    );
    let outside = pixel_at_ui(&image, Vec2::new(50.0, 150.0));
    assert!(
        outside.r < 0.05 && outside.g < 0.05 && outside.b < 0.05,
        "pixel outside the camera viewport must be clipped: {outside:?}"
    );
    assert_eq!(hit_test(&scene, &layout, Vec2::new(50.0, 150.0)), None);
    assert_eq!(
        hit_test(&scene, &layout, Vec2::new(150.0, 150.0)),
        Some(button)
    );

    // Camera-plane depth follows near/far clipping; invalid distances are rejected.
    let view = layout.camera_view.as_ref().unwrap();
    assert!(view.plane_ndc_z(camera.near_clip_plane * 0.5).is_none());
    assert!(view.plane_ndc_z(camera.far_clip_plane + 1.0).is_none());
    assert!(view.plane_ndc_z(0.0).is_none());
    assert!(view.plane_ndc_z(f32::NAN).is_none());
    let z = view.plane_ndc_z(5.0).expect("plane in front of camera");
    assert!((0.0..=1.0).contains(&z), "plane depth {z}");
    assert_eq!(
        Canvas::with_render_mode(CanvasRenderMode::ScreenSpaceCamera)
            .with_plane_distance(-3.0)
            .effective_plane_distance(),
        100.0
    );
}

#[test]
fn screen_space_overlay_sorts_and_hits_above_screen_space_camera() {
    let mut scene = Scene::new("ui-camera-overlay-order");
    let camera_entity = add_camera(&mut scene);
    let camera = scene
        .get(camera_entity)
        .unwrap()
        .get::<Camera>()
        .unwrap()
        .clone();
    let camera_canvas = scene.create_game_object("CameraCanvas");
    {
        let obj = scene.get_mut(camera_canvas).unwrap();
        let mut canvas = Canvas::with_render_mode(CanvasRenderMode::ScreenSpaceCamera);
        canvas.sorting_order = 5;
        obj.add(canvas);
    }
    let camera_btn = add_button(
        &mut scene,
        camera_canvas,
        "Camera",
        RectTransform::center(Vec2::new(100.0, 60.0)),
        Color::RED,
    );
    let overlay = add_overlay_canvas(&mut scene);
    scene
        .get_mut(overlay)
        .unwrap()
        .get_mut::<Canvas>()
        .unwrap()
        .sorting_order = -5;
    let overlay_btn = add_button(
        &mut scene,
        overlay,
        "Overlay",
        RectTransform::center(Vec2::new(100.0, 60.0)),
        Color::BLUE,
    );
    let layout = layout_with(&scene, camera_entity, &camera, SCREEN);
    let order_pos = |e: Entity| layout.order.iter().position(|x| *x == e).unwrap();
    assert!(
        order_pos(camera_btn) < order_pos(overlay_btn),
        "overlay must stay on top even with a lower sorting order"
    );
    let (image, _) = render(&layout, &scene);
    let center = pixel_at_ui(&image, Vec2::new(200.0, 150.0));
    assert!(
        center.b > 0.8 && center.r < 0.2,
        "overlay should draw above the camera canvas: {center:?}"
    );
    assert_eq!(
        hit_test(&scene, &layout, Vec2::new(200.0, 150.0)),
        Some(overlay_btn),
        "hit testing must match overlay draw priority"
    );
}

#[test]
fn world_canvas_render_clips_to_partial_camera_viewport() {
    let mut scene = Scene::new("ui-world-viewport-clip");
    let camera_entity = add_camera(&mut scene);
    let mut camera = scene
        .get(camera_entity)
        .unwrap()
        .get::<Camera>()
        .unwrap()
        .clone();
    camera.viewport = crate::math::Rect::new(0.25, 0.25, 0.5, 0.5);
    // A 16 x 8 world-unit canvas at z = 0 projects wider and taller than the 200 x 150 viewport.
    let canvas = add_world_canvas(&mut scene, Vec2::new(200.0, 100.0));
    scene.set_scale(canvas, Vec3::splat(0.08));
    add_rect(
        &mut scene,
        canvas,
        "Fill",
        RectTransform::center(Vec2::new(200.0, 100.0)),
        Color::RED,
    );
    let camera_world = scene.world_matrix(camera_entity);
    let layout = compute_with_camera(&scene, SCREEN, Some((camera_entity, &camera, camera_world)));
    let mut image = ImageBuffer::new(400, 300, Color::BLACK);
    let mut stats = RenderStats::default();
    let depth = vec![f32::INFINITY; 400 * 300];
    render_ui_with_depth(&scene, &layout, &mut image, &mut stats, &depth);
    let is_red = |c: Color| c.r > 0.8 && c.g < 0.2 && c.b < 0.2;
    for inside in [
        Vec2::new(105.0, 150.0),
        Vec2::new(200.0, 80.0),
        Vec2::new(295.0, 150.0),
        Vec2::new(200.0, 220.0),
    ] {
        let c = pixel_at_ui(&image, inside);
        assert!(is_red(c), "inside viewport {inside:?} should be red: {c:?}");
    }
    // These points project onto the canvas but lie outside the camera viewport (100..300 x
    // 75..225 in UI pixels) and must stay untouched.
    for outside in [
        Vec2::new(50.0, 150.0),
        Vec2::new(350.0, 150.0),
        Vec2::new(200.0, 73.0),
        Vec2::new(200.0, 227.0),
    ] {
        let c = pixel_at_ui(&image, outside);
        assert!(
            c.r < 0.05 && c.g < 0.05 && c.b < 0.05,
            "outside viewport {outside:?} must not draw: {c:?}"
        );
    }
    assert!(stats.ui_elements >= 1);
}

fn add_world_dropdown(scene: &mut Scene, sorting_order: i32, z: f32) -> (Entity, Entity) {
    let canvas = add_world_canvas(scene, Vec2::new(200.0, 100.0));
    scene
        .get_mut(canvas)
        .unwrap()
        .get_mut::<Canvas>()
        .unwrap()
        .sorting_order = sorting_order;
    scene.set_position(canvas, Vec3::new(0.0, 0.0, z));
    let dd = scene.create_child(canvas, "Dropdown").unwrap();
    {
        let obj = scene.get_mut(dd).unwrap();
        obj.add(RectTransform::center(Vec2::new(160.0, 24.0)));
        let mut dropdown = Dropdown::with_options(["A", "B", "C"]);
        dropdown.is_open = true;
        obj.add(dropdown);
    }
    (canvas, dd)
}

#[test]
fn invalid_depth_buffer_falls_back_to_draw_order_for_world_canvases() {
    let mut scene = Scene::new("invalid-depth");
    let camera_entity = add_camera(&mut scene);
    let camera = scene
        .get(camera_entity)
        .unwrap()
        .get::<Camera>()
        .unwrap()
        .clone();
    let near_canvas = add_world_canvas(&mut scene, Vec2::new(200.0, 100.0));
    scene.set_position(near_canvas, Vec3::new(0.0, 0.0, 0.0));
    let near_button = add_button(
        &mut scene,
        near_canvas,
        "Near",
        RectTransform::center(Vec2::new(160.0, 80.0)),
        Color::RED,
    );
    let far_canvas = add_world_canvas(&mut scene, Vec2::new(200.0, 100.0));
    scene
        .get_mut(far_canvas)
        .unwrap()
        .get_mut::<Canvas>()
        .unwrap()
        .sorting_order = 10;
    scene.set_position(far_canvas, Vec3::new(0.0, 0.0, 1.0));
    let far_button = add_button(
        &mut scene,
        far_canvas,
        "Far",
        RectTransform::center(Vec2::new(160.0, 80.0)),
        Color::GREEN,
    );
    let center = Vec2::new(200.0, 150.0);
    let layout = layout_with(&scene, camera_entity, &camera, SCREEN);
    assert_eq!(hit_test(&scene, &layout, center), Some(far_button));

    // A wrong-sized buffer must behave like no depth at all rather than switching to nearest
    // world-canvas ordering.
    let bad = vec![0.0; 3];
    assert_eq!(
        hit_test_with_depth(&scene, &layout, center, &bad),
        Some(far_button),
        "invalid depth buffer must fall back to draw order"
    );
    let depth = vec![f32::INFINITY; 400 * 300];
    assert_eq!(
        hit_test_with_depth(&scene, &layout, center, &depth),
        Some(near_button),
        "valid depth buffer picks the nearest world canvas"
    );
}

#[test]
fn world_space_dropdown_popups_pick_nearest_canvas() {
    let mut scene = Scene::new("popup-depth");
    let camera_entity = add_camera(&mut scene);
    let camera = scene
        .get(camera_entity)
        .unwrap()
        .get::<Camera>()
        .unwrap()
        .clone();
    let (_near_canvas, near_dd) = add_world_dropdown(&mut scene, 0, 0.0);
    let (_far_canvas, far_dd) = add_world_dropdown(&mut scene, 10, 1.0);
    let layout = layout_with(&scene, camera_entity, &camera, SCREEN);
    let dd_rect = layout.rect(near_dd).unwrap();
    let scale = layout.canvas_scale_for(near_dd);
    let item_height = scene
        .get(near_dd)
        .unwrap()
        .get::<Dropdown>()
        .unwrap()
        .item_height;
    let options = layout::dropdown_option_rects(dd_rect, 3, item_height * scale);
    let local = options[1].center();
    let point = layout
        .local_to_screen(&scene, near_dd, local)
        .expect("popup option must project on screen");
    let depth = vec![f32::INFINITY; 400 * 300];
    let mut input = Input::new();
    input.set_mouse_position(point);
    input.mouse_press(MouseButton::Left);
    let mut state = UiState::new();
    step_ui_with_depth(&mut scene, &input, &layout, &mut state, 1.0 / 60.0, &depth);
    let near = scene.get(near_dd).unwrap().get::<Dropdown>().unwrap();
    let far = scene.get(far_dd).unwrap().get::<Dropdown>().unwrap();
    assert_eq!(
        near.selected_index, 1,
        "nearest world-space popup must take the option click"
    );
    assert_eq!(
        far.selected_index, 0,
        "farther world-space popup must not take the option click"
    );
}

#[test]
fn hidden_world_dropdown_popup_ignores_option_click_behind_scene_depth() {
    let mut scene = Scene::new("popup-occluded");
    let camera_entity = add_camera(&mut scene);
    let camera = scene
        .get(camera_entity)
        .unwrap()
        .get::<Camera>()
        .unwrap()
        .clone();
    let (_canvas, dd) = add_world_dropdown(&mut scene, 0, 0.0);
    let layout = layout_with(&scene, camera_entity, &camera, SCREEN);
    let dd_rect = layout.rect(dd).unwrap();
    let scale = layout.canvas_scale_for(dd);
    let item_height = scene
        .get(dd)
        .unwrap()
        .get::<Dropdown>()
        .unwrap()
        .item_height;
    let options = layout::dropdown_option_rects(dd_rect, 3, item_height * scale);
    let local = options[1].center();
    let point = layout
        .local_to_screen(&scene, dd, local)
        .expect("popup option must project on screen");
    let mut depth = vec![f32::INFINITY; 400 * 300];
    let px = point.x.floor() as usize;
    let py = (300.0 - point.y).floor() as usize;
    depth[py * 400 + px] = 0.1;
    let mut input = Input::new();
    input.set_mouse_position(point);
    input.mouse_press(MouseButton::Left);
    let mut state = UiState::new();
    step_ui_with_depth(&mut scene, &input, &layout, &mut state, 1.0 / 60.0, &depth);
    let dropdown = scene.get(dd).unwrap().get::<Dropdown>().unwrap();
    assert_eq!(
        dropdown.selected_index, 0,
        "occluded popup option must not be selected"
    );
}

#[test]
fn depth_aware_hit_test_skips_occluded_world_button_and_keeps_overlay() {
    let mut scene = Scene::new("ui-depth-pick");
    let camera_entity = add_camera(&mut scene);
    let camera = scene
        .get(camera_entity)
        .unwrap()
        .get::<Camera>()
        .unwrap()
        .clone();
    let canvas = add_world_canvas(&mut scene, Vec2::new(200.0, 100.0));
    scene.set_position(canvas, Vec3::new(0.0, 0.0, 1.0));
    let button = add_button(
        &mut scene,
        canvas,
        "World",
        RectTransform::center(Vec2::new(160.0, 80.0)),
        Color::RED,
    );
    let layout = layout_with(&scene, camera_entity, &camera, SCREEN);
    assert_eq!(
        hit_test(&scene, &layout, Vec2::new(200.0, 150.0)),
        Some(button)
    );

    // A nearer scene surface at the center hides the button there, but not at its visible edge.
    let mut depth = vec![f32::INFINITY; 400 * 300];
    let center_idx = (300 - 150) * 400 + 200;
    depth[center_idx] = 0.2;
    assert_eq!(
        hit_test_with_depth(&scene, &layout, Vec2::new(200.0, 150.0), &depth),
        None,
        "button behind a nearer scene surface must not be picked"
    );
    assert_eq!(
        hit_test_with_depth(&scene, &layout, Vec2::new(226.0, 150.0), &depth),
        Some(button),
        "unoccluded button edge must still be picked"
    );

    // Overlay canvases ignore scene depth entirely.
    let overlay = add_overlay_canvas(&mut scene);
    let overlay_button = add_button(
        &mut scene,
        overlay,
        "Overlay",
        RectTransform::center(Vec2::new(160.0, 80.0)),
        Color::BLUE,
    );
    let layout = layout_with(&scene, camera_entity, &camera, SCREEN);
    assert_eq!(
        hit_test_with_depth(&scene, &layout, Vec2::new(200.0, 150.0), &depth),
        Some(overlay_button),
        "overlay button must ignore scene depth"
    );
}
