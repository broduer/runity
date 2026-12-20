//! Transparent primitive collection for sprites, lines and trails.

use std::rc::Rc;

use crate::core::Scene;
use crate::math::{Color, Vec2, Vec3};
use crate::render::{LineRenderer, RenderStats, SpriteRenderer, Texture2D, TrailRenderer};

use super::transparent::{push_unlit_quad, TransItem};
use super::triangle::WorldVtx;

// ---------------------------------------------------------------------------
// Primitive collection: sprites, lines, trails, particles (added by particles module)
// ---------------------------------------------------------------------------

pub(super) fn collect_sprites(
    scene: &Scene,
    camera_pos: Vec3,
    camera_right: Vec3,
    camera_up: Vec3,
    items: &mut Vec<TransItem>,
    stats: &mut RenderStats,
) {
    scene.walk(|entity, obj| {
        if !scene.is_active(entity) {
            return;
        }
        let Some(sr) = obj.get::<SpriteRenderer>() else {
            return;
        };
        if !sr.enabled {
            return;
        }
        let Some(sprite) = &sr.sprite else { return };
        let tex = &sprite.texture;
        let ppu = if sprite.pixels_per_unit.abs() > 1e-5 {
            sprite.pixels_per_unit
        } else {
            100.0
        };
        let scale = scene.lossy_scale(entity);
        let w = (tex.width as f32 / ppu) * scale.x.abs().max(1e-5);
        let h = (tex.height as f32 / ppu) * scale.y.abs().max(1e-5);
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let pivot = (
            sprite.pivot.0.clamp(0.0, 1.0),
            sprite.pivot.1.clamp(0.0, 1.0),
        );
        let mut u0 = 0.0;
        let mut u1 = 1.0;
        let mut v0 = 0.0;
        let mut v1 = 1.0;
        if sr.flip_x {
            std::mem::swap(&mut u0, &mut u1);
        }
        if sr.flip_y {
            std::mem::swap(&mut v0, &mut v1);
        }
        let (bl, tl, tr, br) = if sr.billboard {
            let origin = scene.position(entity);
            let right = camera_right * w;
            let up = camera_up * h;
            let center =
                origin + camera_right * ((0.5 - pivot.0) * w) + camera_up * ((pivot.1 - 0.5) * h);
            (
                center - right * 0.5 - up * 0.5,
                center - right * 0.5 + up * 0.5,
                center + right * 0.5 + up * 0.5,
                center + right * 0.5 - up * 0.5,
            )
        } else {
            let model = scene.world_matrix(entity);
            let left = -pivot.0 * w;
            let right = (1.0 - pivot.0) * w;
            let top = pivot.1 * h;
            let bottom = (pivot.1 - 1.0) * h;
            (
                model.transform_point(Vec3::new(left, bottom, 0.0)),
                model.transform_point(Vec3::new(left, top, 0.0)),
                model.transform_point(Vec3::new(right, top, 0.0)),
                model.transform_point(Vec3::new(right, bottom, 0.0)),
            )
        };
        let n = Vec3::FORWARD;
        let c = sr.color;
        let quad = [
            WorldVtx::new(bl, n, Vec2::new(u0, v1), c),
            WorldVtx::new(tl, n, Vec2::new(u0, v0), c),
            WorldVtx::new(tr, n, Vec2::new(u1, v0), c),
            WorldVtx::new(br, n, Vec2::new(u1, v1), c),
        ];
        let rc: Rc<Texture2D> = Rc::new(tex.clone());
        push_unlit_quad(items, quad, camera_pos, Some(rc), sr.sorting_order);
        stats.visible_objects += 1;
        stats.draw_calls += 1;
    });
}

