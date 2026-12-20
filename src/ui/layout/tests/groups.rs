//! UI layout tests.

use super::*;

#[test]
fn horizontal_vertical_and_grid_groups_arrange_children() {
    let (mut scene, canvas) = scene_with_canvas();
    let row = add_ui(&mut scene, canvas, "Row", RectTransform::top_stretch(0.0));
    scene
        .get_mut(row)
        .unwrap()
        .get_mut::<RectTransform>()
        .unwrap()
        .size_delta = Vec2::new(-20.0, 100.0);
    scene
        .get_mut(row)
        .unwrap()
        .get_mut::<RectTransform>()
        .unwrap()
        .anchored_position = Vec2::new(0.0, -10.0);
    let mut h = HorizontalLayoutGroup::new(10.0)
        .with_padding(UiPadding::all(5.0))
        .with_child_alignment(TextAlignment::MiddleLeft);
    h.control_child_width = true;
    h.control_child_height = false;
    scene.get_mut(row).unwrap().add(h);
    let a = add_ui(
        &mut scene,
        row,
        "A",
        RectTransform::center(Vec2::new(10.0, 20.0)),
    );
    let b = add_ui(
        &mut scene,
        row,
        "B",
        RectTransform::center(Vec2::new(10.0, 30.0)),
    );
    scene
        .get_mut(a)
        .unwrap()
        .add(LayoutElement::preferred(80.0, 20.0));
    scene
        .get_mut(b)
        .unwrap()
        .add(LayoutElement::preferred(60.0, 30.0));
    let layout = compute(&scene, Vec2::new(400.0, 300.0));
    let row_r = layout.rect(row).unwrap();
    assert!(
        (row_r.y - 190.0).abs() < 1e-4 && (row_r.height - 100.0).abs() < 1e-4,
        "row rect {row_r:?}"
    );
    let ar = layout.rect(a).unwrap();
    let br = layout.rect(b).unwrap();
    assert!(
        (ar.x - (row_r.x + 5.0)).abs() < 1e-4
            && (ar.width - 80.0).abs() < 1e-4
            && (ar.height - 20.0).abs() < 1e-4,
        "A {ar:?}"
    );
    assert!(
        (br.x - (ar.x + 80.0 + 10.0)).abs() < 1e-4 && (br.width - 60.0).abs() < 1e-4,
        "B {br:?}"
    );
    // Middle-left vertical alignment centers both children in the row's content height.
    assert!(
        ((ar.y + ar.height * 0.5) - (row_r.y + 50.0)).abs() < 1e-3,
        "A vertical center {ar:?}"
    );

    let col = add_ui(
        &mut scene,
        canvas,
        "Col",
        RectTransform::top_left(Vec2::new(100.0, 200.0), 10.0),
    );
    scene
        .get_mut(col)
        .unwrap()
        .add(VerticalLayoutGroup::new(4.0).with_padding(UiPadding::all(2.0)));
    let c1 = add_ui(&mut scene, col, "C1", RectTransform::default());
    let c2 = add_ui(&mut scene, col, "C2", RectTransform::default());
    scene
        .get_mut(c1)
        .unwrap()
        .add(LayoutElement::preferred(10.0, 30.0));
    scene
        .get_mut(c2)
        .unwrap()
        .add(LayoutElement::preferred(10.0, 20.0));
    let layout = compute(&scene, Vec2::new(400.0, 300.0));
    let col_r = layout.rect(col).unwrap();
    let r1 = layout.rect(c1).unwrap();
    let r2 = layout.rect(c2).unwrap();
    // Vertical group: control_child_width defaults true, so children fill content width.
    assert!(
        (r1.width - (col_r.width - 4.0)).abs() < 1e-4,
        "C1 width {r1:?}"
    );
    assert!(
        (r1.y_max() - (col_r.y_max() - 2.0)).abs() < 1e-4,
        "first child at top {r1:?} {col_r:?}"
    );
    assert!(
        (r2.y_max() - (r1.y - 4.0)).abs() < 1e-4,
        "second child below first {r1:?} {r2:?}"
    );

    let grid = add_ui(
        &mut scene,
        canvas,
        "Grid",
        RectTransform::top_left(Vec2::new(200.0, 150.0), 10.0),
    );
    scene.get_mut(grid).unwrap().add(
        GridLayoutGroup::new(Vec2::new(40.0, 30.0))
            .with_spacing(Vec2::new(5.0, 5.0))
            .with_constraint(GridConstraint::FixedColumnCount, 2),
    );
    let cells: Vec<Entity> = (0..3)
        .map(|i| {
            add_ui(
                &mut scene,
                grid,
                &format!("Cell{i}"),
                RectTransform::default(),
            )
        })
        .collect();
    let layout = compute(&scene, Vec2::new(400.0, 300.0));
    let gr = layout.rect(grid).unwrap();
    let g0 = layout.rect(cells[0]).unwrap();
    let g1 = layout.rect(cells[1]).unwrap();
    let g2 = layout.rect(cells[2]).unwrap();
    assert_eq!(g0.size(), Vec2::new(40.0, 30.0));
    assert!((g1.x - (g0.x + 45.0)).abs() < 1e-4, "cell 1 {g1:?}");
    assert!(
        (g2.x - g0.x).abs() < 1e-4 && (g2.y - (g0.y - 35.0)).abs() < 1e-4,
        "cell 2 on next row {g2:?} g0 {g0:?}"
    );
    assert!(g0.y_max() <= gr.y_max() + 1e-4);
}

