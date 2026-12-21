//! Per-frame UI event processing.

use crate::core::{Entity, Input, KeyCode, MouseButton, Scene};
use crate::math::Vec2;
use crate::ui::components::*;
use crate::ui::layout::{self, UiLayout};

use super::hit::{
    canvas_raycast_enabled, close_dropdown, depth_allows, find_scroll_rect, find_widget,
    hit_test_impl, open_dropdowns, push_event, scene_depth_at, valid_depth, widget_kind,
};
use super::keyboard::{
    handle_dropdown_keys, handle_input_field_keys, handle_scrollbar_keys, handle_slider_keys,
};
use super::pointer::{
    drag_scroll_rect, select_dropdown_option, toggle_click, update_scrollbar_from_pointer,
    update_slider_from_pointer,
};
use super::state::{UiEvent, UiEventKind, UiState, WidgetKind};

/// Processes pointer and keyboard input for the UI, updates widget components (toggles,
/// sliders, scrollbars, input fields, dropdowns, button visuals, scroll positions) and returns
/// the events produced this step. Events are also stored in `state.events`.
pub fn step_ui(
    scene: &mut Scene,
    input: &Input,
    layout: &UiLayout,
    state: &mut UiState,
    dt: f32,
) -> Vec<UiEvent> {
    step_ui_impl(scene, input, layout, state, dt, None)
}

/// Processes pointer and keyboard input like [`step_ui`], skipping UI hidden behind rendered
/// world surfaces.
///
/// `depth` is the render depth buffer in row-major order with the top row first, matching
/// [`RenderFrame::depth`](crate::render::RenderFrame::depth). Hover, presses, clicks and open
/// dropdown popups ignore camera-space and world-space canvases whose surface lies behind the
/// stored scene depth at the pointer. Overlay canvases are never depth-tested. When `depth`
/// does not match the layout screen size, scene depth is ignored.
pub fn step_ui_with_depth(
    scene: &mut Scene,
    input: &Input,
    layout: &UiLayout,
    state: &mut UiState,
    dt: f32,
    depth: &[f32],
) -> Vec<UiEvent> {
    step_ui_impl(scene, input, layout, state, dt, Some(depth))
}

