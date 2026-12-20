use crate::math::{Color, Vec2};

use super::layer::sanitize_color;
use super::TerrainData;

impl TerrainData {
    /// Paints `layer` with a soft brush, transferring weight from other layers. Weights stay
    /// normalized at every vertex. Out-of-range layers are ignored.
    pub fn paint_layer(&mut self, layer: usize, center: Vec2, radius: f32, strength: f32) {
        if layer >= self.layers.len()
            || !center.is_finite()
            || !radius.is_finite()
            || radius <= 0.0
            || !strength.is_finite()
            || strength <= 0.0
        {
            return;
        }
        self.sanitize();
        let strength = strength.clamp(0.0, 1.0);
        let mut updates: Vec<(usize, f32)> = Vec::new();
        self.for_each_brush_vertex(center, radius, |idx, w| updates.push((idx, w)));
        let layer_count = self.layers.len();
        for (idx, w) in updates {
            let alpha = (strength * w).clamp(0.0, 1.0);
            if alpha <= 0.0 {
                continue;
            }
            let mut sum = 0.0_f32;
            for l in 0..layer_count {
                let v = self.splatmaps[l][idx] * (1.0 - alpha);
                self.splatmaps[l][idx] = v;
                sum += v;
            }
            self.splatmaps[layer][idx] += alpha;
            sum += alpha;
            if sum > 1e-8 {
                for l in 0..layer_count {
                    self.splatmaps[l][idx] /= sum;
                }
            } else {
                for l in 0..layer_count {
                    self.splatmaps[l][idx] = if l == layer { 1.0 } else { 0.0 };
                }
            }
        }
    }

    fn sample_splat(&self, layer: usize, x: f32, z: f32) -> f32 {
        let rx = self.resolution_x.max(2);
        let rz = self.resolution_z.max(2);
        let sx = if self.size.x.is_finite() && self.size.x > 0.0 {
            self.size.x
        } else {
            1.0
        };
        let sz = if self.size.y.is_finite() && self.size.y > 0.0 {
            self.size.y
        } else {
            1.0
        };
        let x = if x.is_finite() { x.clamp(0.0, sx) } else { 0.0 };
        let z = if z.is_finite() { z.clamp(0.0, sz) } else { 0.0 };
        let u = (x / sx) * (rx - 1) as f32;
        let v = (z / sz) * (rz - 1) as f32;
        let ix0 = (u.floor() as usize).min(rx - 1);
        let iz0 = (v.floor() as usize).min(rz - 1);
        let ix1 = (ix0 + 1).min(rx - 1);
        let iz1 = (iz0 + 1).min(rz - 1);
        let fx = (u - ix0 as f32).clamp(0.0, 1.0);
        let fz = (v - iz0 as f32).clamp(0.0, 1.0);
        let map = match self.splatmaps.get(layer) {
            Some(m) if m.len() == rx * rz => m,
            _ => return if layer == 0 { 1.0 } else { 0.0 },
        };
        let w = |ix: usize, iz: usize| -> f32 {
            let value = map[iz * rx + ix];
            if value.is_finite() {
                value.max(0.0)
            } else {
                0.0
            }
        };
        let top = w(ix0, iz0) + (w(ix1, iz0) - w(ix0, iz0)) * fx;
        let bottom = w(ix0, iz1) + (w(ix1, iz1) - w(ix0, iz1)) * fx;
        top + (bottom - top) * fz
    }

    /// Bilinearly sampled, normalized layer weights at a terrain-local XZ position.
    pub fn weights_at(&self, x: f32, z: f32) -> Vec<f32> {
        let count = self.layers.len();
        if count == 0 {
            return Vec::new();
        }
        let mut weights: Vec<f32> = (0..count)
            .map(|l| self.sample_splat(l, x, z).max(0.0))
            .collect();
        let sum: f32 = weights.iter().sum();
        if sum.is_finite() && sum > 1e-8 {
            for w in &mut weights {
                *w /= sum;
            }
        } else {
            weights
                .iter_mut()
                .enumerate()
                .for_each(|(i, w)| *w = if i == 0 { 1.0 } else { 0.0 });
        }
        weights
    }

    /// Normalized layer weights for one grid vertex, or `None` when out of range.
    pub fn weights_at_vertex(&self, index: usize) -> Option<Vec<f32>> {
        let count = self.layers.len();
        if count == 0 || index >= self.heights.len() {
            return None;
        }
        let mut weights: Vec<f32> = (0..count)
            .map(|l| {
                self.splatmaps
                    .get(l)
                    .and_then(|m| m.get(index))
                    .copied()
                    .filter(|w| w.is_finite())
                    .unwrap_or(0.0)
                    .max(0.0)
            })
            .collect();
        let sum: f32 = weights.iter().sum();
        if sum > 1e-8 {
            for w in &mut weights {
                *w /= sum;
            }
        } else {
            weights
                .iter_mut()
                .enumerate()
                .for_each(|(i, w)| *w = if i == 0 { 1.0 } else { 0.0 });
        }
        Some(weights)
    }

    /// Blended layer color at a terrain-local XZ position (dominant-layer colors mixed by splat).
    pub fn layer_color_at(&self, x: f32, z: f32) -> Color {
        if self.layers.is_empty() {
            return Color::rgb(0.35, 0.55, 0.3);
        }
        let weights = self.weights_at(x, z);
        let mut out = Color::new(0.0, 0.0, 0.0, 1.0);
        for (layer, w) in self.layers.iter().zip(weights.iter()) {
            let c = layer.sample_color(x, z);
            out.r += c.r * w;
            out.g += c.g * w;
            out.b += c.b * w;
            out.a += c.a * w;
        }
        sanitize_color(out)
    }
}
