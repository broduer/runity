//! UI layout tests.

use super::*;

#[test]
fn anchor_stretch_and_pivot_math() {
    let rt = RectTransform::top_left(Vec2::new(50.0, 20.0), 10.0);
    let screen = Rect::new(0.0, 0.0, 800.0, 600.0);
    let r = rt.rect_in_parent(screen);
    assert!(
        (r.x - 10.0).abs() < 1e-4 && (r.y - 570.0).abs() < 1e-4,
        "top-left {r:?}"
    );
    assert!((r.width - 50.0).abs() < 1e-4 && (r.height - 20.0).abs() < 1e-4);
    let c = RectTransform::center(Vec2::new(100.0, 50.0)).rect_in_parent(screen);
    assert!(
        (c.x - 350.0).abs() < 1e-4 && (c.y - 275.0).abs() < 1e-4,
        "center {c:?}"
    );

    let stretch = RectTransform::stretch_full();
    let s = stretch.rect_in_parent(Rect::new(10.0, 20.0, 300.0, 200.0));
    assert!((s.x - 10.0).abs() < 1e-4 && (s.y - 20.0).abs() < 1e-4);
    assert!((s.width - 300.0).abs() < 1e-4 && (s.height - 200.0).abs() < 1e-4);

    // Stretch with margins: anchors fill parent, size_delta shrinks, anchored_position offsets.
    let mut margin = RectTransform {
        anchor_min: Vec2::ZERO,
        anchor_max: Vec2::ONE,
        anchored_position: Vec2::new(5.0, 0.0),
        size_delta: Vec2::new(-20.0, -10.0),
        pivot: Vec2::new(0.0, 0.0),
    };
    margin.anchored_position = Vec2::new(5.0, 5.0);
    let m = margin.rect_in_parent(Rect::new(0.0, 0.0, 200.0, 100.0));
    assert!(
        (m.x - 5.0).abs() < 1e-4 && (m.y - 5.0).abs() < 1e-4,
        "margin {m:?}"
    );
    assert!(
        (m.width - 180.0).abs() < 1e-4 && (m.height - 90.0).abs() < 1e-4,
        "margin size {m:?}"
    );

    // Right-anchored pivot (0,0) extends left from the right edge.
    let br = RectTransform::bottom_right(Vec2::new(40.0, 30.0), 5.0).rect_in_parent(screen);
    assert!(
        (br.x - 755.0).abs() < 1e-4 && (br.y - 5.0).abs() < 1e-4,
        "bottom right {br:?}"
    );

    // Degenerate / NaN values stay finite.
    let bad = RectTransform {
        anchor_min: Vec2::new(f32::NAN, 0.0),
        anchor_max: Vec2::new(2.0, -1.0),
        anchored_position: Vec2::new(f32::INFINITY, 0.0),
        size_delta: Vec2::new(f32::NAN, -50.0),
        pivot: Vec2::new(f32::NAN, 3.0),
    };
    let b = bad.rect_in_parent(screen);
    assert!(
        b.x.is_finite()
            && b.y.is_finite()
            && b.width.is_finite()
            && b.height.is_finite()
            && b.width >= 0.0
            && b.height >= 0.0
    );
}

#[test]
fn ui_layout_builds_nested_anchor_rects() {
    let (mut scene, canvas) = scene_with_canvas();
    let panel = add_ui(&mut scene, canvas, "Panel", RectTransform::stretch_full());
    scene
        .get_mut(panel)
        .unwrap()
        .add(RectTransform::stretch_full());
    let child = add_ui(
        &mut scene,
        panel,
        "Child",
        RectTransform::center(Vec2::new(50.0, 50.0)),
    );
    let layout = compute(&scene, Vec2::new(400.0, 300.0));
    assert_eq!(layout.order, vec![panel, child]);
    let pr = layout.rect(panel).unwrap();
    assert_eq!(pr, UiRect::new(0.0, 0.0, 400.0, 300.0));
    let cr = layout.rect(child).unwrap();
    assert!(
        (cr.x - 175.0).abs() < 1e-4 && (cr.y - 125.0).abs() < 1e-4,
        "child rect {cr:?}"
    );
    assert_eq!(layout.topmost_at(Vec2::new(200.0, 150.0)), Some(child));
    assert_eq!(
        layout.clip_rect(&scene, child),
        UiRect::new(0.0, 0.0, 400.0, 300.0)
    );

    // Disabled canvas and inactive objects are excluded.
    scene
        .get_mut(canvas)
        .unwrap()
        .get_mut::<Canvas>()
        .unwrap()
        .enabled = false;
    assert!(compute(&scene, Vec2::new(400.0, 300.0)).is_empty());
    scene
        .get_mut(canvas)
        .unwrap()
        .get_mut::<Canvas>()
        .unwrap()
        .enabled = true;
    scene.set_active(panel, false);
    assert!(compute(&scene, Vec2::new(400.0, 300.0)).is_empty());
}
