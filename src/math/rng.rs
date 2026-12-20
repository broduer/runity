//! Deterministic pseudo-random generator (xorshift64*).

use serde::{Deserialize, Serialize};

use super::{Mathf, Quat, Vec2, Vec3};

/// Deterministic pseudo-random number generator using the xorshift64* algorithm.
///
/// The same seed always produces the same sequence. A zero seed is replaced by a fixed
/// non-zero constant so the generator never gets stuck at zero.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Rng {
    state: u64,
}

impl Default for Rng {
    fn default() -> Self {
        Self::new(0x5EED_1234_ABCD_9876)
    }
}

impl Rng {
    /// Creates a generator from `seed`; a zero seed is replaced by a fixed non-zero constant.
    pub fn new(seed: u64) -> Self {
        let state = if seed == 0 {
            0x9E37_79B9_7F4A_7C15
        } else {
            seed
        };
        Self { state }
    }

    /// Returns the current internal state.
    pub fn state(&self) -> u64 {
        self.state
    }

    /// Advances the generator and returns the next 64-bit value.
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.state;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.state = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// Advances the generator and returns the high 32 bits of the next 64-bit value.
    pub fn next_u32(&mut self) -> u32 {
        (self.next_u64() >> 32) as u32
    }

    /// Uniform float in `[0, 1)`.
    pub fn next_f32(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 / (1u64 << 24) as f32
    }

    /// Uniform float in `[min, max)`. Returns `min` when bounds are invalid.
    pub fn range(&mut self, min: f32, max: f32) -> f32 {
        if max <= min || !min.is_finite() || !max.is_finite() {
            return min;
        }
        min + (max - min) * self.next_f32()
    }

    /// Uniform integer in `[min, max)`; returns `min` for an empty range.
    pub fn range_i32(&mut self, min: i32, max: i32) -> i32 {
        if max <= min {
            return min;
        }
        let span = (max as i64 - min as i64) as u64;
        min + (self.next_u64() % span) as i32
    }

    /// Uniform index in `[0, len)`; returns 0 when `len == 0`.
    pub fn index(&mut self, len: usize) -> usize {
        if len == 0 {
            0
        } else {
            (self.next_u64() % len as u64) as usize
        }
    }

    /// Returns a random boolean that is `true` with probability `probability` (`0.0..=1.0`).
    pub fn bool(&mut self, probability: f32) -> bool {
        self.next_f32() < probability
    }

    /// Returns either `-1.0` or `1.0` with equal probability.
    pub fn sign(&mut self) -> f32 {
        if self.next_u64() & 1 == 0 {
            1.0
        } else {
            -1.0
        }
    }

    /// Returns a uniformly distributed point inside the unit circle (`|v| <= 1`).
    pub fn inside_unit_circle(&mut self) -> Vec2 {
        let angle = self.range(0.0, Mathf::TAU);
        let r = self.next_f32().sqrt();
        Vec2::new(angle.cos() * r, angle.sin() * r)
    }

    /// Returns a point of length `1` with a uniformly random angle.
    pub fn on_unit_circle(&mut self) -> Vec2 {
        let angle = self.range(0.0, Mathf::TAU);
        Vec2::new(angle.cos(), angle.sin())
    }

    /// Returns a uniformly distributed point inside the unit sphere (`|v| <= 1`).
    ///
    /// Uses rejection sampling and returns [`Vec3::ZERO`] if 32 attempts fail.
    pub fn inside_unit_sphere(&mut self) -> Vec3 {
        // Rejection sampling keeps the distribution uniform.
        for _ in 0..32 {
            let v = Vec3::new(
                self.range(-1.0, 1.0),
                self.range(-1.0, 1.0),
                self.range(-1.0, 1.0),
            );
            if v.sqr_magnitude() <= 1.0 {
                return v;
            }
        }
        Vec3::ZERO
    }

    /// Returns a point of length `1` uniformly distributed on the unit sphere's surface.
    pub fn on_unit_sphere(&mut self) -> Vec3 {
        let z = self.range(-1.0, 1.0);
        let a = self.range(0.0, Mathf::TAU);
        let r = (1.0 - z * z).max(0.0).sqrt();
        Vec3::new(r * a.cos(), r * a.sin(), z)
    }

    /// Returns a random 180-degree rotation as a unit quaternion with a uniformly distributed axis.
    pub fn rotation(&mut self) -> Quat {
        let a = self.range(0.0, Mathf::TAU);
        let z = self.range(-1.0, 1.0);
        let r = (1.0 - z * z).max(0.0).sqrt();
        Quat::new(r * a.cos(), r * a.sin(), z, 0.0)
    }

    /// Returns a rotation built from Euler angles uniformly sampled in `[min, max)` on each axis.
    pub fn rotation_in_range(&mut self, min: Vec3, max: Vec3) -> Quat {
        Quat::from_euler(Vec3::new(
            self.range(min.x, max.x),
            self.range(min.y, max.y),
            self.range(min.z, max.z),
        ))
    }

    /// Returns a random element from `items`, or `None` when the slice is empty.
    pub fn choose<'a, T>(&mut self, items: &'a [T]) -> Option<&'a T> {
        if items.is_empty() {
            None
        } else {
            Some(&items[self.index(items.len())])
        }
    }

    /// Shuffles `items` in place using the Fisher-Yates algorithm.
    pub fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            let j = self.index(i + 1);
            items.swap(i, j);
        }
    }

    /// Returns an opaque RGB color with uniformly random channels in `[0, 1)`.
    pub fn color(&mut self) -> super::Color {
        super::Color::rgb(self.next_f32(), self.next_f32(), self.next_f32())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deterministic_sequence() {
        let mut a = Rng::new(42);
        let mut b = Rng::new(42);
        for _ in 0..20 {
            assert_eq!(a.next_u64(), b.next_u64());
        }
        let mut z = Rng::new(0);
        assert_ne!(z.next_u64(), 0);
    }

    #[test]
    fn ranges_and_distributions() {
        let mut r = Rng::new(7);
        for _ in 0..1000 {
            let f = r.next_f32();
            assert!((0.0..1.0).contains(&f));
            let x = r.range(-2.0, 3.0);
            assert!((-2.0..3.0).contains(&x));
            let i = r.range_i32(-3, 5);
            assert!((-3..5).contains(&i));
            assert!(r.inside_unit_circle().magnitude() <= 1.0);
            assert!(r.inside_unit_sphere().magnitude() <= 1.0);
            assert!((r.on_unit_sphere().magnitude() - 1.0).abs() < 1e-4);
        }
        assert_eq!(r.range(5.0, 5.0), 5.0);
        assert_eq!(r.range_i32(4, 4), 4);
    }

    #[test]
    fn shuffle_and_choose() {
        let mut r = Rng::new(1);
        let mut v: Vec<i32> = (0..20).collect();
        r.shuffle(&mut v);
        v.sort();
        assert_eq!(v, (0..20).collect::<Vec<_>>());
        let empty: Vec<i32> = vec![];
        assert!(r.choose(&empty).is_none());
        assert!(r.choose(&[1, 2, 3]).is_some());
    }
}
