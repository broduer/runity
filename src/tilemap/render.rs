use std::collections::HashMap;

use crate::core::{Entity, Scene};
use crate::math::{Color, Mat4, Vec2, Vec3, Vec4};
use crate::render::{Camera, ImageBuffer, RenderStats, Texture2D};

use super::components::TilemapRenderer;
use super::map::Tilemap;
use super::MAX_RENDERED_TILES;
use super::{layer_matches, safe_color};

#[derive(Clone)]
struct DrawTexture {
    texture: Texture2D,
}

struct ProjectedTile {
    screen: [(f32, f32); 4],
    depth: [f32; 4],
    uvs: [(f32, f32); 4],
    texture: Option<usize>,
    tint: Color,
    sorting_order: i32,
    distance_sq: f32,
    min_x: f32,
    max_x: f32,
    min_y: f32,
    max_y: f32,
    center_depth: f32,
}

/// Draws all visible tilemaps into `target` using `camera` and its world matrix.
///
/// Tiles are projected through the camera's view-projection matrix, tested against a local
/// depth buffer and drawn far-to-near (respecting [`TilemapRenderer::sorting_order`]). Tiles
/// with any corner behind the camera or outside the clip range are skipped. The caller is
/// responsible for drawing the background first; this function composites over `target`.
/// Returns the number of tiles drawn.
pub fn render_tilemaps(
    scene: &Scene,
    camera: &Camera,
    camera_world: Mat4,
    target: &mut ImageBuffer,
    stats: &mut RenderStats,
) -> usize {
    render_tilemaps_impl(scene, camera, camera_world, target, stats, None)
}

/// Draws all visible tilemaps and merges drawn tile depths into `occlusion`.
///
/// `occlusion` is a row-major world-surface depth buffer (top row first, `INFINITY` empty),
/// sized to match `target`. Drawn tiles lower the stored depth with the nearest tile surface so
/// tilemaps occlude UI picking and depth-tested UI rendering. The local tile depth buffer still
/// resolves overlapping tiles in painter's order.
pub fn render_tilemaps_with_occlusion(
    scene: &Scene,
    camera: &Camera,
    camera_world: Mat4,
    target: &mut ImageBuffer,
    stats: &mut RenderStats,
    occlusion: &mut [f32],
) -> usize {
    render_tilemaps_impl(scene, camera, camera_world, target, stats, Some(occlusion))
}

