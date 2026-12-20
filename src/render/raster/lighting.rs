//! Light preparation, shadow mapping and shadow visibility.

use crate::core::Scene;
use crate::math::{Color, Mat4, Mathf, Vec2, Vec3, Vec4};
use crate::render::{
    CullMode, Light, LightKind, MeshFilter, MeshRenderer, RenderSettings, RenderStats,
};

use super::color::{rgb_of, scale3, Rgb};
use super::triangle::{draw_world_triangle, DrawView, Fragment, Frame, WorldVtx};

// ---------------------------------------------------------------------------
// Light preparation and shadows
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
pub(super) struct PreparedLight {
    pub(super) kind: LightKind,
    pub(super) position: Vec3,
    pub(super) direction: Vec3,
    pub(super) color: Rgb,
    pub(super) range: f32,
    pub(super) spot_cos: f32,
    pub(super) inner_cos: f32,
    pub(super) use_shadow_map: bool,
    pub(super) shadow_strength: f32,
}

pub(super) struct ShadowMap {
    depth: Vec<f32>,
    size: usize,
    vp: Mat4,
    bias: f32,
    camera_pos: Vec3,
    max_distance: f32,
}

pub(super) struct Lighting {
    pub(super) lights: Vec<PreparedLight>,
    pub(super) ambient: Rgb,
    pub(super) shadow: Option<ShadowMap>,
}

pub(super) fn shadow_visibility(world_pos: Vec3, shadow: &ShadowMap, strength: f32) -> f32 {
    if (world_pos - shadow.camera_pos).magnitude() > shadow.max_distance {
        return 1.0;
    }
    let clip = shadow
        .vp
        .mul_vec4(Vec4::new(world_pos.x, world_pos.y, world_pos.z, 1.0));
    if clip.w.abs() < 1e-8 || clip.w <= 0.0 {
        return 1.0;
    }
    let ndc = Vec3::new(clip.x / clip.w, clip.y / clip.w, clip.z / clip.w);
    if ndc.z < 0.0 || ndc.z > 1.0 {
        return 1.0;
    }
    let u = ndc.x * 0.5 + 0.5;
    let v = 0.5 - ndc.y * 0.5;
    if !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v) {
        return 1.0;
    }
    let size = shadow.size as i32;
    let fx = u * size as f32 - 0.5;
    let fy = v * size as f32 - 0.5;
    let cx = fx.round() as i32;
    let cy = fy.round() as i32;
    let mut lit = 0.0;
    let mut count = 0.0;
    for dy in -1..=1 {
        for dx in -1..=1 {
            let sx = (cx + dx).clamp(0, size - 1) as usize;
            let sy = (cy + dy).clamp(0, size - 1) as usize;
            let stored = shadow
                .depth
                .get(sy * shadow.size + sx)
                .copied()
                .unwrap_or(f32::INFINITY);
            if ndc.z - shadow.bias <= stored {
                lit += 1.0;
            }
            count += 1.0;
        }
    }
    let pcf = lit / count;
    Mathf::lerp(1.0, pcf, strength.clamp(0.0, 1.0))
}

// ---------------------------------------------------------------------------
// Scene preparation helpers
// ---------------------------------------------------------------------------

pub(super) fn prepare_lighting(
    scene: &Scene,
    settings: &RenderSettings,
    stats: &mut RenderStats,
    camera_pos: Vec3,
) -> Lighting {
    let mut raw: Vec<(PreparedLight, bool)> = Vec::new();
    scene.walk(|entity, obj| {
        if !scene.is_active(entity) {
            return;
        }
        let Some(light) = obj.get::<Light>() else {
            return;
        };
        if !light.enabled || light.intensity <= 0.0 {
            return;
        }
        let direction = {
            let f = scene.forward(entity);
            if f == Vec3::ZERO {
                Vec3::DOWN
            } else {
                f
            }
        };
        let spot_cos = (light.spot_angle.clamp(1.0, 179.0) * 0.5)
            .to_radians()
            .cos();
        let inner = light
            .inner_spot_angle
            .clamp(1.0, light.spot_angle)
            .min(179.0);
        let inner_cos = (inner * 0.5).to_radians().cos().max(spot_cos);
        let c = light.color.to_linear();
        raw.push((
            PreparedLight {
                kind: light.kind,
                position: scene.position(entity),
                direction,
                color: [
                    c.r * light.intensity,
                    c.g * light.intensity,
                    c.b * light.intensity,
                ],
                range: light.range.max(0.01),
                spot_cos,
                inner_cos,
                use_shadow_map: false,
                shadow_strength: light.shadow_strength.clamp(0.0, 1.0),
            },
            light.shadows,
        ));
    });
    let ambient = rgb_of(settings.ambient_color);
    let ambient = scale3(ambient, settings.ambient_intensity.max(0.0));
    stats.lights = raw.len();
    let mut lights: Vec<PreparedLight> = raw.iter().map(|(l, _)| *l).collect();
    let mut shadow = None;
    if let Some((index, _)) = raw.iter().enumerate().find(|(_, (l, shadows))| {
        settings.shadows_enabled
            && *shadows
            && l.kind == LightKind::Directional
            && l.shadow_strength > 0.0
    }) {
        if let Some((sh, casters)) = build_shadow_map(scene, &raw[index].0, settings, camera_pos) {
            lights[index].use_shadow_map = true;
            stats.shadow_casters = casters;
            shadow = Some(sh);
        }
    }
    Lighting {
        lights,
        ambient,
        shadow,
    }
}

/// Squared distance from `point` to an axis-aligned box; zero when the point is inside.
fn point_aabb_distance_sq(point: Vec3, min: Vec3, max: Vec3) -> f32 {
    let clamped = point.clamp(min, max);
    (point - clamped).sqr_magnitude()
}

