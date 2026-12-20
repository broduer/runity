//! UI layout tests.

use super::*;

#[test]
fn content_size_fitter_and_aspect_fitter() {
    let (mut scene, canvas) = scene_with_canvas();
    let panel = add_ui(
        &mut scene,
        canvas,
        "Panel",
        RectTransform::center(Vec2::new(10.0, 10.0)),
    );
    // child total 3*60 + 2*5 = 190 wide, padding 2*5 = 10 -> 200
    let mut h = HorizontalLayoutGroup::new(5.0).with_padding(UiPadding::all(5.0));
    h.control_child_width = true;
    h.control_child_height = true;
    scene.get_mut(panel).unwrap().add(h);
    scene
        .get_mut(panel)
        .unwrap()
        .add(ContentSizeFitter::preferred_size());
    let mut kids = Vec::new();
    for i in 0..3 {
        let c = add_ui(
            &mut scene,
            panel,
            &format!("K{i}"),
            RectTransform::default(),
        );
        scene
            .get_mut(c)
            .unwrap()
            .add(LayoutElement::preferred(60.0, 25.0 + i as f32 * 5.0));
        kids.push(c);
    }
    let layout = compute(&scene, Vec2::new(800.0, 600.0));
    let pr = layout.rect(panel).unwrap();
    assert!((pr.width - 200.0).abs() < 1e-3, "fitted width {pr:?}");
    assert!(
        (pr.height - 45.0).abs() < 1e-3,
        "fitted height = padding 10 + tallest child 35 -> 45: {pr:?}"
    );
    // Pivot stays centered at the screen center.
    assert!(
        (pr.center().x - 400.0).abs() < 1e-3 && (pr.center().y - 300.0).abs() < 1e-3,
        "center kept {pr:?}"
    );
    let k0 = layout.rect(kids[0]).unwrap();
    assert!(
        (k0.width - 60.0).abs() < 1e-3 && (k0.height - 35.0).abs() < 1e-3,
        "controlled child size {k0:?}"
    );

    // Text fitter uses measured text size.
    let label = add_ui(
        &mut scene,
        canvas,
        "Label",
        RectTransform::center(Vec2::new(1.0, 1.0)),
    );
    scene.get_mut(label).unwrap().add(Text::new("AB", 10.0));
    scene
        .get_mut(label)
        .unwrap()
        .add(ContentSizeFitter::preferred_size());
    let layout = compute(&scene, Vec2::new(800.0, 600.0));
    let lr = layout.rect(label).unwrap();
    assert!(
        (lr.width - font::measure_text("AB", 10.0).x).abs() < 1e-3
            && (lr.height - 14.0).abs() < 1e-3,
        "text fitted {lr:?}"
    );

    // Aspect ratio fitter keeps width / height.
    let img = add_ui(
        &mut scene,
        canvas,
        "Aspect",
        RectTransform::center(Vec2::new(100.0, 10.0)),
    );
    scene
        .get_mut(img)
        .unwrap()
        .add(AspectRatioFitter::new(AspectMode::WidthControlsHeight, 2.0));
    let layout = compute(&scene, Vec2::new(800.0, 600.0));
    let ir = layout.rect(img).unwrap();
    assert!(
        (ir.width - 100.0).abs() < 1e-3 && (ir.height - 50.0).abs() < 1e-3,
        "aspect {ir:?}"
    );
    assert!((ir.center().y - 300.0).abs() < 1e-3);
}
