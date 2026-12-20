use super::{sanitize_params, sanitize_radius, NavLayer, NavMesh, HEIGHT_EPS};
use crate::core::Scene;
use crate::math::{Mat4, Vec3};
use crate::physics::{Collider, ColliderShape};
use crate::render::{MeshFilter, MeshRenderer};
use crate::terrain::{terrain_raycast_data, Terrain, TerrainCollider, TerrainData};

/// Hard cap on either baked grid axis to keep automatic scene baking bounded.
const MAX_BAKE_DIM: usize = 256;

fn empty_navmesh(cell_size: f32, agent_radius: f32, climb: f32) -> NavMesh {
    let (origin, cell_size) = sanitize_params(Vec3::ZERO, cell_size, 0, 0);
    let climb = if climb.is_finite() {
        climb.max(0.0)
    } else {
        0.0
    };
    NavMesh {
        origin,
        cell_size,
        width: 0,
        depth: 0,
        walkable: Vec::new(),
        heights: Vec::new(),
        layers: Vec::new(),
        agent_radius: sanitize_radius(agent_radius),
        climb,
    }
}

impl NavMesh {
    pub(super) fn from_terrain_sampled(
        terrain: &Terrain,
        origin: Vec3,
        cell_size: f32,
        agent_radius: f32,
    ) -> Self {
        let (origin, cell_size) = sanitize_params(origin, cell_size, 0, 0);
        let sx = if terrain.data.size.x.is_finite() {
            terrain.data.size.x.max(0.0)
        } else {
            0.0
        };
        let sz = if terrain.data.size.y.is_finite() {
            terrain.data.size.y.max(0.0)
        } else {
            0.0
        };
        let width = ((sx / cell_size).ceil() as usize).max(1);
        let depth = ((sz / cell_size).ceil() as usize).max(1);
        let mut mesh = Self::new(origin, cell_size, width, depth);
        for z in 0..depth {
            for x in 0..width {
                let lx = (x as f32 + 0.5) * cell_size;
                let lz = (z as f32 + 0.5) * cell_size;
                let h = terrain.height_at(lx, lz);
                let idx = z * width + x;
                mesh.heights[idx] = if h.is_finite() {
                    origin.y + h
                } else {
                    origin.y
                };
            }
        }
        mesh.layers = (0..width * depth)
            .map(|i| {
                vec![NavLayer {
                    height: mesh.heights[i],
                    headroom: f32::INFINITY,
                }]
            })
            .collect();
        mesh.agent_radius = if agent_radius.is_finite() {
            agent_radius.max(0.0)
        } else {
            0.5
        };
        mesh
    }

