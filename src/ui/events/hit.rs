//! Widget lookup and pointer hit testing.

use crate::core::{Entity, Scene};
use crate::math::Vec2;
use crate::ui::components::*;
use crate::ui::layout::UiLayout;
use crate::ui::{depth_in_front, ui_depth_tolerance};

use super::state::{UiEvent, UiEventKind, WidgetKind};

/// Nearest enabled interactive widget on `entity` (not ancestors).
pub fn widget_kind(scene: &Scene, entity: Entity) -> Option<WidgetKind> {
    let obj = scene.get(entity)?;
    if let Some(b) = obj.get::<Button>() {
        if b.enabled && b.interactable {
            return Some(WidgetKind::Button);
        }
    }
    if let Some(t) = obj.get::<Toggle>() {
        if t.enabled && t.interactable {
            return Some(WidgetKind::Toggle);
        }
    }
    if let Some(s) = obj.get::<Slider>() {
        if s.enabled && s.interactable {
            return Some(WidgetKind::Slider);
        }
    }
    if let Some(s) = obj.get::<Scrollbar>() {
        if s.enabled && s.interactable {
            return Some(WidgetKind::Scrollbar);
        }
    }
    if let Some(f) = obj.get::<InputField>() {
        if f.enabled && f.interactable {
            return Some(WidgetKind::InputField);
        }
    }
    if let Some(d) = obj.get::<Dropdown>() {
        if d.enabled && d.interactable {
            return Some(WidgetKind::Dropdown);
        }
    }
    if let Some(sr) = obj.get::<ScrollRect>() {
        if sr.enabled {
            return Some(WidgetKind::ScrollRect);
        }
    }
    None
}

/// Walks from `entity` up the hierarchy to find the closest interactive widget.
pub fn find_widget(scene: &Scene, entity: Entity) -> Option<Entity> {
    let mut cur = Some(entity);
    let mut guard = 0usize;
    while let Some(e) = cur {
        guard += 1;
        if guard > scene.object_count() + 2 {
            break;
        }
        if widget_kind(scene, e).is_some() {
            return Some(e);
        }
        cur = scene.parent(e);
    }
    None
}

pub(super) fn find_toggle_group(scene: &Scene, entity: Entity) -> Option<Entity> {
    let mut cur = Some(entity);
    let mut guard = 0usize;
    while let Some(e) = cur {
        guard += 1;
        if guard > scene.object_count() + 2 {
            break;
        }
        if let Some(g) = scene.get(e).and_then(|o| o.get::<ToggleGroup>()) {
            if g.enabled {
                return Some(e);
            }
        }
        cur = scene.parent(e);
    }
    None
}

pub(super) fn find_scroll_rect(scene: &Scene, entity: Entity) -> Option<Entity> {
    let mut cur = Some(entity);
    let mut guard = 0usize;
    while let Some(e) = cur {
        guard += 1;
        if guard > scene.object_count() + 2 {
            break;
        }
        if let Some(sr) = scene.get(e).and_then(|o| o.get::<ScrollRect>()) {
            if sr.enabled {
                return Some(e);
            }
        }
        cur = scene.parent(e);
    }
    None
}

pub(super) fn canvas_raycast_enabled(scene: &Scene, layout: &UiLayout, entity: Entity) -> bool {
    let Some(canvas) = layout.canvas_of.get(&entity).copied() else {
        return false;
    };
    match scene.get(canvas).and_then(|o| o.get::<GraphicRaycaster>()) {
        Some(gr) => gr.enabled,
        None => true,
    }
}

fn is_raycast_target(scene: &Scene, entity: Entity) -> bool {
    let Some(obj) = scene.get(entity) else {
        return false;
    };
    if !scene.is_active(entity) {
        return false;
    }
    if let Some(img) = obj.get::<Image>() {
        if img.enabled && img.raycast_target {
            return true;
        }
    }
    if let Some(raw) = obj.get::<RawImage>() {
        if raw.enabled && raw.raycast_target {
            return true;
        }
    }
    if let Some(text) = obj.get::<Text>() {
        if text.enabled && text.raycast_target {
            return true;
        }
    }
    widget_kind(scene, entity).is_some()
}

/// True when `depth` has exactly one value per layout screen pixel.
pub(super) fn depth_buffer_matches(layout: &UiLayout, depth: &[f32]) -> bool {
    let w = layout.screen_size.x.round();
    let h = layout.screen_size.y.round();
    if !w.is_finite() || !h.is_finite() || w <= 0.0 || h <= 0.0 {
        return false;
    }
    let expected = (w as usize).checked_mul(h as usize);
    expected == Some(depth.len())
}

/// Treats a depth buffer whose length does not match the layout screen size as absent.
pub(super) fn valid_depth<'a>(layout: &UiLayout, depth: Option<&'a [f32]>) -> Option<&'a [f32]> {
    depth.filter(|d| depth_buffer_matches(layout, d))
}

/// Reads the render depth buffer at a UI screen point (origin bottom-left, +Y up).
///
/// Returns `None` when the point maps outside the buffer or when `depth` does not match the
/// layout screen size.
pub(super) fn scene_depth_at(layout: &UiLayout, point: Vec2, depth: &[f32]) -> Option<f32> {
    if !depth_buffer_matches(layout, depth) || !point.is_finite() {
        return None;
    }
    let w = layout.screen_size.x.round() as usize;
    let h = layout.screen_size.y.round() as usize;
    let px = point.x.floor() as i64;
    if px < 0 || px >= w as i64 {
        return None;
    }
    let py = ((layout.screen_size.y - point.y).floor() as i64).clamp(0, h as i64 - 1);
    depth.get(py as usize * w + px as usize).copied()
}