fn build_ribbon(
    points: &[Vec3],
    colors: &[Color],
    width: f32,
    closed: bool,
    camera_pos: Vec3,
    items: &mut Vec<TransItem>,
) {
    let n = points.len();
    if n < 2 || points.len() != colors.len() || width <= 1e-6 {
        return;
    }
    let mut sides: Vec<Vec3> = Vec::with_capacity(n);
    for i in 0..n {
        let prev = if i > 0 {
            points[i - 1]
        } else if closed {
            points[n - 1]
        } else {
            points[i]
        };
        let next = if i + 1 < n {
            points[i + 1]
        } else if closed {
            points[0]
        } else {
            points[i]
        };
        let mut dir = next - prev;
        if dir.sqr_magnitude() < 1e-10 {
            if i + 1 < n {
                dir = points[i + 1] - points[i];
            } else if i > 0 {
                dir = points[i] - points[i - 1];
            }
        }
        let dir_n = dir.normalized();
        let to_cam = camera_pos - points[i];
        let mut side = dir_n.cross(to_cam);
        if side.sqr_magnitude() < 1e-10 {
            side = dir_n.cross(Vec3::UP);
        }
        if side.sqr_magnitude() < 1e-10 {
            side = dir_n.cross(Vec3::RIGHT);
        }
        sides.push(side.normalized() * width * 0.5);
    }
    let seg_count = if closed { n } else { n - 1 };
    let normal = Vec3::UP;
    for i in 0..seg_count {
        let j = (i + 1) % n;
        let a = points[i];
        let b = points[j];
        let sa = sides[i];
        let sb = sides[j];
        let ca = colors[i];
        let cb = colors[j];
        let quad = [
            WorldVtx::new(a - sa, normal, Vec2::new(0.0, 1.0), ca),
            WorldVtx::new(a + sa, normal, Vec2::new(0.0, 0.0), ca),
            WorldVtx::new(b + sb, normal, Vec2::new(1.0, 0.0), cb),
            WorldVtx::new(b - sb, normal, Vec2::new(1.0, 1.0), cb),
        ];
        push_unlit_quad(items, quad, camera_pos, None, 0);
    }
}

pub(super) fn collect_lines(
    scene: &Scene,
    camera_pos: Vec3,
    items: &mut Vec<TransItem>,
    stats: &mut RenderStats,
) {
    scene.walk(|entity, obj| {
        if !scene.is_active(entity) {
            return;
        }
        let Some(line) = obj.get::<LineRenderer>() else {
            return;
        };
        if !line.enabled || line.points.is_empty() {
            return;
        }
        let model = scene.world_matrix(entity);
        let scale = scene.lossy_scale(entity);
        let width = line.width * ((scale.x.abs() + scale.y.abs()) * 0.5).max(0.01);
        let n = line.points.len();
        let points: Vec<Vec3> = line
            .points
            .iter()
            .map(|p| {
                if line.use_world_space {
                    *p
                } else {
                    model.transform_point(*p)
                }
            })
            .collect();
        let colors: Vec<Color> = (0..n)
            .map(|i| {
                let t = if n <= 1 {
                    0.0
                } else {
                    i as f32 / (n - 1) as f32
                };
                Color::lerp(line.start_color, line.end_color, t)
            })
            .collect();
        build_ribbon(&points, &colors, width, line.looped, camera_pos, items);
        stats.visible_objects += 1;
        stats.draw_calls += 1;
    });
}

pub(super) fn collect_trails(
    scene: &Scene,
    camera_pos: Vec3,
    items: &mut Vec<TransItem>,
    stats: &mut RenderStats,
) {
    scene.walk(|entity, obj| {
        if !scene.is_active(entity) {
            return;
        }
        let Some(trail) = obj.get::<TrailRenderer>() else {
            return;
        };
        if !trail.enabled || trail.points.len() < 2 {
            return;
        }
        let points: Vec<Vec3> = trail.points.iter().map(|p| p.position).collect();
        let max_age = trail.time.max(1e-4);
        let colors: Vec<Color> = trail
            .points
            .iter()
            .map(|p| {
                let fade = (1.0 - (p.age / max_age)).clamp(0.0, 1.0);
                trail.color.with_alpha(trail.color.a * fade)
            })
            .collect();
        build_ribbon(
            &points,
            &colors,
            trail.width.max(0.0),
            false,
            camera_pos,
            items,
        );
        stats.visible_objects += 1;
        stats.draw_calls += 1;
    });
}
