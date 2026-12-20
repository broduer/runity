//! Layout step: fitters, layout groups, scroll rects and child arrangement.

use crate::core::{Entity, Scene};
use crate::math::Vec2;
use crate::ui::components::*;
use crate::ui::font;

use super::compute::{parent_rect_of, place_child, shift_subtree};
use super::measure::{child_pref_min, grid_columns, group_pref_min};
use super::rect::{clamp_size, UiRect};
use super::types::UiLayout;

fn layout_ignored(scene: &Scene, entity: Entity) -> bool {
    scene
        .get(entity)
        .and_then(|o| o.get::<LayoutElement>())
        .map(|le| le.ignore_layout)
        .unwrap_or(false)
}

pub(super) fn apply_layout_step(scene: &Scene, layout: &mut UiLayout, entity: Entity) {
    let Some(obj) = scene.get(entity) else { return };
    let Some(rt) = obj.get::<RectTransform>() else {
        return;
    };
    let rt = rt.clone();
    let Some(mut ui) = layout.rects.get(&entity).copied() else {
        return;
    };
    let children = layout.ui_children(scene, entity);
    let layout_children: Vec<Entity> = children
        .iter()
        .copied()
        .filter(|&c| !layout_ignored(scene, c))
        .collect();

    // 1. ContentSizeFitter.
    if let Some(fit) = obj.get::<ContentSizeFitter>() {
        if fit.enabled
            && (fit.horizontal_fit != FitMode::Unconstrained
                || fit.vertical_fit != FitMode::Unconstrained)
        {
            let (pref, min) =
                if let Some((p, m)) = group_pref_min(scene, layout, entity, &layout_children) {
                    (p, m)
                } else {
                    let current = ui.size();
                    let mut p = current;
                    let mut m = Vec2::ZERO;
                    if let Some(le) = obj.get::<LayoutElement>() {
                        if let Some(w) = le.preferred_width.filter(|v| v.is_finite()) {
                            p.x = w.max(0.0);
                        }
                        if let Some(h) = le.preferred_height.filter(|v| v.is_finite()) {
                            p.y = h.max(0.0);
                        }
                        if let Some(w) = le.min_width.filter(|v| v.is_finite()) {
                            m.x = w.max(0.0);
                        }
                        if let Some(h) = le.min_height.filter(|v| v.is_finite()) {
                            m.y = h.max(0.0);
                        }
                    } else if let Some(t) = obj.get::<Text>() {
                        let measured = font::measure_text(&t.text, t.font_size);
                        p = measured;
                        m = measured;
                    } else {
                        let mut lo = Vec2::splat(f32::INFINITY);
                        let mut hi = Vec2::splat(f32::NEG_INFINITY);
                        let mut any = false;
                        for &c in &layout_children {
                            if let Some(r) = layout.rects.get(&c) {
                                lo.x = lo.x.min(r.x);
                                lo.y = lo.y.min(r.y);
                                hi.x = hi.x.max(r.x_max());
                                hi.y = hi.y.max(r.y_max());
                                any = true;
                            }
                        }
                        if any {
                            p = Vec2::new((hi.x - lo.x).max(0.0), (hi.y - lo.y).max(0.0));
                            m = p;
                        }
                    }
                    (p, m)
                };
            let mut new_w = ui.width;
            let mut new_h = ui.height;
            match fit.horizontal_fit {
                FitMode::Unconstrained => {}
                FitMode::MinSize => new_w = min.x.max(0.0),
                FitMode::PreferredSize => new_w = pref.x.max(0.0),
            }
            match fit.vertical_fit {
                FitMode::Unconstrained => {}
                FitMode::MinSize => new_h = min.y.max(0.0),
                FitMode::PreferredSize => new_h = pref.y.max(0.0),
            }
            new_w = clamp_size(new_w);
            new_h = clamp_size(new_h);
            let px = rt.pivot.x.clamp(0.0, 1.0);
            let py = rt.pivot.y.clamp(0.0, 1.0);
            let pivot_x = ui.x + px * ui.width;
            let pivot_y = ui.y + py * ui.height;
            ui = UiRect::new(pivot_x - px * new_w, pivot_y - py * new_h, new_w, new_h);
            layout.rects.insert(entity, ui);
        }
    }

    // 2. AspectRatioFitter.
    if let Some(aspect) = obj.get::<AspectRatioFitter>() {
        if aspect.enabled && aspect.aspect_mode != AspectMode::None {
            let ratio = if aspect.aspect_ratio.is_finite() && aspect.aspect_ratio > 1e-4 {
                aspect.aspect_ratio
            } else {
                1.0
            };
            let px = rt.pivot.x.clamp(0.0, 1.0);
            let py = rt.pivot.y.clamp(0.0, 1.0);
            let mut new_w = ui.width;
            let mut new_h = ui.height;
            let mut recenter: Option<UiRect> = None;
            match aspect.aspect_mode {
                AspectMode::None => {}
                AspectMode::WidthControlsHeight => new_h = new_w / ratio,
                AspectMode::HeightControlsWidth => new_w = new_h * ratio,
                AspectMode::FitInParent | AspectMode::EnvelopeParent => {
                    let parent = parent_rect_of(scene, layout, entity);
                    let pw = parent.width.max(0.0);
                    let ph = parent.height.max(0.0);
                    let (mut w, mut h) = if pw / ph.max(1e-6) > ratio {
                        (ph * ratio, ph)
                    } else {
                        (pw, pw / ratio)
                    };
                    if aspect.aspect_mode == AspectMode::EnvelopeParent {
                        if pw / ph.max(1e-6) > ratio {
                            w = pw;
                            h = pw / ratio;
                        } else {
                            h = ph;
                            w = ph * ratio;
                        }
                    }
                    new_w = w;
                    new_h = h;
                    recenter = Some(parent);
                }
            }
            new_w = clamp_size(new_w);
            new_h = clamp_size(new_h);
            ui = if let Some(parent) = recenter {
                let c = parent.center();
                UiRect::new(c.x - new_w * px, c.y - new_h * py, new_w, new_h)
            } else {
                let pivot_x = ui.x + px * ui.width;
                let pivot_y = ui.y + py * ui.height;
                UiRect::new(pivot_x - px * new_w, pivot_y - py * new_h, new_w, new_h)
            };
            layout.rects.insert(entity, ui);
        }
    }

    // 3. Layout groups arrange their direct UI children, skipping elements that ignore layout.
    if let Some(h) = obj.get::<HorizontalLayoutGroup>() {
        if h.enabled && !layout_children.is_empty() {
            arrange_horizontal(scene, layout, entity, ui, h, &layout_children);
        }
    } else if let Some(v) = obj.get::<VerticalLayoutGroup>() {
        if v.enabled && !layout_children.is_empty() {
            arrange_vertical(scene, layout, entity, ui, v, &layout_children);
        }
    } else if let Some(g) = obj.get::<GridLayoutGroup>() {
        if g.enabled && !layout_children.is_empty() {
            arrange_grid(scene, layout, entity, ui, g, &layout_children);
        }
    }

    // 4. ScrollRect shifts its content child by the normalized scroll position.
    if let Some(sr) = obj.get::<ScrollRect>() {
        if sr.enabled {
            if let Some(&content) = children.first() {
                if let (Some(viewport), Some(cr)) = (
                    layout.rects.get(&entity).copied(),
                    layout.rects.get(&content).copied(),
                ) {
                    let ox = (cr.width - viewport.width).max(0.0);
                    let oy = (cr.height - viewport.height).max(0.0);
                    let nx = if sr.horizontal {
                        sr.horizontal_normalized_position.clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let ny = if sr.vertical {
                        sr.vertical_normalized_position.clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let dx = if sr.horizontal { -ox * nx } else { 0.0 };
                    let dy = if sr.vertical { oy * ny } else { 0.0 };
                    shift_subtree(scene, layout, content, dx, dy);
                }
            }
        }
    }
}

fn arrange_horizontal(
    scene: &Scene,
    layout: &mut UiLayout,
    parent: Entity,
    rect: UiRect,
    group: &HorizontalLayoutGroup,
    children: &[Entity],
) {
    let pad_l = clamp_size(group.padding.left);
    let pad_r = clamp_size(group.padding.right);
    let pad_t = clamp_size(group.padding.top);
    let pad_b = clamp_size(group.padding.bottom);
    let content_x = rect.x + pad_l;
    let content_w = (rect.width - pad_l - pad_r).max(0.0);
    let content_y = rect.y + pad_b;
    let content_h = (rect.height - pad_t - pad_b).max(0.0);
    let spacing = clamp_size(group.spacing);
    let mut order: Vec<Entity> = children.to_vec();
    if group.reverse_arrangement {
        order.reverse();
    }
    let count = order.len();
    let mut widths: Vec<f32> = Vec::with_capacity(count);
    let mut heights: Vec<f32> = Vec::with_capacity(count);
    let mut flex: Vec<f32> = Vec::with_capacity(count);
    for &c in &order {
        let cur = layout.rects.get(&c).map(|r| r.size()).unwrap_or(Vec2::ZERO);
        let (pref, _) = child_pref_min(scene, layout, c);
        let mut w = if group.control_child_width {
            pref.x
        } else {
            cur.x
        };
        let mut h = if group.control_child_height {
            content_h
        } else {
            cur.y
        };
        if group.child_force_expand_height {
            h = content_h;
        }
        w = clamp_size(w);
        h = clamp_size(h);
        widths.push(w);
        heights.push(h);
        let f = scene
            .get(c)
            .and_then(|o| o.get::<LayoutElement>())
            .and_then(|le| le.flexible_width)
            .filter(|v| v.is_finite())
            .unwrap_or(0.0)
            .max(0.0);
        flex.push(f);
    }
    let used: f32 = widths.iter().sum::<f32>() + spacing * (count.saturating_sub(1)) as f32;
    let extra = (content_w - used).max(0.0);
    if group.child_force_expand_width && count > 0 {
        let total_flex: f32 = flex.iter().sum();
        for i in 0..count {
            let share = if total_flex > 1e-6 {
                flex[i] / total_flex
            } else {
                1.0 / count as f32
            };
            widths[i] += extra * share;
        }
    }
    let mut cursor = content_x;
    let v_align = group.child_alignment.vertical();
    for (i, &c) in order.iter().enumerate() {
        let w = clamp_size(widths[i]);
        let h = clamp_size(heights[i]);
        let x = cursor;
        // child_alignment.vertical(): 0 = top, 0.5 = middle, 1 = bottom.
        let y = content_y
            + ((content_h - h) * (1.0 - v_align)).max(0.0) * if h <= content_h { 1.0 } else { 0.0 };
        place_child(scene, layout, c, UiRect::new(x, y, w, h));
        cursor += w + spacing;
    }
    let _ = parent;
}

fn arrange_vertical(
    scene: &Scene,
    layout: &mut UiLayout,
    parent: Entity,
    rect: UiRect,
    group: &VerticalLayoutGroup,
    children: &[Entity],
) {
    let pad_l = clamp_size(group.padding.left);
    let pad_r = clamp_size(group.padding.right);
    let pad_t = clamp_size(group.padding.top);
    let pad_b = clamp_size(group.padding.bottom);
    let content_x = rect.x + pad_l;
    let content_w = (rect.width - pad_l - pad_r).max(0.0);
    let content_y = rect.y + pad_b;
    let content_h = (rect.height - pad_t - pad_b).max(0.0);
    let spacing = clamp_size(group.spacing);
    let mut order: Vec<Entity> = children.to_vec();
    if group.reverse_arrangement {
        order.reverse();
    }
    let count = order.len();
    let mut widths: Vec<f32> = Vec::with_capacity(count);
    let mut heights: Vec<f32> = Vec::with_capacity(count);
    let mut flex: Vec<f32> = Vec::with_capacity(count);
    for &c in &order {
        let cur = layout.rects.get(&c).map(|r| r.size()).unwrap_or(Vec2::ZERO);
        let (pref, _) = child_pref_min(scene, layout, c);
        let mut w = if group.control_child_width {
            content_w
        } else {
            cur.x
        };
        let mut h = if group.control_child_height {
            pref.y
        } else {
            cur.y
        };
        if group.child_force_expand_width {
            w = content_w;
        }
        w = clamp_size(w);
        h = clamp_size(h);
        widths.push(w);
        heights.push(h);
        let f = scene
            .get(c)
            .and_then(|o| o.get::<LayoutElement>())
            .and_then(|le| le.flexible_height)
            .filter(|v| v.is_finite())
            .unwrap_or(0.0)
            .max(0.0);
        flex.push(f);
    }
    let used: f32 = heights.iter().sum::<f32>() + spacing * (count.saturating_sub(1)) as f32;
    let extra = (content_h - used).max(0.0);
    if group.child_force_expand_height && count > 0 {
        let total_flex: f32 = flex.iter().sum();
        for i in 0..count {
            let share = if total_flex > 1e-6 {
                flex[i] / total_flex
            } else {
                1.0 / count as f32
            };
            heights[i] += extra * share;
        }
    }
    let mut cursor_top = content_y + content_h;
    let h_align = group.child_alignment.horizontal();
    for (i, &c) in order.iter().enumerate() {
        let w = clamp_size(widths[i]);
        let h = clamp_size(heights[i]);
        let x = content_x
            + ((content_w - w) * h_align).max(0.0) * if w <= content_w { 1.0 } else { 0.0 };
        let y = cursor_top - h;
        place_child(scene, layout, c, UiRect::new(x, y, w, h));
        cursor_top -= h + spacing;
    }
    let _ = parent;
}

fn arrange_grid(
    scene: &Scene,
    layout: &mut UiLayout,
    parent: Entity,
    rect: UiRect,
    group: &GridLayoutGroup,
    children: &[Entity],
) {
    let pad_l = clamp_size(group.padding.left);
    let pad_r = clamp_size(group.padding.right);
    let pad_t = clamp_size(group.padding.top);
    let pad_b = clamp_size(group.padding.bottom);
    let content_x = rect.x + pad_l;
    let content_w = (rect.width - pad_l - pad_r).max(0.0);
    let content_y = rect.y + pad_b;
    let content_h = (rect.height - pad_t - pad_b).max(0.0);
    let (cell_w, cell_h) = (clamp_size(group.cell_size.x), clamp_size(group.cell_size.y));
    let (sp_x, sp_y) = (clamp_size(group.spacing.x), clamp_size(group.spacing.y));
    let n = children.len();
    let cols = grid_columns(group, n, content_w).max(1);
    let rows = (n + cols - 1) / cols;
    let grid_w = cols as f32 * cell_w + (cols.saturating_sub(1)) as f32 * sp_x;
    let grid_h = rows as f32 * cell_h + (rows.saturating_sub(1)) as f32 * sp_y;
    let h_align = group.child_alignment.horizontal();
    let v_align = group.child_alignment.vertical();
    let origin_x = content_x + ((content_w - grid_w) * h_align).max(0.0);
    // Vertical alignment: v = 0 top, 0.5 middle, 1 bottom.
    let origin_top = content_y + content_h - ((content_h - grid_h) * (1.0 - v_align)).max(0.0);
    let left_to_right = matches!(
        group.start_corner,
        GridStartCorner::UpperLeft | GridStartCorner::LowerLeft
    );
    let top_to_bottom = matches!(
        group.start_corner,
        GridStartCorner::UpperLeft | GridStartCorner::UpperRight
    );
    let horizontal_axis = group.start_axis == GridStartAxis::Horizontal;

    for (i, &c) in children.iter().enumerate() {
        let (col, row) = if horizontal_axis {
            (i % cols, i / cols)
        } else {
            (i / rows.max(1), i % rows.max(1))
        };
        let cx = if left_to_right {
            col
        } else {
            cols.saturating_sub(1) - col
        };
        let ry = if top_to_bottom {
            row
        } else {
            rows.saturating_sub(1) - row
        };
        let x = origin_x + cx as f32 * (cell_w + sp_x);
        let y = origin_top - cell_h - ry as f32 * (cell_h + sp_y);
        place_child(scene, layout, c, UiRect::new(x, y, cell_w, cell_h));
    }
    let _ = parent;
}
