use crate::math::Vec2;

use super::TerrainData;

impl TerrainData {
    /// Sets one grid vertex. Returns false for out-of-range indices or non-finite heights.
    pub fn set_grid_height(&mut self, ix: usize, iz: usize, height: f32) -> bool {
        if !height.is_finite() {
            return false;
        }
        let rx = self.resolution_x;
        let rz = self.resolution_z;
        if ix >= rx || iz >= rz || self.heights.len() != rx * rz {
            return false;
        }
        self.heights[iz * rx + ix] = height;
        self.sanitize();
        true
    }

    /// Sets the height at a terrain-local XZ position, distributing the value bilinearly across
    /// the four surrounding grid vertices. Returns false when outside the terrain or non-finite.
    pub fn set_height(&mut self, x: f32, z: f32, height: f32) -> bool {
        if !x.is_finite() || !z.is_finite() || !height.is_finite() {
            return false;
        }
        if x < -1e-5 || z < -1e-5 || x > self.size.x + 1e-5 || z > self.size.y + 1e-5 {
            return false;
        }
        self.sanitize();
        let rx = self.resolution_x;
        let rz = self.resolution_z;
        let x = x.clamp(0.0, self.size.x);
        let z = z.clamp(0.0, self.size.y);
        let u = (x / self.size.x) * (rx - 1) as f32;
        let v = (z / self.size.y) * (rz - 1) as f32;
        let ix0 = (u.floor() as usize).min(rx - 1);
        let iz0 = (v.floor() as usize).min(rz - 1);
        let ix1 = (ix0 + 1).min(rx - 1);
        let iz1 = (iz0 + 1).min(rz - 1);
        let fx = (u - ix0 as f32).clamp(0.0, 1.0);
        let fz = (v - iz0 as f32).clamp(0.0, 1.0);
        let weights = [
            ((ix0, iz0), (1.0 - fx) * (1.0 - fz)),
            ((ix1, iz0), fx * (1.0 - fz)),
            ((ix0, iz1), (1.0 - fx) * fz),
            ((ix1, iz1), fx * fz),
        ];
        for ((ix, iz), w) in weights {
            if w > 0.0 {
                self.heights[iz * rx + ix] = height * w;
            }
        }
        self.sanitize();
        true
    }

    pub(super) fn for_each_brush_vertex(
        &mut self,
        center: Vec2,
        radius: f32,
        mut f: impl FnMut(usize, f32),
    ) {
        let Some((ix0, ix1, iz0, iz1, dx, dz)) = self.index_range(center, radius) else {
            return;
        };
        let rx = self.resolution_x;
        for iz in iz0..=iz1 {
            let vz = iz as f32 * dz;
            for ix in ix0..=ix1 {
                let vx = ix as f32 * dx;
                let dist = ((vx - center.x).powi(2) + (vz - center.y).powi(2)).sqrt();
                let w = smooth_falloff(dist / radius);
                if w > 0.0 {
                    f(iz * rx + ix, w);
                }
            }
        }
    }

    /// Raises (positive strength) or lowers (negative strength) terrain with a smooth brush.
    pub fn raise(&mut self, center: Vec2, radius: f32, strength: f32) {
        if !center.is_finite()
            || !radius.is_finite()
            || radius <= 0.0
            || !strength.is_finite()
            || strength == 0.0
        {
            return;
        }
        self.sanitize();
        let mut updates: Vec<(usize, f32)> = Vec::new();
        self.for_each_brush_vertex(center, radius, |idx, w| updates.push((idx, w)));
        for (idx, w) in updates {
            let h = self.heights[idx] + strength * w;
            if h.is_finite() {
                self.heights[idx] = h;
            }
        }
        self.sanitize();
    }

    /// Smooths heights toward the average of their eight neighbors with a soft brush.
    pub fn smooth(&mut self, center: Vec2, radius: f32, strength: f32) {
        if !center.is_finite()
            || !radius.is_finite()
            || radius <= 0.0
            || !strength.is_finite()
            || strength <= 0.0
        {
            return;
        }
        self.sanitize();
        let strength = strength.clamp(0.0, 1.0);
        let snapshot = self.heights.clone();
        let rx = self.resolution_x;
        let rz = self.resolution_z;
        let mut updates: Vec<(usize, f32)> = Vec::new();
        self.for_each_brush_vertex(center, radius, |idx, w| updates.push((idx, w)));
        for (idx, w) in updates {
            let ix = idx % rx;
            let iz = idx / rx;
            let mut sum = 0.0_f32;
            let mut count = 0.0_f32;
            for dz in -1i32..=1 {
                for dx in -1i32..=1 {
                    if dx == 0 && dz == 0 {
                        continue;
                    }
                    let nx = ix as i32 + dx;
                    let nz = iz as i32 + dz;
                    if nx >= 0 && nz >= 0 && (nx as usize) < rx && (nz as usize) < rz {
                        sum += snapshot[nz as usize * rx + nx as usize];
                        count += 1.0;
                    }
                }
            }
            if count > 0.0 {
                let avg = sum / count;
                let old = self.heights[idx];
                let h = old + (avg - old) * (strength * w);
                if h.is_finite() {
                    self.heights[idx] = h;
                }
            }
        }
        self.sanitize();
    }

    /// Blends heights toward `target_height` with a soft brush.
    pub fn flatten(&mut self, center: Vec2, radius: f32, target_height: f32, strength: f32) {
        if !center.is_finite()
            || !radius.is_finite()
            || radius <= 0.0
            || !target_height.is_finite()
            || !strength.is_finite()
            || strength <= 0.0
        {
            return;
        }
        self.sanitize();
        let strength = strength.clamp(0.0, 1.0);
        let mut updates: Vec<(usize, f32)> = Vec::new();
        self.for_each_brush_vertex(center, radius, |idx, w| updates.push((idx, w)));
        for (idx, w) in updates {
            let old = self.heights[idx];
            let h = old + (target_height - old) * (strength * w);
            if h.is_finite() {
                self.heights[idx] = h;
            }
        }
        self.sanitize();
    }
}

fn smooth_falloff(t: f32) -> f32 {
    if !(t < 1.0) || t < 0.0 || !t.is_finite() {
        return 0.0;
    }
    let s = 1.0 - t * t;
    s * s
}
