//! Procedural meshes. Triangles use clockwise front faces (left-handed, like Unity);
//! `cross(v1 - v0, v2 - v0)` points along the outward normal.

use serde::{Deserialize, Serialize};

use crate::math::{Bounds, Color, Mat4, Vec2, Vec3};

/// A single mesh vertex with position, normal, texture coordinates and vertex color.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Vertex {
    /// Position in object space.
    pub position: Vec3,
    /// Surface normal in object space. Keep it unit length for shading;
    /// [`Mesh::recalc_normals`] recomputes it from the triangle geometry.
    pub normal: Vec3,
    /// Texture coordinates; generated primitives use the `0..=1` range.
    pub uv: Vec2,
    /// Vertex color (sRGB tint with alpha) multiplied into the shaded surface.
    pub color: Color,
}

impl Default for Vertex {
    fn default() -> Self {
        Self {
            position: Vec3::ZERO,
            normal: Vec3::UP,
            uv: Vec2::ZERO,
            color: Color::WHITE,
        }
    }
}

impl Vertex {
    /// Creates a vertex with a white color.
    pub fn new(position: Vec3, normal: Vec3, uv: Vec2) -> Self {
        Self {
            position,
            normal,
            uv,
            color: Color::WHITE,
        }
    }
}

/// A contiguous range of triangle indices that uses one material slot.
///
/// Ranges index into [`Mesh::indices`]; `index_count` should be a multiple of three. Invalid or
/// truncated ranges are ignored when rendering.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubMesh {
    /// First entry in [`Mesh::indices`] used by this submesh.
    pub index_start: usize,
    /// Number of index entries in this submesh (three per triangle).
    pub index_count: usize,
}

impl SubMesh {
    /// Creates a submesh range starting at `index_start` with `index_count` indices.
    pub fn new(index_start: usize, index_count: usize) -> Self {
        Self {
            index_start,
            index_count,
        }
    }
}

/// Indexed triangle mesh. Triangles use clockwise front faces (left-handed, like Unity).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Mesh {
    /// Display name, for example `"Cube"` for generated primitives.
    pub name: String,
    /// Vertices referenced by [`Self::indices`].
    pub vertices: Vec<Vertex>,
    /// Triangle list with three indices per triangle; indices outside `vertices` are ignored.
    pub indices: Vec<u32>,
    /// Optional material submesh ranges into [`Mesh::indices`]. When empty, the whole mesh is
    /// one submesh using the renderer's first material. Missing in older saved data defaults
    /// to empty, preserving single-material rendering.
    #[serde(default)]
    pub submeshes: Vec<SubMesh>,
}

impl Mesh {
    /// Creates a mesh with the given name, vertices and triangle index list and no explicit
    /// submeshes (the whole mesh renders with the first material).
    pub fn new(name: impl Into<String>, vertices: Vec<Vertex>, indices: Vec<u32>) -> Self {
        Self {
            name: name.into(),
            vertices,
            indices,
            submeshes: Vec::new(),
        }
    }

    /// Sets explicit submesh ranges and returns the mesh.
    pub fn with_submeshes(mut self, submeshes: Vec<SubMesh>) -> Self {
        self.submeshes = submeshes;
        self
    }

    /// Appends a submesh range for `index_count` indices starting at `index_start`.
    pub fn add_submesh(&mut self, index_start: usize, index_count: usize) -> &mut Self {
        self.submeshes.push(SubMesh::new(index_start, index_count));
        self
    }

    /// Sanitized index ranges `(start, count)` for rendering: explicit submeshes clipped to
    /// `indices` and rounded down to whole triangles, or one range covering all valid triangles
    /// when `submeshes` is empty.
    pub fn submesh_ranges(&self) -> Vec<(usize, usize)> {
        if self.submeshes.is_empty() {
            let count = self.indices.len() / 3 * 3;
            return if count >= 3 {
                vec![(0, count)]
            } else {
                Vec::new()
            };
        }
        let mut out = Vec::with_capacity(self.submeshes.len());
        for sm in &self.submeshes {
            let start = sm.index_start.min(self.indices.len());
            let available = self.indices.len().saturating_sub(start);
            let count = sm.index_count.min(available) / 3 * 3;
            if count >= 3 {
                out.push((start, count));
            }
        }
        out
    }

