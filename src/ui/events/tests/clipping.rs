//! Mask clipping and raycast-target guard tests.

use super::{refresh, setup};
use crate::core::Input;
use crate::math::{Color, Vec2};
use crate::ui::components::{
    Button, GraphicRaycaster, Image, RectMask2D, RectTransform, ScrollRect,
};
use crate::ui::events::{step_ui, UiState};

#[test]
fn clipped_child_is_not_clickable_outside_mask_and_raycaster_can_disable() {
    let (mut scene, _) = setup();
    let canvas = scene.roots[0];
    let scroller = scene.create_child(canvas, "Scroll").unwrap();
    scene
        .get_mut(scroller)
        .unwrap()
        .add(RectTransform::top_left(Vec2::new(120.0, 60.0), 20.0));
    scene
        .get_mut(scroller)
        .unwrap()
        .get_mut::<RectTransform>()
        .unwrap()
        .anchored_position = Vec2::new(20.0, -20.0);
    scene.get_mut(scroller).unwrap().add(ScrollRect::new());
    scene.get_mut(scroller).unwrap().add(RectMask2D::new());
    let child = scene.create_child(scroller, "Child").unwrap();
    scene
        .get_mut(child)
        .unwrap()
        .add(RectTransform::top_left(Vec2::new(120.0, 60.0), 0.0));
    scene.get_mut(child).unwrap().add(Button::new());
    let layout = refresh(&scene);
    let srect = layout.rect(scroller).unwrap();
    // Child spans from the scroll view top-left, 60px tall inside a 60px viewport; push it up so half is clipped.
    scene
        .get_mut(child)
        .unwrap()
        .get_mut::<RectTransform>()
        .unwrap()
        .anchored_position = Vec2::new(0.0, 30.0);
    let layout = refresh(&scene);
    let crect = layout.rect(child).unwrap();
    assert!(crect.y_max() > srect.y_max());
    let mut state = UiState::new();
    let mut input = Input::new();
    // A point inside the child but above the scroll viewport is clipped: no hit.
    input.set_mouse_position(Vec2::new(srect.x + 10.0, srect.y_max() + 10.0));
    step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);
    assert_eq!(state.hovered, None, "clipped point must not hit");
    // Inside the viewport portion hits.
    input.set_mouse_position(Vec2::new(srect.x + 10.0, srect.y_max() - 10.0));
    step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);
    assert_eq!(state.hovered, Some(child));

    // GraphicRaycaster disabled on the canvas blocks all hits.
    scene
        .get_mut(canvas)
        .unwrap()
        .add(GraphicRaycaster { enabled: false });
    let layout = refresh(&scene);
    step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);
    assert_eq!(state.hovered, None);
    // Image with raycast_target false is transparent to clicks.
    scene
        .get_mut(canvas)
        .unwrap()
        .get_mut::<GraphicRaycaster>()
        .unwrap()
        .enabled = true;
    let ghost = scene.create_child(canvas, "Ghost").unwrap();
    scene
        .get_mut(ghost)
        .unwrap()
        .add(RectTransform::top_left(Vec2::new(100.0, 50.0), 20.0));
    scene
        .get_mut(ghost)
        .unwrap()
        .get_mut::<RectTransform>()
        .unwrap()
        .anchored_position = Vec2::new(260.0, -200.0);
    scene
        .get_mut(ghost)
        .unwrap()
        .add(Image::colored(Color::from_rgb8(20, 20, 20)).with_raycast_target(false));
    let layout = refresh(&scene);
    input.set_mouse_position(layout.rect(ghost).unwrap().center());
    step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);
    assert_eq!(
        state.hovered, None,
        "non-raycast image should not catch pointer"
    );
}
