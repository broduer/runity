//! Clip playback math and spatial mixing helpers.

use crate::core::Scene;
use crate::math::Vec3;

use crate::audio::clip::AudioClip;

use super::source::AudioListener;

#[derive(Clone, Copy, Debug)]
pub(crate) struct ListenerInfo {
    pub(crate) pos: Vec3,
    pub(crate) right: Vec3,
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

fn vec_to_array(value: Vec3) -> [f32; 3] {
    [value.x, value.y, value.z]
}

/// Finds the first active scene object with an [`AudioListener`] in scene walk order.
pub(crate) fn listener_from_scene(scene: &Scene) -> Option<ListenerInfo> {
    let mut listener = None;
    scene.walk(|entity, obj| {
        if listener.is_none() && scene.is_active(entity) && obj.has::<AudioListener>() {
            listener = Some(ListenerInfo {
                pos: scene.position(entity),
                right: scene.right(entity),
            });
        }
    });
    listener
}

/// Renders one channel of `clip` at `time_sec` without speaker-mask folding.
///
/// Mono clips copy to every output channel and wider clips clamp the output channel to the last
/// source channel. Used for output formats with more than two channels, where the shared
/// [`DownmixPlan`](::audio::DownmixPlan) does not define a fold.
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
///
/// Mono and stereo output fold source channels through the shared
/// [`DownmixPlan`](::audio::DownmixPlan) built from the clip's channel mask, matching the core
/// mixer. Wider output formats keep the clip's speaker order and clamp extra output channels
/// to the last source channel.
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
    let (left_gain, right_gain, center_gain) = ::audio::spatial_gains(
        params.volume,
        params.position.map(vec_to_array),
        params.spatial_blend,
        params.min_distance,
        params.max_distance,
        listener.map(|listener| {
            ::audio::SpatialListener::new(vec_to_array(listener.pos), vec_to_array(listener.right))
        }),
        out_channels,
    );

    let mut start = if start_time.is_finite() {
        start_time.max(0.0)
    } else {
        0.0
    };
    if params.looping && dur > 0.0 {
        start %= dur;
    }
    let src_channels = clip.channels.max(1) as usize;
    let downmix =
        (out_channels <= 2).then(|| ::audio::DownmixPlan::new(src_channels, clip.channel_mask));
    let mut frame = Vec::new();
    let mut finished = false;
    for n in 0..frames {
        let raw_t = start + n as f32 * pitch / sr;
        if !params.looping && raw_t >= dur {
            finished = true;
            break;
        }
        let t = if params.looping { raw_t % dur } else { raw_t };
        let base = n * out_channels;
        if let Some(plan) = downmix.as_ref() {
            let frame_pos = t * clip.sample_rate as f32;
            frame.clear();
            frame.extend((0..src_channels).map(|ch| clip.sample_linear_at_frame(frame_pos, ch)));
            for ch in 0..out_channels {
                let gain = match ch {
                    0 => left_gain,
                    1 => right_gain,
                    _ => center_gain,
                };
                if gain > 0.0 {
                    let s = plan.sample(&frame, ch, out_channels);
                    if let Some(slot) = buffer.get_mut(base + ch) {
                        *slot += s * gain;
                    }
                }
            }
        } else {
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
