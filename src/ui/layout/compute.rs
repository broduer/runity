//! Layout pass entry point and tree traversal.

use crate::core::{Entity, Scene};
use crate::math::{Mat4, Rect, Vec2};
use crate::render::Camera;
use crate::ui::components::*;

use super::arrange::apply_layout_step;
use super::controls::dropdown_option_rects;
use super::rect::UiRect;
use super::types::{camera_view_from, UiLayout};

/// Fallback world-space canvas size in canvas-local units when the canvas has no `RectTransform`.
pub(crate) const DEFAULT_WORLD_CANVAS_SIZE: Vec2 = Vec2::new(640.0, 480.0);

pub(super) fn collect_ui_children(
    scene: &Scene,
    layout: &UiLayout,
    entity: Entity,
    out: &mut Vec<Entity>,
) {
    for &child in scene.children(entity) {
        let Some(obj) = scene.get(child) else {
            continue;
        };
        if !scene.is_active(child) {
            continue;
        }
        if obj.has::<Canvas>() {
            continue;
        }
        if layout.rects.contains_key(&child) {
            out.push(child);
        } else {
            collect_ui_children(scene, layout, child, out);
        }
    }
}

pub(super) fn parent_rect_of(scene: &Scene, layout: &UiLayout, entity: Entity) -> UiRect {
    let fallback = UiRect::new(
        0.0,
        0.0,
        layout.screen_size.x.max(0.0),
        layout.screen_size.y.max(0.0),
    );
    let mut cur = scene.parent(entity);
    let mut guard = 0usize;
    while let Some(p) = cur {
        guard += 1;
        if guard > scene.object_count() + 2 {
            break;
        }
        if let Some(r) = layout.rects.get(&p) {
            return *r;
        }
        if scene.get(p).map(|o| o.has::<Canvas>()).unwrap_or(false) {
            return layout.canvas_rects.get(&p).copied().unwrap_or(fallback);
        }
        cur = scene.parent(p);
    }
    fallback
}

fn scale_rect(rect: UiRect, scale: f32) -> UiRect {
    UiRect::new(
        rect.x * scale,
        rect.y * scale,
        rect.width * scale,
        rect.height * scale,
    )
}

fn union_rect(a: UiRect, b: UiRect) -> UiRect {
    let x0 = a.x.min(b.x);
    let y0 = a.y.min(b.y);
    let x1 = a.x_max().max(b.x_max());
    let y1 = a.y_max().max(b.y_max());
    UiRect::new(x0, y0, x1 - x0, y1 - y0)
}

/// Defines the canvas-local rectangle of a world-space canvas from its root `RectTransform`.
///
/// `size_delta` provides the unscaled local width and height (absolute values; non-finite values
/// use the fallback size), and `pivot` places the local origin inside that rectangle. A root
/// canvas has no parent rectangle, so anchors and anchored position are ignored. Without a
/// `RectTransform` the canvas uses a centered `640 x 480` fallback rectangle. The rectangle is
/// divided by the effective canvas scale so child layout runs in reference units and is scaled
/// afterward.
fn world_canvas_rect(scene: &Scene, canvas_entity: Entity, scale: f32) -> UiRect {
    let (w, h, pivot_x, pivot_y) = scene
        .get(canvas_entity)
        .and_then(|obj| obj.get::<RectTransform>())
        .map(|rt| {
            let w = if rt.size_delta.x.is_finite() {
                rt.size_delta.x.abs()
            } else {
                DEFAULT_WORLD_CANVAS_SIZE.x
            };
            let h = if rt.size_delta.y.is_finite() {
                rt.size_delta.y.abs()
            } else {
                DEFAULT_WORLD_CANVAS_SIZE.y
            };
            let px = if rt.pivot.x.is_finite() {
                rt.pivot.x.clamp(0.0, 1.0)
            } else {
                0.5
            };
            let py = if rt.pivot.y.is_finite() {
                rt.pivot.y.clamp(0.0, 1.0)
            } else {
                0.5
            };
            (w, h, px, py)
        })
        .unwrap_or((
            DEFAULT_WORLD_CANVAS_SIZE.x,
            DEFAULT_WORLD_CANVAS_SIZE.y,
            0.5,
            0.5,
        ));
    let logical_w = w / scale;
    let logical_h = h / scale;
    UiRect::new(
        -pivot_x * logical_w,
        -pivot_y * logical_h,
        logical_w,
        logical_h,
    )
}