    pub(super) fn from_terrain_transformed_sampled(
        terrain: &Terrain,
        world: Mat4,
        cell_size: f32,
        agent_radius: f32,
    ) -> Self {
        let agent_radius = sanitize_radius(agent_radius);
        if !world.is_finite() || world.inverse().is_none() {
            return empty_navmesh(cell_size, agent_radius, 0.5);
        }
        let mut data = terrain.data.clone();
        data.sanitize();
        let sx = data.size.x.max(1e-4);
        let sz = data.size.y.max(1e-4);
        let mut min_h = f32::INFINITY;
        let mut max_h = f32::NEG_INFINITY;
        for h in &data.heights {
            if h.is_finite() {
                min_h = min_h.min(*h);
                max_h = max_h.max(*h);
            }
        }
        if !min_h.is_finite() || !max_h.is_finite() {
            min_h = 0.0;
            max_h = 0.0;
        }
        let mut bounds = WorldBounds::new();
        bounds.include_box(&world, Vec3::new(0.0, min_h, 0.0), Vec3::new(sx, max_h, sz));
        let Some((min, max)) = bounds.min_max() else {
            return empty_navmesh(cell_size, agent_radius, 0.5);
        };
        let span_x = (max.x - min.x).max(0.0);
        let span_z = (max.z - min.z).max(0.0);
        let (cs, width, depth) = clamped_bake_grid(span_x, span_z, cell_size);
        let origin = Vec3::new(min.x, min.y, min.z);
        let margin = 1.0 + (max.y - min.y).abs().max(1.0) * 0.05;
        let top = max.y + margin;
        let bottom = min.y - margin;
        let max_dist = (top - bottom).max(1.0);
        let mut walkable = Vec::with_capacity(width * depth);
        let mut heights = Vec::with_capacity(width * depth);
        let mut layers = Vec::with_capacity(width * depth);
        for z in 0..depth {
            for x in 0..width {
                let cx = origin.x + (x as f32 + 0.5) * cs;
                let cz = origin.z + (z as f32 + 0.5) * cs;
                let ray_origin = Vec3::new(cx, top, cz);
                match terrain_raycast_data(&data, &world, ray_origin, Vec3::DOWN, max_dist) {
                    Some((point, _normal, _t)) if point.y.is_finite() => {
                        walkable.push(true);
                        heights.push(point.y);
                        layers.push(vec![NavLayer {
                            height: point.y,
                            headroom: f32::INFINITY,
                        }]);
                    }
                    _ => {
                        walkable.push(false);
                        heights.push(origin.y);
                        layers.push(Vec::new());
                    }
                }
            }
        }
        NavMesh {
            origin,
            cell_size: cs,
            width,
            depth,
            walkable,
            heights,
            layers,
            agent_radius,
            climb: 0.5,
        }
    }

