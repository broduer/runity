//! uGUI-style UI: RectTransform anchors, layout groups, fitters, widgets, pointer/keyboard
//! events, clipping and a CPU renderer with a built-in bitmap font.
//!
//! Coordinate space: screen pixels, origin at the bottom-left, +Y up. Pointer positions from
//! [`crate::core::Input`] use the same space. `ScreenSpaceOverlay` and `ScreenSpaceCamera`
//! canvases use screen pixels; `ScreenSpaceCamera` canvases fill the rendering camera viewport
//! and are depth-tested at their `Canvas::plane_distance`. `WorldSpace` canvases are laid out in
//! canvas-local units and are projected, rendered and picked through the active camera when
//! camera context is supplied to [`compute_with_camera`] or [`render_ui_with_camera`].
//! [`render_ui_with_depth`] and [`render_ui_camera_layers`] use the rendered world-surface depth
//! buffer (opaque and transparent geometry plus tilemaps) to occlude world-space and camera-plane
//! canvases behind 3D geometry. [`hit_test_with_depth`] and [`step_ui_with_depth`] use the same
//! depth buffer for picking, skipping hidden canvases, and overlapping world-space canvases compare
//! depth during both rendering and picking. Render and hit-test classes from lowest to highest are
//! `WorldSpace`, `ScreenSpaceCamera` and `ScreenSpaceOverlay`; overlay canvases are drawn once
//! after all cameras and ignore scene depth.

pub mod components;
pub mod events;
pub mod font;
pub mod layout;
pub mod render;

pub use components::*;
pub use events::{
    find_widget, hit_test, hit_test_with_depth, step_ui, step_ui_with_depth, widget_kind, UiEvent,
    UiEventKind, UiState, WidgetKind,
};

/// Smallest normalized-device-depth tolerance used when no camera clip range is available.
pub(crate) const DEPTH_FALLBACK_NDC: f32 = 1e-7;

/// Tolerance in normalized device depth at `ndc_z` for the layout camera.
///
/// The tolerance corresponds to a small world-space separation, so coplanar UI does not flicker
/// while distant overlapping canvases can still be ordered by depth.
pub(crate) fn ui_depth_tolerance(layout: &UiLayout, ndc_z: f32) -> f32 {
    layout
        .camera_view
        .as_ref()
        .map(|view| view.depth_tolerance(ndc_z))
        .unwrap_or(DEPTH_FALLBACK_NDC)
}

/// True when `front` lies in front of `back`, allowing `tolerance` in normalized device depth.
pub(crate) fn depth_in_front(front: f32, back: f32, tolerance: f32) -> bool {
    front <= back + tolerance
}
pub use layout::{
    compute, compute_with_camera, directional_fraction, directional_point, dropdown_option_rects,
    UiCamera, UiLayout, UiRect,
};
pub use render::{
    render_ui, render_ui_camera_layers, render_ui_overlay, render_ui_with_camera,
    render_ui_with_depth,
};

impl UiLayout {
    /// Convenience associated function; same as [`compute`].
    pub fn compute(scene: &crate::core::Scene, screen_size: crate::math::Vec2) -> UiLayout {
        compute(scene, screen_size)
    }
}

