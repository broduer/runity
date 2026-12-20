//! Input field and dropdown tests.

use super::{refresh, setup};
use crate::core::{Input, KeyCode, MouseButton};
use crate::math::Vec2;
use crate::ui::components::{Dropdown, InputField, RectTransform};
use crate::ui::events::{step_ui, UiEventKind, UiState};
use crate::ui::layout;

#[test]
fn input_field_typing_backspace_and_submit() {
    let (mut scene, _) = setup();
    let canvas = scene.roots[0];
    let field_e = scene.create_child(canvas, "Field").unwrap();
    scene
        .get_mut(field_e)
        .unwrap()
        .add(RectTransform::top_left(Vec2::new(160.0, 24.0), 20.0));
    scene
        .get_mut(field_e)
        .unwrap()
        .get_mut::<RectTransform>()
        .unwrap()
        .anchored_position = Vec2::new(20.0, -60.0);
    let mut field = InputField::new("");
    field.character_limit = 8;
    scene.get_mut(field_e).unwrap().add(field);
    let layout = refresh(&scene);
    let rect = layout.rect(field_e).unwrap();
    let mut state = UiState::new();
    let mut input = Input::new();
    input.set_mouse_position(rect.center());
    input.mouse_press(MouseButton::Left);
    step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);
    input.end_frame();
    input.mouse_release(MouseButton::Left);
    step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);
    assert_eq!(state.focused, Some(field_e));

    // Type "Hi 42", with shift for the capital H.
    input.end_frame();
    input.press_key(KeyCode::LeftShift);
    input.press_key(KeyCode::H);
    let ev = step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);
    assert!(ev
        .iter()
        .any(|e| e.kind == UiEventKind::ValueChanged && e.target == field_e));
    input.end_frame();
    input.release_key(KeyCode::H);
    input.release_key(KeyCode::LeftShift);
    for key in [KeyCode::I, KeyCode::Space, KeyCode::Digit4, KeyCode::Digit2] {
        input.press_key(key);
        step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);
        input.end_frame();
        input.release_key(key);
        input.end_frame();
    }
    assert_eq!(
        scene
            .get(field_e)
            .unwrap()
            .get::<InputField>()
            .unwrap()
            .text,
        "Hi 42"
    );
    input.press_key(KeyCode::Backspace);
    step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);
    input.end_frame();
    input.release_key(KeyCode::Backspace);
    input.end_frame();
    assert_eq!(
        scene
            .get(field_e)
            .unwrap()
            .get::<InputField>()
            .unwrap()
            .text,
        "Hi 4"
    );
    input.press_key(KeyCode::Enter);
    let ev = step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);
    assert!(
        ev.iter()
            .any(|e| e.kind == UiEventKind::Submit && e.target == field_e),
        "{ev:?}"
    );
    input.end_frame();
    input.release_key(KeyCode::Enter);

    // Character limit is enforced.
    for _ in 0..12 {
        input.press_key(KeyCode::W);
        step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);
        input.end_frame();
        input.release_key(KeyCode::W);
        input.end_frame();
    }
    let text = &scene
        .get(field_e)
        .unwrap()
        .get::<InputField>()
        .unwrap()
        .text;
    assert_eq!(
        text.chars().count(),
        8,
        "character limit enforced: {text:?}"
    );
}

#[test]
fn dropdown_opens_selects_with_mouse_and_keyboard() {
    let (mut scene, _) = setup();
    let canvas = scene.roots[0];
    let dd_e = scene.create_child(canvas, "Dropdown").unwrap();
    scene
        .get_mut(dd_e)
        .unwrap()
        .add(RectTransform::top_left(Vec2::new(160.0, 24.0), 20.0));
    scene
        .get_mut(dd_e)
        .unwrap()
        .get_mut::<RectTransform>()
        .unwrap()
        .anchored_position = Vec2::new(20.0, -100.0);
    scene
        .get_mut(dd_e)
        .unwrap()
        .add(Dropdown::with_options(["Low", "Medium", "High"]));
    let layout = refresh(&scene);
    let rect = layout.rect(dd_e).unwrap();
    let mut state = UiState::new();
    let mut input = Input::new();

    // Click header to open.
    input.set_mouse_position(rect.center());
    input.mouse_press(MouseButton::Left);
    step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);
    input.end_frame();
    input.mouse_release(MouseButton::Left);
    let ev = step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);
    assert!(scene.get(dd_e).unwrap().get::<Dropdown>().unwrap().is_open);
    assert!(
        ev.iter()
            .any(|e| e.kind == UiEventKind::Open && e.target == dd_e),
        "{ev:?}"
    );
    assert_eq!(state.dropdown_open, Some(dd_e));
    assert_eq!(state.focused, Some(dd_e));

    // Click the third option (index 2) in the popup below the header.
    let opts = layout::dropdown_option_rects(rect, 3, 24.0);
    input.end_frame();
    input.set_mouse_position(opts[2].center());
    input.mouse_press(MouseButton::Left);
    let ev = step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);
    let dd = scene.get(dd_e).unwrap().get::<Dropdown>().unwrap();
    assert_eq!(dd.selected_index, 2);
    assert!(!dd.is_open, "popup closes after selection");
    assert!(
        ev.iter()
            .any(|e| e.kind == UiEventKind::ValueChanged && e.target == dd_e && e.value == 2.0),
        "{ev:?}"
    );
    input.end_frame();
    input.mouse_release(MouseButton::Left);
    step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);

    // Keyboard: up arrow changes selection; Enter opens and closes.
    input.end_frame();
    input.press_key(KeyCode::UpArrow);
    step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);
    input.end_frame();
    input.release_key(KeyCode::UpArrow);
    input.end_frame();
    assert_eq!(
        scene
            .get(dd_e)
            .unwrap()
            .get::<Dropdown>()
            .unwrap()
            .selected_index,
        1
    );
    input.press_key(KeyCode::Enter);
    step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);
    assert!(scene.get(dd_e).unwrap().get::<Dropdown>().unwrap().is_open);
    input.end_frame();
    input.release_key(KeyCode::Enter);
    input.end_frame();
    input.press_key(KeyCode::Enter);
    step_ui(&mut scene, &input, &layout, &mut state, 1.0 / 60.0);
    assert!(!scene.get(dd_e).unwrap().get::<Dropdown>().unwrap().is_open);
}
