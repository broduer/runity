//! Terrain mesh generation from heightfields and layer/splat data.

use crate::math::{Color, Vec2, Vec3};
use crate::render::{Material, Mesh, Vertex};

use super::data::TerrainData;

/// Builds a terrain mesh in terrain-local space.
///
/// Vertices are ordered row-major (`z` outer, `x` inner) with smooth normals, terrain UVs in
/// `0..=1`, and vertex colors blended from the layers according to the splat weights. Triangles
/// wind so `cross(v1 - v0, v2 - v0)` points up (+Y), matching the renderer's convention.
/// The input is sanitized on a copy so malformed data can never panic.
pub fn build_terrain_mesh(data: &TerrainData) -> Mesh {
    let mut clean = data.clone();
    clean.sanitize();
    let data = &clean;
    let rx = data.resolution_x;
    let rz = data.resolution_z;
    let count = rx * rz;
    let dx = data.size.x / (rx - 1) as f32;
    let dz = data.size.y / (rz - 1) as f32;
    let mut vertices = Vec::with_capacity(count);
    for iz in 0..rz {
        for ix in 0..rx {
            let x = ix as f32 * dx;
            let z = iz as f32 * dz;
            let idx = iz * rx + ix;
            let h = data
                .heights
                .get(idx)
                .copied()
                .filter(|h| h.is_finite())
                .unwrap_or(0.0);
            let normal = data.normal_at(x, z);
            let uv = Vec2::new(x / data.size.x, z / data.size.y);
            let weights = data.weights_at_vertex(idx).unwrap_or_default();
            let color = if data.layers.is_empty() {
                Color::rgb(0.35, 0.55, 0.3)
            } else {
                let mut c = Color::new(0.0, 0.0, 0.0, 1.0);
                for (layer, w) in data.layers.iter().zip(weights.iter()) {
                    let lc = layer.sample_color(x, z);
                    c.r += lc.r * w;
                    c.g += lc.g * w;
                    c.b += lc.b * w;
                    c.a += lc.a * w;
                }
                Color::new(
                    c.r.clamp(0.0, 1.0),
                    c.g.clamp(0.0, 1.0),
                    c.b.clamp(0.0, 1.0),
                    c.a.clamp(0.0, 1.0),
                )
            };
            vertices.push(Vertex {
                position: Vec3::new(x, h, z),
                normal,
                uv,
                color,
            });
        }
    }
    let cells = (rx - 1) * (rz - 1);
    let mut indices = Vec::with_capacity(cells * 6);
    for iz in 0..(rz - 1) {
        for ix in 0..(rx - 1) {
            let a = (iz * rx + ix) as u32;
            let b = a + 1;
            let c = a + rx as u32;
            let d = c + 1;
            // Outward (+Y) winding: (a, c, b) and (b, c, d).
            indices.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }
    Mesh::new("Terrain", vertices, indices)
}

/// Convenience material for terrain meshes: white Lambert so vertex colors and layer textures show.
pub fn terrain_material() -> Material {
    let mut mat = Material::lambert(Color::WHITE);
    mat.name = "Terrain".into();
    mat
}