fn build_shadow_map(
    scene: &Scene,
    light: &PreparedLight,
    settings: &RenderSettings,
    camera_pos: Vec3,
) -> Option<(ShadowMap, usize)> {
    let max_distance = if settings.shadow_distance.is_finite() {
        settings.shadow_distance.max(0.0)
    } else {
        f32::INFINITY
    };
    // Bounds of all active, shadow-casting mesh renderers within `shadow_distance` of the
    // active camera. The same filtered list is used when drawing the shadow map so the map
    // fits only the participating casters.
    let mut included: Vec<crate::core::Entity> = Vec::new();
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    scene.walk(|entity, obj| {
        if !scene.is_active(entity) {
            return;
        }
        let (Some(mr), Some(mf)) = (obj.get::<MeshRenderer>(), obj.get::<MeshFilter>()) else {
            return;
        };
        let Some(mesh) = &mf.mesh else { return };
        if !mr.enabled || !mr.cast_shadows || mesh.vertices.is_empty() {
            return;
        }
        let ranges = mesh.submesh_ranges();
        if ranges.is_empty() {
            return;
        }
        let all_transparent = ranges.iter().enumerate().all(|(i, _)| {
            mr.materials
                .get(i)
                .or_else(|| mr.materials.first())
                .map(|m| m.is_transparent())
                .unwrap_or(false)
        });
        if all_transparent {
            return;
        }
        let b = mesh.bounds();
        let model = scene.world_matrix(entity);
        let bmin = b.min();
        let bmax = b.max();
        let mut caster_min = Vec3::splat(f32::INFINITY);
        let mut caster_max = Vec3::splat(f32::NEG_INFINITY);
        let mut caster_any = false;
        for i in 0..8 {
            let corner = Vec3::new(
                if i & 1 == 0 { bmin.x } else { bmax.x },
                if i & 2 == 0 { bmin.y } else { bmax.y },
                if i & 4 == 0 { bmin.z } else { bmax.z },
            );
            let w = model.transform_point(corner);
            if w.is_finite() {
                caster_min = caster_min.min(w);
                caster_max = caster_max.max(w);
                caster_any = true;
            }
        }
        if !caster_any || !caster_min.is_finite() || !caster_max.is_finite() {
            return;
        }
        if max_distance.is_finite()
            && point_aabb_distance_sq(camera_pos, caster_min, caster_max)
                > max_distance * max_distance
        {
            return;
        }
        included.push(entity);
        min = min.min(caster_min);
        max = max.max(caster_max);
    });
    if included.is_empty() || !min.is_finite() || !max.is_finite() {
        return None;
    }
    let center = (min + max) * 0.5;
    let radius = ((max - min).magnitude() * 0.5).max(1.0) + 2.0;
    let dir = light.direction;
    let eye = center - dir * (radius + 5.0);
    let up = if dir.y.abs() > 0.95 {
        Vec3::RIGHT
    } else {
        Vec3::UP
    };
    let light_view = Mat4::look_at_lh(eye, center, up);
    let near = 0.1f32;
    let far = radius * 2.0 + 12.0;
    let light_proj = Mat4::orthographic_lh(-radius, radius, -radius, radius, near, far);
    let size = settings.shadow_map_size.clamp(128, 4096);
    let view = DrawView {
        vx: 0.0,
        vy: 0.0,
        vw: size as f32,
        vh: size as f32,
        ix0: 0,
        iy0: 0,
        ix1: size as i32 - 1,
        iy1: size as i32 - 1,
        view: light_view,
        proj: light_proj,
        near,
        camera_pos: eye,
    };
    let mut frame = Frame::new(size, size);
    let mut depth_stats = RenderStats::default();
    let casters = included.len();
    for entity in included {
        let Some(obj) = scene.get(entity) else {
            continue;
        };
        let (Some(mr), Some(mf)) = (obj.get::<MeshRenderer>(), obj.get::<MeshFilter>()) else {
            continue;
        };
        let Some(mesh) = &mf.mesh else { continue };
        let model = scene.world_matrix(entity);
        let normal_mat = model.inverse().map(|m| m.transpose()).unwrap_or(model);
        let mut shade_depth = |_frag: &Fragment| [0.0, 0.0, 0.0, 1.0];
        for (submesh_index, (start, count)) in mesh.submesh_ranges().into_iter().enumerate() {
            let transparent = mr
                .materials
                .get(submesh_index)
                .or_else(|| mr.materials.first())
                .map(|m| m.is_transparent())
                .unwrap_or(false);
            if transparent {
                continue;
            }
            for tri in mesh.triangles_in_range(start, count) {
                let mut wv = [WorldVtx::new(Vec3::ZERO, Vec3::UP, Vec2::ZERO, Color::WHITE); 3];
                for (i, &vi) in tri.iter().enumerate() {
                    let v = mesh.vertices[vi];
                    let n = normal_mat.transform_vector(v.normal).normalized();
                    wv[i] = WorldVtx::new(
                        model.transform_point(v.position),
                        if n == Vec3::ZERO { Vec3::UP } else { n },
                        v.uv,
                        v.color,
                    );
                }
                draw_world_triangle(
                    &view,
                    &mut frame,
                    &mut depth_stats,
                    wv,
                    CullMode::Back,
                    false,
                    true,
                    &mut shade_depth,
                );
            }
        }
    }
    Some((
        ShadowMap {
            depth: frame.depth,
            size,
            vp: light_proj * light_view,
            bias: 0.0022,
            camera_pos,
            max_distance,
        },
        casters,
    ))
}
