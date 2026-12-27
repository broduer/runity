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
    pub(super) downmix: ::audio::DownmixOptions,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PlaybackKey {
    frames: usize,
    sample_rate: u32,
    channels: u16,
    channel_mask: u32,
    probe: [u32; 3],
    output_rate: u32,
    output_channels: u16,
}

fn clip_probe(clip: &AudioClip) -> [u32; 3] {
    fn probe(sample: Option<&f32>) -> u32 {
        match sample {
            Some(value) if value.is_finite() => value.clamp(-1.0, 1.0).to_bits(),
            _ => 0.0_f32.to_bits(),
        }
    }
    let channels = clip.channels.max(1) as usize;
    let len = clip.samples.len() - clip.samples.len() % channels;
    let samples = &clip.samples[..len];
    [
        probe(samples.first()),
        probe(samples.get(len / 2)),
        probe(samples.last()),
    ]
}

/// Persisted low-frequency filter and delay state for one rendered clip voice.
#[derive(Clone, Debug)]
pub(crate) struct DownmixVoiceState {
    key: PlaybackKey,
    options: ::audio::DownmixOptions,
    expected_time: f32,
    processor: ::audio::DownmixProcessor,
}

fn time_matches(expected: f32, actual: f32) -> bool {
    (expected - actual).abs() <= 1e-5 * (1.0 + expected.abs().max(actual.abs()))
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

/// Renders a clip into `buffer` (interleaved, `out_channels`) and returns
/// `(new_clip_time, finished)`. Spatial attenuation is linear between min and max distance,
/// with stereo panning based on the listener's right vector.
///
/// Mono and stereo output fold source channels through the shared
/// [`DownmixProcessor`](::audio::DownmixProcessor) built from the clip's channel mask, sample
/// rate and options, matching the core mixer including low-frequency filter and delay state.
/// The caller keeps the returned state per voice and passes it back on the next call; media,
/// options, output format or a playback time that does not match the expected position resets
/// the state. Wider output formats keep the clip's speaker order and ignore fold options,
/// clamping extra output channels to the last source channel. Source positions interpolate
/// between neighboring frames, wrapping to frame zero while looping and clamping to the last
/// frame otherwise, which matches the core mixer at fractional playback rates.
pub(super) fn render_clip_into(
    clip: &AudioClip,
    start_time: f32,
    params: &PlaybackParams,
    frames: usize,
    sample_rate: u32,
    out_channels: usize,
    listener: Option<ListenerInfo>,
    buffer: &mut [f32],
    state: &mut Option<DownmixVoiceState>,
) -> (f32, bool) {
    if clip.is_empty() || clip.sample_rate == 0 {
        *state = None;
        return (0.0, true);
    }
    if frames == 0 {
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
    let src_frames = clip.frames();
    let src_rate = clip.sample_rate as f64;
    let frames_f = src_frames as f64;
    let step = pitch as f64 * src_rate / sr as f64;
    let options = params.downmix.sanitized();
    let state_key = PlaybackKey {
        frames: src_frames,
        sample_rate: clip.sample_rate,
        channels: clip.channels,
        channel_mask: clip.channel_mask,
        probe: clip_probe(clip),
        output_rate: sample_rate.max(1),
        output_channels: out_channels as u16,
    };
    let mut processor = if out_channels <= 2 {
        let reusable = state.take().filter(|existing| {
            existing.key == state_key
                && existing.options == options
                && time_matches(existing.expected_time, start)
        });
        Some(match reusable {
            Some(existing) => existing.processor,
            None => ::audio::DownmixProcessor::new(
                clip.channel_mask,
                src_channels,
                sample_rate.max(1),
                params.downmix,
            ),
        })
    } else {
        *state = None;
        None
    };
    let mut frame = vec![0.0f32; src_channels];
    let mut folded = [0.0f32; 2];
    let mut cursor = start as f64 * src_rate;
    if params.looping {
        cursor = cursor.rem_euclid(frames_f);
    }
    let mut finished = false;
    for n in 0..frames {
        if params.looping {
            cursor = cursor.rem_euclid(frames_f);
        } else if cursor >= frames_f {
            finished = true;
            break;
        }
        let i0 = cursor.floor() as usize;
        let i1 = if params.looping {
            (i0 + 1) % src_frames
        } else {
            (i0 + 1).min(src_frames - 1)
        };
        let frac = (cursor - i0 as f64) as f32;
        for sc in 0..src_channels {
            let a = clip.samples[i0 * src_channels + sc];
            let b = clip.samples[i1 * src_channels + sc];
            frame[sc] = a + (b - a) * frac;
        }
        let base = n * out_channels;
        if let Some(proc) = processor.as_mut() {
            proc.fold_frame(&frame, out_channels, &mut folded);
        }
        let folding = processor.is_some();
        for ch in 0..out_channels {
            let gain = match ch {
                0 => left_gain,
                1 => right_gain,
                _ => center_gain,
            };
            if gain <= 0.0 {
                continue;
            }
            let sample = if folding {
                folded[ch.min(1)]
            } else if src_channels == 1 {
                frame[0]
            } else {
                frame[ch.min(src_channels - 1)]
            };
            if let Some(slot) = buffer.get_mut(base + ch) {
                *slot += sample * gain;
            }
        }
        cursor += step;
    }
    let new_time = start + frames as f32 * pitch / sr;
    let finished = finished || (!params.looping && new_time >= dur - 1e-6);
    let new_time = if params.looping {
        new_time % dur
    } else {
        new_time
    };
    if !finished && out_channels <= 2 {
        if let Some(processor) = processor.take() {
            *state = Some(DownmixVoiceState {
                key: state_key,
                options,
                expected_time: new_time,
                processor,
            });
        }
    }
    (new_time, finished)
}