fn render_tilemaps_impl(
    scene: &Scene,
    camera: &Camera,
    camera_world: Mat4,
    target: &mut ImageBuffer,
    stats: &mut RenderStats,
    mut occlusion: Option<&mut [f32]>,
) -> usize {
    if !camera.enabled || target.width == 0 || target.height == 0 {
        return 0;
    }
    let width = target.width;
    let height = target.height;
    let tw = width as f32;
    let th = height as f32;
    let (vx, vy, vw, vh) = camera.viewport_pixels(width, height);
    let aspect = vw / vh.max(1.0);
    let vp = camera.view_projection(camera_world, aspect);
    let camera_pos = camera_world.translation_part();

    let mut projected: Vec<ProjectedTile> = Vec::new();
    let mut textures: Vec<DrawTexture> = Vec::new();
    let mut texture_index: HashMap<String, usize> = HashMap::new();
    let mut maps_visible = 0usize;
    let mut overflow = false;

    scene.walk(|entity, obj| {
        if overflow || !scene.is_active(entity) {
            return;
        }
        let Some(renderer) = obj.get::<TilemapRenderer>() else {
            return;
        };
        if !renderer.enabled {
            return;
        }
        let Some(tilemap) = obj.get::<Tilemap>() else {
            return;
        };
        if !tilemap.enabled || tilemap.tiles.is_empty() {
            return;
        }
        if !layer_matches(obj.layer, camera.culling_mask) {
            return;
        }
        let matrix = scene.world_matrix(entity);
        let scale = scene.lossy_scale(entity);
        if !scale.is_finite() || scale.x.abs() <= 1e-6 || scale.y.abs() <= 1e-6 {
            return;
        }
        if !matrix.is_finite() {
            return;
        }
        let cell = tilemap.grid.safe_cell_size();
        let half = cell * 0.5;
        let renderer_tint = safe_color(renderer.color);
        let mut any = false;
        for (key, tile) in &tilemap.tiles {
            if projected.len() >= MAX_RENDERED_TILES {
                overflow = true;
                break;
            }
            let c = tilemap.grid.cell_to_world((key.x, key.y));
            if !c.is_finite() {
                continue;
            }
            // Corners: bottom-left, bottom-right, top-right, top-left.
            let local = [
                Vec3::new(c.x - half.x, c.y - half.y, 0.0),
                Vec3::new(c.x + half.x, c.y - half.y, 0.0),
                Vec3::new(c.x + half.x, c.y + half.y, 0.0),
                Vec3::new(c.x - half.x, c.y + half.y, 0.0),
            ];
            // Texture UV origin is top-left: bottom-left -> (0,1), bottom-right -> (1,1),
            // top-right -> (1,0), top-left -> (0,0).
            let uvs = [(0.0, 1.0), (1.0, 1.0), (1.0, 0.0), (0.0, 0.0)];
            let mut screen = [(0.0f32, 0.0f32); 4];
            let mut depth = [0.0f32; 4];
            let mut valid = true;
            for i in 0..4 {
                let world = matrix.transform_point(local[i]);
                if !world.is_finite() {
                    valid = false;
                    break;
                }
                let clip: Vec4 = vp.mul_vec4(Vec4::new(world.x, world.y, world.z, 1.0));
                if !clip.is_finite() || clip.w <= 1e-6 {
                    valid = false;
                    break;
                }
                let ndc = Vec3::new(clip.x / clip.w, clip.y / clip.w, clip.z / clip.w);
                if !ndc.is_finite() || ndc.z < 0.0 || ndc.z > 1.0 {
                    valid = false;
                    break;
                }
                screen[i] = (
                    vx + (ndc.x * 0.5 + 0.5) * vw,
                    vy + (1.0 - (ndc.y * 0.5 + 0.5)) * vh,
                );
                depth[i] = ndc.z;
            }
            if !valid {
                continue;
            }
            let mut min_x = f32::INFINITY;
            let mut max_x = f32::NEG_INFINITY;
            let mut min_y = f32::INFINITY;
            let mut max_y = f32::NEG_INFINITY;
            for s in &screen {
                min_x = min_x.min(s.0);
                max_x = max_x.max(s.0);
                min_y = min_y.min(s.1);
                max_y = max_y.max(s.1);
            }
            if !(min_x.is_finite() && max_x.is_finite() && min_y.is_finite() && max_y.is_finite()) {
                continue;
            }
            if max_x < 0.0 || min_x >= tw || max_y < 0.0 || min_y >= th {
                continue;
            }
            let tile_tint = tile.sanitized_tint();
            let tint = Color::new(
                renderer_tint.r * tile_tint.r,
                renderer_tint.g * tile_tint.g,
                renderer_tint.b * tile_tint.b,
                (renderer_tint.a * tile_tint.a).clamp(0.0, 1.0),
            );
            let tex_index = tile.sprite.as_ref().map(|tex| {
                let key = format!("{}:{}x{}", tex.name, tex.width, tex.height);
                if let Some(&idx) = texture_index.get(&key) {
                    idx
                } else {
                    let idx = textures.len();
                    textures.push(DrawTexture {
                        texture: tex.clone(),
                    });
                    texture_index.insert(key, idx);
                    idx
                }
            });
            let center_local = local[0] + (local[1] - local[0]) * 0.5 + (local[3] - local[0]) * 0.5;
            let center_world = matrix.transform_point(center_local);
            let dist_sq = (center_world - camera_pos).sqr_magnitude();
            projected.push(ProjectedTile {
                screen,
                depth,
                uvs,
                texture: tex_index,
                tint,
                sorting_order: renderer.sorting_order,
                distance_sq: if dist_sq.is_finite() { dist_sq } else { 0.0 },
                min_x,
                max_x,
                min_y,
                max_y,
                center_depth: (depth[0] + depth[1] + depth[2] + depth[3]) * 0.25,
            });
            any = true;
        }
        if any {
            maps_visible += 1;
        }
    });

    if projected.is_empty() {
        return 0;
    }

    // Painter's order: lower sorting order first; within the same order draw far tiles first.
    projected.sort_by(|a, b| {
        a.sorting_order
            .cmp(&b.sorting_order)
            .then(
                b.distance_sq
                    .partial_cmp(&a.distance_sq)
                    .unwrap_or(std::cmp::Ordering::Equal),
            )
            .then(
                b.center_depth
                    .partial_cmp(&a.center_depth)
                    .unwrap_or(std::cmp::Ordering::Equal),
            )
    });

    let mut depth_buffer = vec![f32::INFINITY; width * height];
    let mut drawn = 0usize;
    let mut current_order: Option<i32> = None;

    for tile in &projected {
        // Each sorting-order group gets its own depth pass: higher orders always draw over
        // lower orders, while tiles within one order are still depth-tested.
        if current_order != Some(tile.sorting_order) {
            depth_buffer.fill(f32::INFINITY);
            current_order = Some(tile.sorting_order);
        }
        let bx0 = (tile.min_x.floor() as i64).clamp(0, width as i64) as usize;
        let bx1 = (tile.max_x.ceil() as i64).clamp(0, width as i64) as usize;
        let by0 = (tile.min_y.floor() as i64).clamp(0, height as i64) as usize;
        let by1 = (tile.max_y.ceil() as i64).clamp(0, height as i64) as usize;
        if bx0 >= bx1 || by0 >= by1 {
            continue;
        }
        let texture = tile
            .texture
            .and_then(|i| textures.get(i))
            .map(|t| &t.texture);
        let mut wrote_pixel = false;
        for tri in [[0usize, 1, 2], [0, 2, 3]] {
            let a = tile.screen[tri[0]];
            let b = tile.screen[tri[1]];
            let c = tile.screen[tri[2]];
            let area = edge(a, b, c);
            if !area.is_finite() || area.abs() < 1e-7 {
                continue;
            }
            let mut tri_wrote = false;
            for py in by0..by1 {
                let fy = py as f32 + 0.5;
                for px in bx0..bx1 {
                    let fx = px as f32 + 0.5;
                    let p = (fx, fy);
                    let w0 = edge(b, c, p) / area;
                    let w1 = edge(c, a, p) / area;
                    let w2 = edge(a, b, p) / area;
                    if w0 < -1e-5 || w1 < -1e-5 || w2 < -1e-5 {
                        continue;
                    }
                    let i0 = tri[0];
                    let i1 = tri[1];
                    let i2 = tri[2];
                    let z = w0 * tile.depth[i0] + w1 * tile.depth[i1] + w2 * tile.depth[i2];
                    if !z.is_finite() {
                        continue;
                    }
                    let idx = py * width + px;
                    if z > depth_buffer[idx] + 1e-5 {
                        continue;
                    }
                    let u = w0 * tile.uvs[i0].0 + w1 * tile.uvs[i1].0 + w2 * tile.uvs[i2].0;
                    let v = w0 * tile.uvs[i0].1 + w1 * tile.uvs[i1].1 + w2 * tile.uvs[i2].1;
                    let tex_color = match texture {
                        Some(tex) => {
                            let t = tex.sample(Vec2::new(u, v));
                            Color::new(
                                t.r * tile.tint.r,
                                t.g * tile.tint.g,
                                t.b * tile.tint.b,
                                t.a * tile.tint.a,
                            )
                        }
                        None => tile.tint,
                    };
                    if !tex_color.r.is_finite()
                        || !tex_color.g.is_finite()
                        || !tex_color.b.is_finite()
                        || !tex_color.a.is_finite()
                    {
                        continue;
                    }
                    if tex_color.a <= 0.0 {
                        continue;
                    }
                    depth_buffer[idx] = z.min(depth_buffer[idx]);
                    if let Some(buffer) = occlusion.as_deref_mut() {
                        if let Some(stored) = buffer.get_mut(idx) {
                            if z < *stored {
                                *stored = z;
                            }
                        }
                    }
                    if tex_color.a >= 0.999 {
                        target.pixels[idx] = Color::new(
                            tex_color.r.clamp(0.0, 1.0),
                            tex_color.g.clamp(0.0, 1.0),
                            tex_color.b.clamp(0.0, 1.0),
                            1.0,
                        );
                    } else {
                        target.blend_pixel(px as i32, py as i32, tex_color);
                    }
                    stats.fragments_shaded += 1;
                    tri_wrote = true;
                    wrote_pixel = true;
                }
            }
            if tri_wrote {
                stats.triangles_rasterized += 1;
            }
            stats.triangles_submitted += 1;
        }
        if wrote_pixel {
            drawn += 1;
        }
        stats.draw_calls += 1;
    }
    stats.visible_objects += maps_visible.max(1);
    drawn
}

#[inline]
fn edge(a: (f32, f32), b: (f32, f32), c: (f32, f32)) -> f32 {
    (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)
}

/// Convenience wrapper that finds the [`Camera`] component on `camera_entity` and renders
/// tilemaps with its world matrix. Returns the number of tiles drawn (0 when the entity has
/// no enabled camera).
pub fn render_tilemaps_for_entity(
    scene: &Scene,
    camera_entity: Entity,
    target: &mut ImageBuffer,
    stats: &mut RenderStats,
) -> usize {
    let Some(camera) = scene.get(camera_entity).and_then(|o| o.get::<Camera>()) else {
        return 0;
    };
    if !camera.enabled {
        return 0;
    }
    let camera_world = scene.world_matrix(camera_entity);
    render_tilemaps(scene, camera, camera_world, target, stats)
}
