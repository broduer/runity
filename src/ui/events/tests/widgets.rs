//! Toggle, slider, scrollbar and scroll rect tests.

use super::{refresh, setup};
use crate::core::{Input, KeyCode, MouseButton};
use crate::math::{Color, Vec2};
use crate::ui::components::{
    ContentSizeFitter, FitMode, Image, LayoutElement, RectTransform, ScrollRect, Scrollbar, Slider,
    Toggle, ToggleGroup,
};
use crate::ui::events::{step_ui, UiEventKind, UiState};

#[test]
fn toggles_flip_and_respect_toggle_group() {
    let (mut scene, _) = setup();
    let canvas = scene.roots[0];
    let group = scene.create_child(canvas, "Group").unwrap();
    scene
        .get_mut(group)
        .unwrap()
        .add(RectTransform::top_left(Vec2::new(200.0, 200.0), 0.0));
    scene.get_mut(group).unwrap().add(ToggleGroup::new());
    let a = scene.create_child(group, "A").unwrap();
    scene
        .get_mut(a)
        .unwrap()
        .add(RectTransform::top_left(Vec2::new(80.0, 24.0), 0.0));
    scene.get_mut(a).unwrap().add(Toggle::new(true));
    scene.get_mut(a).unwrap().add(Image::colored(Color::GRAY));
    let b = scene.create_child(group, "B").unwrap();
    scene
        .get_mut(b)
        .unwrap()
        .add(RectTransform::top_left(Vec2::new(80.0, 24.0), 0.0));
    scene
        .get_mut(b)
        .unwrap()
        .get_mut::<RectTransform>()
        .unwrap()
        .anchored_position = Vec2::new(0.0, -30.0);
    scene.get_mut(b).unwrap().add(Toggle::new(false));
    scene.get_mut(b).unwrap().add(Image::colored(Color::GRAY));

    let layout = refresh(&scene);
    let ra = layout.rect(a).unwrap();
    let rb = layout.rect(b).unwrap();
    let mut state = UiState::new();
    let mut input = Input::new();

    // Clicking A (already on) cannot turn it off because allow_switch_off is false.
    input.set_mouse_position(ra.center());
    input.mouse_press(MouseButton::Left);
    step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);
    input.end_frame();
    input.mouse_release(MouseButton::Left);
    step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);
    assert!(
        scene.get(a).unwrap().get::<Toggle>().unwrap().is_on,
        "group keeps A on"
    );

    // Clicking B turns B on and A off.
    input.end_frame();
    input.set_mouse_position(rb.center());
    input.mouse_press(MouseButton::Left);
    step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);
    input.end_frame();
    input.mouse_release(MouseButton::Left);
    let ev = step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);
    assert!(scene.get(b).unwrap().get::<Toggle>().unwrap().is_on);
    assert!(!scene.get(a).unwrap().get::<Toggle>().unwrap().is_on);
    assert!(
        ev.iter()
            .any(|e| e.kind == UiEventKind::ValueChanged && e.target == b && e.value == 1.0),
        "{ev:?}"
    );

    // Standalone toggle flips both ways.
    let solo = scene.create_child(canvas, "Solo").unwrap();
    scene
        .get_mut(solo)
        .unwrap()
        .add(RectTransform::top_left(Vec2::new(80.0, 24.0), 10.0));
    scene
        .get_mut(solo)
        .unwrap()
        .get_mut::<RectTransform>()
        .unwrap()
        .anchored_position = Vec2::new(10.0, -10.0);
    scene.get_mut(solo).unwrap().add(Toggle::new(false));
    let layout = refresh(&scene);
    let rs = layout.rect(solo).unwrap();
    input.end_frame();
    input.set_mouse_position(rs.center());
    input.mouse_press(MouseButton::Left);
    step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);
    input.end_frame();
    input.mouse_release(MouseButton::Left);
    step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);
    assert!(scene.get(solo).unwrap().get::<Toggle>().unwrap().is_on);
}