#[cfg(test)]
mod world_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{Entity, Scene};
    use crate::math::{Color, Vec2};
    use crate::render::{ImageBuffer, RenderStats, Texture2D};

    fn setup() -> (Scene, Entity) {
        let mut scene = Scene::new("ui-render");
        let canvas = scene.create_game_object("Canvas");
        scene.get_mut(canvas).unwrap().add(Canvas::new());
        (scene, canvas)
    }

    fn add(scene: &mut Scene, canvas: Entity, name: &str, rt: RectTransform) -> Entity {
        let e = scene.create_child(canvas, name).unwrap();
        scene.get_mut(e).unwrap().add(rt);
        e
    }

    #[test]
    fn text_renders_pixels_and_is_deterministic() {
        let (mut scene, canvas) = setup();
        let label = add(
            &mut scene,
            canvas,
            "Label",
            RectTransform::center(Vec2::new(120.0, 30.0)),
        );
        scene.get_mut(label).unwrap().add(
            Text::new("Hello UI 42", 10.0)
                .with_color(Color::WHITE)
                .with_alignment(TextAlignment::MiddleCenter),
        );
        let layout = UiLayout::compute(&scene, Vec2::new(400.0, 300.0));
        let mut img = ImageBuffer::new(400, 300, Color::BLACK);
        let mut stats = RenderStats::default();
        render_ui(&scene, &layout, &mut img, &mut stats);
        let lit = img.count_pixels_different_from(Color::BLACK, 0.05);
        assert!(lit > 40, "text should draw visible pixels, got {lit}");
        assert_eq!(stats.ui_elements, 1);
        assert!(stats.draw_calls >= 1 && stats.fragments_shaded >= 40);
        // All lit pixels lie inside the label rect (centered text alignment).
        let rect = layout.rect(label).unwrap();
        for y in 0..img.height {
            for x in 0..img.width {
                if img.pixel(x, y) != Color::BLACK {
                    let ux = x as f32 + 0.5;
                    let uy = img.height as f32 - y as f32 - 0.5;
                    assert!(
                        rect.contains(Vec2::new(ux, uy)),
                        "text pixel outside rect at ({ux},{uy}) rect {rect:?}"
                    );
                }
            }
        }
        let mut img2 = ImageBuffer::new(400, 300, Color::BLACK);
        let mut stats2 = RenderStats::default();
        render_ui(&scene, &layout, &mut img2, &mut stats2);
        assert_eq!(img.pixels, img2.pixels);

        // Wrapped text uses multiple lines and stays inside its rect.
        let wrap_e = add(
            &mut scene,
            canvas,
            "Wrap",
            RectTransform::top_left(Vec2::new(60.0, 80.0), 10.0),
        );
        scene
            .get_mut(wrap_e)
            .unwrap()
            .get_mut::<RectTransform>()
            .unwrap()
            .anchored_position = Vec2::new(20.0, -150.0);
        scene
            .get_mut(wrap_e)
            .unwrap()
            .add(Text::new("WRAP THIS LONG TEXT", 10.0).with_wrap(true));
        let layout = UiLayout::compute(&scene, Vec2::new(400.0, 300.0));
        let mut img3 = ImageBuffer::new(400, 300, Color::BLACK);
        let mut stats3 = RenderStats::default();
        render_ui(&scene, &layout, &mut img3, &mut stats3);
        assert_eq!(stats3.ui_elements, 2);
        assert!(img3.count_pixels_different_from(Color::BLACK, 0.05) > 40);
    }

    #[test]
    fn image_and_raw_image_draw_textures_and_colors() {
        let (mut scene, canvas) = setup();
        let tex = Texture2D::from_fn("stripes", 2, 2, |x, _y| {
            if x == 0 {
                Color::RED
            } else {
                Color::BLUE
            }
        });
        let img_e = add(
            &mut scene,
            canvas,
            "Image",
            RectTransform::bottom_left(Vec2::new(20.0, 20.0), 10.0),
        );
        scene
            .get_mut(img_e)
            .unwrap()
            .add(Image::textured(tex.clone()));
        let raw_e = add(
            &mut scene,
            canvas,
            "Raw",
            RectTransform::bottom_left(Vec2::new(20.0, 20.0), 40.0),
        );
        let mut raw =
            RawImage::new(tex.clone()).with_uv_rect(crate::math::Rect::new(0.5, 0.0, 0.5, 1.0));
        raw.color = Color::WHITE;
        scene.get_mut(raw_e).unwrap().add(raw);
        let solid_e = add(
            &mut scene,
            canvas,
            "Solid",
            RectTransform::bottom_left(Vec2::new(20.0, 20.0), 70.0),
        );
        scene
            .get_mut(solid_e)
            .unwrap()
            .add(Image::colored(Color::rgb(0.2, 0.9, 0.3)));
        let layout = UiLayout::compute(&scene, Vec2::new(400.0, 300.0));
        let mut img = ImageBuffer::new(400, 300, Color::BLACK);
        let mut stats = RenderStats::default();
        render_ui(&scene, &layout, &mut img, &mut stats);
        // Image at UI (10..30, 10..30): left half red, right half blue.
        let py = 300 - 1 - 20;
        let left = img.pixel(14, py);
        let right = img.pixel(25, py);
        assert!(left.r > 0.8 && left.b < 0.2, "left texel red: {left:?}");
        assert!(
            right.b > 0.8 && right.r < 0.2,
            "right texel blue: {right:?}"
        );
        // RawImage at UI (40..60, 40..60) samples only the right (blue) half of the texture.
        let raw_px = img.pixel(50, 300 - 1 - 50);
        assert!(
            raw_px.b > 0.8 && raw_px.r < 0.2,
            "raw image sampled blue half: {raw_px:?}"
        );
        // Solid image at UI (70..90, 70..90).
        let solid_px = img.pixel(80, 300 - 1 - 80);
        assert!(
            (solid_px.r - 0.2).abs() < 0.02 && solid_px.g > 0.85,
            "solid color: {solid_px:?}"
        );
        assert_eq!(stats.ui_elements, 3);
        // Textures with alpha blend over the background.
        let transparent = Texture2D::new("half", 2, 2, Color::new(1.0, 0.0, 0.0, 0.5));
        let blend_e = add(
            &mut scene,
            canvas,
            "Blend",
            RectTransform::bottom_left(Vec2::new(10.0, 10.0), 120.0),
        );
        scene
            .get_mut(blend_e)
            .unwrap()
            .add(Image::textured(transparent));
        let layout = UiLayout::compute(&scene, Vec2::new(400.0, 300.0));
        let mut img2 = ImageBuffer::new(400, 300, Color::BLACK);
        let mut stats2 = RenderStats::default();
        render_ui(&scene, &layout, &mut img2, &mut stats2);
        let blended = img2.pixel(125, 300 - 1 - 125);
        assert!(
            (blended.r - 0.5).abs() < 0.05 && blended.b < 0.05,
            "half-alpha red over black: {blended:?}"
        );
    }

    #[test]
    fn rect_mask_2d_clips_children() {
        let (mut scene, canvas) = setup();
        let parent = add(
            &mut scene,
            canvas,
            "Mask",
            RectTransform::top_left(Vec2::new(40.0, 40.0), 50.0),
        );
        scene
            .get_mut(parent)
            .unwrap()
            .add(Image::colored(Color::from_rgb8(20, 40, 200)));
        scene.get_mut(parent).unwrap().add(RectMask2D::new());
        let child = scene.create_child(parent, "Child").unwrap();
        let rt = RectTransform {
            anchor_min: Vec2::ZERO,
            anchor_max: Vec2::ZERO,
            anchored_position: Vec2::new(-20.0, -20.0),
            size_delta: Vec2::new(80.0, 80.0),
            pivot: Vec2::ZERO,
        };
        scene.get_mut(child).unwrap().add(rt);
        scene
            .get_mut(child)
            .unwrap()
            .add(Image::colored(Color::from_rgb8(220, 30, 30)));
        let layout = UiLayout::compute(&scene, Vec2::new(400.0, 300.0));
        let pr = layout.rect(parent).unwrap();
        let cr = layout.rect(child).unwrap();
        assert!(
            cr.x < pr.x && cr.y < pr.y && cr.x_max() > pr.x_max() && cr.y_max() > pr.y_max(),
            "child overflows mask: {cr:?} vs {pr:?}"
        );
        let mut img = ImageBuffer::new(400, 300, Color::BLACK);
        let mut stats = RenderStats::default();
        render_ui(&scene, &layout, &mut img, &mut stats);
        let inside = img.pixel(60, 300 - 1 - 230);
        assert!(
            inside.r > 0.8 && inside.b < 0.2,
            "child visible inside mask: {inside:?}"
        );
        let outside_left = img.pixel(35, 300 - 1 - 195);
        assert_eq!(
            outside_left,
            Color::BLACK,
            "child clipped left/below the mask"
        );
        let outside_top = img.pixel(60, 300 - 1 - 255);
        assert_eq!(outside_top, Color::BLACK, "child clipped above the mask");
        // Parent itself inside its rect shows red child over blue parent.
        let parent_only = img.pixel(52, 300 - 1 - 212);
        assert!(
            parent_only.r > 0.8,
            "child covers masked area: {parent_only:?}"
        );
        // Text is clipped as well.
        let label = scene.create_child(parent, "ClippedText").unwrap();
        scene
            .get_mut(label)
            .unwrap()
            .add(RectTransform::top_left(Vec2::new(200.0, 40.0), 0.0));
        scene
            .get_mut(label)
            .unwrap()
            .add(Text::new("OUTSIDE", 10.0).with_color(Color::WHITE));
        let layout = UiLayout::compute(&scene, Vec2::new(400.0, 300.0));
        let mut img2 = ImageBuffer::new(400, 300, Color::BLACK);
        let mut stats2 = RenderStats::default();
        render_ui(&scene, &layout, &mut img2, &mut stats2);
        // The label lies entirely outside the mask; no white text pixels appear there.
        let lr = layout.rect(label).unwrap();
        let mut white_outside = 0;
        for y in 0..img2.height {
            for x in 0..img2.width {
                let ux = x as f32 + 0.5;
                let uy = img2.height as f32 - y as f32 - 0.5;
                if lr.contains(Vec2::new(ux, uy)) && !pr.contains(Vec2::new(ux, uy)) {
                    let p = img2.pixel(x, y);
                    if p.r > 0.5 && p.g > 0.5 && p.b > 0.5 {
                        white_outside += 1;
                    }
                }
            }
        }
        assert_eq!(
            white_outside, 0,
            "clipped text must not paint outside the mask"
        );
    }

    #[test]
    fn widget_visuals_draw_button_toggle_slider_scrollbar_input_and_dropdown() {
        let (mut scene, canvas) = setup();
        let btn = add(
            &mut scene,
            canvas,
            "Button",
            RectTransform::top_left(Vec2::new(80.0, 24.0), 10.0),
        );
        scene.get_mut(btn).unwrap().add(Button::new());
        let toggle = add(
            &mut scene,
            canvas,
            "Toggle",
            RectTransform::top_left(Vec2::new(24.0, 24.0), 100.0),
        );
        scene
            .get_mut(toggle)
            .unwrap()
            .get_mut::<RectTransform>()
            .unwrap()
            .anchored_position = Vec2::new(100.0, -10.0);
        scene.get_mut(toggle).unwrap().add(Toggle::new(true));
        let slider = add(
            &mut scene,
            canvas,
            "Slider",
            RectTransform::top_left(Vec2::new(120.0, 20.0), 10.0),
        );
        scene
            .get_mut(slider)
            .unwrap()
            .get_mut::<RectTransform>()
            .unwrap()
            .anchored_position = Vec2::new(10.0, -50.0);
        scene
            .get_mut(slider)
            .unwrap()
            .add(Slider::new(0.0, 1.0, 0.5));
        let scrollbar = add(
            &mut scene,
            canvas,
            "Scrollbar",
            RectTransform::top_left(Vec2::new(20.0, 80.0), 10.0),
        );
        scene
            .get_mut(scrollbar)
            .unwrap()
            .get_mut::<RectTransform>()
            .unwrap()
            .anchored_position = Vec2::new(360.0, -80.0);
        scene.get_mut(scrollbar).unwrap().add(Scrollbar::new(0.25));
        let field = add(
            &mut scene,
            canvas,
            "Field",
            RectTransform::top_left(Vec2::new(150.0, 24.0), 10.0),
        );
        scene
            .get_mut(field)
            .unwrap()
            .get_mut::<RectTransform>()
            .unwrap()
            .anchored_position = Vec2::new(10.0, -90.0);
        scene.get_mut(field).unwrap().add(InputField::new("abc"));
        let dd = add(
            &mut scene,
            canvas,
            "Dropdown",
            RectTransform::top_left(Vec2::new(150.0, 24.0), 10.0),
        );
        scene
            .get_mut(dd)
            .unwrap()
            .get_mut::<RectTransform>()
            .unwrap()
            .anchored_position = Vec2::new(10.0, -130.0);
        let mut dropdown = Dropdown::with_options(["One", "Two", "Three"]);
        dropdown.is_open = true;
        dropdown.selected_index = 1;
        scene.get_mut(dd).unwrap().add(dropdown);
        let layout = UiLayout::compute(&scene, Vec2::new(400.0, 300.0));
        let mut img = ImageBuffer::new(400, 300, Color::BLACK);
        let mut stats = RenderStats::default();
        render_ui(&scene, &layout, &mut img, &mut stats);
        assert!(
            stats.ui_elements >= 6,
            "all widgets paint something: {}",
            stats.ui_elements
        );
        assert!(img.count_pixels_different_from(Color::BLACK, 0.05) > 200);

        // Toggle (on): checkbox center is blue (check color) and brighter than the box edges.
        let tr = layout.rect(toggle).unwrap();
        let box_s = (tr.height - 4.0).clamp(6.0, 28.0);
        let check_px = img.pixel(
            (tr.x + box_s * 0.5) as usize,
            (300.0 - (tr.y + tr.height * 0.5)) as usize,
        );
        assert!(
            check_px.b > check_px.r && check_px.b > 0.5,
            "toggle check mark should be blue: {check_px:?}"
        );

        // Slider handle at 50% is light (handle color).
        let sr = layout.rect(slider).unwrap();
        let handle_px = img.pixel((sr.center().x) as usize, (300.0 - sr.center().y) as usize);
        assert!(
            handle_px.r > 0.6 && handle_px.g > 0.6 && handle_px.b > 0.6,
            "slider handle at midpoint: {handle_px:?}"
        );

        // Button default background when no Image is attached.
        let br = layout.rect(btn).unwrap();
        let btn_px = img.pixel((br.center().x) as usize, (300.0 - br.center().y) as usize);
        assert!(
            btn_px.r > 0.5 && btn_px.b > 0.5,
            "button background drawn: {btn_px:?}"
        );

        // Dropdown popup is drawn below the header (option 0 near y = header bottom - item_height/2).
        let dr = layout.rect(dd).unwrap();
        let opts = dropdown_option_rects(dr, 3, 24.0);
        let opt_px = img.pixel(
            (opts[0].x + 4.0) as usize,
            (300.0 - opts[0].center().y) as usize,
        );
        assert_ne!(
            opt_px,
            Color::BLACK,
            "dropdown popup option should be painted"
        );
        let selected_px = img.pixel(
            (opts[1].x + 4.0) as usize,
            (300.0 - opts[1].center().y) as usize,
        );
        assert!(
            selected_px.b > selected_px.r,
            "selected option uses highlight color: {selected_px:?}"
        );

        // Disabled canvas renders nothing.
        scene
            .get_mut(canvas)
            .unwrap()
            .get_mut::<Canvas>()
            .unwrap()
            .enabled = false;
        let layout = UiLayout::compute(&scene, Vec2::new(400.0, 300.0));
        let mut img2 = ImageBuffer::new(400, 300, Color::BLACK);
        let mut stats2 = RenderStats::default();
        render_ui(&scene, &layout, &mut img2, &mut stats2);
        assert_eq!(img2.count_pixels_different_from(Color::BLACK, 0.05), 0);
        assert_eq!(stats2.ui_elements, 0);
    }

    #[test]
    fn canvas_sorting_order_controls_overlap_and_hit_order() {
        let mut scene = Scene::new("ui-sort");
        let low = scene.create_game_object("Low");
        scene
            .get_mut(low)
            .unwrap()
            .add(Canvas::new().with_sorting_order(0));
        let high = scene.create_game_object("High");
        scene
            .get_mut(high)
            .unwrap()
            .add(Canvas::new().with_sorting_order(10));
        let low_panel = scene.create_child(low, "LowPanel").unwrap();
        scene
            .get_mut(low_panel)
            .unwrap()
            .add(RectTransform::center(Vec2::new(100.0, 100.0)));
        scene
            .get_mut(low_panel)
            .unwrap()
            .add(Image::colored(Color::RED));
        let high_panel = scene.create_child(high, "HighPanel").unwrap();
        let mut rt = RectTransform::center(Vec2::new(60.0, 60.0));
        rt.anchored_position = Vec2::new(0.0, 0.0);
        scene.get_mut(high_panel).unwrap().add(rt);
        scene
            .get_mut(high_panel)
            .unwrap()
            .add(Image::colored(Color::BLUE));
        let layout = UiLayout::compute(&scene, Vec2::new(200.0, 200.0));
        let mut img = ImageBuffer::new(200, 200, Color::BLACK);
        let mut stats = RenderStats::default();
        render_ui(&scene, &layout, &mut img, &mut stats);
        let center = img.pixel(100, 100);
        assert!(
            center.b > 0.8 && center.r < 0.2,
            "higher sorting order canvas draws on top: {center:?}"
        );
        // Topmost hit at center belongs to the high canvas.
        assert_eq!(layout.topmost_at(Vec2::new(100.0, 100.0)), Some(high_panel));
        // Outside the high panel but inside the low panel the low canvas shows red.
        let edge = img.pixel(55, 100);
        assert!(
            edge.r > 0.8 && edge.b < 0.2,
            "low canvas visible around high panel: {edge:?}"
        );
    }
}