fn step_ui_impl(
    scene: &mut Scene,
    input: &Input,
    layout: &UiLayout,
    state: &mut UiState,
    _dt: f32,
    depth: Option<&[f32]>,
) -> Vec<UiEvent> {
    let depth = valid_depth(layout, depth);
    state.events.clear();
    state.clicked = None;
    let pointer = input.mouse_position();
    state.pointer = pointer;
    let mut events: Vec<UiEvent> = Vec::new();

    // Reset transient button visuals.
    for &e in &layout.order {
        if let Some(b) = scene.get_mut(e).and_then(|o| o.get_mut::<Button>()) {
            b.is_hovered = false;
            b.is_pressed = false;
        }
    }

    let hit_raw = hit_test_impl(scene, layout, pointer, depth);
    let hover_widget = hit_raw.and_then(|h| find_widget(scene, h));

    // Hover enter/exit.
    if state.hovered != hit_raw {
        if let Some(old) = state.hovered {
            push_event(&mut events, UiEventKind::PointerExit, old, 0.0);
        }
        if let Some(new) = hit_raw {
            push_event(&mut events, UiEventKind::PointerEnter, new, 1.0);
        }
        state.hovered = hit_raw;
    }

    // Keep Button hover visuals current.
    if let Some(hw) = hover_widget {
        if let Some(b) = scene.get_mut(hw).and_then(|o| o.get_mut::<Button>()) {
            b.is_hovered = true;
        }
    }

    let left_pressed = input.get_mouse_button_down(MouseButton::Left);
    let left_down = input.get_mouse_button(MouseButton::Left);
    let left_released = input.get_mouse_button_up(MouseButton::Left);
    let wheel = input.mouse_scroll();

    let mut consumed_press = false;

    // Open dropdown popups take precedence over normal hit testing. Overlay popups beat
    // camera-space popups, which beat world-space popups; overlapping world-space popups pick
    // the nearest surface and keep draw order on ties.
    if left_pressed {
        #[derive(Clone, Copy)]
        enum PopupHit {
            Option(Entity, usize),
            Header(Entity),
        }
        let open = open_dropdowns(scene, layout);
        let mut chosen: Option<PopupHit> = None;
        let mut chosen_world_z = f32::INFINITY;
        for &dd_ent in open.iter().rev() {
            if !canvas_raycast_enabled(scene, layout, dd_ent) {
                continue;
            }
            let Some(dd) = scene.get(dd_ent).and_then(|o| o.get::<Dropdown>()).cloned() else {
                continue;
            };
            let Some(rect) = layout.rects.get(&dd_ent).copied() else {
                continue;
            };
            let Some((local_pointer, ui_depth)) =
                layout.pointer_to_local_with_depth(scene, dd_ent, pointer)
            else {
                continue;
            };
            let scene_z = depth.and_then(|d| scene_depth_at(layout, pointer, d));
            if !depth_allows(layout, ui_depth, scene_z) {
                continue;
            }
            let scale = layout.canvas_scale_for(dd_ent);
            let opts =
                layout::dropdown_option_rects(rect, dd.options.len(), dd.item_height * scale);
            let inside_screen = layout.is_world_space(dd_ent)
                || (pointer.x >= 0.0
                    && pointer.y >= 0.0
                    && pointer.x < layout.screen_size.x
                    && pointer.y < layout.screen_size.y);
            let clip = layout.clip_rect(scene, dd_ent);
            if !(inside_screen && clip.contains(local_pointer)) {
                continue;
            }
            let hit = if let Some(i) = opts.iter().position(|r| r.contains(local_pointer)) {
                Some(PopupHit::Option(dd_ent, i))
            } else if rect.contains(local_pointer) {
                Some(PopupHit::Header(dd_ent))
            } else {
                None
            };
            let Some(hit) = hit else {
                continue;
            };
            if !layout.is_world_space(dd_ent) {
                // Reverse layout order reaches overlay and camera-space popups before world ones;
                // the first hit is the topmost visible popup in that class.
                chosen = Some(hit);
                break;
            }
            let z = ui_depth.unwrap_or(f32::INFINITY);
            if chosen.is_none()
                || !crate::ui::depth_in_front(
                    chosen_world_z,
                    z,
                    crate::ui::ui_depth_tolerance(layout, z),
                )
            {
                chosen = Some(hit);
                chosen_world_z = z;
            }
        }
        match chosen {
            Some(PopupHit::Option(dd_ent, index)) => {
                for &other in &open {
                    if let Some(d) = scene.get_mut(other).and_then(|o| o.get_mut::<Dropdown>()) {
                        d.is_open = false;
                    }
                }
                select_dropdown_option(scene, dd_ent, index, &mut events);
                consumed_press = true;
            }
            Some(PopupHit::Header(dd_ent)) => {
                // Clicking the dropdown header closes its popup without reopening it.
                close_dropdown(scene, dd_ent, &mut events);
                consumed_press = true;
            }
            None => {
                // Clicking elsewhere closes any open popups, then processes normally.
                for &dd_ent in &open {
                    close_dropdown(scene, dd_ent, &mut events);
                }
            }
        }
        if consumed_press {
            state.pressed = None;
            state.drag = None;
        }
    }

    // Pointer down on normal UI.
    if left_pressed && !consumed_press {
        if let Some(hit) = hit_raw {
            let widget = find_widget(scene, hit);
            state.pressed = Some(widget.unwrap_or(hit));
            state.focused = widget;
            state.drag =
                widget.filter(|w| widget_kind(scene, *w).map(|k| k.is_drag()).unwrap_or(false));
            push_event(&mut events, UiEventKind::PointerDown, hit, 0.0);
            if let Some(w) = widget {
                if let Some(kind) = widget_kind(scene, w) {
                    if let Some(rect) = layout.rects.get(&w).copied() {
                        match kind {
                            WidgetKind::Slider => {
                                if let Some(local) = layout.pointer_to_local(scene, w, pointer) {
                                    update_slider_from_pointer(scene, w, rect, local, &mut events);
                                }
                            }
                            WidgetKind::Scrollbar => {
                                if let Some(local) = layout.pointer_to_local(scene, w, pointer) {
                                    update_scrollbar_from_pointer(
                                        scene,
                                        w,
                                        rect,
                                        local,
                                        &mut events,
                                    );
                                }
                            }
                            WidgetKind::InputField => {
                                if let Some(f) =
                                    scene.get_mut(w).and_then(|o| o.get_mut::<InputField>())
                                {
                                    f.caret_index = f.text.len();
                                }
                            }
                            WidgetKind::Button => {
                                if let Some(b) =
                                    scene.get_mut(w).and_then(|o| o.get_mut::<Button>())
                                {
                                    b.is_pressed = true;
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
        } else {
            state.pressed = None;
            state.drag = None;
            state.focused = None;
        }
    }

    // Dragging widgets.
    if left_down && !left_pressed {
        if let Some(drag_target) = state.drag {
            if let Some(kind) = widget_kind(scene, drag_target) {
                match kind {
                    WidgetKind::Slider => {
                        if let (Some(rect), Some(local)) = (
                            layout.rects.get(&drag_target).copied(),
                            layout.pointer_to_local(scene, drag_target, pointer),
                        ) {
                            update_slider_from_pointer(
                                scene,
                                drag_target,
                                rect,
                                local,
                                &mut events,
                            );
                        }
                    }
                    WidgetKind::Scrollbar => {
                        if let (Some(rect), Some(local)) = (
                            layout.rects.get(&drag_target).copied(),
                            layout.pointer_to_local(scene, drag_target, pointer),
                        ) {
                            update_scrollbar_from_pointer(
                                scene,
                                drag_target,
                                rect,
                                local,
                                &mut events,
                            );
                        }
                    }
                    WidgetKind::ScrollRect => {
                        let delta = layout
                            .pointer_delta_to_local(
                                scene,
                                drag_target,
                                pointer,
                                input.mouse_delta(),
                            )
                            .unwrap_or(Vec2::ZERO);
                        drag_scroll_rect(scene, layout, drag_target, delta, &mut events);
                    }
                    _ => {}
                }
            }
        }
    }

    // Pointer up / click.
    if left_released {
        let pressed = state.pressed.take();
        state.drag = None;
        if let Some(pressed_target) = pressed {
            if let Some(hit) = hit_raw {
                push_event(&mut events, UiEventKind::PointerUp, hit, 0.0);
            } else {
                push_event(&mut events, UiEventKind::PointerUp, pressed_target, 0.0);
            }
            if let Some(kind) = widget_kind(scene, pressed_target) {
                let inside_rect = layout
                    .pointer_to_local(scene, pressed_target, pointer)
                    .and_then(|local| layout.rects.get(&pressed_target).map(|r| r.contains(local)))
                    .unwrap_or(false);
                let over_same = hit_raw.and_then(|h| find_widget(scene, h)) == Some(pressed_target);
                if inside_rect && over_same {
                    match kind {
                        WidgetKind::Button => {
                            state.clicked = Some(pressed_target);
                            push_event(&mut events, UiEventKind::Click, pressed_target, 1.0);
                        }
                        WidgetKind::Toggle => {
                            state.clicked = Some(pressed_target);
                            toggle_click(scene, pressed_target, &mut events);
                        }
                        WidgetKind::Dropdown => {
                            let (now_open, interactable) = {
                                match scene
                                    .get_mut(pressed_target)
                                    .and_then(|o| o.get_mut::<Dropdown>())
                                {
                                    Some(d) => {
                                        if d.interactable && d.enabled {
                                            d.is_open = !d.is_open;
                                        }
                                        (d.is_open, d.interactable && d.enabled)
                                    }
                                    None => (false, false),
                                }
                            };
                            if interactable {
                                push_event(
                                    &mut events,
                                    if now_open {
                                        UiEventKind::Open
                                    } else {
                                        UiEventKind::Close
                                    },
                                    pressed_target,
                                    0.0,
                                );
                            }
                        }
                        WidgetKind::InputField
                        | WidgetKind::Slider
                        | WidgetKind::Scrollbar
                        | WidgetKind::ScrollRect => {}
                    }
                    state.focused = Some(pressed_target);
                }
            }
        }
    }

    // Mouse wheel scrolling.
    if wheel.y.abs() > 1e-6 {
        if let Some(hit) = hit_raw.or(state.hovered) {
            if let Some(sr_ent) = find_scroll_rect(scene, hit) {
                let sr = scene
                    .get(sr_ent)
                    .and_then(|o| o.get::<ScrollRect>())
                    .cloned();
                if let Some(sr) = sr {
                    let content = layout.ui_children(scene, sr_ent).into_iter().next();
                    if let (Some(viewport), Some(cr)) = (
                        layout.rects.get(&sr_ent).copied(),
                        content.and_then(|c| layout.rects.get(&c).copied()),
                    ) {
                        let ox = (cr.width - viewport.width).max(0.0);
                        let oy = (cr.height - viewport.height).max(0.0);
                        let sens = if sr.scroll_sensitivity.is_finite() {
                            sr.scroll_sensitivity.max(0.0)
                        } else {
                            1.0
                        };
                        let amount = wheel.y * 0.1 * sens;
                        if let Some(sr_mut) = scene
                            .get_mut(sr_ent)
                            .and_then(|o| o.get_mut::<ScrollRect>())
                        {
                            let mut changed = false;
                            if sr_mut.vertical && oy > 1e-4 {
                                let old = sr_mut.vertical_normalized_position;
                                // Wheel up (positive Y) reveals earlier content (decreases normalized position).
                                sr_mut.vertical_normalized_position =
                                    (old - amount).clamp(0.0, 1.0);
                                changed |= (sr_mut.vertical_normalized_position - old).abs() > 1e-6;
                                if changed {
                                    let v = sr_mut.vertical_normalized_position;
                                    push_event(&mut events, UiEventKind::Scroll, sr_ent, v);
                                }
                            } else if sr_mut.horizontal && ox > 1e-4 {
                                let old = sr_mut.horizontal_normalized_position;
                                sr_mut.horizontal_normalized_position =
                                    (old + amount).clamp(0.0, 1.0);
                                changed |=
                                    (sr_mut.horizontal_normalized_position - old).abs() > 1e-6;
                                if changed {
                                    let v = sr_mut.horizontal_normalized_position;
                                    push_event(&mut events, UiEventKind::Scroll, sr_ent, v);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // Keyboard input for the focused widget.
    if let Some(focused) = state.focused {
        match widget_kind(scene, focused) {
            Some(WidgetKind::InputField) => {
                handle_input_field_keys(scene, focused, input, &mut events)
            }
            Some(WidgetKind::Dropdown) => handle_dropdown_keys(scene, focused, input, &mut events),
            Some(WidgetKind::Slider) => handle_slider_keys(scene, focused, input, &mut events),
            Some(WidgetKind::Scrollbar) => {
                handle_scrollbar_keys(scene, focused, input, &mut events)
            }
            Some(WidgetKind::Toggle) => {
                if input.get_key_down(KeyCode::Space) {
                    toggle_click(scene, focused, &mut events);
                }
            }
            Some(WidgetKind::Button) => {
                if input.get_key_down(KeyCode::Space) || input.get_key_down(KeyCode::Enter) {
                    state.clicked = Some(focused);
                    push_event(&mut events, UiEventKind::Click, focused, 1.0);
                }
            }
            _ => {}
        }
    }

    // Button pressed visuals.
    if let Some(pressed_target) = state.pressed {
        if let Some(b) = scene
            .get_mut(pressed_target)
            .and_then(|o| o.get_mut::<Button>())
        {
            b.is_pressed = true;
            b.is_hovered = true;
        }
    }

    // Keep the open-dropdown cache in sync with component state.
    state.dropdown_open = open_dropdowns(scene, layout).into_iter().next_back();

    state.events = events.clone();
    events
}
