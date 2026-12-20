//! Tests for clips, mixer effects, spatial playback and offline rendering.

use super::*;
use crate::audio::clip::AudioClip;
use crate::audio::mixer::{db_to_linear, linear_to_db, AudioMixer, BusEffect};
use crate::core::Scene;
use crate::math::Vec3;

mod clips;
mod engine;
mod mixer;
mod sources;

fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0_f32, |m, s| m.max(s.abs()))
}

fn rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
}