#[test]
fn ignored_layout_elements_are_skipped_by_groups_and_fitters() {
    let (mut scene, canvas) = scene_with_canvas();
    let row = add_ui(
        &mut scene,
        canvas,
        "Row",
        RectTransform::top_left(Vec2::new(300.0, 80.0), 10.0),
    );
    let mut h = HorizontalLayoutGroup::new(5.0);
    h.control_child_width = true;
    h.control_child_height = false;
    scene.get_mut(row).unwrap().add(h);
    let a = add_ui(
        &mut scene,
        row,
        "A",
        RectTransform::center(Vec2::new(10.0, 20.0)),
    );
    let ignored = add_ui(
        &mut scene,
        row,
        "Ignored",
        RectTransform::bottom_right(Vec2::new(30.0, 12.0), 4.0),
    );
    let c = add_ui(
        &mut scene,
        row,
        "C",
        RectTransform::center(Vec2::new(10.0, 20.0)),
    );
    scene
        .get_mut(a)
        .unwrap()
        .add(LayoutElement::preferred(40.0, 20.0));
    scene.get_mut(ignored).unwrap().add(LayoutElement::ignore());
    scene
        .get_mut(c)
        .unwrap()
        .add(LayoutElement::preferred(60.0, 20.0));

    let layout = compute(&scene, Vec2::new(400.0, 300.0));
    let row_r = layout.rect(row).unwrap();
    let ar = layout.rect(a).unwrap();
    let cr = layout.rect(c).unwrap();
    let ir = layout.rect(ignored).unwrap();
    assert!((ar.x - row_r.x).abs() < 1e-4, "A at row start {ar:?}");
    assert!(
        (cr.x - (ar.x + 40.0 + 5.0)).abs() < 1e-4,
        "C follows A without a slot for the ignored child: {cr:?} {ar:?}"
    );
    assert_eq!(ir.size(), Vec2::new(30.0, 12.0));
    assert!(
        ir.x > row_r.x_max() - 60.0,
        "ignored child keeps its anchors: {ir:?}"
    );
    let pref = layout.preferred_size(&scene, row);
    assert!(
        (pref.x - 105.0).abs() < 1e-4,
        "preferred width excludes the ignored child: {pref:?}"
    );

    // A content-size fitter on the row also ignores the child.
    scene
        .get_mut(row)
        .unwrap()
        .get_mut::<RectTransform>()
        .unwrap()
        .size_delta = Vec2::new(10.0, 80.0);
    scene
        .get_mut(row)
        .unwrap()
        .add(ContentSizeFitter::preferred_size());
    let fitted = compute(&scene, Vec2::new(400.0, 300.0));
    let fr = fitted.rect(row).unwrap();
    assert!(
        (fr.width - 105.0).abs() < 1e-3,
        "fitted width excludes ignored child: {fr:?}"
    );
}
