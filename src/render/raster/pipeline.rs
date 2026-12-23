//! Scene render pipeline and public rasterizer entry points.

use std::rc::Rc;

use crate::core::{Entity, Scene};
use crate::math::{Color, Vec2, Vec3};
use crate::render::{
    Camera, CameraClearFlags, CullMode, ImageBuffer, LightKind, MeshFilter, MeshRenderer,
    RenderSettings, RenderStats, TonemapMode,
};

use super::background::fill_background;
use super::billboards::{collect_billboards, Billboard};
use super::color::{safe3, scale3, Rgb};
use super::lighting::prepare_lighting;
use super::primitives::{collect_lines, collect_sprites, collect_trails};
use super::shading::{shade_material, shade_soft_disc, shade_unlit_texture};
use super::transparent::{centroid_depth, TransItem, TransShade};
use super::triangle::{draw_world_triangle, DrawView, Fragment, Frame, WorldVtx};

fn finite_or_zero(v: [f32; 3]) -> Rgb {
    safe3(v)
}

// ---------------------------------------------------------------------------
// Public entry points
// ---------------------------------------------------------------------------

/// One rendered camera frame: the sRGB image, the world-surface depth buffer and render stats.
///
/// `depth` has one entry per pixel in row-major order (top row first), matching
/// [`ImageBuffer::pixels`]. Values are normalized device coordinates in `0.0..=1.0` where `0.0`
/// is the near plane and `1.0` is the far plane; pixels with no drawn geometry are
/// `f32::INFINITY`. The buffer records the nearest drawn fragment from opaque meshes,
/// transparent meshes, sprites, lines, trails and particle billboards. Engine tilemap rendering
/// merges tile surfaces into the same buffer. UI compositors and depth-aware picking use it to
/// occlusion-test world-space and camera-plane canvases.
#[derive(Clone, Debug)]
pub struct RenderFrame {
    /// Final sRGB RGBA image for the camera. `Skybox` and `SolidColor` cameras produce opaque
    /// pixels. With `DepthOnly` and `Nothing`, uncovered pixels are transparent black and drawn
    /// translucent pixels carry their coverage as alpha.
    pub image: ImageBuffer,
    /// World-surface depth buffer, row-major, top row first; `INFINITY` means empty.
    pub depth: Vec<f32>,
    /// Counters collected while rendering this camera frame.
    pub stats: RenderStats,
}

/// Renders the scene from `camera_entity` into an sRGB RGBA image.
pub fn render_scene(
    scene: &Scene,
    camera_entity: Entity,
    width: usize,
    height: usize,
    settings: &RenderSettings,
) -> ImageBuffer {
    render_scene_with_stats(scene, camera_entity, width, height, settings).0
}

/// Renders the world (meshes, shadows, transparent objects, sprites, lines and trails) and reports
/// stats.
/// UI canvases are composited separately (see `Engine::render`).
pub fn render_scene_with_stats(
    scene: &Scene,
    camera_entity: Entity,
    width: usize,
    height: usize,
    settings: &RenderSettings,
) -> (ImageBuffer, RenderStats) {
    render_scene_with_billboards_with_stats(scene, camera_entity, width, height, settings, &[])
}

/// Renders the world plus extra soft particle billboards and reports stats.
///
/// Billboards take part in the same depth-tested, back-to-front transparent pass as sprites,
/// transparent meshes, lines and trails, so opaque geometry occludes them correctly.
/// UI canvases are composited separately (see `Engine::render`).
pub fn render_scene_with_billboards_with_stats(
    scene: &Scene,
    camera_entity: Entity,
    width: usize,
    height: usize,
    settings: &RenderSettings,
    billboards: &[Billboard],
) -> (ImageBuffer, RenderStats) {
    let frame = render_scene_frame_with_billboards(
        scene,
        camera_entity,
        width,
        height,
        settings,
        billboards,
    );
    (frame.image, frame.stats)
}

