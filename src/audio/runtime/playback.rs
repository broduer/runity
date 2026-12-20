//! Clip playback math and spatial mixing helpers.

use crate::math::Vec3;

use crate::audio::clip::AudioClip;

#[derive(Clone, Copy, Debug)]
pub(super) struct ListenerInfo {
    pub(super) pos: Vec3,
    pub(super) right: Vec3,
}

pub(super) struct PlaybackParams {
    pub(super) volume: f32,
    pub(super) pitch: f32,
    pub(super) looping: bool,
    pub(super) position: Option<Vec3>,
    pub(super) spatial_blend: f32,
    pub(super) min_distance: f32,
    pub(super) max_distance: f32,
}

fn finite_or(v: f32, fallback: f32) -> f32 {
    if v.is_finite() {
        v
    } else {
        fallback
    }
}

fn channel_sample(clip: &AudioClip, time_sec: f32, out_channel: usize, out_channels: usize) -> f32 {
    if clip.sample_rate == 0 || clip.frames() == 0 || !time_sec.is_finite() {
        return 0.0;
    }
    let frame_pos = time_sec * clip.sample_rate as f32;
    let src_ch = clip.channels.max(1) as usize;
    if src_ch == 1 {
        return clip.sample_linear_at_frame(frame_pos, 0);
    }
    if out_channels <= 1 {
        let mut sum = 0.0;
        for ch in 0..src_ch {
            sum += clip.sample_linear_at_frame(frame_pos, ch);
        }
        sum / src_ch as f32
    } else {
        clip.sample_linear_at_frame(frame_pos, out_channel.min(src_ch - 1))
    }
}

/// Renders a clip into `buffer` (interleaved, `out_channels`) and returns
/// `(new_clip_time, finished)`. Spatial attenuation is linear between min and max distance,
/// with stereo panning based on the listener's right vector.
pub(super) fn render_clip_into(
    clip: &AudioClip,
    start_time: f32,
    params: &PlaybackParams,
    frames: usize,
    sample_rate: u32,
    out_channels: usize,
    listener: Option<ListenerInfo>,
    buffer: &mut [f32],
) -> (f32, bool) {
    if clip.is_empty() || frames == 0 {
        return (0.0, true);
    }
    let sr = sample_rate.max(1) as f32;
    let dur = clip.duration();
    let pitch = if params.pitch.is_finite() && params.pitch > 0.001 {
        params.pitch.clamp(0.01, 16.0)
    } else {
        1.0
    };
    let volume = if params.volume.is_finite() {
        params.volume.clamp(0.0, 8.0)
    } else {
        0.0
    };
    let blend = if params.spatial_blend.is_finite() {
        params.spatial_blend.clamp(0.0, 1.0)
    } else {
        0.0
    };

    let mut spatial_gain = 1.0_f32;
    let mut pan = 0.0_f32;
    if let (Some(listener), Some(pos)) = (listener, params.position) {
        if blend > 0.0 {
            let delta = pos - listener.pos;
            let dist = delta.magnitude();
            let min_d = finite_or(params.min_distance, 1.0).max(0.0);
            let max_d = finite_or(params.max_distance, 500.0).max(min_d + 1e-4);
            let atten = if !dist.is_finite() || dist <= min_d {
                1.0
            } else if dist >= max_d {
                0.0
            } else {
                1.0 - (dist - min_d) / (max_d - min_d)
            };
            spatial_gain = 1.0 + (atten - 1.0) * blend;
            if out_channels >= 2 && dist > 1e-5 && dist.is_finite() {
                let dir = delta / dist;
                pan = (dir.dot(listener.right).clamp(-1.0, 1.0)) * blend;
            }
        }
    }
    let left_gain = volume * spatial_gain * (1.0 - 0.5 * pan).max(0.0);
    let right_gain = volume * spatial_gain * (1.0 + 0.5 * pan).max(0.0);
    let center_gain = volume * spatial_gain;

    let mut start = if start_time.is_finite() {
        start_time.max(0.0)
    } else {
        0.0
    };
    if params.looping && dur > 0.0 {
        start %= dur;
    }
    let mut finished = false;
    for n in 0..frames {
        let raw_t = start + n as f32 * pitch / sr;
        if !params.looping && raw_t >= dur {
            finished = true;
            break;
        }
        let t = if params.looping { raw_t % dur } else { raw_t };
        let base = n * out_channels;
        for ch in 0..out_channels {
            let gain = match ch {
                0 => left_gain,
                1 => right_gain,
                _ => center_gain,
            };
            if gain > 0.0 {
                let s = channel_sample(clip, t, ch, out_channels);
                if let Some(slot) = buffer.get_mut(base + ch) {
                    *slot += s * gain;
                }
            }
        }
    }
    let new_time = start + frames as f32 * pitch / sr;
    let finished = finished || (!params.looping && new_time >= dur - 1e-6);
    let new_time = if params.looping {
        new_time % dur
    } else {
        new_time
    };
    (new_time, finished)
}
