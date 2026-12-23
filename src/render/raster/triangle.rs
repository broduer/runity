//! Triangle projection, near-plane clipping and barycentric rasterization.

use crate::math::{Color, Mat4, Vec2, Vec3, Vec4};
use crate::render::{CullMode, RenderStats};

use super::color::Rgb;

#[inline]
fn edge(ax: f32, ay: f32, bx: f32, by: f32, px: f32, py: f32) -> f32 {
    (bx - ax) * (py - ay) - (by - ay) * (px - ax)
}

// ---------------------------------------------------------------------------
// Raster pipeline types
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
pub(super) struct WorldVtx {
    pub(super) pos: Vec3,
    normal: Vec3,
    uv: Vec2,
    /// Authored sRGB tint (vertex color). Alpha is kept.
    tint: Color,
}

impl WorldVtx {
    pub(super) fn new(pos: Vec3, normal: Vec3, uv: Vec2, tint: Color) -> Self {
        Self {
            pos,
            normal,
            uv,
            tint,
        }
    }
}

#[derive(Clone, Copy)]
struct ViewVtx {
    world: Vec3,
    view: Vec3,
    normal: Vec3,
    uv: Vec2,
    tint: Color,
}

#[derive(Clone, Copy)]
struct RVert {
    sx: f32,
    sy: f32,
    z: f32,
    inv_w: f32,
    world: Vec3,
    normal: Vec3,
    uv: Vec2,
    tint: Color,
}

pub(super) struct Fragment {
    pub(super) world_pos: Vec3,
    pub(super) normal: Vec3,
    pub(super) uv: Vec2,
    pub(super) tint: Color,
    pub(super) bary: Vec3,
    pub(super) view_dir: Vec3,
    pub(super) view_dist: f32,
}

pub(super) struct Frame {
    pub(super) width: usize,
    pub(super) height: usize,
    pub(super) color: Vec<Rgb>,
    pub(super) depth: Vec<f32>,
    /// Per-pixel linear coverage: 0 untouched, 1 opaque, partial for transparent layers.
    pub(super) coverage: Vec<f32>,
    /// Optional depth buffer that records every drawn fragment, including transparent ones.
    /// Empty for internal passes such as the shadow map.
    pub(super) occlusion: Vec<f32>,
}

impl Frame {
    pub(super) fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            color: vec![[0.0; 3]; width * height],
            depth: vec![f32::INFINITY; width * height],
            coverage: vec![0.0; width * height],
            occlusion: Vec::new(),
        }
    }

    /// Creates a frame that also records a full world-surface depth buffer for UI occlusion.
    pub(super) fn with_occlusion(width: usize, height: usize) -> Self {
        let mut frame = Self::new(width, height);
        frame.occlusion = vec![f32::INFINITY; width * height];
        frame
    }

    /// Records a drawn fragment depth in the optional occlusion buffer.
    pub(super) fn record_occlusion(&mut self, idx: usize, z: f32) {
        if let Some(stored) = self.occlusion.get_mut(idx) {
            if z < *stored {
                *stored = z;
            }
        }
    }
}

pub(super) struct DrawView {
    /// Viewport in target pixels and its integer pixel bounds.
    pub(super) vx: f32,
    pub(super) vy: f32,
    pub(super) vw: f32,
    pub(super) vh: f32,
    pub(super) ix0: i32,
    pub(super) iy0: i32,
    pub(super) ix1: i32,
    pub(super) iy1: i32,
    pub(super) view: Mat4,
    pub(super) proj: Mat4,
    pub(super) near: f32,
    pub(super) camera_pos: Vec3,
}

fn lerp_color(a: Color, b: Color, t: f32) -> Color {
    Color::new(
        a.r + (b.r - a.r) * t,
        a.g + (b.g - a.g) * t,
        a.b + (b.b - a.b) * t,
        a.a + (b.a - a.a) * t,
    )
}

fn lerp_vtx(a: &ViewVtx, b: &ViewVtx, t: f32) -> ViewVtx {
    ViewVtx {
        world: a.world + (b.world - a.world) * t,
        view: a.view + (b.view - a.view) * t,
        normal: a.normal + (b.normal - a.normal) * t,
        uv: a.uv + (b.uv - a.uv) * t,
        tint: lerp_color(a.tint, b.tint, t),
    }
}

