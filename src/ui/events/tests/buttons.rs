//! Button click, child hit-testing and pointer hover tests.

use super::{add_button, refresh, setup};
use crate::core::{Input, MouseButton};
use crate::math::Vec2;
use crate::ui::components::{Button, RectTransform, Text};
use crate::ui::events::{step_ui, UiEventKind, UiState};

#[test]
fn click_selects_topmost_button_and_ignores_non_interactable() {
    let (mut scene, _) = setup();
    let canvas = scene.roots[0];
    let back = add_button(
        &mut scene,
        canvas,
        "Back",
        RectTransform::top_left(Vec2::new(120.0, 60.0), 10.0),
    );
    let front = add_button(
        &mut scene,
        canvas,
        "Front",
        RectTransform::top_left(Vec2::new(120.0, 60.0), 10.0),
    );
    // A disabled button placed apart from the stack must not receive clicks.
    let disabled = add_button(
        &mut scene,
        canvas,
        "Disabled",
        RectTransform::top_left(Vec2::new(80.0, 30.0), 10.0),
    );
    scene
        .get_mut(disabled)
        .unwrap()
        .get_mut::<RectTransform>()
        .unwrap()
        .anchored_position = Vec2::new(300.0, -80.0);
    scene
        .get_mut(disabled)
        .unwrap()
        .get_mut::<Button>()
        .unwrap()
        .interactable = false;
    let layout = refresh(&scene);
    let mut state = UiState::new();
    let mut input = Input::new();
    // Inside the top-left stack: UI pixel (50, 300 - 30) = (50, 270).
    input.set_mouse_position(Vec2::new(50.0, 270.0));
    input.mouse_press(MouseButton::Left);
    let ev = step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);
    assert!(
        ev.iter().any(|e| e.kind == UiEventKind::PointerDown),
        "{ev:?}"
    );
    assert_eq!(state.pressed, Some(front));
    input.end_frame();
    input.mouse_release(MouseButton::Left);
    let ev = step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);
    assert!(
        ev.iter()
            .any(|e| e.kind == UiEventKind::Click && e.target == front),
        "{ev:?}"
    );
    assert_eq!(state.clicked, Some(front));
    assert!(ev.iter().all(|e| e.target != back && e.target != disabled));
    assert_ne!(state.focused, Some(disabled));

    // Clicking the disabled button does nothing.
    input.end_frame();
    let dr = layout.rect(disabled).unwrap();
    input.set_mouse_position(dr.center());
    input.mouse_press(MouseButton::Left);
    step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);
    input.end_frame();
    input.mouse_release(MouseButton::Left);
    let ev = step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);
    assert!(
        ev.iter().all(|e| e.kind != UiEventKind::Click),
        "disabled button must not click: {ev:?}"
    );
    assert_eq!(state.clicked, None);
    input.end_frame();

    // Releasing away from the button does not click.
    input.end_frame();
    input.set_mouse_position(Vec2::new(50.0, 260.0));
    input.mouse_press(MouseButton::Left);
    step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);
    input.end_frame();
    input.set_mouse_position(Vec2::new(350.0, 20.0));
    input.mouse_release(MouseButton::Left);
    let ev = step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);
    assert!(
        ev.iter().all(|e| e.kind != UiEventKind::Click),
        "no click when released outside: {ev:?}"
    );
}

#[test]
fn click_through_child_text_finds_button_and_hover_events_fire() {
    let (mut scene, _) = setup();
    let canvas = scene.roots[0];
    let btn = add_button(
        &mut scene,
        canvas,
        "Btn",
        RectTransform::top_left(Vec2::new(100.0, 40.0), 20.0),
    );
    let label = scene.create_child(btn, "Label").unwrap();
    scene
        .get_mut(label)
        .unwrap()
        .add(RectTransform::stretch_full());
    scene.get_mut(label).unwrap().add(Text::new("GO", 10.0));
    let layout = refresh(&scene);
    let mut state = UiState::new();
    let mut input = Input::new();
    input.set_mouse_position(Vec2::new(50.0, 265.0));
    let ev1 = step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);
    assert_eq!(state.hovered, Some(label));
    assert!(ev1
        .iter()
        .any(|e| e.kind == UiEventKind::PointerEnter && e.target == label));
    assert!(scene.get(btn).unwrap().get::<Button>().unwrap().is_hovered);
    let ev2 = step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);
    assert!(
        ev2.iter().all(|e| e.kind != UiEventKind::PointerEnter),
        "no repeated enter while hovering"
    );
    input.mouse_press(MouseButton::Left);
    step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);
    input.end_frame();
    input.mouse_release(MouseButton::Left);
    let ev3 = step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);
    assert!(
        ev3.iter()
            .any(|e| e.kind == UiEventKind::Click && e.target == btn),
        "{ev3:?}"
    );
    input.end_frame();
    input.set_mouse_position(Vec2::new(390.0, 290.0));
    let ev4 = step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);
    assert!(ev4
        .iter()
        .any(|e| e.kind == UiEventKind::PointerExit && e.target == label));
    assert_eq!(state.hovered, None);
}