/// Computes rectangles, layout groups, fitters and scroll offsets for all active overlay,
/// screen-space camera and world-space canvases without camera projection context.
///
/// `screen_size` is in pixels. World-space canvases are laid out in canvas-local units and become
/// visible to rendering and picking when camera context is supplied; use
/// [`compute_with_camera`] or [`render_ui_with_camera`](crate::ui::render_ui_with_camera) for
/// that. Inactive objects and disabled canvases are skipped.
pub fn compute(scene: &Scene, screen_size: Vec2) -> UiLayout {
    compute_with_camera(scene, screen_size, None)
}

/// Like [`compute`], and also builds camera projection context for camera-space and world-space
/// canvas layout, rendering and hit testing.
///
/// `camera` is `Some((camera_entity, &camera_component, camera_world_matrix))`. Overlay canvases
/// are unaffected; `ScreenSpaceCamera` canvases fill the camera viewport instead of the full
/// screen, and world-space canvases remain laid out in canvas-local units using the stored
/// [`UiLayout::camera_view`] to project between screen and canvas space.
pub fn compute_with_camera(
    scene: &Scene,
    screen_size: Vec2,
    camera: Option<(Entity, &Camera, Mat4)>,
) -> UiLayout {
    let sw = if screen_size.x.is_finite() {
        screen_size.x.max(0.0)
    } else {
        0.0
    };
    let sh = if screen_size.y.is_finite() {
        screen_size.y.max(0.0)
    } else {
        0.0
    };
    let mut layout = UiLayout {
        screen_size: Vec2::new(sw, sh),
        camera_view: camera.map(|(camera_entity, camera, camera_world)| {
            camera_view_from(camera_entity, camera, camera_world, Vec2::new(sw, sh))
        }),
        ..UiLayout::default()
    };
    // Find enabled canvases. Render classes, lowest to highest: WorldSpace (0),
    // ScreenSpaceCamera (1), ScreenSpaceOverlay (2). Within each class, sorting order then
    // hierarchy order decides draw and hit-test order, matching the render passes.
    let mut canvases: Vec<(u8, i32, usize, Entity, CanvasRenderMode, f32)> = Vec::new();
    let mut index = 0usize;
    scene.walk(|entity, obj| {
        if scene.is_active(entity) {
            if let Some(canvas) = obj.get::<Canvas>() {
                if canvas.enabled {
                    let class = match canvas.render_mode {
                        CanvasRenderMode::WorldSpace => 0,
                        CanvasRenderMode::ScreenSpaceCamera => 1,
                        CanvasRenderMode::ScreenSpaceOverlay => 2,
                    };
                    canvases.push((
                        class,
                        canvas.sorting_order,
                        index,
                        entity,
                        canvas.render_mode,
                        canvas.effective_scale(),
                    ));
                }
            }
        }
        index += 1;
    });
    canvases.sort_by_key(|c| (c.0, c.1, c.2));

    for (_, _, _, canvas_entity, mode, scale) in canvases {
        layout.canvases.push(canvas_entity);
        layout.canvas_modes.insert(canvas_entity, mode);
        layout.canvas_scales.insert(canvas_entity, scale);

        let logical_root = match mode {
            CanvasRenderMode::ScreenSpaceOverlay => UiRect::new(0.0, 0.0, sw / scale, sh / scale),
            CanvasRenderMode::ScreenSpaceCamera => match &layout.camera_view {
                Some(view) => {
                    let vp = view.viewport_ui_rect();
                    UiRect::new(
                        vp.x / scale,
                        vp.y / scale,
                        vp.width / scale,
                        vp.height / scale,
                    )
                }
                None => UiRect::new(0.0, 0.0, sw / scale, sh / scale),
            },
            CanvasRenderMode::WorldSpace => world_canvas_rect(scene, canvas_entity, scale),
        };
        // Expose the root rectangle while layout steps run (AspectRatioFitter consults it).
        layout.canvas_rects.insert(canvas_entity, logical_root);

        let mut entries: Vec<Entity> = Vec::new();
        collect_ui(
            scene,
            &mut layout,
            canvas_entity,
            canvas_entity,
            None,
            logical_root.to_rect(),
            canvas_entity,
            &mut entries,
        );
        // Bottom-up: children settle before parents measure and arrange them.
        for &entity in entries.iter().rev() {
            apply_layout_step(scene, &mut layout, entity);
        }

        // Apply the canvas scale factor to all laid-out rectangles in one pass.
        let scaled = (scale - 1.0).abs() > 1e-6;
        if scaled {
            for &entity in &entries {
                if let Some(rect) = layout.rects.get_mut(&entity) {
                    *rect = scale_rect(*rect, scale);
                }
            }
        }
        let root_scaled = if scaled {
            scale_rect(logical_root, scale)
        } else {
            logical_root
        };
        layout.canvas_rects.insert(canvas_entity, root_scaled);

        // World-space canvases render content outside their root rect (including dropdown
        // popups), so their clip bounds cover the union of the root and all laid-out rectangles.
        // Screen-space canvases clip to the target screen rectangle.
        let mut bounds = root_scaled;
        if mode == CanvasRenderMode::WorldSpace {
            for &entity in &entries {
                if let Some(rect) = layout.rects.get(&entity).copied() {
                    bounds = union_rect(bounds, rect);
                }
                if let Some(dd) = scene.get(entity).and_then(|obj| obj.get::<Dropdown>()) {
                    if dd.enabled && dd.is_open {
                        if let Some(rect) = layout.rects.get(&entity).copied() {
                            for option_rect in dropdown_option_rects(
                                rect,
                                dd.options.len(),
                                dd.item_height * scale,
                            ) {
                                bounds = union_rect(bounds, option_rect);
                            }
                        }
                    }
                }
            }
        }
        layout.canvas_bounds.insert(canvas_entity, bounds);
        layout.order.extend(entries);
    }

    layout
}

