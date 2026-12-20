//! Scalar animation curves.

use serde::{Deserialize, Serialize};

/// Tangent style used to interpolate from a keyframe to the next one.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TangentMode {
    /// Straight line between the key and the next key.
    #[default]
    Linear,
    /// Smoothstep ease between the key and the next key (flat tangents at both ends).
    Smooth,
    /// Hold the key value until the next key.
    Constant,
}

/// One scalar keyframe.
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Keyframe {
    /// Key time in seconds.
    pub time: f32,
    /// Curve value at this key.
    pub value: f32,
    /// Interpolation mode for the segment that starts at this key.
    pub tangent_mode: TangentMode,
}

impl Keyframe {
    /// Creates a keyframe at `time` seconds with `value` and the given interpolation mode.
    pub fn new(time: f32, value: f32, tangent_mode: TangentMode) -> Self {
        Self {
            time,
            value,
            tangent_mode,
        }
    }

    /// Creates a keyframe that interpolates linearly to the next key.
    pub fn linear(time: f32, value: f32) -> Self {
        Self::new(time, value, TangentMode::Linear)
    }

    /// Creates a keyframe that eases with smoothstep to the next key.
    pub fn smooth(time: f32, value: f32) -> Self {
        Self::new(time, value, TangentMode::Smooth)
    }

    /// Creates a keyframe that holds its value until the next key.
    pub fn constant(time: f32, value: f32) -> Self {
        Self::new(time, value, TangentMode::Constant)
    }
}

/// A piecewise scalar curve sorted by key time.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AnimationCurve {
    keys: Vec<Keyframe>,
}

impl AnimationCurve {
    /// Creates an empty curve, which evaluates to `0.0`.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a curve with one key at time `0.0` that always evaluates to `value`.
    pub fn constant(value: f32) -> Self {
        Self {
            keys: vec![Keyframe::linear(0.0, value)],
        }
    }

    /// Builds a curve from keys, dropping non-finite entries and sorting by time.
    pub fn from_keys(keys: Vec<Keyframe>) -> Self {
        let mut curve = Self { keys: Vec::new() };
        for key in keys {
            curve.add_key(key.time, key.value, key.tangent_mode);
        }
        curve
    }

    /// Keys in ascending time order.
    pub fn keys(&self) -> &[Keyframe] {
        &self.keys
    }

    /// Number of keys.
    pub fn len(&self) -> usize {
        self.keys.len()
    }

    /// True when the curve has no keys.
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    /// Inserts or replaces a key at `time`. Non-finite inputs are ignored.
    pub fn add_key(&mut self, time: f32, value: f32, mode: TangentMode) {
        if !time.is_finite() || !value.is_finite() {
            return;
        }
        if let Some(existing) = self.keys.iter_mut().find(|k| (k.time - time).abs() < 1e-6) {
            existing.time = time;
            existing.value = value;
            existing.tangent_mode = mode;
        } else {
            self.keys.push(Keyframe::new(time, value, mode));
        }
        self.keys.sort_by(|a, b| {
            a.time
                .partial_cmp(&b.time)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
    }

    /// Removes all keys.
    pub fn clear(&mut self) {
        self.keys.clear();
    }

    /// Time of the last key (0 for an empty curve).
    pub fn length(&self) -> f32 {
        self.keys.last().map(|k| k.time.max(0.0)).unwrap_or(0.0)
    }

    /// Evaluates the curve at `time`, clamping outside the key range.
    pub fn evaluate(&self, time: f32) -> f32 {
        if !time.is_finite() {
            return self.keys.first().map(|k| k.value).unwrap_or(0.0);
        }
        if self.keys.is_empty() {
            return 0.0;
        }
        let first = self.keys[0];
        if time <= first.time {
            return first.value;
        }
        let last = *self.keys.last().unwrap();
        if time >= last.time {
            return last.value;
        }
        for pair in self.keys.windows(2) {
            let a = pair[0];
            let b = pair[1];
            if time >= a.time && time <= b.time {
                let span = b.time - a.time;
                if span <= 1e-9 {
                    return b.value;
                }
                let t = ((time - a.time) / span).clamp(0.0, 1.0);
                return match a.tangent_mode {
                    TangentMode::Constant => a.value,
                    TangentMode::Linear => a.value + (b.value - a.value) * t,
                    TangentMode::Smooth => {
                        let s = t * t * (3.0 - 2.0 * t);
                        a.value + (b.value - a.value) * s
                    }
                };
            }
        }
        last.value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linear_and_constant_evaluation() {
        let curve = AnimationCurve::from_keys(vec![
            Keyframe::linear(0.0, 0.0),
            Keyframe::constant(1.0, 10.0),
            Keyframe::linear(2.0, 20.0),
        ]);
        assert!((curve.evaluate(0.5) - 5.0).abs() < 1e-5);
        assert!((curve.evaluate(1.0) - 10.0).abs() < 1e-5);
        // Constant segment from key at 1.0 holds 10 until 2.0.
        assert!((curve.evaluate(1.5) - 10.0).abs() < 1e-5);
        assert!((curve.evaluate(2.0) - 20.0).abs() < 1e-5);
        assert_eq!(curve.length(), 2.0);
    }

    #[test]
    fn smooth_tangent_eases_and_clamps_outside() {
        let curve =
            AnimationCurve::from_keys(vec![Keyframe::smooth(1.0, 2.0), Keyframe::smooth(3.0, 6.0)]);
        // Smoothstep at t=0.25 gives 1/16 of the delta + start.
        let expected = 2.0 + 4.0 * (0.25_f32 * 0.25 * (3.0 - 0.5));
        assert!(
            (curve.evaluate(1.5) - expected).abs() < 1e-4,
            "{}",
            curve.evaluate(1.5)
        );
        assert_eq!(curve.evaluate(-100.0), 2.0);
        assert_eq!(curve.evaluate(100.0), 6.0);
        assert_eq!(curve.evaluate(f32::NAN), 2.0);
    }

    #[test]
    fn add_key_keeps_sorted_and_replaces_same_time() {
        let mut curve = AnimationCurve::new();
        curve.add_key(2.0, 4.0, TangentMode::Linear);
        curve.add_key(0.0, 1.0, TangentMode::Linear);
        curve.add_key(1.0, 2.0, TangentMode::Linear);
        curve.add_key(1.0, 3.0, TangentMode::Smooth);
        curve.add_key(f32::NAN, 5.0, TangentMode::Linear);
        let times: Vec<f32> = curve.keys().iter().map(|k| k.time).collect();
        assert_eq!(times, vec![0.0, 1.0, 2.0]);
        assert_eq!(curve.evaluate(1.0), 3.0);
        assert_eq!(curve.len(), 3);
        let empty = AnimationCurve::new();
        assert_eq!(empty.evaluate(0.5), 0.0);
        assert_eq!(empty.length(), 0.0);
    }
}
