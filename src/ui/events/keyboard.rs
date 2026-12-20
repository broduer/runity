//! Keyboard handling for focused UI widgets.

use crate::core::{Entity, Input, KeyCode, Scene};
use crate::ui::components::{Dropdown, InputField, InputLineType, Scrollbar, Slider};

use super::hit::push_event;
use super::state::{UiEvent, UiEventKind};

fn all_pressed_keys(input: &Input) -> Vec<KeyCode> {
    const KEYS: &[KeyCode] = &[
        KeyCode::A,
        KeyCode::B,
        KeyCode::C,
        KeyCode::D,
        KeyCode::E,
        KeyCode::F,
        KeyCode::G,
        KeyCode::H,
        KeyCode::I,
        KeyCode::J,
        KeyCode::K,
        KeyCode::L,
        KeyCode::M,
        KeyCode::N,
        KeyCode::O,
        KeyCode::P,
        KeyCode::Q,
        KeyCode::R,
        KeyCode::S,
        KeyCode::T,
        KeyCode::U,
        KeyCode::V,
        KeyCode::W,
        KeyCode::X,
        KeyCode::Y,
        KeyCode::Z,
        KeyCode::Digit0,
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
        KeyCode::Digit5,
        KeyCode::Digit6,
        KeyCode::Digit7,
        KeyCode::Digit8,
        KeyCode::Digit9,
        KeyCode::Space,
        KeyCode::Backspace,
        KeyCode::Delete,
        KeyCode::Enter,
        KeyCode::LeftArrow,
        KeyCode::RightArrow,
        KeyCode::UpArrow,
        KeyCode::DownArrow,
        KeyCode::Home,
        KeyCode::End,
        KeyCode::Escape,
        KeyCode::Tab,
    ];
    KEYS.iter()
        .copied()
        .filter(|k| input.get_key_down(*k))
        .collect()
}

fn key_char(key: KeyCode, shift: bool) -> Option<char> {
    let letter = match key {
        KeyCode::A => Some('a'),
        KeyCode::B => Some('b'),
        KeyCode::C => Some('c'),
        KeyCode::D => Some('d'),
        KeyCode::E => Some('e'),
        KeyCode::F => Some('f'),
        KeyCode::G => Some('g'),
        KeyCode::H => Some('h'),
        KeyCode::I => Some('i'),
        KeyCode::J => Some('j'),
        KeyCode::K => Some('k'),
        KeyCode::L => Some('l'),
        KeyCode::M => Some('m'),
        KeyCode::N => Some('n'),
        KeyCode::O => Some('o'),
        KeyCode::P => Some('p'),
        KeyCode::Q => Some('q'),
        KeyCode::R => Some('r'),
        KeyCode::S => Some('s'),
        KeyCode::T => Some('t'),
        KeyCode::U => Some('u'),
        KeyCode::V => Some('v'),
        KeyCode::W => Some('w'),
        KeyCode::X => Some('x'),
        KeyCode::Y => Some('y'),
        KeyCode::Z => Some('z'),
        _ => None,
    };
    if let Some(c) = letter {
        return Some(if shift { c.to_ascii_uppercase() } else { c });
    }
    let digit = match key {
        KeyCode::Digit0 => Some('0'),
        KeyCode::Digit1 => Some('1'),
        KeyCode::Digit2 => Some('2'),
        KeyCode::Digit3 => Some('3'),
        KeyCode::Digit4 => Some('4'),
        KeyCode::Digit5 => Some('5'),
        KeyCode::Digit6 => Some('6'),
        KeyCode::Digit7 => Some('7'),
        KeyCode::Digit8 => Some('8'),
        KeyCode::Digit9 => Some('9'),
        KeyCode::Space => Some(' '),
        _ => None,
    };
    digit
}

pub(super) fn handle_input_field_keys(
    scene: &mut Scene,
    entity: Entity,
    input: &Input,
    events: &mut Vec<UiEvent>,
) {
    let Some(field) = scene
        .get(entity)
        .and_then(|o| o.get::<InputField>())
        .cloned()
    else {
        return;
    };
    if !field.enabled || !field.interactable {
        return;
    }
    let shift = input.get_key(KeyCode::LeftShift) || input.get_key(KeyCode::RightShift);
    let keys = all_pressed_keys(input);
    for key in keys {
        let Some(field_mut) = scene
            .get_mut(entity)
            .and_then(|o| o.get_mut::<InputField>())
        else {
            return;
        };
        match key {
            KeyCode::Backspace => {
                if field_mut.backspace() {
                    push_event(events, UiEventKind::ValueChanged, entity, 0.0);
                }
            }
            KeyCode::Delete => {
                if field_mut.delete() {
                    push_event(events, UiEventKind::ValueChanged, entity, 0.0);
                }
            }
            KeyCode::LeftArrow => field_mut.move_caret_left(),
            KeyCode::RightArrow => field_mut.move_caret_right(),
            KeyCode::Home => field_mut.caret_index = 0,
            KeyCode::End => field_mut.caret_index = field_mut.text.len(),
            KeyCode::Enter => {
                if field_mut.line_type == InputLineType::MultiLine {
                    if field_mut.insert_char('\n') {
                        push_event(events, UiEventKind::ValueChanged, entity, 0.0);
                    }
                } else {
                    push_event(events, UiEventKind::Submit, entity, 0.0);
                }
            }
            KeyCode::Escape | KeyCode::Tab => {}
            other => {
                if let Some(c) = key_char(other, shift) {
                    if field_mut.insert_char(c) {
                        push_event(events, UiEventKind::ValueChanged, entity, 0.0);
                    }
                }
            }
        }
    }
}