#[allow(clippy::too_many_arguments)]
fn collect_ui(
    scene: &Scene,
    layout: &mut UiLayout,
    node: Entity,
    ui_parent: Entity,
    rt_parent: Option<Entity>,
    parent_rect: Rect,
    canvas: Entity,
    entries: &mut Vec<Entity>,
) {
    for &child in scene.children(node) {
        if !scene.is_active(child) {
            continue;
        }
        let Some(obj) = scene.get(child) else {
            continue;
        };
        if obj.has::<Canvas>() {
            // Nested canvases are processed as their own root.
            continue;
        }
        if let Some(rt) = obj.get::<RectTransform>() {
            let r = rt.rect_in_parent(parent_rect);
            let safe = Rect::new(
                if r.x.is_finite() { r.x } else { 0.0 },
                if r.y.is_finite() { r.y } else { 0.0 },
                if r.width.is_finite() {
                    r.width.max(0.0)
                } else {
                    0.0
                },
                if r.height.is_finite() {
                    r.height.max(0.0)
                } else {
                    0.0
                },
            );
            layout.rects.insert(child, UiRect::from_rect(safe));
            layout.canvas_of.insert(child, canvas);
            layout
                .parent_ui
                .insert(child, if ui_parent == canvas { None } else { rt_parent });
            entries.push(child);
            collect_ui(
                scene,
                layout,
                child,
                child,
                Some(child),
                safe,
                canvas,
                entries,
            );
        } else {
            collect_ui(
                scene,
                layout,
                child,
                ui_parent,
                rt_parent,
                parent_rect,
                canvas,
                entries,
            );
        }
    }
}

pub(super) fn shift_subtree(
    scene: &Scene,
    layout: &mut UiLayout,
    entity: Entity,
    dx: f32,
    dy: f32,
) {
    if !dx.is_finite() || !dy.is_finite() || (dx == 0.0 && dy == 0.0) {
        return;
    }
    let mut stack = vec![entity];
    let mut guard = 0usize;
    while let Some(e) = stack.pop() {
        guard += 1;
        if guard > scene.object_count() * 2 + 8 {
            break;
        }
        if let Some(r) = layout.rects.get_mut(&e) {
            r.x += dx;
            r.y += dy;
        }
        for &c in scene.children(e) {
            let is_canvas = scene.get(c).map(|o| o.has::<Canvas>()).unwrap_or(false);
            if !is_canvas && scene.is_active(c) {
                stack.push(c);
            }
        }
    }
}

pub(super) fn place_child(scene: &Scene, layout: &mut UiLayout, child: Entity, new_rect: UiRect) {
    let Some(old) = layout.rects.get(&child).copied() else {
        return;
    };
    shift_subtree(scene, layout, child, new_rect.x - old.x, new_rect.y - old.y);
    layout.rects.insert(child, new_rect);
}
