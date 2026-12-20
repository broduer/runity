//! Preferred-size and minimum-size measurement helpers.

use crate::core::{Entity, Scene};
use crate::math::Vec2;
use crate::ui::components::*;
use crate::ui::font;

use super::rect::clamp_size;
use super::types::UiLayout;

fn layout_ignored(scene: &Scene, entity: Entity) -> bool {
    scene
        .get(entity)
        .and_then(|o| o.get::<LayoutElement>())
        .map(|le| le.ignore_layout)
        .unwrap_or(false)
}

pub(super) fn child_pref_min(scene: &Scene, layout: &UiLayout, child: Entity) -> (Vec2, Vec2) {
    let current = layout
        .rects
        .get(&child)
        .map(|r| r.size())
        .unwrap_or(Vec2::new(100.0, 100.0));
    let mut pref = current;
    let mut min = Vec2::new(0.0, 0.0);
    if let Some(le) = scene.get(child).and_then(|o| o.get::<LayoutElement>()) {
        if let Some(w) = le.preferred_width {
            if w.is_finite() {
                pref.x = w.max(0.0);
            }
        }
        if let Some(h) = le.preferred_height {
            if h.is_finite() {
                pref.y = h.max(0.0);
            }
        }
        if let Some(w) = le.min_width {
            if w.is_finite() {
                min.x = w.max(0.0);
            }
        }
        if let Some(h) = le.min_height {
            if h.is_finite() {
                min.y = h.max(0.0);
            }
        }
        return (pref, min);
    }
    if let Some(obj) = scene.get(child) {
        if let Some(text) = obj.get::<Text>() {
            let m = font::measure_text(&text.text, text.font_size);
            pref = Vec2::new(m.x, m.y);
            min = pref;
            return (pref, min);
        }
    }
    (pref, min)
}

/// Preferred and minimum size of a layout group's content.
pub(super) fn group_pref_min(
    scene: &Scene,
    layout: &UiLayout,
    entity: Entity,
    children: &[Entity],
) -> Option<(Vec2, Vec2)> {
    let obj = scene.get(entity)?;
    if let Some(h) = obj.get::<HorizontalLayoutGroup>() {
        if !h.enabled {
            return None;
        }
        let pad_x = clamp_size(h.padding.left) + clamp_size(h.padding.right);
        let pad_y = clamp_size(h.padding.top) + clamp_size(h.padding.bottom);
        let spacing = clamp_size(h.spacing);
        let included: Vec<Entity> = children
            .iter()
            .copied()
            .filter(|&c| !layout_ignored(scene, c))
            .collect();
        let n = included.len() as f32;
        let mut pref = Vec2::new(pad_x + spacing * (n - 1.0).max(0.0), pad_y);
        let mut min = pref;
        for &c in &included {
            let (p, m) = child_pref_min(scene, layout, c);
            pref.x += p.x;
            pref.y = pref.y.max(pad_y + p.y);
            min.x += m.x;
            min.y = min.y.max(pad_y + m.y);
        }
        return Some((pref, min));
    }
    if let Some(v) = obj.get::<VerticalLayoutGroup>() {
        if !v.enabled {
            return None;
        }
        let pad_x = clamp_size(v.padding.left) + clamp_size(v.padding.right);
        let pad_y = clamp_size(v.padding.top) + clamp_size(v.padding.bottom);
        let spacing = clamp_size(v.spacing);
        let included: Vec<Entity> = children
            .iter()
            .copied()
            .filter(|&c| !layout_ignored(scene, c))
            .collect();
        let n = included.len() as f32;
        let mut pref = Vec2::new(pad_x, pad_y + spacing * (n - 1.0).max(0.0));
        let mut min = pref;
        for &c in &included {
            let (p, m) = child_pref_min(scene, layout, c);
            pref.y += p.y;
            pref.x = pref.x.max(pad_x + p.x);
            min.y += m.y;
            min.x = min.x.max(pad_x + m.x);
        }
        return Some((pref, min));
    }
    if let Some(g) = obj.get::<GridLayoutGroup>() {
        if !g.enabled {
            return None;
        }
        let n = children
            .iter()
            .filter(|&&c| !layout_ignored(scene, c))
            .count();
        if n == 0 {
            return Some((
                Vec2::new(
                    clamp_size(g.padding.left) + clamp_size(g.padding.right),
                    clamp_size(g.padding.top) + clamp_size(g.padding.bottom),
                ),
                Vec2::ZERO,
            ));
        }
        let (cell_w, cell_h) = (clamp_size(g.cell_size.x), clamp_size(g.cell_size.y));
        let (sp_x, sp_y) = (clamp_size(g.spacing.x), clamp_size(g.spacing.y));
        let cols = grid_columns(&g, n, 0.0);
        let rows = (n + cols - 1) / cols.max(1);
        let cols_f = cols.max(1) as f32;
        let rows_f = rows.max(1) as f32;
        let size = Vec2::new(
            clamp_size(g.padding.left)
                + clamp_size(g.padding.right)
                + cols_f * cell_w
                + sp_x * (cols_f - 1.0),
            clamp_size(g.padding.top)
                + clamp_size(g.padding.bottom)
                + rows_f * cell_h
                + sp_y * (rows_f - 1.0),
        );
        return Some((size, size));
    }
    None
}

pub(super) fn entity_preferred_size(
    scene: &Scene,
    layout: &UiLayout,
    entity: Entity,
    children: &[Entity],
) -> Vec2 {
    if let Some(obj) = scene.get(entity) {
        if let Some(le) = obj.get::<LayoutElement>() {
            let current = layout
                .rects
                .get(&entity)
                .map(|r| r.size())
                .unwrap_or(Vec2::new(100.0, 100.0));
            return Vec2::new(
                le.preferred_width
                    .filter(|v| v.is_finite())
                    .map(|v| v.max(0.0))
                    .unwrap_or(current.x),
                le.preferred_height
                    .filter(|v| v.is_finite())
                    .map(|v| v.max(0.0))
                    .unwrap_or(current.y),
            );
        }
        if let Some(t) = obj.get::<Text>() {
            return font::measure_text(&t.text, t.font_size);
        }
    }
    if let Some((pref, _)) = group_pref_min(scene, layout, entity, children) {
        return pref;
    }
    // Fallback: bounds of the direct children.
    let mut min = Vec2::splat(f32::INFINITY);
    let mut max = Vec2::splat(f32::NEG_INFINITY);
    let mut any = false;
    for &c in children {
        if layout_ignored(scene, c) {
            continue;
        }
        if let Some(r) = layout.rects.get(&c) {
            min.x = min.x.min(r.x);
            min.y = min.y.min(r.y);
            max.x = max.x.max(r.x_max());
            max.y = max.y.max(r.y_max());
            any = true;
        }
    }
    if any {
        Vec2::new((max.x - min.x).max(0.0), (max.y - min.y).max(0.0))
    } else {
        Vec2::ZERO
    }
}

pub(super) fn grid_columns(g: &GridLayoutGroup, count: usize, content_width: f32) -> usize {
    let n = count.max(1);
    match g.constraint {
        GridConstraint::FixedColumnCount => g.constraint_count.max(1),
        GridConstraint::FixedRowCount => {
            let rows = g.constraint_count.max(1);
            (n + rows - 1) / rows
        }
        GridConstraint::Flexible => {
            let cell = clamp_size(g.cell_size.x);
            let spacing = clamp_size(g.spacing.x);
            let usable = clamp_size(content_width);
            let cols = ((usable + spacing) / (cell + spacing)).floor() as usize;
            cols.max(1)
        }
    }
}