fn clip_near(poly: &[ViewVtx], near: f32) -> Vec<ViewVtx> {
    let mut out = Vec::with_capacity(4);
    if poly.is_empty() {
        return out;
    }
    for i in 0..poly.len() {
        let a = &poly[i];
        let b = &poly[(i + 1) % poly.len()];
        let da = a.view.z - near;
        let db = b.view.z - near;
        let ina = da >= 0.0;
        let inb = db >= 0.0;
        if ina && inb {
            out.push(*b);
        } else if ina && !inb {
            let t = da / (da - db);
            out.push(lerp_vtx(a, b, t.clamp(0.0, 1.0)));
        } else if !ina && inb {
            let t = da / (da - db);
            out.push(lerp_vtx(a, b, t.clamp(0.0, 1.0)));
            out.push(*b);
        }
    }
    out
}

fn project_vertex(v: &ViewVtx, view: &DrawView) -> Option<RVert> {
    let clip = view
        .proj
        .mul_vec4(Vec4::new(v.view.x, v.view.y, v.view.z, 1.0));
    if clip.w.abs() < 1e-7 || clip.w <= 0.0 {
        return None;
    }
    let inv_w = 1.0 / clip.w;
    let ndc_x = clip.x * inv_w;
    let ndc_y = clip.y * inv_w;
    let ndc_z = clip.z * inv_w;
    if !ndc_x.is_finite() || !ndc_y.is_finite() || !ndc_z.is_finite() {
        return None;
    }
    let sx = view.vx + (ndc_x * 0.5 + 0.5) * view.vw;
    let sy = view.vy + (1.0 - (ndc_y * 0.5 + 0.5)) * view.vh;
    Some(RVert {
        sx,
        sy,
        z: ndc_z,
        inv_w,
        world: v.world,
        normal: v.normal,
        uv: v.uv,
        tint: v.tint,
    })
}