pub(super) fn handle_dropdown_keys(
    scene: &mut Scene,
    entity: Entity,
    input: &Input,
    events: &mut Vec<UiEvent>,
) {
    let Some(dd) = scene.get(entity).and_then(|o| o.get::<Dropdown>()).cloned() else {
        return;
    };
    if !dd.enabled || !dd.interactable {
        return;
    }
    let keys = all_pressed_keys(input);
    for key in keys {
        match key {
            KeyCode::UpArrow => {
                let Some(d) = scene.get_mut(entity).and_then(|o| o.get_mut::<Dropdown>()) else {
                    return;
                };
                if d.selected_index > 0
                    && !d.options.is_empty()
                    && d.selected_index < d.options.len()
                {
                    d.selected_index -= 1;
                    let v = d.selected_index as f32;
                    push_event(events, UiEventKind::ValueChanged, entity, v);
                }
            }
            KeyCode::DownArrow => {
                let Some(d) = scene.get_mut(entity).and_then(|o| o.get_mut::<Dropdown>()) else {
                    return;
                };
                if d.selected_index + 1 < d.options.len() {
                    d.selected_index += 1;
                    let v = d.selected_index as f32;
                    push_event(events, UiEventKind::ValueChanged, entity, v);
                }
            }
            KeyCode::Enter | KeyCode::Space => {
                let mut now_open = false;
                let mut was_open = false;
                if let Some(d) = scene.get_mut(entity).and_then(|o| o.get_mut::<Dropdown>()) {
                    was_open = d.is_open;
                    d.is_open = !d.is_open;
                    now_open = d.is_open;
                }
                push_event(
                    events,
                    if now_open {
                        UiEventKind::Open
                    } else {
                        UiEventKind::Close
                    },
                    entity,
                    0.0,
                );
                let _ = was_open;
            }
            KeyCode::Escape => {
                let was_open = scene
                    .get(entity)
                    .and_then(|o| o.get::<Dropdown>())
                    .map(|d| d.is_open)
                    .unwrap_or(false);
                if was_open {
                    if let Some(d) = scene.get_mut(entity).and_then(|o| o.get_mut::<Dropdown>()) {
                        d.is_open = false;
                    }
                    push_event(events, UiEventKind::Close, entity, 0.0);
                }
            }
            _ => {}
        }
    }
}

pub(super) fn handle_slider_keys(
    scene: &mut Scene,
    entity: Entity,
    input: &Input,
    events: &mut Vec<UiEvent>,
) {
    let Some(slider) = scene.get(entity).and_then(|o| o.get::<Slider>()).cloned() else {
        return;
    };
    if !slider.enabled || !slider.interactable {
        return;
    }
    let range = (slider.max_value - slider.min_value).abs();
    let step = if slider.whole_numbers {
        if range > 1e-6 {
            1.0 / range
        } else {
            1.0
        }
    } else {
        0.1
    };
    let cur = slider.normalized_value();
    let mut target = cur;
    for key in all_pressed_keys(input) {
        match key {
            KeyCode::LeftArrow | KeyCode::DownArrow => target -= step,
            KeyCode::RightArrow | KeyCode::UpArrow => target += step,
            KeyCode::Home => target = 0.0,
            KeyCode::End => target = 1.0,
            _ => {}
        }
    }
    if (target - cur).abs() > 1e-9 {
        if let Some(s) = scene.get_mut(entity).and_then(|o| o.get_mut::<Slider>()) {
            let v = s.set_normalized(target);
            push_event(events, UiEventKind::ValueChanged, entity, v);
        }
    }
}

pub(super) fn handle_scrollbar_keys(
    scene: &mut Scene,
    entity: Entity,
    input: &Input,
    events: &mut Vec<UiEvent>,
) {
    let Some(sb) = scene
        .get(entity)
        .and_then(|o| o.get::<Scrollbar>())
        .cloned()
    else {
        return;
    };
    if !sb.enabled || !sb.interactable {
        return;
    }
    let mut target = sb.value;
    for key in all_pressed_keys(input) {
        match key {
            KeyCode::LeftArrow | KeyCode::DownArrow => target -= 0.05,
            KeyCode::RightArrow | KeyCode::UpArrow => target += 0.05,
            KeyCode::Home => target = 0.0,
            KeyCode::End => target = 1.0,
            _ => {}
        }
    }
    if (target - sb.value).abs() > 1e-9 {
        if let Some(s) = scene.get_mut(entity).and_then(|o| o.get_mut::<Scrollbar>()) {
            let v = s.set_value(target);
            push_event(events, UiEventKind::ValueChanged, entity, v);
        }
    }
}
