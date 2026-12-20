//! Frame clock and fixed-step accumulator, modelled after Unity's `Time`.

use serde::{Deserialize, Serialize};

/// Frame clock modelled after Unity's `Time`.
///
/// The engine advances it once per frame with [`Time::begin_frame`], then consumes fixed
/// steps with [`Time::next_fixed`].
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Time {
    /// Scaled delta time for the current frame in seconds.
    pub delta_time: f32,
    /// Unscaled, clamped frame delta in seconds.
    pub unscaled_delta_time: f32,
    /// Scaled time since startup.
    pub time: f32,
    /// Unscaled time since startup.
    pub unscaled_time: f32,
    /// Fixed timestep in seconds (default 0.02 s, 50 Hz).
    pub fixed_delta_time: f32,
    /// Total fixed steps simulated so far.
    pub fixed_time: f32,
    /// Multiplier applied to `delta_time` and accumulated `time`; negative or non-finite
    /// values are treated as zero.
    pub time_scale: f32,
    /// Number of frames started with [`Time::begin_frame`] since creation or the last reset.
    pub frame_count: u64,
    /// Upper clamp for a single frame's raw delta (spiral-of-death guard).
    pub maximum_delta_time: f32,
    /// Maximum fixed steps simulated per frame.
    pub max_fixed_steps: u32,
    /// Raw accumulated real time (unclamped) since startup.
    pub realtime_since_startup: f64,
    /// Fixed-step accumulator.
    pub fixed_accumulator: f32,
}

impl Default for Time {
    fn default() -> Self {
        Self {
            delta_time: 0.0,
            unscaled_delta_time: 0.0,
            time: 0.0,
            unscaled_time: 0.0,
            fixed_delta_time: 0.02,
            fixed_time: 0.0,
            time_scale: 1.0,
            frame_count: 0,
            maximum_delta_time: 0.333,
            max_fixed_steps: 8,
            realtime_since_startup: 0.0,
            fixed_accumulator: 0.0,
        }
    }
}

impl Time {
    /// Creates a clock with default settings (`fixed_delta_time` 0.02 s, `time_scale` 1.0).
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts a frame. Negative, NaN or infinite values are treated as zero.
    pub fn begin_frame(&mut self, raw_dt: f32) {
        let raw = if raw_dt.is_finite() && raw_dt > 0.0 {
            raw_dt
        } else {
            0.0
        };
        self.realtime_since_startup += raw as f64;
        let clamped = raw.min(self.maximum_delta_time);
        let scale = if self.time_scale.is_finite() {
            self.time_scale.max(0.0)
        } else {
            0.0
        };
        self.unscaled_delta_time = clamped;
        self.delta_time = clamped * scale;
        self.unscaled_time += clamped;
        self.time += self.delta_time;
        self.frame_count += 1;
        let fixed = self.fixed_delta_time.max(1e-5);
        let cap = fixed * self.max_fixed_steps.max(1) as f32;
        self.fixed_accumulator = (self.fixed_accumulator + self.delta_time).min(cap);
    }

    /// Consumes one fixed step when enough scaled time has accumulated.
    pub fn next_fixed(&mut self) -> Option<f32> {
        let fixed = self.fixed_delta_time.max(1e-5);
        if self.fixed_accumulator + 1e-6 >= fixed {
            self.fixed_accumulator = (self.fixed_accumulator - fixed).max(0.0);
            self.fixed_time += fixed;
            Some(fixed)
        } else {
            None
        }
    }

    /// Returns all counters and accumulators to their defaults, keeping the configured
    /// `fixed_delta_time`.
    pub fn reset(&mut self) {
        *self = Self {
            fixed_delta_time: self.fixed_delta_time,
            ..Self::default()
        };
    }
}
