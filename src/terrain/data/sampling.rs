use crate::math::{Vec2, Vec3};

use super::TerrainData;

impl TerrainData {
    fn height_at_unchecked(&self, x: f32, z: f32) -> f32 {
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
        let h = |ix: usize, iz: usize| -> f32 {
            let idx = iz * self.resolution_x + ix;
            self.heights
                .get(idx)
                .copied()
                .filter(|h| h.is_finite())
                .unwrap_or(0.0)
        };
        let h00 = h(ix0, iz0);
        let h10 = h(ix1, iz0);
        let h01 = h(ix0, iz1);
        let h11 = h(ix1, iz1);
        let top = h00 + (h10 - h00) * fx;
        let bottom = h01 + (h11 - h01) * fx;
        let value = top + (bottom - top) * fz;
        if value.is_finite() {
            value
        } else {
            0.0
        }
    }

    /// Bilinearly sampled height at terrain-local XZ. Inputs outside the terrain clamp to its edge.
    pub fn height_at(&self, x: f32, z: f32) -> f32 {
        if self.heights.len() != self.resolution_x * self.resolution_z
            || self.resolution_x < 2
            || self.resolution_z < 2
            || !self.size.is_finite()
            || self.size.x <= 0.0
            || self.size.y <= 0.0
        {
            return 0.0;
        }
        self.height_at_unchecked(x, z)
    }

    /// Surface normal at terrain-local XZ from central differences (units: world, +Y up).
    pub fn normal_at(&self, x: f32, z: f32) -> Vec3 {
        let rx = self.resolution_x.max(2);
        let rz = self.resolution_z.max(2);
        let dx = (self.size.x / (rx - 1) as f32).abs().max(1e-4);
        let dz = (self.size.y / (rz - 1) as f32).abs().max(1e-4);
        let h_l = self.height_at(x - dx, z);
        let h_r = self.height_at(x + dx, z);
        let h_d = self.height_at(x, z - dz);
        let h_u = self.height_at(x, z + dz);
        let ddx = (h_r - h_l) / (2.0 * dx);
        let ddz = (h_u - h_d) / (2.0 * dz);
        let n = Vec3::new(-ddx, 1.0, -ddz).normalized();
        if n.is_finite() && n != Vec3::ZERO {
            n
        } else {
            Vec3::UP
        }
    }

    pub(super) fn index_range(
        &self,
        center: Vec2,
        radius: f32,
    ) -> Option<(usize, usize, usize, usize, f32, f32)> {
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
        let dx = sx / (rx - 1) as f32;
        let dz = sz / (rz - 1) as f32;
        let min_x = ((center.x - radius) / dx).floor();
        let max_x = ((center.x + radius) / dx).ceil();
        let min_z = ((center.y - radius) / dz).floor();
        let max_z = ((center.y + radius) / dz).ceil();
        if !(max_x >= 0.0 && min_x <= (rx - 1) as f32 && max_z >= 0.0 && min_z <= (rz - 1) as f32) {
            return None;
        }
        let ix0 = min_x.max(0.0) as usize;
        let ix1 = (max_x.min((rx - 1) as f32)) as usize;
        let iz0 = min_z.max(0.0) as usize;
        let iz1 = (max_z.min((rz - 1) as f32)) as usize;
        if ix0 > ix1 || iz0 > iz1 {
            return None;
        }
        Some((ix0, ix1, iz0, iz1, dx, dz))
    }
}