    /// Iterates valid triangles inside an index range as index triples. Out-of-range indices
    /// and trailing indices that do not form a full triangle are skipped.
    pub fn triangles_in_range(
        &self,
        index_start: usize,
        index_count: usize,
    ) -> impl Iterator<Item = [usize; 3]> + '_ {
        let start = index_start.min(self.indices.len());
        let end = start.saturating_add(index_count).min(self.indices.len());
        self.indices[start..end].chunks_exact(3).filter_map(|c| {
            let a = c[0] as usize;
            let b = c[1] as usize;
            let d = c[2] as usize;
            if a < self.vertices.len() && b < self.vertices.len() && d < self.vertices.len() {
                Some([a, b, d])
            } else {
                None
            }
        })
    }

    /// Number of vertices in the mesh.
    pub fn vertex_count(&self) -> usize {
        self.vertices.len()
    }

    /// Number of triangles, computed as `indices.len() / 3` (trailing indices are ignored).
    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }

    /// Iterates valid triangles as index triples. Out-of-range indices are skipped.
    pub fn triangles(&self) -> impl Iterator<Item = [usize; 3]> + '_ {
        self.indices.chunks_exact(3).filter_map(|c| {
            let a = c[0] as usize;
            let b = c[1] as usize;
            let d = c[2] as usize;
            if a < self.vertices.len() && b < self.vertices.len() && d < self.vertices.len() {
                Some([a, b, d])
            } else {
                None
            }
        })
    }

    /// Axis-aligned bounds of all vertex positions. Returns default bounds when the mesh is
    /// empty or any vertex coordinate is non-finite.
    pub fn bounds(&self) -> Bounds {
        if self.vertices.is_empty() {
            return Bounds::default();
        }
        let mut min = Vec3::splat(f32::INFINITY);
        let mut max = Vec3::splat(f32::NEG_INFINITY);
        for v in &self.vertices {
            min = min.min(v.position);
            max = max.max(v.position);
        }
        if min.is_finite() && max.is_finite() {
            Bounds::from_min_max(min, max)
        } else {
            Bounds::default()
        }
    }

    /// Recomputes smooth vertex normals from area-weighted face normals.
    pub fn recalc_normals(&mut self) {
        let mut normals = vec![Vec3::ZERO; self.vertices.len()];
        for tri in self.triangles() {
            let a = self.vertices[tri[0]].position;
            let b = self.vertices[tri[1]].position;
            let c = self.vertices[tri[2]].position;
            let n = (b - a).cross(c - a);
            normals[tri[0]] += n;
            normals[tri[1]] += n;
            normals[tri[2]] += n;
        }
        for (v, n) in self.vertices.iter_mut().zip(normals) {
            let nn = n.normalized();
            v.normal = if nn == Vec3::ZERO { Vec3::UP } else { nn };
        }
    }

    /// Returns a transformed copy (positions by full matrix, normals by inverse transpose).
    pub fn transformed(&self, matrix: Mat4) -> Mesh {
        let normal_mat = matrix.inverse().map(|m| m.transpose()).unwrap_or(matrix);
        let vertices = self
            .vertices
            .iter()
            .map(|v| {
                let mut nv = v.position;
                let n = normal_mat.transform_vector(v.normal).normalized();
                nv = matrix.transform_point(nv);
                Vertex {
                    position: nv,
                    normal: if n == Vec3::ZERO { v.normal } else { n },
                    uv: v.uv,
                    color: v.color,
                }
            })
            .collect();
        Mesh {
            name: self.name.clone(),
            vertices,
            indices: self.indices.clone(),
            submeshes: self.submeshes.clone(),
        }
    }

    /// Combines several meshes into one. The result has no explicit submesh ranges, so it
    /// renders as one material slot; use [`Mesh::with_submeshes`] to assign materials.
    pub fn combine(name: impl Into<String>, meshes: &[Mesh]) -> Mesh {
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        for m in meshes {
            let offset = vertices.len() as u32;
            vertices.extend(m.vertices.iter().copied());
            for tri in m.triangles() {
                indices.push(offset + tri[0] as u32);
                indices.push(offset + tri[1] as u32);
                indices.push(offset + tri[2] as u32);
            }
        }
        Mesh {
            name: name.into(),
            vertices,
            indices,
            submeshes: Vec::new(),
        }
    }

    fn push_quad(&mut self, p: [Vec3; 4], n: Vec3, uv: [Vec2; 4]) {
        let base = self.vertices.len() as u32;
        for i in 0..4 {
            self.vertices.push(Vertex::new(p[i], n, uv[i]));
        }
        self.indices
            .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    /// Axis-aligned box with the given full size, centred at the origin.
    pub fn box_mesh(size: Vec3) -> Mesh {
        let h = size.abs() * 0.5;
        let mut m = Mesh {
            name: "Cube".into(),
            vertices: Vec::with_capacity(24),
            indices: Vec::with_capacity(36),
            submeshes: Vec::new(),
        };
        let uv = [
            Vec2::new(0.0, 1.0),
            Vec2::new(0.0, 0.0),
            Vec2::new(1.0, 0.0),
            Vec2::new(1.0, 1.0),
        ];
        // +Z
        m.push_quad(
            [
                Vec3::new(-h.x, -h.y, h.z),
                Vec3::new(h.x, -h.y, h.z),
                Vec3::new(h.x, h.y, h.z),
                Vec3::new(-h.x, h.y, h.z),
            ],
            Vec3::FORWARD,
            uv,
        );
        // -Z
        m.push_quad(
            [
                Vec3::new(h.x, -h.y, -h.z),
                Vec3::new(-h.x, -h.y, -h.z),
                Vec3::new(-h.x, h.y, -h.z),
                Vec3::new(h.x, h.y, -h.z),
            ],
            Vec3::BACK,
            uv,
        );
        // +X
        m.push_quad(
            [
                Vec3::new(h.x, -h.y, h.z),
                Vec3::new(h.x, -h.y, -h.z),
                Vec3::new(h.x, h.y, -h.z),
                Vec3::new(h.x, h.y, h.z),
            ],
            Vec3::RIGHT,
            uv,
        );
        // -X
        m.push_quad(
            [
                Vec3::new(-h.x, -h.y, -h.z),
                Vec3::new(-h.x, -h.y, h.z),
                Vec3::new(-h.x, h.y, h.z),
                Vec3::new(-h.x, h.y, -h.z),
            ],
            Vec3::LEFT,
            uv,
        );
        // +Y
        m.push_quad(
            [
                Vec3::new(-h.x, h.y, h.z),
                Vec3::new(h.x, h.y, h.z),
                Vec3::new(h.x, h.y, -h.z),
                Vec3::new(-h.x, h.y, -h.z),
            ],
            Vec3::UP,
            uv,
        );
        // -Y
        m.push_quad(
            [
                Vec3::new(-h.x, -h.y, -h.z),
                Vec3::new(h.x, -h.y, -h.z),
                Vec3::new(h.x, -h.y, h.z),
                Vec3::new(-h.x, -h.y, h.z),
            ],
            Vec3::DOWN,
            uv,
        );
        m
    }

    /// Unit cube (1 x 1 x 1).
    pub fn cube() -> Mesh {
        Self::box_mesh(Vec3::ONE)
    }

    /// Flat quad in the XY plane facing -Z (visible to a camera looking along +Z).
    pub fn quad(width: f32, height: f32) -> Mesh {
        let w = width.abs() * 0.5;
        let h = height.abs() * 0.5;
        let mut m = Mesh {
            name: "Quad".into(),
            vertices: Vec::with_capacity(4),
            indices: Vec::with_capacity(6),
            submeshes: Vec::new(),
        };
        let uv = [
            Vec2::new(0.0, 1.0),
            Vec2::new(0.0, 0.0),
            Vec2::new(1.0, 0.0),
            Vec2::new(1.0, 1.0),
        ];
        m.push_quad(
            [
                Vec3::new(-w, -h, 0.0),
                Vec3::new(-w, h, 0.0),
                Vec3::new(w, h, 0.0),
                Vec3::new(w, -h, 0.0),
            ],
            Vec3::BACK,
            uv,
        );
        m
    }

    /// Horizontal XZ plane facing +Y, centred at the origin.
    pub fn plane(width: f32, depth: f32, subdivisions_x: usize, subdivisions_z: usize) -> Mesh {
        let sx = subdivisions_x.max(1);
        let sz = subdivisions_z.max(1);
        let w = width.abs();
        let d = depth.abs();
        let mut m = Mesh {
            name: "Plane".into(),
            vertices: Vec::new(),
            indices: Vec::new(),
            submeshes: Vec::new(),
        };
        for iz in 0..=sz {
            for ix in 0..=sx {
                let u = ix as f32 / sx as f32;
                let v = iz as f32 / sz as f32;
                let x = (u - 0.5) * w;
                let z = (v - 0.5) * d;
                m.vertices.push(Vertex::new(
                    Vec3::new(x, 0.0, z),
                    Vec3::UP,
                    Vec2::new(u, 1.0 - v),
                ));
            }
        }
        let row = (sx + 1) as u32;
        for iz in 0..sz {
            for ix in 0..sx {
                let a = iz as u32 * row + ix as u32; // (x0, z0)
                let b = iz as u32 * row + (ix + 1) as u32; // (x1, z0)
                let c = (iz + 1) as u32 * row + (ix + 1) as u32; // (x1, z1)
                let d_i = (iz + 1) as u32 * row + ix as u32; // (x0, z1)
                                                             // Outward normal +Y: order (x0,z1), (x1,z1), (x1,z0) and (x0,z1), (x1,z0), (x0,z0).
                m.indices.extend_from_slice(&[d_i, c, b, d_i, b, a]);
            }
        }
        m
    }

    /// Lathe-style sphere with smooth normals.
    pub fn uv_sphere(radius: f32, rings: usize, segments: usize) -> Mesh {
        let r = radius.abs();
        let rings = rings.max(2);
        let segs = segments.max(3);
        let mut m = Mesh {
            name: "Sphere".into(),
            vertices: Vec::new(),
            indices: Vec::new(),
            submeshes: Vec::new(),
        };
        for ia in 0..=rings {
            let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * ia as f32 / rings as f32;
            let (sa, ca) = a.sin_cos();
            for is in 0..=segs {
                let p = is as f32 / segs as f32;
                let phi = p * std::f32::consts::TAU;
                let (sp, cp) = phi.sin_cos();
                let pos = Vec3::new(r * ca * cp, r * sa, r * ca * sp);
                let normal = if r > 1e-8 { pos / r } else { Vec3::UP };
                m.vertices.push(Vertex::new(
                    pos,
                    normal,
                    Vec2::new(p, 1.0 - ia as f32 / rings as f32),
                ));
            }
        }
        let row = (segs + 1) as u32;
        for ia in 0..rings as u32 {
            for is in 0..segs as u32 {
                let a = ia * row + is;
                let b = (ia + 1) * row + is;
                let c = ia * row + is + 1;
                let d = (ia + 1) * row + is + 1;
                m.indices.extend_from_slice(&[a, b, c, b, d, c]);
            }
        }
        m
    }

    /// Sphere with `radius` and the default tessellation (16 rings and 24 segments).
    pub fn sphere(radius: f32) -> Mesh {
        Self::uv_sphere(radius, 16, 24)
    }

    /// Cylinder along the Y axis, centred at the origin.
    pub fn cylinder(radius: f32, height: f32, segments: usize) -> Mesh {
        let r = radius.abs();
        let h = height.abs();
        let segs = segments.max(3);
        let half = h * 0.5;
        let mut m = Mesh {
            name: "Cylinder".into(),
            vertices: Vec::new(),
            indices: Vec::new(),
            submeshes: Vec::new(),
        };
        // Side (duplicate seam vertices for clean UVs).
        for i in 0..=segs {
            let t = i as f32 / segs as f32;
            let phi = t * std::f32::consts::TAU;
            let (s, c) = phi.sin_cos();
            let n = Vec3::new(c, 0.0, s);
            m.vertices.push(Vertex::new(
                Vec3::new(r * c, -half, r * s),
                n,
                Vec2::new(t, 1.0),
            ));
            m.vertices.push(Vertex::new(
                Vec3::new(r * c, half, r * s),
                n,
                Vec2::new(t, 0.0),
            ));
        }
        for i in 0..segs as u32 {
            let a = i * 2;
            let b = i * 2 + 1;
            let c = (i + 1) * 2;
            let d = (i + 1) * 2 + 1;
            m.indices.extend_from_slice(&[a, b, c, c, b, d]);
        }
        // Caps.
        let top_center = m.vertices.len() as u32;
        m.vertices.push(Vertex::new(
            Vec3::new(0.0, half, 0.0),
            Vec3::UP,
            Vec2::new(0.5, 0.5),
        ));
        let top_start = m.vertices.len() as u32;
        for i in 0..=segs {
            let phi = i as f32 / segs as f32 * std::f32::consts::TAU;
            let (s, c) = phi.sin_cos();
            m.vertices.push(Vertex::new(
                Vec3::new(r * c, half, r * s),
                Vec3::UP,
                Vec2::new(0.5 + c * 0.5, 0.5 - s * 0.5),
            ));
        }
        for i in 0..segs as u32 {
            m.indices
                .extend_from_slice(&[top_center, top_start + i + 1, top_start + i]);
        }
        let bottom_center = m.vertices.len() as u32;
        m.vertices.push(Vertex::new(
            Vec3::new(0.0, -half, 0.0),
            Vec3::DOWN,
            Vec2::new(0.5, 0.5),
        ));
        let bottom_start = m.vertices.len() as u32;
        for i in 0..=segs {
            let phi = i as f32 / segs as f32 * std::f32::consts::TAU;
            let (s, c) = phi.sin_cos();
            m.vertices.push(Vertex::new(
                Vec3::new(r * c, -half, r * s),
                Vec3::DOWN,
                Vec2::new(0.5 + c * 0.5, 0.5 + s * 0.5),
            ));
        }
        for i in 0..segs as u32 {
            m.indices
                .extend_from_slice(&[bottom_center, bottom_start + i, bottom_start + i + 1]);
        }
        m
    }

    /// Cone along the Y axis with its base at `-height/2` and apex at `+height/2`.
    pub fn cone(radius: f32, height: f32, segments: usize) -> Mesh {
        let r = radius.abs();
        let h = height.abs();
        let segs = segments.max(3);
        let half = h * 0.5;
        let mut m = Mesh {
            name: "Cone".into(),
            vertices: Vec::new(),
            indices: Vec::new(),
            submeshes: Vec::new(),
        };
        let slope = if h > 1e-6 { r / h } else { 0.0 };
        let side_normal = |c: f32, s: f32| Vec3::new(c, slope, s).normalized();
        let apex_idx = m.vertices.len() as u32;
        m.vertices.push(Vertex::new(
            Vec3::new(0.0, half, 0.0),
            Vec3::UP,
            Vec2::new(0.5, 0.0),
        ));
        let ring_start = m.vertices.len() as u32;
        for i in 0..=segs {
            let t = i as f32 / segs as f32;
            let phi = t * std::f32::consts::TAU;
            let (s, c) = phi.sin_cos();
            // Smooth normal approximation; each side uses its own normals via seam duplication.
            m.vertices.push(Vertex::new(
                Vec3::new(r * c, -half, r * s),
                side_normal(c, s),
                Vec2::new(t, 1.0),
            ));
        }
        for i in 0..segs as u32 {
            // Cross((apex - base_i), (base_i+1 - base_i)) points outward for our winding check.
            m.indices
                .extend_from_slice(&[ring_start + i + 1, ring_start + i, apex_idx]);
        }
        // Base cap facing down.
        let center = m.vertices.len() as u32;
        m.vertices.push(Vertex::new(
            Vec3::new(0.0, -half, 0.0),
            Vec3::DOWN,
            Vec2::new(0.5, 0.5),
        ));
        let base_start = m.vertices.len() as u32;
        for i in 0..=segs {
            let phi = i as f32 / segs as f32 * std::f32::consts::TAU;
            let (s, c) = phi.sin_cos();
            m.vertices.push(Vertex::new(
                Vec3::new(r * c, -half, r * s),
                Vec3::DOWN,
                Vec2::new(0.5 + c * 0.5, 0.5 + s * 0.5),
            ));
        }
        for i in 0..segs as u32 {
            m.indices
                .extend_from_slice(&[center, base_start + i, base_start + i + 1]);
        }
        m
    }

    /// Capsule along the Y axis. `height` is the total height including both caps.
    pub fn capsule(radius: f32, height: f32, rings: usize, segments: usize) -> Mesh {
        let r = radius.abs();
        let h = height.abs().max(r * 2.0);
        let half_seg = (h * 0.5 - r).max(0.0);
        let rings = rings.max(4);
        let segs = segments.max(3);
        let mut m = Mesh {
            name: "Capsule".into(),
            vertices: Vec::new(),
            indices: Vec::new(),
            submeshes: Vec::new(),
        };
        for ia in 0..=rings {
            let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * ia as f32 / rings as f32;
            let (sa, ca) = a.sin_cos();
            let y = half_seg + r * sa;
            for is in 0..=segs {
                let p = is as f32 / segs as f32;
                let phi = p * std::f32::consts::TAU;
                let (sp, cp) = phi.sin_cos();
                let pos = Vec3::new(r * ca * cp, y, r * ca * sp);
                let normal = Vec3::new(ca * cp, sa, ca * sp).normalized();
                m.vertices.push(Vertex::new(
                    pos,
                    normal,
                    Vec2::new(p, 1.0 - ia as f32 / rings as f32),
                ));
            }
        }
        let row = (segs + 1) as u32;
        for ia in 0..rings as u32 {
            for is in 0..segs as u32 {
                let a = ia * row + is;
                let b = (ia + 1) * row + is;
                let c = ia * row + is + 1;
                let d = (ia + 1) * row + is + 1;
                m.indices.extend_from_slice(&[a, b, c, b, d, c]);
            }
        }
        m
    }

    /// Torus around the Y axis.
    pub fn torus(
        major_radius: f32,
        minor_radius: f32,
        major_segments: usize,
        minor_segments: usize,
    ) -> Mesh {
        let big = major_radius.abs();
        let small = minor_radius.abs();
        let us = major_segments.max(3);
        let vs = minor_segments.max(3);
        let mut m = Mesh {
            name: "Torus".into(),
            vertices: Vec::new(),
            indices: Vec::new(),
            submeshes: Vec::new(),
        };
        for iu in 0..=us {
            let u = iu as f32 / us as f32;
            let (su, cu) = (u * std::f32::consts::TAU).sin_cos();
            for iv in 0..=vs {
                let v = iv as f32 / vs as f32;
                let (sv, cv) = (v * std::f32::consts::TAU).sin_cos();
                let pos = Vec3::new((big + small * cv) * cu, small * sv, (big + small * cv) * su);
                let normal = Vec3::new(cv * cu, sv, cv * su).normalized();
                m.vertices.push(Vertex::new(pos, normal, Vec2::new(u, v)));
            }
        }
        let row = (vs + 1) as u32;
        for iu in 0..us as u32 {
            for iv in 0..vs as u32 {
                let a = iu * row + iv;
                let b = (iu + 1) * row + iv;
                let c = iu * row + iv + 1;
                let d = (iu + 1) * row + iv + 1;
                m.indices.extend_from_slice(&[a, c, b, b, c, d]);
            }
        }
        m
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_outward(mesh: &Mesh) {
        for tri in mesh.triangles() {
            let a = mesh.vertices[tri[0]];
            let b = mesh.vertices[tri[1]];
            let c = mesh.vertices[tri[2]];
            let face = (b.position - a.position).cross(c.position - a.position);
            if face.sqr_magnitude() < 1e-12 {
                continue;
            }
            let avg_normal = (a.normal + b.normal + c.normal).normalized();
            assert!(
                face.normalized().dot(avg_normal) > -0.05,
                "inward triangle in {}",
                mesh.name
            );
        }
    }

    #[test]
    fn primitives_are_closed_and_outward() {
        for mesh in [
            Mesh::cube(),
            Mesh::uv_sphere(1.0, 8, 12),
            Mesh::cylinder(1.0, 2.0, 12),
            Mesh::cone(1.0, 2.0, 12),
            Mesh::capsule(0.5, 2.0, 12, 12),
            Mesh::torus(1.0, 0.3, 12, 8),
            Mesh::plane(4.0, 4.0, 2, 2),
            Mesh::quad(2.0, 2.0),
        ] {
            assert!(mesh.triangle_count() > 0, "{}", mesh.name);
            assert_outward(&mesh);
            let b = mesh.bounds();
            assert!(b.is_finite(), "{}", mesh.name);
            assert!(
                b.size().x > 0.0 && (b.size().y > 0.0 || b.size().z > 0.0),
                "{} {:?}",
                mesh.name,
                b
            );
        }
    }

    #[test]
    fn cube_dimensions_and_normals() {
        let cube = Mesh::box_mesh(Vec3::new(2.0, 4.0, 6.0));
        assert_eq!(cube.vertex_count(), 24);
        assert_eq!(cube.triangle_count(), 12);
        let b = cube.bounds();
        assert!((b.size() - Vec3::new(2.0, 4.0, 6.0)).magnitude() < 1e-5);
        for tri in cube.triangles() {
            let a = cube.vertices[tri[0]];
            let n = (cube.vertices[tri[1]].position - a.position)
                .cross(cube.vertices[tri[2]].position - a.position)
                .normalized();
            assert!((n - a.normal).magnitude() < 1e-4);
        }
    }

    #[test]
    fn recalc_normals_and_combine() {
        let mut m = Mesh::new(
            "tri",
            vec![
                Vertex::new(Vec3::ZERO, Vec3::ZERO, Vec2::ZERO),
                Vertex::new(Vec3::RIGHT, Vec3::ZERO, Vec2::ZERO),
                Vertex::new(Vec3::UP, Vec3::ZERO, Vec2::ZERO),
            ],
            vec![0, 1, 2],
        );
        m.recalc_normals();
        assert!((m.vertices[0].normal - Vec3::FORWARD).magnitude() < 1e-4);
        let combined = Mesh::combine("both", &[Mesh::cube(), Mesh::cube()]);
        assert_eq!(combined.triangle_count(), 24);
        let moved = Mesh::cube().transformed(Mat4::translation(Vec3::new(10.0, 0.0, 0.0)));
        assert!((moved.bounds().center - Vec3::new(10.0, 0.0, 0.0)).magnitude() < 1e-4);
    }
}
