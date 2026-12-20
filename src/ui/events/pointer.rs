//! Pointer-driven widget updates (sliders, scrollbars, toggles, dropdowns, scroll rects).

use crate::core::{Entity, Scene};
use crate::math::Vec2;
use crate::ui::components::*;
use crate::ui::layout::{self, UiLayout, UiRect};

use super::hit::{find_toggle_group, push_event};
use super::state::{UiEvent, UiEventKind};

pub(super) fn update_slider_from_pointer(
    scene: &mut Scene,
    entity: Entity,
    rect: UiRect,
    pointer: Vec2,
    events: &mut Vec<UiEvent>,
) -> bool {
    let Some(slider) = scene.get(entity).and_then(|o| o.get::<Slider>()) else {
        return false;
    };
    let direction = slider.direction;
    let t = layout::directional_fraction(rect, pointer, direction);
    let old = slider.value;
    let Some(slider_mut) = scene.get_mut(entity).and_then(|o| o.get_mut::<Slider>()) else {
        return false;
    };
    let new_value = slider_mut.set_normalized(t);
    let changed = (new_value - old).abs() > 1e-6;
    if changed {
        push_event(events, UiEventKind::ValueChanged, entity, new_value);
        push_event(events, UiEventKind::Drag, entity, t);
    }
    changed
}

pub(super) fn update_scrollbar_from_pointer(
    scene: &mut Scene,
    entity: Entity,
    rect: UiRect,
    pointer: Vec2,
    events: &mut Vec<UiEvent>,
) -> bool {
    let Some(sb) = scene.get(entity).and_then(|o| o.get::<Scrollbar>()) else {
        return false;
    };
    let direction = sb.direction;
    let t = layout::directional_fraction(rect, pointer, direction);
    let old = sb.value;
    let Some(sb_mut) = scene.get_mut(entity).and_then(|o| o.get_mut::<Scrollbar>()) else {
        return false;
    };
    let new_value = sb_mut.set_value(t);
    let changed = (new_value - old).abs() > 1e-6;
    if changed {
        push_event(events, UiEventKind::ValueChanged, entity, new_value);
        push_event(events, UiEventKind::Drag, entity, new_value);
    }
    changed
}

pub(super) fn toggle_click(scene: &mut Scene, entity: Entity, events: &mut Vec<UiEvent>) {
    let Some(toggle) = scene.get(entity).and_then(|o| o.get::<Toggle>()) else {
        return;
    };
    if !toggle.enabled || !toggle.interactable {
        return;
    }
    let was_on = toggle.is_on;
    let group = find_toggle_group(scene, entity);
    let mut new_state = !was_on;
    if was_on && !new_state {
        // Turning off: allowed unless a ToggleGroup forbids switching off.
        if let Some(g) = group {
            let allow_off = scene
                .get(g)
                .and_then(|o| o.get::<ToggleGroup>())
                .map(|g| g.allow_switch_off)
                .unwrap_or(true);
            if !allow_off {
                return;
            }
        }
    }
    if let Some(t) = scene.get_mut(entity).and_then(|o| o.get_mut::<Toggle>()) {
        t.is_on = new_state;
    }
    new_state = !was_on;
    if new_state {
        if let Some(g) = group {
            // Turn off other toggles that share this group.
            let mut siblings: Vec<Entity> = Vec::new();
            scene.walk(|e, obj| {
                if e != entity && obj.has::<Toggle>() {
                    siblings.push(e);
                }
            });
            for other in siblings {
                if find_toggle_group(scene, other) == Some(g) {
                    if let Some(t) = scene.get_mut(other).and_then(|o| o.get_mut::<Toggle>()) {
                        t.is_on = false;
                    }
                }
            }
        }
    }
    let value = if new_state { 1.0 } else { 0.0 };
    push_event(events, UiEventKind::ValueChanged, entity, value);
    push_event(events, UiEventKind::Toggle, entity, value);
}

pub(super) fn select_dropdown_option(
    scene: &mut Scene,
    entity: Entity,
    index: usize,
    events: &mut Vec<UiEvent>,
) {
    let Some(dd) = scene.get(entity).and_then(|o| o.get::<Dropdown>()) else {
        return;
    };
    if !dd.enabled || !dd.interactable || index >= dd.options.len() {
        return;
    }
    let changed = dd.selected_index != index;
    if let Some(dd_mut) = scene.get_mut(entity).and_then(|o| o.get_mut::<Dropdown>()) {
        dd_mut.selected_index = index;
        dd_mut.is_open = false;
    }
    if changed {
        push_event(events, UiEventKind::ValueChanged, entity, index as f32);
    }
    push_event(events, UiEventKind::Close, entity, 0.0);
}

pub(super) fn drag_scroll_rect(
    scene: &mut Scene,
    layout: &UiLayout,
    entity: Entity,
    delta: Vec2,
    events: &mut Vec<UiEvent>,
) {
    let Some(sr) = scene
        .get(entity)
        .and_then(|o| o.get::<ScrollRect>())
        .cloned()
    else {
        return;
    };
    if !sr.enabled {
        return;
    }
    let Some(viewport) = layout.rects.get(&entity).copied() else {
        return;
    };
    let content = layout.ui_children(scene, entity).into_iter().next();
    let Some(cr) = content.and_then(|c| layout.rects.get(&c).copied()) else {
        return;
    };
    let ox = (cr.width - viewport.width).max(0.0);
    let oy = (cr.height - viewport.height).max(0.0);
    let mut changed = false;
    if let Some(sr_mut) = scene
        .get_mut(entity)
        .and_then(|o| o.get_mut::<ScrollRect>())
    {
        if sr_mut.vertical && oy > 1e-4 && delta.y.is_finite() && sr_mut.inertia {
            let old = sr_mut.vertical_normalized_position;
            sr_mut.vertical_normalized_position = (old + delta.y / oy).clamp(0.0, 1.0);
            changed |= (sr_mut.vertical_normalized_position - old).abs() > 1e-6;
        }
        if sr_mut.horizontal && ox > 1e-4 && delta.x.is_finite() {
            let old = sr_mut.horizontal_normalized_position;
            sr_mut.horizontal_normalized_position = (old - delta.x / ox).clamp(0.0, 1.0);
            changed |= (sr_mut.horizontal_normalized_position - old).abs() > 1e-6;
        }
        if changed {
            let v = if sr_mut.vertical {
                sr_mut.vertical_normalized_position
            } else {
                sr_mut.horizontal_normalized_position
            };
            push_event(events, UiEventKind::Drag, entity, v);
            push_event(events, UiEventKind::Scroll, entity, v);
        }
    }
}