/// Renders the world plus extra soft particle billboards and returns the image, world-surface
/// depth buffer and stats.
///
/// Depth follows the layout described on [`RenderFrame`]. UI compositors such as
/// [`crate::ui::render_ui_with_depth`] and depth-aware UI picking use it to test world-space and
/// camera-plane canvases against rendered world surfaces, including transparent geometry.
pub fn render_scene_frame_with_billboards(
    scene: &Scene,
    camera_entity: Entity,
    width: usize,
    height: usize,
    settings: &RenderSettings,
    billboards: &[Billboard],
) -> RenderFrame {
    let width = width.max(1);
    let height = height.max(1);
    let mut stats = RenderStats {
        width,
        height,
        ..RenderStats::default()
    };
    let camera = scene
        .get(camera_entity)
        .and_then(|o| o.get::<Camera>())
        .cloned()
        .unwrap_or_default();
    let preserve_color = matches!(
        camera.clear_flags(),
        CameraClearFlags::DepthOnly | CameraClearFlags::Nothing
    );
    let camera_world = scene.world_matrix(camera_entity);
    let viewport = camera.viewport_pixels(width, height);
    let (vx, vy, vw, vh) = viewport;
    let near = camera.near_clip_plane.max(1e-4);
    let aspect = (vw / vh.max(1.0)).max(1e-5);
    let view = DrawView {
        vx,
        vy,
        vw,
        vh,
        ix0: vx.floor() as i32,
        iy0: vy.floor() as i32,
        ix1: (vx + vw).ceil() as i32 - 1,
        iy1: (vy + vh).ceil() as i32 - 1,
        view: camera.view_matrix(camera_world),
        proj: camera.projection_matrix(aspect),
        near,
        camera_pos: camera_world.translation_part(),
    };
    let lighting = prepare_lighting(scene, settings, &mut stats, view.camera_pos);
    let mut frame = Frame::with_occlusion(width, height);
    let sun = lighting
        .lights
        .iter()
        .find(|l| l.kind == LightKind::Directional)
        .map(|l| {
            (
                -l.direction,
                [
                    l.color[0].min(1.5),
                    l.color[1].min(1.5),
                    l.color[2].min(1.5),
                ],
            )
        });
    fill_background(&mut frame, &camera, camera_world, viewport, settings, sun);

    let mut items: Vec<TransItem> = Vec::new();

    // Opaque meshes and transparent triangles.
    scene.walk(|entity, obj| {
        if !scene.is_active(entity) {
            return;
        }
        if let Some(mask) = Some(camera.culling_mask) {
            if obj.layer >= 0 && obj.layer < 32 && (mask & (1u32 << obj.layer)) == 0 {
                return;
            }
        }
        let (Some(mr), Some(mf)) = (obj.get::<MeshRenderer>(), obj.get::<MeshFilter>()) else {
            return;
        };
        if !mr.enabled {
            return;
        }
        let Some(mesh) = &mf.mesh else { return };
        if mesh.vertices.is_empty() || mesh.indices.len() < 3 {
            return;
        }
        let default_material = mr.materials.first().cloned().unwrap_or_default();
        let ranges = mesh.submesh_ranges();
        if ranges.is_empty() {
            return;
        }
        let model = scene.world_matrix(entity);
        let normal_mat = model.inverse().map(|m| m.transpose()).unwrap_or(model);
        stats.visible_objects += 1;
        for (submesh_index, (start, count)) in ranges.into_iter().enumerate() {
            let material = mr
                .materials
                .get(submesh_index)
                .cloned()
                .unwrap_or_else(|| default_material.clone());
            let cull = if settings.backface_culling {
                material.cull_mode
            } else {
                CullMode::Off
            };
            if material.is_transparent() {
                let rc = Rc::new(material);
                let mut submitted = 0usize;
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
                    items.push(TransItem {
                        depth: centroid_depth(&wv, view.camera_pos),
                        sorting_order: 0,
                        tri: wv,
                        shade: TransShade::Lit {
                            material: rc.clone(),
                            receive_shadows: mr.receive_shadows,
                        },
                    });
                    submitted += 1;
                }
                stats.triangles_submitted += submitted;
                continue;
            }
            stats.draw_calls += 1;
            let receive_shadows = mr.receive_shadows;
            let mut shade = |frag: &Fragment| {
                shade_material(&material, frag, &lighting, settings, receive_shadows)
            };
            for tri in mesh.triangles_in_range(start, count) {
                stats.triangles_submitted += 1;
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
                    &view, &mut frame, &mut stats, wv, cull, false, true, &mut shade,
                );
            }
        }
    });

    // Sprites, lines, trails.
    let (cam_right, cam_up, _) = Camera::basis(camera_world);
    collect_sprites(
        scene,
        view.camera_pos,
        cam_right,
        cam_up,
        &mut items,
        &mut stats,
    );
    collect_lines(scene, view.camera_pos, &mut items, &mut stats);
    collect_trails(scene, view.camera_pos, &mut items, &mut stats);
    collect_billboards(billboards, view.camera_pos, cam_right, cam_up, &mut items);
    stats.transparent_items = items.len();

    // Transparent pass: lower sorting orders first, then back-to-front within each order.
    items.sort_by(|a, b| {
        a.sorting_order.cmp(&b.sorting_order).then_with(|| {
            b.depth
                .partial_cmp(&a.depth)
                .unwrap_or(std::cmp::Ordering::Equal)
        })
    });
    for item in &items {
        let cull = item.cull(settings);
        let mut shade = |frag: &Fragment| -> [f32; 4] {
            match &item.shade {
                TransShade::Lit {
                    material,
                    receive_shadows,
                } => shade_material(material, frag, &lighting, settings, *receive_shadows),
                TransShade::Unlit { texture } => shade_unlit_texture(texture.as_deref(), frag),
                TransShade::SoftDisc => shade_soft_disc(frag),
            }
        };
        draw_world_triangle(
            &view, &mut frame, &mut stats, item.tri, cull, true, false, &mut shade,
        );
    }
    if !items.is_empty() {
        stats.draw_calls += items.len();
    }

    // Post-process into sRGB image.
    let exposure = settings.exposure.max(0.0);
    let vignette = settings.vignette.max(0.0);
    let mut out = ImageBuffer::new(width, height, Color::BLACK);
    for y in 0..height {
        for x in 0..width {
            let idx = y * width + x;
            let coverage = frame.coverage[idx].clamp(0.0, 1.0);
            if preserve_color && coverage <= 0.0 {
                out.pixels[idx] = Color::CLEAR;
                continue;
            }
            let mut c = finite_or_zero(frame.color[idx]);
            if preserve_color && coverage < 1.0 {
                // Transparent layers over an unfilled background store premultiplied color.
                c = scale3(c, 1.0 / coverage);
            }
            if vignette > 0.0 {
                let dx = (x as f32 + 0.5) / width as f32 - 0.5;
                let dy = (y as f32 + 0.5) / height as f32 - 0.5;
                let f = (1.0 - vignette * (dx * dx + dy * dy) * 2.0).clamp(0.0, 1.0);
                c = scale3(c, f);
            }
            c = scale3(c, exposure);
            let mapped: Rgb = match settings.tonemap {
                TonemapMode::None => c,
                TonemapMode::Reinhard => [
                    c[0] / (1.0 + c[0]),
                    c[1] / (1.0 + c[1]),
                    c[2] / (1.0 + c[2]),
                ],
                TonemapMode::Aces => {
                    let aces = |v: f32| {
                        let v = v.max(0.0);
                        ((v * (2.51 * v + 0.03)) / (v * (2.43 * v + 0.59) + 0.14)).clamp(0.0, 1.0)
                    };
                    [aces(c[0]), aces(c[1]), aces(c[2])]
                }
            };
            let alpha = if preserve_color { coverage } else { 1.0 };
            let encoded = if settings.gamma_correction {
                Color::new(mapped[0], mapped[1], mapped[2], alpha).from_linear()
            } else {
                Color::new(
                    mapped[0].clamp(0.0, 1.0),
                    mapped[1].clamp(0.0, 1.0),
                    mapped[2].clamp(0.0, 1.0),
                    alpha,
                )
            };
            out.pixels[idx] = encoded;
        }
    }
    RenderFrame {
        image: out,
        depth: frame.occlusion,
        stats,
    }
}