/// True when a UI surface depth is in front of the scene depth at the same pixel.
pub(super) fn depth_allows(
    layout: &UiLayout,
    ui_depth: Option<f32>,
    scene_depth: Option<f32>,
) -> bool {
    match (ui_depth, scene_depth) {
        (Some(ui_z), Some(scene_z)) => {
            depth_in_front(ui_z, scene_z, ui_depth_tolerance(layout, scene_z))
        }
        _ => true,
    }
}

/// Topmost raycast target at `point` (UI screen pixels, origin bottom-left), honoring clipping,
/// the Canvas GraphicRaycaster and world-space canvas projection, but ignoring scene geometry.
///
/// Canvases are tested in reverse draw order: `ScreenSpaceOverlay` above `ScreenSpaceCamera`
/// above `WorldSpace`. World-space elements are hit only when the layout has camera context and
/// the camera ray through `point` hits the canvas plane inside the element's local rectangle and
/// clip bounds. Use [`hit_test_with_depth`] to skip canvases hidden behind rendered world
/// surfaces.
pub fn hit_test(scene: &Scene, layout: &UiLayout, point: Vec2) -> Option<Entity> {
    hit_test_impl(scene, layout, point, None)
}

/// Topmost raycast target at `point`, skipping UI hidden behind rendered world surfaces.
///
/// `depth` is the render depth buffer in row-major order with the top row first, matching
/// [`RenderFrame::depth`](crate::render::RenderFrame::depth) and
/// [`render_ui_with_depth`](crate::ui::render_ui_with_depth). Overlay canvases ignore scene
/// depth. Camera-space and world-space canvases are skipped when their surface depth lies behind
/// the stored scene depth at the pointer. Overlapping world-space canvases choose the nearest
/// surface; equal depths keep draw order. `ScreenSpaceOverlay` above `ScreenSpaceCamera` above
/// `WorldSpace` still takes priority across canvas classes. When `depth` does not match the
/// layout screen size, scene depth is ignored.
pub fn hit_test_with_depth(
    scene: &Scene,
    layout: &UiLayout,
    point: Vec2,
    depth: &[f32],
) -> Option<Entity> {
    hit_test_impl(scene, layout, point, Some(depth))
}

pub(super) fn hit_test_impl(
    scene: &Scene,
    layout: &UiLayout,
    point: Vec2,
    depth: Option<&[f32]>,
) -> Option<Entity> {
    let depth = valid_depth(layout, depth);
    if !point.is_finite() {
        return None;
    }
    if point.x < 0.0
        || point.y < 0.0
        || point.x >= layout.screen_size.x
        || point.y >= layout.screen_size.y
    {
        return None;
    }
    let scene_z = depth.and_then(|d| scene_depth_at(layout, point, d));
    let mut best_world: Option<(Entity, f32)> = None;
    for &entity in layout.order.iter().rev() {
        if !canvas_raycast_enabled(scene, layout, entity) {
            continue;
        }
        let Some(rect) = layout.rects.get(&entity) else {
            continue;
        };
        let Some((local_point, ui_depth)) =
            layout.pointer_to_local_with_depth(scene, entity, point)
        else {
            continue;
        };
        if !rect.contains(local_point) {
            continue;
        }
        if !is_raycast_target(scene, entity) {
            continue;
        }
        let clip = layout.clip_rect(scene, entity);
        if !clip.contains(local_point) {
            continue;
        }
        if depth.is_none() {
            return Some(entity);
        }
        match layout.canvas_mode_for(entity) {
            CanvasRenderMode::ScreenSpaceOverlay => return Some(entity),
            CanvasRenderMode::ScreenSpaceCamera => {
                if !depth_allows(layout, ui_depth, scene_z) {
                    continue;
                }
                return Some(entity);
            }
            CanvasRenderMode::WorldSpace => {
                if !depth_allows(layout, ui_depth, scene_z) {
                    continue;
                }
                let Some(ui_z) = ui_depth else {
                    continue;
                };
                // Keep the existing canvas unless this candidate is clearly nearer; equal depths
                // keep reverse draw order (the first candidate found).
                match best_world {
                    Some((_, best_z))
                        if depth_in_front(best_z, ui_z, ui_depth_tolerance(layout, ui_z)) => {}
                    _ => best_world = Some((entity, ui_z)),
                }
            }
        }
    }
    best_world.map(|(entity, _)| entity)
}

pub(super) fn open_dropdowns(scene: &Scene, layout: &UiLayout) -> Vec<Entity> {
    let mut out = Vec::new();
    for &e in layout.order.iter() {
        if let Some(d) = scene.get(e).and_then(|o| o.get::<Dropdown>()) {
            if d.enabled && d.is_open {
                out.push(e);
            }
        }
    }
    out
}

pub(super) fn close_dropdown(scene: &mut Scene, entity: Entity, events: &mut Vec<UiEvent>) {
    if let Some(d) = scene.get_mut(entity).and_then(|o| o.get_mut::<Dropdown>()) {
        if d.is_open {
            d.is_open = false;
            push_event(events, UiEventKind::Close, entity, 0.0);
        }
    }
}

pub(super) fn push_event(events: &mut Vec<UiEvent>, kind: UiEventKind, target: Entity, value: f32) {
    events.push(UiEvent {
        kind,
        target,
        value,
    });
}
