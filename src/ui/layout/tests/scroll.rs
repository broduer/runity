//! UI layout tests.

use super::*;

#[test]
fn scrollrect_shifts_and_clips_overflowing_content() {
    let (mut scene, canvas) = scene_with_canvas();
    let view = add_ui(
        &mut scene,
        canvas,
        "Scroll",
        RectTransform::top_left(Vec2::new(200.0, 100.0), 10.0),
    );
    let mut sr = ScrollRect::new();
    sr.vertical = true;
    sr.vertical_normalized_position = 0.0;
    scene.get_mut(view).unwrap().add(sr);
    let content = add_ui(
        &mut scene,
        view,
        "Content",
        RectTransform {
            anchor_min: Vec2::new(0.0, 1.0),
            anchor_max: Vec2::new(1.0, 1.0),
            anchored_position: Vec2::ZERO,
            size_delta: Vec2::new(0.0, 0.0),
            pivot: Vec2::new(0.5, 1.0),
        },
    );
    scene
        .get_mut(content)
        .unwrap()
        .add(LayoutElement::preferred(0.0, 250.0));
    scene.get_mut(content).unwrap().add(ContentSizeFitter {
        horizontal_fit: FitMode::Unconstrained,
        vertical_fit: FitMode::PreferredSize,
        enabled: true,
    });
    let item = add_ui(
        &mut scene,
        content,
        "Item",
        RectTransform::top_left(Vec2::new(50.0, 20.0), 0.0),
    );
    let layout = compute(&scene, Vec2::new(800.0, 600.0));
    let vr = layout.rect(view).unwrap();
    let cr0 = layout.rect(content).unwrap();
    assert!((cr0.height - 250.0).abs() < 1e-3, "content height {cr0:?}");
    // Top of content aligned with viewport top at normalized 0.
    assert!(
        (cr0.y_max() - vr.y_max()).abs() < 1e-3,
        "content top {cr0:?} view {vr:?}"
    );
    let ir = layout.rect(item).unwrap();
    let clip = layout.clip_rect(&scene, item);
    assert!(
        clip.intersect(vr).is_some() && (clip.height - vr.height).abs() < 1e-3,
        "item clipped to viewport {clip:?}"
    );

    // Scrolled to the bottom: content shifts up by overflow (150) so its bottom meets the viewport bottom.
    scene
        .get_mut(view)
        .unwrap()
        .get_mut::<ScrollRect>()
        .unwrap()
        .vertical_normalized_position = 1.0;
    let layout = compute(&scene, Vec2::new(800.0, 600.0));
    let cr1 = layout.rect(content).unwrap();
    let ir1 = layout.rect(item).unwrap();
    assert!(
        (cr1.y_min() - vr.y_min()).abs() < 1e-3,
        "content bottom aligns at norm 1: {cr1:?} vs {vr:?}"
    );
    assert!(
        (ir1.y - (ir.y + 150.0)).abs() < 1e-3,
        "descendants move with content: {ir:?} -> {ir1:?}"
    );
}