#[test]
fn slider_drag_scrollbar_and_keyboard_update_values() {
    let (mut scene, _) = setup();
    let canvas = scene.roots[0];
    let slider_e = scene.create_child(canvas, "Slider").unwrap();
    scene
        .get_mut(slider_e)
        .unwrap()
        .add(RectTransform::top_left(Vec2::new(200.0, 20.0), 20.0));
    scene
        .get_mut(slider_e)
        .unwrap()
        .get_mut::<RectTransform>()
        .unwrap()
        .anchored_position = Vec2::new(20.0, -20.0);
    scene
        .get_mut(slider_e)
        .unwrap()
        .add(Slider::new(0.0, 100.0, 0.0).with_interactable(true));
    let sb_e = scene.create_child(canvas, "Scrollbar").unwrap();
    scene
        .get_mut(sb_e)
        .unwrap()
        .add(RectTransform::top_left(Vec2::new(20.0, 200.0), 20.0));
    scene
        .get_mut(sb_e)
        .unwrap()
        .get_mut::<RectTransform>()
        .unwrap()
        .anchored_position = Vec2::new(370.0, -20.0);
    scene.get_mut(sb_e).unwrap().add(Scrollbar::new(0.2));
    let layout = refresh(&scene);
    let sr = layout.rect(slider_e).unwrap();
    let mut state = UiState::new();
    let mut input = Input::new();

    // Press at 25% along the slider track.
    input.set_mouse_position(Vec2::new(sr.x + sr.width * 0.25, sr.center().y));
    input.mouse_press(MouseButton::Left);
    let ev = step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);
    let v = scene.get(slider_e).unwrap().get::<Slider>().unwrap().value;
    assert!((v - 25.0).abs() < 1.0, "click sets slider value, got {v}");
    assert!(
        ev.iter()
            .any(|e| e.kind == UiEventKind::ValueChanged && e.target == slider_e),
        "{ev:?}"
    );
    assert_eq!(state.drag, Some(slider_e));
    // Drag to 75%.
    input.end_frame();
    input.set_mouse_position(Vec2::new(sr.x + sr.width * 0.75, sr.center().y));
    step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);
    let v = scene.get(slider_e).unwrap().get::<Slider>().unwrap().value;
    assert!((v - 75.0).abs() < 1.0, "drag updates slider, got {v}");
    input.end_frame();
    input.mouse_release(MouseButton::Left);
    step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);
    assert_eq!(state.drag, None);

    // Keyboard arrows adjust the focused slider.
    input.end_frame();
    input.press_key(KeyCode::LeftArrow);
    step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);
    let v = scene.get(slider_e).unwrap().get::<Slider>().unwrap().value;
    assert!(
        (v - 65.0).abs() < 1.0,
        "left arrow decreases slider by 10%, got {v}"
    );
    input.end_frame();
    input.release_key(KeyCode::LeftArrow);

    // Scrollbar click at 50%.
    let sbr = layout.rect(sb_e).unwrap();
    input.set_mouse_position(Vec2::new(sbr.x + sbr.width * 0.5, sbr.center().y));
    input.mouse_press(MouseButton::Left);
    step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);
    let sv = scene.get(sb_e).unwrap().get::<Scrollbar>().unwrap().value;
    assert!((sv - 0.5).abs() < 0.05, "scrollbar value {sv}");
    input.end_frame();
    input.mouse_release(MouseButton::Left);
    step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);
}

#[test]
fn scroll_rect_drags_and_wheel_scrolls() {
    let (mut scene, _) = setup();
    let canvas = scene.roots[0];
    let view = scene.create_child(canvas, "View").unwrap();
    scene
        .get_mut(view)
        .unwrap()
        .add(RectTransform::top_left(Vec2::new(200.0, 100.0), 10.0));
    scene
        .get_mut(view)
        .unwrap()
        .get_mut::<RectTransform>()
        .unwrap()
        .anchored_position = Vec2::new(10.0, -10.0);
    let mut sr = ScrollRect::new();
    sr.vertical_normalized_position = 0.0;
    scene.get_mut(view).unwrap().add(sr);
    let content = scene.create_child(view, "Content").unwrap();
    scene.get_mut(content).unwrap().add(RectTransform {
        anchor_min: Vec2::new(0.0, 1.0),
        anchor_max: Vec2::new(1.0, 1.0),
        anchored_position: Vec2::ZERO,
        size_delta: Vec2::new(0.0, 0.0),
        pivot: Vec2::new(0.5, 1.0),
    });
    scene
        .get_mut(content)
        .unwrap()
        .add(LayoutElement::preferred(0.0, 300.0));
    scene.get_mut(content).unwrap().add(ContentSizeFitter {
        horizontal_fit: FitMode::Unconstrained,
        vertical_fit: FitMode::PreferredSize,
        enabled: true,
    });
    let layout = refresh(&scene);
    let vr = layout.rect(view).unwrap();
    let mut state = UiState::new();
    let mut input = Input::new();
    // Drag upwards by 50px (content scrolls up, revealing lower content -> normalized 50/200 = 0.25).
    input.set_mouse_position(Vec2::new(vr.x + 50.0, vr.y + 30.0));
    input.mouse_press(MouseButton::Left);
    step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);
    assert_eq!(state.drag, Some(view));
    input.end_frame();
    input.set_mouse_position(Vec2::new(vr.x + 50.0, vr.y + 80.0));
    step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);
    let norm = scene
        .get(view)
        .unwrap()
        .get::<ScrollRect>()
        .unwrap()
        .vertical_normalized_position;
    assert!(
        (norm - 0.25).abs() < 1e-3,
        "drag up scrolls toward bottom, norm={norm}"
    );
    input.end_frame();
    input.mouse_release(MouseButton::Left);
    step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);
    input.end_frame();
    // Wheel up decreases the normalized position.
    input.add_mouse_scroll(Vec2::new(0.0, 1.0));
    step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);
    let norm = scene
        .get(view)
        .unwrap()
        .get::<ScrollRect>()
        .unwrap()
        .vertical_normalized_position;
    assert!(
        (norm - 0.15).abs() < 1e-3,
        "wheel scroll delta, norm={norm}"
    );
}
