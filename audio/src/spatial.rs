//! Spatial listener settings and gain math for the offline mixer.

use crate::mask::{speaker_side, SpeakerSide};
use crate::source::normalize_spatial;

/// Listener position and facing used for spatial mixing.
///
/// `position` and `right` are in the same world units as
/// [`AudioSource::position`](crate::AudioSource::position). `right`
/// points along the listener's right axis. It does not need to be unit length: the mixer
/// normalizes finite non-zero vectors before computing stereo panning.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpatialListener {
    /// World-space position of the listener.
    pub position: [f32; 3],
    /// World-space direction pointing to the listener's right.
    pub right: [f32; 3],
}

impl Default for SpatialListener {
    fn default() -> Self {
        Self {
            position: [0.0; 3],
            right: [1.0, 0.0, 0.0],
        }
    }
}

impl SpatialListener {
    /// Creates a listener at `position` with `right` as its right direction.
    pub const fn new(position: [f32; 3], right: [f32; 3]) -> Self {
        Self { position, right }
    }
}

/// Computes `(left, right, center)` linear gains for one voice.
///
/// Stereo output uses `left` for channel 0 and `right` for channel 1. Mono output uses
/// `center`, which includes attenuation but no panning. Finite `volume` clamps to
/// `0.0..=8.0` and non-finite volume becomes `0.0`. Finite `spatial_blend` clamps to
/// `0.0..=1.0` and non-finite values become `0.0`. Finite `min_distance` clamps to
/// non-negative values and non-finite values become `1.0`. Finite `max_distance` is raised to
/// at least `min_distance + 1e-4`, and non-finite values become `500.0` before the same span
/// rule applies.
///
/// Distance attenuation falls linearly from full volume at `min_distance` to silence at
/// `max_distance`; `spatial_blend` mixes that result with the 2D gain. Panning projects the
/// direction to `position` onto the listener's normalized right axis and clamps it to
/// `-1.0..=1.0` before applying up to `0.5` gain reduction on the opposite channel. A
/// missing listener or position, a zero blend, or a zero right vector keeps the voice
/// centered.
pub fn spatial_gains(
    volume: f32,
    position: Option<[f32; 3]>,
    spatial_blend: f32,
    min_distance: f32,
    max_distance: f32,
    listener: Option<SpatialListener>,
    output_channels: usize,
) -> (f32, f32, f32) {
    let volume = if volume.is_finite() {
        volume.clamp(0.0, 8.0)
    } else {
        0.0
    };
    let (blend, min_distance, max_distance) =
        normalize_spatial(spatial_blend, min_distance, max_distance);
    let mut spatial_gain = 1.0_f32;
    let mut pan = 0.0_f32;
    if let (Some(listener), Some(position)) = (listener, position) {
        if blend > 0.0 {
            let delta = [
                position[0] - listener.position[0],
                position[1] - listener.position[1],
                position[2] - listener.position[2],
            ];
            let dist = (delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2]).sqrt();
            let atten = if !dist.is_finite() || dist <= min_distance {
                1.0
            } else if dist >= max_distance {
                0.0
            } else {
                1.0 - (dist - min_distance) / (max_distance - min_distance)
            };
            spatial_gain = 1.0 + (atten - 1.0) * blend;
            if output_channels >= 2 && dist > 1e-5 && dist.is_finite() {
                let dir = [delta[0] / dist, delta[1] / dist, delta[2] / dist];
                let right = normalized_right(listener.right);
                pan = (dir[0] * right[0] + dir[1] * right[1] + dir[2] * right[2]).clamp(-1.0, 1.0)
                    * blend;
            }
        }
    }
    let left_gain = volume * spatial_gain * (1.0 - 0.5 * pan).max(0.0);
    let right_gain = volume * spatial_gain * (1.0 + 0.5 * pan).max(0.0);
    let center_gain = volume * spatial_gain;
    (left_gain, right_gain, center_gain)
}

/// Computes per-lane spatial gains for up to 32 output lanes.
///
/// Mono output uses the center gain (attenuation without panning). Stereo output uses the
/// left gain for lane 0 and the right gain for lane 1. Wider output with a valid non-zero
/// `channel_mask` routes each lane by its WAVE speaker bit: left-side speakers use the left
/// gain, right-side speakers use the right gain, center speakers use the center gain, and the
/// low-frequency speaker uses the center gain (attenuation without panning). A zero or invalid
/// mask, lanes without a speaker bit, and output widths above 32 fall back to left gain on
/// lane 0, right gain on lane 1 and center gain on every other lane. The input rules match
/// [`spatial_gains`].
#[allow(clippy::too_many_arguments)]
pub fn spatial_lane_gains(
    volume: f32,
    position: Option<[f32; 3]>,
    spatial_blend: f32,
    min_distance: f32,
    max_distance: f32,
    listener: Option<SpatialListener>,
    output_channels: usize,
    channel_mask: u32,
) -> [f32; 32] {
    let (left_gain, right_gain, center_gain) = spatial_gains(
        volume,
        position,
        spatial_blend,
        min_distance,
        max_distance,
        listener,
        output_channels,
    );
    let mut gains = [center_gain; 32];
    let masked = output_channels > 2
        && output_channels <= 18
        && channel_mask != 0
        && crate::mask::is_valid_channel_mask(channel_mask, output_channels as u16);
    if masked {
        let mut lane = 0usize;
        for bit in 0..18u32 {
            if channel_mask & (1 << bit) == 0 {
                continue;
            }
            if lane < gains.len() {
                gains[lane] = match speaker_side(bit) {
                    Some(SpeakerSide::Left) => left_gain,
                    Some(SpeakerSide::Right) => right_gain,
                    _ => center_gain,
                };
            }
            lane += 1;
        }
    } else if output_channels >= 2 {
        gains[0] = left_gain;
        gains[1] = right_gain;
    } else {
        gains[0] = center_gain;
    }
    gains
}

fn normalized_right(right: [f32; 3]) -> [f32; 3] {
    let len_sq = right[0] * right[0] + right[1] * right[1] + right[2] * right[2];
    if len_sq.is_finite() && len_sq > 1e-12 {
        let inv = 1.0 / len_sq.sqrt();
        [right[0] * inv, right[1] * inv, right[2] * inv]
    } else {
        [0.0; 3]
    }
}