    pub(super) fn bake_layered_from_scene(
        scene: &Scene,
        cell_size: f32,
        agent_radius: f32,
        max_slope_deg: f32,
        climb: f32,
    ) -> Self {
        let agent_radius = sanitize_radius(agent_radius);
        let climb = if climb.is_finite() {
            climb.max(0.0)
        } else {
            0.0
        };
        let slope_deg = if max_slope_deg.is_finite() {
            max_slope_deg.clamp(0.0, 90.0)
        } else {
            45.0
        };
        let slope_cos = slope_deg.to_radians().cos();
        let mut bounds = WorldBounds::new();
        let mut triangles: Vec<BakeTriangle> = Vec::new();
        let mut terrains: Vec<BakeTerrain> = Vec::new();
        let mut colliders: Vec<BakeCollider> = Vec::new();
        scene.walk(|entity, obj| {
            if !scene.is_active(entity) {
                return;
            }
            let model = scene.world_matrix(entity);
            if !model.is_finite() {
                return;
            }
            let terrain_enabled = obj
                .get::<TerrainCollider>()
                .map(|c| c.enabled)
                .unwrap_or(true);
            let has_bakeable_terrain = obj.get::<Terrain>().is_some() && terrain_enabled;
            if let Some(terrain) = obj.get::<Terrain>() {
                if terrain_enabled {
                    let mut data = terrain.data.clone();
                    data.sanitize();
                    let b = data.bounds();
                    bounds.include_box(&model, b.min(), b.max());
                    terrains.push(BakeTerrain { data, world: model });
                }
            }
            for c in obj.all::<Collider>() {
                if !c.enabled || c.is_trigger {
                    continue;
                }
                if matches!(c.shape, ColliderShape::Plane) {
                    continue;
                }
                let (bc, bh) = c.shape.local_bounds();
                if !bc.is_finite() || !bh.is_finite() {
                    continue;
                }
                let center = c.center + bc;
                bounds.include_box(&model, center - bh, center + bh);
                if let ColliderShape::Mesh { vertices, indices } = &c.shape {
                    let positions: Vec<Vec3> = vertices
                        .iter()
                        .map(|v| model.transform_point(c.center + *v))
                        .collect();
                    for tri in indices.chunks_exact(3) {
                        let (Some(&a), Some(&b), Some(&c2)) = (
                            positions.get(tri[0] as usize),
                            positions.get(tri[1] as usize),
                            positions.get(tri[2] as usize),
                        ) else {
                            continue;
                        };
                        if a.is_finite() && b.is_finite() && c2.is_finite() {
                            push_bake_triangle(&mut triangles, a, b, c2);
                        }
                    }
                } else {
                    let inverse = model.inverse();
                    let normal_matrix = model.inverse().map(|m| m.transpose()).unwrap_or(model);
                    colliders.push(BakeCollider {
                        model,
                        inverse,
                        normal_matrix,
                        center: c.center,
                        shape: c.shape.clone(),
                    });
                }
            }
            if !has_bakeable_terrain {
                if let (Some(mr), Some(mf)) = (obj.get::<MeshRenderer>(), obj.get::<MeshFilter>()) {
                    if mr.enabled {
                        if let Some(mesh) = &mf.mesh {
                            if !mesh.vertices.is_empty() && mesh.indices.len() >= 3 {
                                let positions: Vec<Vec3> = mesh
                                    .vertices
                                    .iter()
                                    .map(|v| model.transform_point(v.position))
                                    .collect();
                                for &p in &positions {
                                    if p.is_finite() {
                                        bounds.include_point(p);
                                    }
                                }
                                for tri in mesh.triangles() {
                                    let a = positions[tri[0]];
                                    let b = positions[tri[1]];
                                    let c = positions[tri[2]];
                                    if a.is_finite() && b.is_finite() && c.is_finite() {
                                        push_bake_triangle(&mut triangles, a, b, c);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        });
        let Some((min, max)) = bounds.min_max() else {
            return empty_navmesh(cell_size, agent_radius, climb);
        };
        let span_x = (max.x - min.x).max(0.0);
        let span_z = (max.z - min.z).max(0.0);
        let (cs, width, depth) = clamped_bake_grid(span_x, span_z, cell_size);
        let origin = Vec3::new(min.x, min.y, min.z);
        let margin = 1.0 + (max.y - min.y).abs().max(1.0) * 0.05;
        let top = max.y + margin;
        let bottom = min.y - margin;
        let max_dist = (top - bottom).max(1.0);
        let mut walkable = vec![false; width * depth];
        let mut heights = vec![origin.y; width * depth];
        let mut layers: Vec<Vec<NavLayer>> = vec![Vec::new(); width * depth];
        for z in 0..depth {
            for x in 0..width {
                let cx = origin.x + (x as f32 + 0.5) * cs;
                let cz = origin.z + (z as f32 + 0.5) * cs;
                let ray_origin = Vec3::new(cx, top, cz);
                let mut events: Vec<BakeEvent> = Vec::new();
                let mut intervals: Vec<(f32, f32)> = Vec::new();
                for terrain in &terrains {
                    if let Some((point, normal, _)) = terrain_raycast_data(
                        &terrain.data,
                        &terrain.world,
                        ray_origin,
                        Vec3::DOWN,
                        max_dist,
                    ) {
                        if point.y.is_finite() && normal.is_finite() {
                            events.push(BakeEvent {
                                y: point.y,
                                normal_y: normal.y,
                                solid_entry: false,
                                solid_exit: false,
                            });
                        }
                    }
                }
                for tri in &triangles {
                    if cx < tri.min_x - 1e-4
                        || cx > tri.max_x + 1e-4
                        || cz < tri.min_z - 1e-4
                        || cz > tri.max_z + 1e-4
                    {
                        continue;
                    }
                    if let Some((t, normal)) = ray_triangle_hit(ray_origin, tri.a, tri.b, tri.c) {
                        if t.is_finite() && t >= 0.0 && t <= max_dist {
                            let ny = normal.y;
                            events.push(BakeEvent {
                                y: ray_origin.y - t,
                                normal_y: ny,
                                solid_entry: ny > 0.05,
                                solid_exit: ny < -0.05,
                            });
                        }
                    }
                }
                for collider in &colliders {
                    collider_vertical_events(
                        collider,
                        ray_origin,
                        max_dist,
                        cx,
                        cz,
                        &mut events,
                        &mut intervals,
                    );
                }
                let cell_layers = build_cell_layers(&mut events, &intervals, slope_cos);
                let idx = z * width + x;
                if let Some(top_layer) = cell_layers.first().copied() {
                    walkable[idx] = true;
                    heights[idx] = top_layer.height;
                }
                layers[idx] = cell_layers;
            }
        }
        NavMesh {
            origin,
            cell_size: cs,
            width,
            depth,
            walkable,
            heights,
            layers,
            agent_radius,
            climb,
        }
    }
}

/// Computes a world-aligned grid size for a footprint, coarsening the cell size when either
/// axis would exceed [`MAX_BAKE_DIM`].
fn clamped_bake_grid(span_x: f32, span_z: f32, requested_cell: f32) -> (f32, usize, usize) {
    let (_, base_cell) = sanitize_params(Vec3::ZERO, requested_cell, 0, 0);
    let sx = if span_x.is_finite() {
        span_x.abs().max(0.0)
    } else {
        0.0
    };
    let sz = if span_z.is_finite() {
        span_z.abs().max(0.0)
    } else {
        0.0
    };
    // Small tolerance avoids one extra cell when a transformed span lands a few ulps above an
    // exact multiple of the cell size.
    let axis_cells =
        |span: f32, cell: f32| -> usize { ((span / cell - 1e-4).ceil().max(1.0)) as usize };
    let mut cell = base_cell;
    let width = axis_cells(sx, cell);
    let depth = axis_cells(sz, cell);
    if width > MAX_BAKE_DIM || depth > MAX_BAKE_DIM {
        let max_span = sx.max(sz);
        cell = cell.max(max_span / MAX_BAKE_DIM as f32);
    }
    let width = axis_cells(sx, cell).clamp(1, MAX_BAKE_DIM);
    let depth = axis_cells(sz, cell).clamp(1, MAX_BAKE_DIM);
    (cell, width, depth)
}

struct WorldBounds {
    min: Vec3,
    max: Vec3,
    any: bool,
}

impl WorldBounds {
    fn new() -> Self {
        Self {
            min: Vec3::splat(f32::INFINITY),
            max: Vec3::splat(f32::NEG_INFINITY),
            any: false,
        }
    }

    fn include_point(&mut self, point: Vec3) {
        if !point.is_finite() {
            return;
        }
        if !self.any {
            self.min = point;
            self.max = point;
            self.any = true;
        } else {
            self.min = self.min.min(point);
            self.max = self.max.max(point);
        }
    }

    fn include_box(&mut self, model: &Mat4, min: Vec3, max: Vec3) {
        if !min.is_finite() || !max.is_finite() {
            return;
        }
        for i in 0..8 {
            let corner = Vec3::new(
                if i & 1 == 0 { min.x } else { max.x },
                if i & 2 == 0 { min.y } else { max.y },
                if i & 4 == 0 { min.z } else { max.z },
            );
            self.include_point(model.transform_point(corner));
        }
    }

    fn min_max(&self) -> Option<(Vec3, Vec3)> {
        if self.any && self.min.is_finite() && self.max.is_finite() {
            Some((self.min, self.max))
        } else {
            None
        }
    }
}

struct BakeTriangle {
    a: Vec3,
    b: Vec3,
    c: Vec3,
    min_x: f32,
    max_x: f32,
    min_z: f32,
    max_z: f32,
}

fn push_bake_triangle(triangles: &mut Vec<BakeTriangle>, a: Vec3, b: Vec3, c: Vec3) {
    let min_x = a.x.min(b.x).min(c.x);
    let max_x = a.x.max(b.x).max(c.x);
    let min_z = a.z.min(b.z).min(c.z);
    let max_z = a.z.max(b.z).max(c.z);
    triangles.push(BakeTriangle {
        a,
        b,
        c,
        min_x,
        max_x,
        min_z,
        max_z,
    });
}

struct BakeTerrain {
    data: TerrainData,
    world: Mat4,
}

struct BakeCollider {
    model: Mat4,
    inverse: Option<Mat4>,
    normal_matrix: Mat4,
    center: Vec3,
    shape: ColliderShape,
}

#[derive(Clone, Copy)]
struct BakeEvent {
    y: f32,
    normal_y: f32,
    solid_entry: bool,
    solid_exit: bool,
}

fn ray_aabb_all(o: Vec3, d: Vec3, center: Vec3, half: Vec3) -> Option<(f32, f32, Vec3, Vec3)> {
    let min = center - half;
    let max = center + half;
    let mut tmin = f32::NEG_INFINITY;
    let mut tmax = f32::INFINITY;
    let mut nmin = Vec3::ZERO;
    let mut nmax = Vec3::ZERO;
    for axis in 0..3 {
        let oa = o[axis];
        let da = d[axis];
        if da.abs() < 1e-9 {
            if oa < min[axis] || oa > max[axis] {
                return None;
            }
            continue;
        }
        let inv = 1.0 / da;
        let mut t1 = (min[axis] - oa) * inv;
        let mut t2 = (max[axis] - oa) * inv;
        let mut n1 = Vec3::ZERO;
        n1[axis] = -1.0;
        let mut n2 = Vec3::ZERO;
        n2[axis] = 1.0;
        if t1 > t2 {
            std::mem::swap(&mut t1, &mut t2);
            std::mem::swap(&mut n1, &mut n2);
        }
        if t1 > tmin {
            tmin = t1;
            nmin = n1;
        }
        if t2 < tmax {
            tmax = t2;
            nmax = n2;
        }
        if tmin > tmax {
            return None;
        }
    }
    if !tmin.is_finite() || !tmax.is_finite() || tmax < 0.0 || tmin > tmax {
        return None;
    }
    Some((tmin, tmax, nmin, nmax))
}

fn collider_vertical_events(
    c: &BakeCollider,
    ray_origin: Vec3,
    max_dist: f32,
    cx: f32,
    cz: f32,
    events: &mut Vec<BakeEvent>,
    intervals: &mut Vec<(f32, f32)>,
) {
    let down = Vec3::DOWN;
    match &c.shape {
        ColliderShape::Box { size } => {
            let Some(inv) = c.inverse else {
                return;
            };
            let o = inv.transform_point(ray_origin);
            let d = inv.transform_vector(down);
            let half = Vec3::new(
                (size.x.abs() * 0.5).max(1e-5),
                (size.y.abs() * 0.5).max(1e-5),
                (size.z.abs() * 0.5).max(1e-5),
            );
            let Some((t_enter, t_exit, n_enter, n_exit)) = ray_aabb_all(o, d, c.center, half)
            else {
                return;
            };
            let mut ys = Vec::new();
            for (t, n_local) in [(t_enter, n_enter), (t_exit, n_exit)] {
                if t.is_finite() && t >= 0.0 && t <= max_dist {
                    let normal = c.normal_matrix.transform_vector(n_local).normalized();
                    let ny = if normal.is_finite() { normal.y } else { 0.0 };
                    let y = ray_origin.y - t;
                    if y.is_finite() {
                        events.push(BakeEvent {
                            y,
                            normal_y: ny,
                            solid_entry: ny > 0.05,
                            solid_exit: ny < -0.05,
                        });
                        ys.push(y);
                    }
                }
            }
            if ys.len() == 2 {
                intervals.push((ys[0].min(ys[1]), ys[0].max(ys[1])));
            }
        }
        ColliderShape::Sphere { radius } => {
            let world_center = c.model.transform_point(c.center);
            let scale = c.model.lossy_scale();
            let r = radius.abs() * scale.x.max(scale.y).max(scale.z);
            if !r.is_finite() || r <= 1e-6 {
                return;
            }
            let dx = cx - world_center.x;
            let dz = cz - world_center.z;
            let rem = r * r - dx * dx - dz * dz;
            if rem < 0.0 {
                return;
            }
            let dy = rem.sqrt();
            let y_top = world_center.y + dy;
            let y_bottom = world_center.y - dy;
            for (y, ny) in [(y_top, dy / r), (y_bottom, -dy / r)] {
                let t = ray_origin.y - y;
                if y.is_finite() && t.is_finite() && t >= 0.0 && t <= max_dist {
                    events.push(BakeEvent {
                        y,
                        normal_y: ny,
                        solid_entry: ny > 0.05,
                        solid_exit: ny < -0.05,
                    });
                }
            }
            if y_top.is_finite() && y_bottom.is_finite() {
                intervals.push((y_bottom, y_top));
            }
        }
        ColliderShape::Capsule { radius, height } => {
            let Some(inv) = c.inverse else {
                return;
            };
            let o = inv.transform_point(ray_origin) - c.center;
            let d = inv.transform_vector(down);
            let a = d.dot(d);
            if !a.is_finite() || a <= 1e-12 {
                return;
            }
            let r = radius.abs().max(1e-5);
            let half_len = (height.abs() * 0.5 - r).max(0.0);
            let mut hits: Vec<(f32, Vec3)> = Vec::new();
            let caps: &[f32] = if half_len > 1e-5 {
                &[-half_len, half_len]
            } else {
                &[0.0]
            };
            for &cap_y in caps {
                let center = Vec3::new(0.0, cap_y, 0.0);
                let m = o - center;
                let b = m.dot(d);
                let cc = m.dot(m) - r * r;
                let disc = b * b - a * cc;
                if disc < 0.0 {
                    continue;
                }
                let sq = disc.sqrt();
                for t in [(-b - sq) / a, (-b + sq) / a] {
                    if !t.is_finite() || t < 0.0 || t > max_dist {
                        continue;
                    }
                    let p = o + d * t;
                    let cap_ok = if half_len > 1e-5 {
                        if cap_y > 0.0 {
                            p.y >= cap_y - 1e-3
                        } else {
                            p.y <= cap_y + 1e-3
                        }
                    } else {
                        true
                    };
                    if !cap_ok {
                        continue;
                    }
                    let n = (p - center).normalized();
                    if n.is_finite() && n != Vec3::ZERO {
                        hits.push((t, n));
                    }
                }
            }
            if half_len > 1e-5 {
                let aa = d.x * d.x + d.z * d.z;
                if aa > 1e-12 {
                    let b = 2.0 * (o.x * d.x + o.z * d.z);
                    let cc = o.x * o.x + o.z * o.z - r * r;
                    let disc = b * b - 4.0 * aa * cc;
                    if disc >= 0.0 {
                        let sq = disc.sqrt();
                        for t in [(-b - sq) / (2.0 * aa), (-b + sq) / (2.0 * aa)] {
                            if !t.is_finite() || t < 0.0 || t > max_dist {
                                continue;
                            }
                            let p = o + d * t;
                            if p.y >= -half_len - 1e-3 && p.y <= half_len + 1e-3 {
                                let mut n = Vec3::new(p.x, 0.0, p.z).normalized();
                                if !n.is_finite() || n == Vec3::ZERO {
                                    n = Vec3::new(0.0, 0.0, 1.0);
                                }
                                hits.push((t, n));
                            }
                        }
                    }
                }
            }
            hits.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut dedup: Vec<(f32, Vec3)> = Vec::new();
            for hit in hits {
                if dedup
                    .last()
                    .map(|last| (hit.0 - last.0).abs() > 1e-3)
                    .unwrap_or(true)
                {
                    dedup.push(hit);
                }
            }
            let mut ys = Vec::new();
            for (t, n_local) in dedup {
                let normal = c.normal_matrix.transform_vector(n_local).normalized();
                let ny = if normal.is_finite() { normal.y } else { 0.0 };
                let y = ray_origin.y - t;
                if y.is_finite() {
                    events.push(BakeEvent {
                        y,
                        normal_y: ny,
                        solid_entry: ny > 0.05,
                        solid_exit: ny < -0.05,
                    });
                    ys.push(y);
                }
            }
            if ys.len() >= 2 {
                let mut low = f32::INFINITY;
                let mut high = f32::NEG_INFINITY;
                for y in ys {
                    low = low.min(y);
                    high = high.max(y);
                }
                intervals.push((low, high));
            }
        }
        _ => {}
    }
}

fn build_cell_layers(
    events: &mut Vec<BakeEvent>,
    intervals: &[(f32, f32)],
    slope_cos: f32,
) -> Vec<NavLayer> {
    events.retain(|e| e.y.is_finite() && e.normal_y.is_finite());
    if events.is_empty() {
        return Vec::new();
    }
    events.sort_by(|a, b| b.y.total_cmp(&a.y));
    let tol = 1e-3;
    // Pair closed-mesh entry and exit events so ground enclosed by a solid mesh is rejected.
    let mut solid_intervals = intervals.to_vec();
    let mut last_entry: Option<f32> = None;
    for e in events.iter() {
        if e.solid_entry {
            last_entry = Some(e.y);
        }
        if e.solid_exit {
            if let Some(entry) = last_entry {
                if entry > e.y + tol {
                    solid_intervals.push((e.y, entry));
                }
            }
        }
    }
    let mut candidates: Vec<f32> = events
        .iter()
        .filter(|e| e.normal_y > 0.0 && e.normal_y >= slope_cos - 1e-4)
        .map(|e| e.y)
        .collect();
    candidates.sort_by(|a, b| b.total_cmp(a));
    candidates.dedup_by(|a, b| (*a - *b).abs() <= tol);
    let mut layers = Vec::new();
    for y0 in candidates {
        let inside_solid = solid_intervals
            .iter()
            .any(|(low, high)| *high - y0 > tol && y0 - *low > tol);
        let touching_underside = events
            .iter()
            .any(|e| (e.y - y0).abs() <= tol && e.normal_y < -0.05);
        let headroom = if inside_solid || touching_underside {
            0.0
        } else {
            let mut ceiling = f32::INFINITY;
            for e in events.iter() {
                if e.y > y0 + tol {
                    ceiling = ceiling.min(e.y);
                }
            }
            if ceiling.is_finite() {
                (ceiling - y0).max(0.0)
            } else {
                f32::INFINITY
            }
        };
        if headroom <= HEIGHT_EPS {
            continue;
        }
        layers.push(NavLayer {
            height: y0,
            headroom,
        });
    }
    layers
}

/// Möller–Trumbore intersection of a downward ray with a triangle. The returned normal keeps
/// the triangle's winding, so only faces whose outward normal points up are walkable.
fn ray_triangle_hit(origin: Vec3, a: Vec3, b: Vec3, c: Vec3) -> Option<(f32, Vec3)> {
    let dir = Vec3::DOWN;
    let e1 = b - a;
    let e2 = c - a;
    let p = dir.cross(e2);
    let det = e1.dot(p);
    if !det.is_finite() || det.abs() < 1e-10 {
        return None;
    }
    let inv = 1.0 / det;
    let tvec = origin - a;
    let u = tvec.dot(p) * inv;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = tvec.cross(e1);
    let v = dir.dot(q) * inv;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let t = e2.dot(q) * inv;
    if !t.is_finite() || t < 0.0 {
        return None;
    }
    let normal = e1.cross(e2).normalized();
    if !normal.is_finite() || normal == Vec3::ZERO {
        return None;
    }
    Some((t, normal))
}

fn hash_mix(hash: &mut u64, value: u64) {
    *hash ^= value;
    *hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
}

fn hash_bool(hash: &mut u64, value: bool) {
    hash_mix(hash, if value { 1 } else { 0 });
}

fn hash_f32(hash: &mut u64, value: f32) {
    let bits = if value.is_finite() {
        value.to_bits() as u64
    } else {
        0x7fc0_0000
    };
    hash_mix(hash, bits);
}

fn hash_vec3(hash: &mut u64, value: Vec3) {
    hash_f32(hash, value.x);
    hash_f32(hash, value.y);
    hash_f32(hash, value.z);
}

/// Deterministic hash of active scene bake geometry (transforms, terrains, colliders and render
/// meshes). Used by [`NavMeshSurface`](crate::ai::NavMeshSurface) auto-bake caching.
pub(crate) fn scene_geometry_signature(scene: &Scene) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    scene.walk(|entity, obj| {
        if !scene.is_active(entity) {
            return;
        }
        let has_terrain = obj.get::<Terrain>().is_some();
        let terrain_enabled = obj
            .get::<TerrainCollider>()
            .map(|c| c.enabled)
            .unwrap_or(true);
        let terrain_is_source = has_terrain && terrain_enabled;
        let has_collider = obj.has::<Collider>();
        let has_render_mesh = obj.has::<MeshRenderer>() && obj.has::<MeshFilter>();
        if !(terrain_is_source || has_collider || has_render_mesh) {
            return;
        }
        hash_mix(&mut hash, entity);
        let model = scene.world_matrix(entity);
        for point in
            [Vec3::ZERO, Vec3::RIGHT, Vec3::UP, Vec3::FORWARD].map(|v| model.transform_point(v))
        {
            hash_vec3(&mut hash, point);
        }
        if let Some(terrain) = obj.get::<Terrain>() {
            hash_mix(&mut hash, 0x5452_4149_4e00_0001);
            let enabled = obj
                .get::<TerrainCollider>()
                .map(|c| c.enabled)
                .unwrap_or(true);
            hash_bool(&mut hash, enabled);
            hash_mix(&mut hash, terrain.data.resolution_x as u64);
            hash_mix(&mut hash, terrain.data.resolution_z as u64);
            hash_f32(&mut hash, terrain.data.size.x);
            hash_f32(&mut hash, terrain.data.size.y);
            hash_mix(&mut hash, terrain.data.heights.len() as u64);
            for &h in &terrain.data.heights {
                hash_f32(&mut hash, h);
            }
        }
        for collider in obj.all::<Collider>() {
            hash_mix(&mut hash, 0x434f_4c4c_4944_4552);
            hash_bool(&mut hash, collider.enabled);
            hash_bool(&mut hash, collider.is_trigger);
            hash_vec3(&mut hash, collider.center);
            match &collider.shape {
                ColliderShape::Sphere { radius } => {
                    hash_mix(&mut hash, 1);
                    hash_f32(&mut hash, *radius);
                }
                ColliderShape::Box { size } => {
                    hash_mix(&mut hash, 2);
                    hash_vec3(&mut hash, *size);
                }
                ColliderShape::Capsule { radius, height } => {
                    hash_mix(&mut hash, 3);
                    hash_f32(&mut hash, *radius);
                    hash_f32(&mut hash, *height);
                }
                ColliderShape::Plane => {
                    hash_mix(&mut hash, 4);
                }
                ColliderShape::Mesh { vertices, indices } => {
                    hash_mix(&mut hash, 5);
                    hash_mix(&mut hash, vertices.len() as u64);
                    for &v in vertices {
                        hash_vec3(&mut hash, v);
                    }
                    hash_mix(&mut hash, indices.len() as u64);
                    for &index in indices {
                        hash_mix(&mut hash, index as u64);
                    }
                }
            }
        }
        if !terrain_is_source && has_render_mesh {
            if let (Some(mr), Some(mf)) = (obj.get::<MeshRenderer>(), obj.get::<MeshFilter>()) {
                hash_mix(&mut hash, 0x4d45_5348_5245_4e44);
                hash_bool(&mut hash, mr.enabled);
                match &mf.mesh {
                    Some(mesh) => {
                        hash_mix(&mut hash, 1);
                        hash_mix(&mut hash, mesh.vertices.len() as u64);
                        for v in &mesh.vertices {
                            hash_vec3(&mut hash, v.position);
                        }
                        hash_mix(&mut hash, mesh.indices.len() as u64);
                        for &index in &mesh.indices {
                            hash_mix(&mut hash, index as u64);
                        }
                    }
                    None => hash_mix(&mut hash, 0),
                }
            }
        }
    });
    hash
}