fn draw_raster_triangle(
    view: &DrawView,
    frame: &mut Frame,
    stats: &mut RenderStats,
    mut tri: [RVert; 3],
    cull: CullMode,
    blend: bool,
    depth_write: bool,
    shade: &mut dyn FnMut(&Fragment) -> [f32; 4],
) {
    let mut area = edge(
        tri[0].sx, tri[0].sy, tri[1].sx, tri[1].sy, tri[2].sx, tri[2].sy,
    );
    match cull {
        CullMode::Back => {
            if area <= 1e-7 {
                return;
            }
        }
        CullMode::Front => {
            if area >= -1e-7 {
                return;
            }
        }
        CullMode::Off => {
            if area.abs() <= 1e-7 {
                return;
            }
        }
    }
    if area < 0.0 {
        tri.swap(1, 2);
        area = -area;
    }
    let min_x = tri[0].sx.min(tri[1].sx).min(tri[2].sx).floor() as i32;
    let max_x = tri[0].sx.max(tri[1].sx).max(tri[2].sx).ceil() as i32;
    let min_y = tri[0].sy.min(tri[1].sy).min(tri[2].sy).floor() as i32;
    let max_y = tri[0].sy.max(tri[1].sy).max(tri[2].sy).ceil() as i32;
    let x0 = min_x.max(view.ix0).max(0);
    let x1 = max_x.min(view.ix1).min(frame.width as i32 - 1);
    let y0 = min_y.max(view.iy0).max(0);
    let y1 = max_y.min(view.iy1).min(frame.height as i32 - 1);
    if x0 > x1 || y0 > y1 {
        return;
    }
    stats.triangles_rasterized += 1;
    let inv_area = 1.0 / area;
    let (a, b, c) = (tri[0], tri[1], tri[2]);
    let camera_pos = view.camera_pos;
    for py in y0..=y1 {
        let cy = py as f32 + 0.5;
        for px in x0..=x1 {
            let cx = px as f32 + 0.5;
            let b0 = edge(b.sx, b.sy, c.sx, c.sy, cx, cy);
            let b1 = edge(c.sx, c.sy, a.sx, a.sy, cx, cy);
            let b2 = edge(a.sx, a.sy, b.sx, b.sy, cx, cy);
            if b0 < -1e-4 || b1 < -1e-4 || b2 < -1e-4 {
                continue;
            }
            let w0 = (b0 * inv_area).max(0.0);
            let w1 = (b1 * inv_area).max(0.0);
            let w2 = (b2 * inv_area).max(0.0);
            let z = w0 * a.z + w1 * b.z + w2 * c.z;
            if !(0.0..=1.0).contains(&z) {
                continue;
            }
            let idx = py as usize * frame.width + px as usize;
            let stored = frame.depth[idx];
            if !(z < stored) {
                // Allow transparent surfaces exactly coplanar with nothing (depth is INF there).
                continue;
            }
            let iw = w0 * a.inv_w + w1 * b.inv_w + w2 * c.inv_w;
            if iw.abs() < 1e-12 {
                continue;
            }
            let k0 = w0 * a.inv_w / iw;
            let k1 = w1 * b.inv_w / iw;
            let k2 = w2 * c.inv_w / iw;
            let world = a.world * k0 + b.world * k1 + c.world * k2;
            let normal = (a.normal * k0 + b.normal * k1 + c.normal * k2).normalized();
            let uv = a.uv * k0 + b.uv * k1 + c.uv * k2;
            let tint = Color::new(
                a.tint.r * k0 + b.tint.r * k1 + c.tint.r * k2,
                a.tint.g * k0 + b.tint.g * k1 + c.tint.g * k2,
                a.tint.b * k0 + b.tint.b * k1 + c.tint.b * k2,
                a.tint.a * k0 + b.tint.a * k1 + c.tint.a * k2,
            );
            let delta = camera_pos - world;
            let dist = delta.magnitude();
            let view_dir = if dist > 1e-8 {
                delta / dist
            } else {
                Vec3::FORWARD
            };
            let frag = Fragment {
                world_pos: world,
                normal: if normal == Vec3::ZERO {
                    Vec3::UP
                } else {
                    normal
                },
                uv,
                tint,
                bary: Vec3::new(w0, w1, w2),
                view_dir,
                view_dist: dist,
            };
            let mut src = shade(&frag);
            if src.iter().any(|v| !v.is_finite()) {
                src = [0.0, 0.0, 0.0, 1.0];
            }
            stats.fragments_shaded += 1;
            let alpha = src[3].clamp(0.0, 1.0);
            if blend {
                if alpha <= 0.0 {
                    continue;
                }
                let dst = frame.color[idx];
                let inv = 1.0 - alpha;
                frame.color[idx] = [
                    src[0] * alpha + dst[0] * inv,
                    src[1] * alpha + dst[1] * inv,
                    src[2] * alpha + dst[2] * inv,
                ];
                let cov = frame.coverage[idx].clamp(0.0, 1.0);
                frame.coverage[idx] = (alpha + cov * inv).clamp(0.0, 1.0);
                if depth_write {
                    frame.depth[idx] = z;
                }
                frame.record_occlusion(idx, z);
            } else {
                frame.color[idx] = [src[0], src[1], src[2]];
                frame.coverage[idx] = 1.0;
                if depth_write {
                    frame.depth[idx] = z;
                }
                frame.record_occlusion(idx, z);
            }
        }
    }
}

/// Transforms a world triangle into view space, clips it to the near plane and rasterizes the fan.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_world_triangle(
    view: &DrawView,
    frame: &mut Frame,
    stats: &mut RenderStats,
    tri: [WorldVtx; 3],
    cull: CullMode,
    blend: bool,
    depth_write: bool,
    shade: &mut dyn FnMut(&Fragment) -> [f32; 4],
) {
    let mut poly = Vec::with_capacity(3);
    for w in &tri {
        let vp = view.view.transform_point(w.pos);
        let normal = if w.normal == Vec3::ZERO {
            Vec3::UP
        } else {
            w.normal.normalized()
        };
        poly.push(ViewVtx {
            world: w.pos,
            view: vp,
            normal,
            uv: w.uv,
            tint: w.tint,
        });
    }
    // Quick reject: all vertices behind the near plane.
    if poly.iter().all(|v| v.view.z < view.near) {
        return;
    }
    let clipped = if poly.iter().any(|v| v.view.z < view.near) {
        clip_near(&poly, view.near)
    } else {
        poly
    };
    if clipped.len() < 3 {
        return;
    }
    let mut projected: Vec<RVert> = Vec::with_capacity(clipped.len());
    for v in &clipped {
        match project_vertex(v, view) {
            Some(rv) => projected.push(rv),
            None => return,
        }
    }
    for i in 1..projected.len() - 1 {
        draw_raster_triangle(
            view,
            frame,
            stats,
            [projected[0], projected[i], projected[i + 1]],
            cull,
            blend,
            depth_write,
            shade,
        );
    }
}
