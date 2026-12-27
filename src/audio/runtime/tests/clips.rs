//! Audio runtime tests.

use super::*;
use crate::audio::{
    mix_clips, mix_clips_to, mix_clips_to_with_options, mix_clips_with_options, CrossoverFilter,
    DownmixOptions, WavEncoding,
};

#[test]
fn tone_generators_have_expected_bounds_and_shape() {
    let sine = AudioClip::sine("s", 440.0, 0.5, 44_100, 0.8);
    assert_eq!(sine.frames(), 22_050);
    assert!((sine.duration() - 0.5).abs() < 1e-4);
    assert!(peak(&sine.samples) <= 0.8 + 1e-5);
    assert!(peak(&sine.samples) > 0.79);
    assert!(sine.sample(0, 0).abs() < 1e-5);
    // Quarter period at 440 Hz is ~0.568 ms.
    let quarter = ((0.25_f32 / 440.0) * 44_100.0).round() as usize;
    assert!(
        (sine.sample(quarter, 0) - 0.8).abs() < 0.01,
        "quarter-period sample {}",
        sine.sample(quarter, 0)
    );

    let square = AudioClip::square("q", 100.0, 0.05, 10_000, 0.5);
    assert!(square.samples.iter().all(|s| (s.abs() - 0.5).abs() < 1e-4));
    let saw = AudioClip::saw("w", 100.0, 0.05, 10_000, 1.0);
    assert!(saw.sample(0, 0) < -0.9);
    let tri = AudioClip::triangle("t", 100.0, 0.05, 10_000, 1.0);
    assert!(tri.sample(0, 0).abs() < 0.01);
    let noise_a = AudioClip::noise("n", 0.1, 8_000, 0.5, 7);
    let noise_b = AudioClip::noise("n", 0.1, 8_000, 0.5, 7);
    assert_eq!(
        noise_a.samples, noise_b.samples,
        "noise must be deterministic"
    );
    assert!(noise_a.samples.iter().any(|s| s.abs() > 0.1));
    assert!(peak(&noise_a.samples) <= 0.5 + 1e-5);
    // Degenerate inputs are safe.
    assert!(AudioClip::sine("x", f32::NAN, -1.0, 44_100, 1.0).is_empty());
    assert!(AudioClip::sine("x", 440.0, 0.1, 0, 1.0).is_empty());
}

#[test]
fn adsr_quiet_at_edges_and_sustains() {
    let note = AudioClip::square("note", 200.0, 1.0, 10_000, 1.0).with_adsr(0.1, 0.1, 0.5, 0.2);
    assert!(note.sample(0, 0).abs() < 0.05, "starts near zero");
    assert!(
        (note.sample(1000, 0).abs() - 1.0).abs() < 0.05,
        "peak after attack"
    );
    assert!(
        (note.sample(5000, 0).abs() - 0.5).abs() < 0.05,
        "sustain level"
    );
    assert!(note.sample(9000, 0).abs() < 0.3, "release fades out");
    assert!(
        note.sample(9800, 0).abs() < 0.1,
        "release nearly silent at the end"
    );
    assert!(note.sample(note.frames() - 1, 0).abs() < 0.05);
    // Monotonic-ish sanity: envelope never exceeds 1.
    assert!(note.samples.iter().all(|s| s.abs() <= 1.0 + 1e-6));
}

#[test]
fn wav_round_trip_and_malformed_rejection() {
    let clip = AudioClip::sine("tone", 330.0, 0.25, 22_050, 0.6);
    let bytes = clip.to_wav_bytes().unwrap();
    assert_eq!(&bytes[0..4], b"RIFF");
    assert_eq!(&bytes[8..12], b"WAVE");
    let decoded = AudioClip::from_wav_bytes(&bytes).unwrap();
    assert_eq!(decoded.sample_rate, 22_050);
    assert_eq!(decoded.channels, 1);
    assert_eq!(decoded.frames(), clip.frames());
    let max_err = clip
        .samples
        .iter()
        .zip(decoded.samples.iter())
        .map(|(a, b)| (a - b).abs())
        .fold(0.0_f32, f32::max);
    assert!(max_err < 1e-3, "16-bit quantization error {max_err}");

    let stereo = ImageHelper::stereo_clip();
    let bytes = stereo.to_wav_bytes().unwrap();
    let decoded = AudioClip::from_wav_bytes(&bytes).unwrap();
    assert_eq!(decoded.channels, 2);
    assert_eq!(decoded.frames(), 100);
    assert!((decoded.sample(10, 1) - 0.5).abs() < 1e-3);

    // Missing header, truncated data, bad fmt, unsupported encoding, zero channels.
    assert!(AudioClip::from_wav_bytes(b"nope").is_err());
    assert!(AudioClip::from_wav_bytes(&bytes[..20]).is_err());
    let mut bad = bytes.clone();
    bad.truncate(bad.len() - 3);
    assert!(AudioClip::from_wav_bytes(&bad).is_err());
    let mut bad_chan = AudioClip::from_wav_bytes(&bytes).unwrap();
    bad_chan.channels = 0;
    assert!(bad_chan.to_wav_bytes().is_err());
    let mut empty_rate = AudioClip::sine("z", 100.0, 0.01, 8000, 0.1);
    empty_rate.sample_rate = 0;
    assert!(empty_rate.to_wav_bytes().is_err());

    // Extra non-audio chunks (e.g. LIST) before data are skipped and odd sizes padded.
    let mut with_list = Vec::new();
    with_list.extend_from_slice(b"RIFF");
    with_list.extend_from_slice(&0u32.to_le_bytes());
    with_list.extend_from_slice(b"WAVE");
    with_list.extend_from_slice(b"LIST");
    with_list.extend_from_slice(&3u32.to_le_bytes());
    with_list.extend_from_slice(b"abc\0");
    // Reuse the fmt+data payload of the valid mono file.
    with_list.extend_from_slice(&bytes[12..]);
    let riff_size = (with_list.len() - 8) as u32;
    with_list[4..8].copy_from_slice(&riff_size.to_le_bytes());
    let decoded = AudioClip::from_wav_bytes(&with_list).unwrap();
    assert_eq!(decoded.frames(), stereo.frames());
}

#[test]
fn wav_loader_reads_extensible_channel_mask() {
    fn extensible_wav(mask: u32) -> Vec<u8> {
        let mut fmt = Vec::new();
        fmt.extend_from_slice(&0xFFFEu16.to_le_bytes());
        fmt.extend_from_slice(&3u16.to_le_bytes()); // FL, FR, LFE
        fmt.extend_from_slice(&8_000u32.to_le_bytes());
        fmt.extend_from_slice(&(8_000u32 * 12).to_le_bytes());
        fmt.extend_from_slice(&12u16.to_le_bytes());
        fmt.extend_from_slice(&32u16.to_le_bytes());
        fmt.extend_from_slice(&22u16.to_le_bytes());
        fmt.extend_from_slice(&32u16.to_le_bytes());
        fmt.extend_from_slice(&mask.to_le_bytes());
        fmt.extend_from_slice(&3u32.to_le_bytes());
        fmt.extend_from_slice(&[
            0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71,
        ]);
        let data = [0.5f32, -0.25, 0.9].map(f32::to_le_bytes).concat();
        let mut chunk_body = Vec::new();
        chunk_body.extend_from_slice(b"fmt ");
        chunk_body.extend_from_slice(&(fmt.len() as u32).to_le_bytes());
        chunk_body.extend_from_slice(&fmt);
        chunk_body.extend_from_slice(b"data");
        chunk_body.extend_from_slice(&(data.len() as u32).to_le_bytes());
        chunk_body.extend_from_slice(&data);
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&((4 + chunk_body.len()) as u32).to_le_bytes());
        bytes.extend_from_slice(b"WAVE");
        bytes.extend_from_slice(&chunk_body);
        bytes
    }

    let clip = AudioClip::from_wav_bytes(&extensible_wav(0xB)).unwrap();
    assert_eq!(clip.channels, 3);
    assert_eq!(clip.channel_mask, 0xB);
    assert_eq!(clip.to_core().channel_mask(), Some(0xB));

    // Invalid masks (wrong bit count or reserved bits) load as unspecified.
    assert_eq!(
        AudioClip::from_wav_bytes(&extensible_wav(0x3))
            .unwrap()
            .channel_mask,
        0
    );
    assert_eq!(
        AudioClip::from_wav_bytes(&extensible_wav(0x8000_0000))
            .unwrap()
            .channel_mask,
        0
    );

    let masked = AudioClip::new("masked", 8_000, 3, vec![0.5, -0.25, 0.9]).with_channel_mask(0xB);
    assert_eq!(masked.channel_mask, 0xB);
    assert_eq!(masked.with_channel_mask(0xF).channel_mask, 0);
}

#[test]
fn clip_channel_mask_round_trips_serde_and_old_json_defaults_to_zero() {
    let clip = AudioClip::new("masked", 8_000, 3, vec![0.25, -0.5, 0.9]).with_channel_mask(0xB);
    let json = serde_json::to_string(&clip).unwrap();
    let back: AudioClip = serde_json::from_str(&json).unwrap();
    assert_eq!(back.channel_mask, 0xB);
    assert_eq!(back.channels, 3);
    assert_eq!(back.frames(), 1);

    // Scenes saved before the field existed load with an unspecified layout.
    let mut value: serde_json::Value = serde_json::from_str(&json).unwrap();
    value.as_object_mut().unwrap().remove("channel_mask");
    let legacy: AudioClip = serde_json::from_value(value).unwrap();
    assert_eq!(legacy.channel_mask, 0);
    assert_eq!(legacy.samples, clip.samples);
}

struct ImageHelper;
impl ImageHelper {
    fn stereo_clip() -> AudioClip {
        let mut samples = Vec::new();
        for i in 0..100 {
            samples.push(i as f32 / 200.0);
            samples.push(if i % 2 == 0 { 0.5 } else { -0.25 });
        }
        AudioClip::new("stereo", 8_000, 2, samples)
    }
}

#[test]
fn mix_sums_clips_in_time() {
    let a = AudioClip::sine("a", 100.0, 0.1, 8_000, 0.3);
    let b = AudioClip::sine("b", 100.0, 0.2, 8_000, 0.3);
    let mixed = a.mix(&b);
    assert_eq!(mixed.frames(), b.frames());
    assert_eq!(mixed.sample_rate, 8_000);
    // In the first half both clips add; in the second half only b remains.
    let half = a.frames() / 2;
    assert!(
        peak(&mixed.samples[..half]) > 0.4,
        "overlap region should be louder"
    );
    let first_half_peak = peak(&a.samples) + peak(&b.samples[..a.frames()]);
    assert!(peak(&mixed.samples) <= first_half_peak + 1e-4);
    // Mixing a mono and stereo clip produces stereo with mono duplicated.
    let stereo = ImageHelper::stereo_clip();
    let combined = AudioClip::from_mono("m", 8_000, vec![0.25; 100]).mix(&stereo);
    assert_eq!(combined.channels, 2);
    assert!((combined.sample(10, 0) - (0.05 + 0.25)).abs() < 1e-3);
    assert!((combined.sample(11, 1) - (-0.25 + 0.25)).abs() < 1e-3);
}

#[test]
fn mix_clips_folds_masked_stereo_and_keeps_mask_metadata() {
    // A single masked multichannel clip keeps its channel count and mask.
    let front = AudioClip::new("front", 8_000, 3, vec![0.25, -0.5, 0.9]).with_channel_mask(0xB);
    let mixed = mix_clips(&[front]);
    assert_eq!(mixed.channels, 3);
    assert_eq!(mixed.channel_mask, 0xB);
    assert_eq!(mixed.frames(), 1);

    // A masked stereo clip with a non-front layout folds to stereo and clears the mask so the
    // result is not mislabeled (FC + LFE becomes equal left/right, LFE dropped).
    let center_lfe = AudioClip::new("center-lfe", 8_000, 2, vec![0.5, 0.9]).with_channel_mask(0xC);
    let folded = mix_clips(&[center_lfe.clone()]);
    assert_eq!(folded.channels, 2);
    assert_eq!(folded.channel_mask, 0);
    assert!((folded.sample(0, 0) - 0.5).abs() < 1e-4);
    assert!((folded.sample(0, 1) - 0.5).abs() < 1e-4);

    // The core mixer produces the same stereo fold for the original masked clip.
    let mut source = crate::audio::CoreAudioSource::new(center_lfe.to_core());
    source.play();
    let mut mixer = crate::audio::CoreAudioMixer::new(8_000, 2);
    let output = mixer.mix(std::slice::from_mut(&mut source), 1);
    assert!((output[0] - 0.5).abs() < 1e-4);
    assert!((output[1] - 0.5).abs() < 1e-4);

    // Standard stereo masks survive a mono and stereo mix; mixed masks clear.
    let stereo = AudioClip::new("stereo", 8_000, 2, vec![0.25, -0.25]).with_channel_mask(0x3);
    let mono = AudioClip::from_mono("mono", 8_000, vec![0.1]);
    let mixed = mix_clips(&[mono, stereo.clone()]);
    assert_eq!(mixed.channels, 2);
    assert_eq!(mixed.channel_mask, 0x3);
    assert!((mixed.sample(0, 0) - 0.35).abs() < 1e-4);
    assert!((mixed.sample(0, 1) - -0.15).abs() < 1e-4);
    let plain = AudioClip::new("plain", 8_000, 2, vec![0.0, 0.0]);
    assert_eq!(mix_clips(&[plain, stereo]).channel_mask, 0);

    // A mono-only mix keeps a consistent mono mask.
    let center = AudioClip::from_mono("center", 8_000, vec![0.5]).with_channel_mask(0x4);
    let mono_mix = mix_clips(&[center]);
    assert_eq!(mono_mix.channels, 1);
    assert_eq!(mono_mix.channel_mask, 0x4);
    assert!((mono_mix.sample(0, 0) - 0.5).abs() < 1e-4);
}

#[test]
fn mix_clips_maps_speaker_layouts_and_validates_widest_mask() {
    let surround = AudioClip::new("surround", 8_000, 6, vec![0.1, 0.2, 0.3, 0.9, 0.4, 0.5])
        .with_channel_mask(0x3F);
    // Mono duplicates to every channel; the widest clip's 5.1 mask is kept.
    let mono = AudioClip::from_mono("mono", 8_000, vec![0.05]);
    let mixed = mix_clips(&[surround.clone(), mono]);
    assert_eq!(mixed.channels, 6);
    assert_eq!(mixed.channel_mask, 0x3F);
    for (ch, expected) in [0.15, 0.25, 0.35, 0.95, 0.45, 0.55].iter().enumerate() {
        assert!(
            (mixed.sample(0, ch) - expected).abs() < 1e-4,
            "channel {ch}"
        );
    }

    // Masked 2.1 (FL, FR, LFE) maps into the front left/right and LFE lanes.
    let front = AudioClip::new("front", 8_000, 3, vec![0.25, -0.5, 0.9]).with_channel_mask(0xB);
    let silent = AudioClip::new("silent", 8_000, 6, vec![0.0; 6]).with_channel_mask(0x3F);
    let mapped = mix_clips(&[silent.clone(), front]);
    assert_eq!(mapped.channel_mask, 0x3F);
    for (ch, expected) in [0.25, -0.5, 0.0, 0.9, 0.0, 0.0].iter().enumerate() {
        assert!(
            (mapped.sample(0, ch) - expected).abs() < 1e-4,
            "channel {ch}"
        );
    }

    // Masked stereo (FL, FR) maps into the front left/right lanes, not clamped onto FL.
    let stereo = AudioClip::new("stereo", 8_000, 2, vec![0.2, -0.2]).with_channel_mask(0x3);
    let mapped = mix_clips(&[silent.clone(), stereo]);
    for (ch, expected) in [0.2, -0.2, 0.0, 0.0, 0.0, 0.0].iter().enumerate() {
        assert!(
            (mapped.sample(0, ch) - expected).abs() < 1e-4,
            "channel {ch}"
        );
    }

    // Quad (FL, FR, BL, BR) maps back left/right into lanes 4/5.
    let quad = AudioClip::new("quad", 8_000, 4, vec![0.1, 0.2, 0.3, 0.4]).with_channel_mask(0x33);
    let mapped = mix_clips(&[silent.clone(), quad]);
    for (ch, expected) in [0.1, 0.2, 0.0, 0.0, 0.3, 0.4].iter().enumerate() {
        assert!(
            (mapped.sample(0, ch) - expected).abs() < 1e-4,
            "channel {ch}"
        );
    }

    // Without matching masks, narrower stereo clips clamp to the last source channel as before.
    let plain_stereo = AudioClip::new("plain", 8_000, 2, vec![0.2, -0.2]);
    let clamped = mix_clips(&[silent.clone(), plain_stereo]);
    assert_eq!(clamped.channel_mask, 0x3F);
    for (ch, expected) in [0.2, -0.2, -0.2, -0.2, -0.2, -0.2].iter().enumerate() {
        assert!(
            (clamped.sample(0, ch) - expected).abs() < 1e-4,
            "channel {ch}"
        );
    }

    // Conflicting or missing masks on the widest clips clear the result mask.
    let side = AudioClip::new("side", 8_000, 6, vec![0.1; 6]).with_channel_mask(0x60F);
    assert_eq!(mix_clips(&[surround.clone(), side]).channel_mask, 0);
    let plain = AudioClip::new("plain", 8_000, 6, vec![0.0; 6]);
    assert_eq!(mix_clips(&[plain, surround.clone()]).channel_mask, 0);

    // Partial overlap drops speakers missing from the result layout: 2.1 LFE has no quad lane.
    let quad = AudioClip::new("quad", 8_000, 4, vec![0.0, 0.0, 0.0, 0.0]).with_channel_mask(0x33);
    let front = AudioClip::new("front", 8_000, 3, vec![0.25, -0.5, 0.9]).with_channel_mask(0xB);
    let mixed = mix_clips(&[quad, front]);
    assert_eq!(mixed.channels, 4);
    assert_eq!(mixed.channel_mask, 0x33);
    for (ch, expected) in [0.25, -0.5, 0.0, 0.0].iter().enumerate() {
        assert!(
            (mixed.sample(0, ch) - expected).abs() < 1e-4,
            "channel {ch}"
        );
    }

    // Valid masks with no shared speakers drop the clip instead of clamping its last channel.
    let side = AudioClip::new("side", 8_000, 2, vec![0.2, -0.2]).with_channel_mask(0x600);
    let mixed = mix_clips(&[surround, side]);
    assert_eq!(mixed.channels, 6);
    assert_eq!(mixed.channel_mask, 0x3F);
    for (ch, expected) in [0.1, 0.2, 0.3, 0.9, 0.4, 0.5].iter().enumerate() {
        assert!(
            (mixed.sample(0, ch) - expected).abs() < 1e-4,
            "channel {ch}"
        );
    }

    // Resampling clamps the interpolation neighbor to the last frame at the clip end.
    let half_rate = AudioClip::new("rate", 4_000, 1, vec![0.0, 1.0]);
    let full_rate = AudioClip::new("silence", 8_000, 1, vec![0.0; 4]);
    let mixed = mix_clips(&[full_rate, half_rate]);
    assert_eq!(mixed.sample_rate, 8_000);
    assert_eq!(mixed.frames(), 4);
    assert!((mixed.sample(0, 0) - 0.0).abs() < 1e-4);
    assert!((mixed.sample(1, 0) - 0.5).abs() < 1e-4);
    assert!((mixed.sample(2, 0) - 1.0).abs() < 1e-4);
    assert!(
        (mixed.sample(3, 0) - 1.0).abs() < 1e-4,
        "clamped to the last frame"
    );
}

#[test]
fn mix_clips_to_renders_explicit_target_layouts() {
    let surround = AudioClip::new("surround", 8_000, 6, vec![0.1, 0.2, 0.3, 0.9, 0.4, 0.5])
        .with_channel_mask(0x3F);
    let stereo = mix_clips_to(std::slice::from_ref(&surround), 2, 0x3);
    assert_eq!(stereo.channels, 2);
    assert_eq!(stereo.channel_mask, 0x3);
    assert!((stereo.sample(0, 0) - (0.1 + 0.3 + 0.4) / 3.0).abs() < 1e-4);
    assert!((stereo.sample(0, 1) - (0.2 + 0.3 + 0.5) / 3.0).abs() < 1e-4);

    let mono = mix_clips_to(&[surround.clone()], 1, 0x4);
    assert_eq!(mono.channels, 1);
    assert_eq!(mono.channel_mask, 0x4);
    assert!((mono.sample(0, 0) - 0.3).abs() < 1e-4);

    let options = DownmixOptions::new()
        .with_center_gain(0.5)
        .with_lfe_gain(0.5);
    let bass = mix_clips_to_with_options(&[surround.clone()], 2, 0x3, options.clone());
    assert!((bass.sample(0, 0) - ((0.1 + 0.15 + 0.4) / 3.0 + 0.45)).abs() < 1e-4);
    assert!((bass.sample(0, 1) - ((0.2 + 0.15 + 0.5) / 3.0 + 0.45)).abs() < 1e-4);

    // Masked folds to stereo apply options; wider targets run the wide LFE bus when their
    // mask includes an LFE lane and otherwise keep lane mapping.
    let center_lfe = AudioClip::new("center-lfe", 8_000, 2, vec![0.5, 0.9]).with_channel_mask(0xC);
    let folded = mix_clips_with_options(
        &[center_lfe],
        DownmixOptions::new()
            .with_center_gain(0.5)
            .with_lfe_gain(0.5),
    );
    assert_eq!((folded.channels, folded.channel_mask), (2, 0));
    assert!((folded.sample(0, 0) - 0.7).abs() < 1e-4);
    assert!((folded.sample(0, 1) - 0.7).abs() < 1e-4);
    let front = AudioClip::new("front", 8_000, 3, vec![0.25, -0.5, 0.9]).with_channel_mask(0xB);
    let wide = mix_clips_with_options(&[front], DownmixOptions::new().with_lfe_gain(1.0));
    assert_eq!((wide.channels, wide.channel_mask), (3, 0xB));
    assert!((wide.sample(0, 2) - 0.9).abs() < 1e-4);

    // Explicit wider targets without an LFE lane map matching speaker bits and drop missing
    // source speakers.
    let quad = mix_clips_to(&[surround.clone()], 4, 0x33);
    assert_eq!(quad.channel_mask, 0x33);
    for (ch, expected) in [0.1, 0.2, 0.4, 0.5].iter().enumerate() {
        assert!((quad.sample(0, ch) - expected).abs() < 1e-4, "channel {ch}");
    }
    let stereo_src = AudioClip::new("stereo", 8_000, 2, vec![0.2, -0.2]).with_channel_mask(0x3);
    let up = mix_clips_to(&[stereo_src], 6, 0x3F);
    for (ch, expected) in [0.2, -0.2, 0.0, 0.0, 0.0, 0.0].iter().enumerate() {
        assert!((up.sample(0, ch) - expected).abs() < 1e-4, "channel {ch}");
    }
    let plain = AudioClip::new("plain", 8_000, 2, vec![0.2, -0.2]);
    let positional = mix_clips_to(&[plain], 6, 0x3F);
    for (ch, expected) in [0.2, -0.2, -0.2, -0.2, -0.2, -0.2].iter().enumerate() {
        assert!(
            (positional.sample(0, ch) - expected).abs() < 1e-4,
            "channel {ch}"
        );
    }
    let center = AudioClip::from_mono("center", 8_000, vec![0.5]).with_channel_mask(0x4);
    let mapped = mix_clips_to(&[center], 6, 0x3F);
    for (ch, expected) in [0.0, 0.0, 0.5, 0.0, 0.0, 0.0].iter().enumerate() {
        assert!(
            (mapped.sample(0, ch) - expected).abs() < 1e-4,
            "channel {ch}"
        );
    }

    // Invalid masks clear, channel counts clamp, and empty input keeps the target format.
    let invalid = mix_clips_to(&[surround.clone()], 2, 0x7);
    assert_eq!((invalid.channels, invalid.channel_mask), (2, 0));
    let clamped = mix_clips_to(&[surround.clone()], 0, 0);
    assert_eq!((clamped.channels, clamped.channel_mask), (1, 0));
    let empty = mix_clips_to(&[], 2, 0x3);
    assert!(empty.is_empty());
    assert_eq!(
        (empty.channels, empty.channel_mask, empty.sample_rate),
        (2, 0x3, 44_100)
    );
    let empty_clamped = mix_clips_to(&[], 0, 0);
    assert_eq!((empty_clamped.channels, empty_clamped.channel_mask), (1, 0));

    // Target mixing resamples slower clips and clamps interpolation at the clip end.
    let low = AudioClip::new("low", 4_000, 3, vec![0.25, -0.5, 0.9, 0.4, -0.1, 0.75])
        .with_channel_mask(0xB);
    let high = AudioClip::new("high", 8_000, 1, vec![0.0; 4]);
    let resampled = mix_clips_to(&[high, low], 2, 0x3);
    assert_eq!(resampled.sample_rate, 8_000);
    assert_eq!(resampled.frames(), 4);
    assert!((resampled.sample(3, 0) - 0.4).abs() < 1e-4);
    assert!((resampled.sample(3, 1) - -0.1).abs() < 1e-4);
    assert!((resampled.sample(1, 0) - 0.325).abs() < 1e-4);
    assert!((resampled.sample(1, 1) - -0.3).abs() < 1e-4);
}

#[test]
fn mix_clips_apply_speaker_trims_and_lfe_bass_controls() {
    let mut samples = Vec::new();
    for value in [0.8f32, 0.0, 0.8, 0.0] {
        samples.extend_from_slice(&[0.1, 0.2, 0.3, value, 0.4, 0.5]);
    }
    let surround = AudioClip::new("surround", 1_000, 6, samples).with_channel_mask(0x3F);
    let options = DownmixOptions::new()
        .with_lfe_gain(0.5)
        .with_front_gain(1.0)
        .with_surround_gain(0.25)
        .with_lfe_crossover_hz(200.0)
        .with_lfe_delay_ms(2.0);
    let bounce = surround.to_stereo_with_options(options.clone());
    let mixed = mix_clips_to_with_options(&[surround.clone()], 2, 0x3, options.clone());
    assert_eq!((mixed.channels, mixed.channel_mask), (2, 0x3));
    assert_eq!(mixed.frames(), bounce.frames());
    for (actual, expected) in mixed.samples.iter().zip(&bounce.samples) {
        assert!(
            (actual - expected).abs() < 1e-5,
            "mix_clips {actual} vs bounce {expected}"
        );
    }
    let no_delay =
        mix_clips_to_with_options(&[surround.clone()], 2, 0x3, options.with_lfe_delay_ms(0.0));
    assert!(
        (mixed.sample(0, 0) - no_delay.sample(0, 0)).abs() > 1e-3,
        "LFE delay changes the first folded frame"
    );

    // 7.1 front, side and back trims use distinct effective gains through mix_clips.
    let frame = [0.5f32, 0.5, 0.5, 0.4, 0.5, 0.5, 0.5, 0.5];
    let surround_71 = AudioClip::new("7.1", 8_000, 8, frame.to_vec()).with_channel_mask(0x63F);
    let trim_options = DownmixOptions::new()
        .with_lfe_gain(0.5)
        .with_front_gain(1.0)
        .with_surround_gain(0.5)
        .with_back_gain(0.25);
    let bounce = surround_71.to_stereo_with_options(trim_options.clone());
    let mixed = mix_clips_to_with_options(&[surround_71], 2, 0x3, trim_options.clone());
    let expected_frame0 = (0.5 + 0.5 * 0.25 + 0.5 * 0.5 + 0.5) / 4.0 + 0.5 * 0.4;
    assert!((mixed.sample(0, 0) - expected_frame0).abs() < 1e-5);
    assert!((mixed.sample(0, 1) - expected_frame0).abs() < 1e-5);
    for (actual, expected) in mixed.samples.iter().zip(&bounce.samples) {
        assert!((actual - expected).abs() < 1e-5);
    }
}

#[test]
fn runity_clip_downmix_and_wav_format_wrappers() {
    let surround = AudioClip::new("surround", 8_000, 6, vec![0.1, 0.2, 0.3, 0.9, 0.4, 0.5])
        .with_channel_mask(0x3F);
    let stereo = surround.to_stereo();
    assert_eq!(stereo.name, "surround");
    assert_eq!((stereo.channels, stereo.channel_mask), (2, 0x3));
    assert!((stereo.sample(0, 0) - (0.1 + 0.3 + 0.4) / 3.0).abs() < 1e-4);
    assert!((stereo.sample(0, 1) - (0.2 + 0.3 + 0.5) / 3.0).abs() < 1e-4);

    let mono = surround.to_mono();
    assert_eq!(mono.name, "surround");
    assert_eq!((mono.channels, mono.channel_mask), (1, 0x4));
    assert!((mono.sample(0, 0) - 0.3).abs() < 1e-4);

    let options = DownmixOptions::new()
        .with_center_gain(0.5)
        .with_lfe_gain(0.5);
    let bass = surround.to_stereo_with_options(options.clone());
    assert!((bass.sample(0, 0) - ((0.1 + 0.15 + 0.4) / 3.0 + 0.45)).abs() < 1e-4);
    let mono_bass = surround.to_mono_with_options(options.clone());
    assert!((mono_bass.sample(0, 0) - 0.72).abs() < 1e-4);
    let quad = surround.downmix_to(4, 0x33);
    assert_eq!((quad.channels, quad.channel_mask), (4, 0x33));
    for (ch, expected) in [0.1, 0.2, 0.4, 0.5].iter().enumerate() {
        assert!((quad.sample(0, ch) - expected).abs() < 1e-4, "channel {ch}");
    }
    let with_options = surround.downmix_to_with_options(4, 0x33, options.clone());
    assert_eq!(with_options.channel_mask, 0x33);

    // Encoder wrappers cover every core format and preserve masks through the core encoder.
    for (encoding, tolerance) in [
        (WavEncoding::Pcm8, 0.01),
        (WavEncoding::Pcm16, 1e-4),
        (WavEncoding::Pcm24, 1e-6),
        (WavEncoding::Pcm32, 1e-6),
        (WavEncoding::Float32, 1e-6),
        (WavEncoding::Float64, 1e-6),
    ] {
        let bytes = surround.to_wav_bytes_with(encoding).unwrap();
        assert_eq!(u16::from_le_bytes([bytes[20], bytes[21]]), 0xFFFE);
        assert_eq!(
            u16::from_le_bytes([bytes[34], bytes[35]]),
            encoding.bits_per_sample()
        );
        assert_eq!(
            u32::from_le_bytes([bytes[40], bytes[41], bytes[42], bytes[43]]),
            0x3F
        );
        let decoded = AudioClip::from_wav_bytes(&bytes).unwrap();
        assert_eq!(decoded.channels, 6);
        assert_eq!(decoded.channel_mask, 0x3F);
        for (actual, expected) in decoded.samples.iter().zip(&surround.samples) {
            assert!(
                (actual - expected).abs() < tolerance,
                "{encoding:?}: got {actual}, expected {expected}"
            );
        }
    }

    // Masked mono writes extensible metadata; unmasked mono keeps a plain header.
    let masked_mono = AudioClip::from_mono("center", 8_000, vec![0.5]).with_channel_mask(0x4);
    let bytes = masked_mono.to_wav_bytes().unwrap();
    assert_eq!(u16::from_le_bytes([bytes[20], bytes[21]]), 0xFFFE);
    assert_eq!(
        u32::from_le_bytes([bytes[40], bytes[41], bytes[42], bytes[43]]),
        0x4
    );
    assert_eq!(AudioClip::from_wav_bytes(&bytes).unwrap().channel_mask, 0x4);
    let plain = AudioClip::from_mono("plain", 8_000, vec![0.5]);
    let bytes = plain.to_wav_bytes().unwrap();
    assert_eq!(u16::from_le_bytes([bytes[20], bytes[21]]), 1);

    let path =
        std::env::temp_dir().join(format!("runity_audio_f32_test_{}.wav", std::process::id()));
    for encoding in [WavEncoding::Float32, WavEncoding::Float64] {
        surround.save_wav_with(encoding, &path).unwrap();
        let loaded = AudioClip::load_wav(&path).unwrap();
        assert_eq!((loaded.channels, loaded.channel_mask), (6, 0x3F));
        assert!((loaded.sample(0, 2) - 0.3).abs() < 1e-6);
    }
    let _ = std::fs::remove_file(&path);

    // Invalid channels and zero sample rates still fail through the core encoder.
    let mut bad = AudioClip::from_mono("bad", 8_000, vec![0.0]);
    bad.channels = 33;
    assert!(bad.to_wav_bytes().is_err());
    let mut zero_rate = AudioClip::from_mono("rate", 8_000, vec![0.0]);
    zero_rate.sample_rate = 0;
    assert!(zero_rate.to_wav_bytes().is_err());
    let mut high_rate = AudioClip::from_mono("high", 8_000, vec![0.0]);
    high_rate.sample_rate = 1_536_001;
    assert!(high_rate.to_wav_bytes_with(WavEncoding::Pcm16).is_err());
    high_rate.sample_rate = 1_536_000;
    let bytes = high_rate.to_wav_bytes_with(WavEncoding::Pcm16).unwrap();
    assert_eq!(
        AudioClip::from_wav_bytes(&bytes).unwrap().sample_rate,
        1_536_000
    );
    let mut invalid_mask = AudioClip::new("mask", 8_000, 2, vec![0.0, 0.0]);
    invalid_mask.channel_mask = 0x7;
    assert!(invalid_mask.to_wav_bytes_with(WavEncoding::Pcm32).is_err());

    // 64-bit IEEE float WAV input decodes and sanitizes samples.
    let data: Vec<u8> = [0.25_f64, -0.5, 2.0, f64::NAN]
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect();
    let sample_rate = 8_000u32;
    let block_align = 16u16;
    let mut wav = Vec::new();
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&((36 + data.len()) as u32).to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&3u16.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&sample_rate.to_le_bytes());
    wav.extend_from_slice(&(sample_rate * block_align as u32).to_le_bytes());
    wav.extend_from_slice(&block_align.to_le_bytes());
    wav.extend_from_slice(&64u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&(data.len() as u32).to_le_bytes());
    wav.extend_from_slice(&data);
    let decoded = AudioClip::from_wav_bytes(&wav).unwrap();
    assert_eq!((decoded.channels, decoded.frames()), (2, 2));
    assert!((decoded.sample(0, 0) - 0.25).abs() < 1e-6);
    assert!((decoded.sample(0, 1) - -0.5).abs() < 1e-6);
    assert!((decoded.sample(1, 0) - 1.0).abs() < 1e-6);
    assert_eq!(decoded.sample(1, 1), 0.0);

    // WAVE_FORMAT_EXTENSIBLE 64-bit float keeps the speaker mask.
    let ext_data: Vec<u8> = [0.1_f64, -0.2, 0.3]
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect();
    let ext_block_align = 24u16;
    let mut ext_fmt = Vec::new();
    ext_fmt.extend_from_slice(&0xFFFEu16.to_le_bytes());
    ext_fmt.extend_from_slice(&3u16.to_le_bytes());
    ext_fmt.extend_from_slice(&sample_rate.to_le_bytes());
    ext_fmt.extend_from_slice(&(sample_rate * ext_block_align as u32).to_le_bytes());
    ext_fmt.extend_from_slice(&ext_block_align.to_le_bytes());
    ext_fmt.extend_from_slice(&64u16.to_le_bytes());
    ext_fmt.extend_from_slice(&22u16.to_le_bytes());
    ext_fmt.extend_from_slice(&64u16.to_le_bytes());
    ext_fmt.extend_from_slice(&0xBu32.to_le_bytes());
    ext_fmt.extend_from_slice(&3u32.to_le_bytes());
    ext_fmt.extend_from_slice(&[
        0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71,
    ]);
    let mut ext = Vec::new();
    let riff_size = 4 + 8 + ext_fmt.len() + 8 + ext_data.len();
    ext.extend_from_slice(b"RIFF");
    ext.extend_from_slice(&(riff_size as u32).to_le_bytes());
    ext.extend_from_slice(b"WAVE");
    ext.extend_from_slice(b"fmt ");
    ext.extend_from_slice(&(ext_fmt.len() as u32).to_le_bytes());
    ext.extend_from_slice(&ext_fmt);
    ext.extend_from_slice(b"data");
    ext.extend_from_slice(&(ext_data.len() as u32).to_le_bytes());
    ext.extend_from_slice(&ext_data);
    let ext_decoded = AudioClip::from_wav_bytes(&ext).unwrap();
    assert_eq!((ext_decoded.channels, ext_decoded.channel_mask), (3, 0xB));
    assert!((ext_decoded.sample(0, 0) - 0.1).abs() < 1e-6);
    assert!((ext_decoded.sample(0, 1) - -0.2).abs() < 1e-6);
    assert!((ext_decoded.sample(0, 2) - 0.3).abs() < 1e-6);
}

#[test]
fn mix_clips_apply_bass_redirection_linkwitz_riley_and_speaker_delays() {
    let mut samples = Vec::new();
    for (index, &lfe) in [0.2f32, 0.4, 0.0, 0.6].iter().enumerate() {
        let tone = 0.2 + index as f32 * 0.05;
        samples.extend_from_slice(&[tone, 0.0, 0.0, lfe, 0.1, 0.0]);
    }
    let clip = AudioClip::new("surround", 1_000, 6, samples).with_channel_mask(0x3F);
    let options = DownmixOptions::new()
        .with_lfe_gain(0.5)
        .with_lfe_crossover_hz(200.0)
        .with_lfe_crossover_filter(CrossoverFilter::LinkwitzRiley2)
        .with_lfe_delay_ms(1.0)
        .with_bass_redirect(180.0, 0.7)
        .with_bass_redirect_filter(CrossoverFilter::LinkwitzRiley2)
        .with_speaker_delay_ms(0, 1.0)
        .with_speaker_delay_ms(4, 2.0)
        .with_speaker_delay_ms(3, 1.0);
    let expected = clip.to_stereo_with_options(options.clone());
    assert!(expected.samples.iter().any(|sample| sample.abs() > 0.01));
    let mixed = mix_clips_to_with_options(&[clip.clone()], 2, 0x3, options.clone());
    assert_eq!(mixed.channels, 2);
    assert_eq!(mixed.channel_mask, expected.channel_mask);
    for (a, b) in mixed.samples.iter().zip(&expected.samples) {
        assert!((a - b).abs() < 1e-5, "target stereo {a} vs expected {b}");
    }
    let expected_mono = clip.to_mono_with_options(options.clone());
    let mixed_mono = mix_clips_to_with_options(&[clip.clone()], 1, 0x4, options.clone());
    for (a, b) in mixed_mono.samples.iter().zip(&expected_mono.samples) {
        assert!((a - b).abs() < 1e-5, "target mono {a} vs expected {b}");
    }
    // A stereo-width result keeps stereo and folds with the new options directly.
    let stereo_input = AudioClip::new("stereo", 1_000, 2, vec![0.4, 0.1, 0.2, 0.0, 0.0, 0.3])
        .with_channel_mask(0x3);
    let stereo_expected = stereo_input.to_stereo_with_options(options.clone());
    let stereo_mixed = mix_clips_with_options(&[stereo_input], options.clone());
    assert_eq!((stereo_mixed.channels, stereo_mixed.channel_mask), (2, 0x3));
    for (a, b) in stereo_mixed.samples.iter().zip(&stereo_expected.samples) {
        assert!((a - b).abs() < 1e-5, "stereo mix_clips {a} vs expected {b}");
    }
    // A wider 5.1 result keeps its layout and mask and runs wide bass management with
    // options, matching the clip bounce instead of ignoring the options.
    let plain = mix_clips_with_options(&[clip.clone()], DownmixOptions::default());
    assert_eq!((plain.channels, plain.channel_mask), (6, 0x3F));
    let wide_expected = clip.downmix_to_with_options(6, 0x3F, options.clone());
    let wide = mix_clips_with_options(&[clip], options.clone());
    assert_eq!((wide.channels, wide.channel_mask), (6, 0x3F));
    for (actual, expected) in wide.samples.iter().zip(&wide_expected.samples) {
        assert!(
            (actual - expected).abs() < 1e-5,
            "wide mix_clips {actual} vs {expected}"
        );
    }
    assert!(
        wide.samples
            .iter()
            .zip(&plain.samples)
            .any(|(managed, raw)| (managed - raw).abs() > 1e-4),
        "wide options must change the LFE and high-pass output"
    );
}

#[test]
fn downmix_presets_apply_to_engines_scenes_and_projects() {
    use crate::assets::{load_downmix_presets, save_downmix_presets, ProjectSettings};
    use crate::audio::{AudioEngine, DownmixPresetLibrary, SceneAudioEngine};
    use crate::core::Scene;
    use crate::engine::Engine;

    let custom = DownmixOptions::new()
        .with_lfe_gain(0.75)
        .with_bass_redirect(120.0, 0.5)
        .with_bass_redirect_filter(CrossoverFilter::LinkwitzRiley2)
        .with_lfe_crossover_filter(CrossoverFilter::LinkwitzRiley2);
    let clean = custom.sanitized();
    let mut engine = AudioEngine::new(1_000);
    assert!(engine.downmix_presets().contains("Bass Managed Stereo"));
    assert_eq!(engine.define_downmix_preset("Room", custom.clone()), None);
    assert_eq!(engine.downmix_presets().get("Room"), Some(clean.clone()));
    assert!(engine.downmix_presets().contains("Cinema"));
    assert!(engine.use_downmix_preset("Room"));
    assert_eq!(engine.downmix_options(), clean.clone());
    assert!(!engine.use_downmix_preset("Missing"));

    let dir = std::env::temp_dir().join(format!("runity_audio_presets_{}", std::process::id()));
    let path = dir.join("presets/downmix.json");
    let _ = std::fs::remove_dir_all(&dir);
    save_downmix_presets(engine.downmix_presets(), &path).unwrap();
    let loaded = load_downmix_presets(&path).unwrap();
    assert_eq!(loaded.get("Room"), Some(clean.clone()));
    assert!(loaded.contains("Cinema"));
    let mut fresh = AudioEngine::new(1_000);
    fresh.load_downmix_presets(&path).unwrap();
    assert!(fresh.use_downmix_preset("Room"));
    assert_eq!(fresh.downmix_options(), clean.clone());
    let again = dir.join("presets/again.json");
    fresh.save_downmix_presets(&again).unwrap();
    assert_eq!(
        DownmixPresetLibrary::load(&again).unwrap().get("Room"),
        Some(clean.clone())
    );

    let mut scene_engine = SceneAudioEngine::new(1_000, 2);
    assert!(scene_engine.use_downmix_preset("Cinema"));
    assert_eq!(
        scene_engine.downmix_options(),
        scene_engine.downmix_presets().get("Cinema").unwrap()
    );
    let scene_options = DownmixOptions::new()
        .with_lfe_gain(0.4)
        .with_bass_redirect(100.0, 0.3);
    assert_eq!(
        scene_engine.define_downmix_preset("Scene", scene_options.clone()),
        None
    );
    assert!(scene_engine.use_downmix_preset("Scene"));
    assert_eq!(scene_engine.downmix_options(), scene_options.sanitized());
    scene_engine
        .save_downmix_presets(dir.join("scene-presets.json"))
        .unwrap();
    let mut scene_fresh = SceneAudioEngine::new(1_000, 2);
    scene_fresh
        .load_downmix_presets(dir.join("scene-presets.json"))
        .unwrap();
    assert!(scene_fresh.use_downmix_preset("Scene"));
    assert_eq!(scene_fresh.downmix_options(), scene_options.sanitized());

    // Top-level Engine shares presets across both backends and applies scene/project names.
    let mut game = Engine::new();
    assert_eq!(
        game.define_audio_downmix_preset("Room", custom.clone()),
        None
    );
    assert!(game.use_audio_downmix_preset("Room"));
    assert_eq!(game.audio.downmix_options(), clean.clone());
    assert_eq!(game.scene_audio.downmix_options(), clean.clone());
    assert!(!game.use_audio_downmix_preset("Missing"));

    // Presets defined on one backend library are mirrored and visible to top-level Engine.
    game.scene_audio
        .define_downmix_preset("Scene Only", scene_options.clone());
    assert!(game.use_audio_downmix_preset("Scene Only"));
    assert_eq!(game.audio.downmix_options(), scene_options.sanitized());
    assert_eq!(
        game.scene_audio.downmix_options(),
        scene_options.sanitized()
    );
    assert!(game.audio.downmix_presets().contains("Scene Only"));
    assert_eq!(
        game.audio.downmix_presets().get("Scene Only"),
        Some(scene_options.sanitized())
    );

    let mut scene = Scene::new("preset-scene");
    assert_eq!(scene.audio_downmix_preset(), None);
    assert!(!scene.to_json().unwrap().contains("audio_downmix_preset"));
    scene.set_audio_downmix_preset(" Room ");
    assert_eq!(scene.audio_downmix_preset(), Some("Room"));
    let scene_json = scene.to_json().unwrap();
    assert!(scene_json.contains("\"audio_downmix_preset\": \"Room\""));
    let restored = Scene::from_json(&scene_json).unwrap();
    assert_eq!(restored.audio_downmix_preset(), Some("Room"));
    game.scene = restored;
    game.set_audio_downmix_options(DownmixOptions::default());
    assert!(game.apply_scene_audio_downmix_preset());
    assert_eq!(game.audio_downmix_options(), clean.clone());
    game.scene.clear_audio_downmix_preset();
    assert_eq!(game.scene.audio_downmix_preset(), None);
    assert!(!game.apply_scene_audio_downmix_preset());

    let mut settings = ProjectSettings::new("Demo", "3d").unwrap();
    assert_eq!(settings.audio_downmix_preset(), None);
    assert!(!settings.to_json().unwrap().contains("audio_downmix_preset"));
    settings.set_audio_downmix_preset(" Room ");
    assert_eq!(settings.audio_downmix_preset(), Some("Room"));
    let settings_path = dir.join("ProjectSettings.json");
    settings.save(&settings_path).unwrap();
    let loaded_settings = ProjectSettings::load(&settings_path).unwrap();
    assert_eq!(loaded_settings.audio_downmix_preset(), Some("Room"));
    game.set_audio_downmix_options(DownmixOptions::default());
    assert!(game.apply_project_audio_downmix_preset(&loaded_settings));
    assert_eq!(game.audio_downmix_options(), clean.clone());
    settings.set_audio_downmix_preset("   ");
    assert_eq!(settings.audio_downmix_preset(), None);
    assert!(!game.apply_project_audio_downmix_preset(&settings));

    game.save_audio_downmix_presets(dir.join("game-presets.json"))
        .unwrap();
    let mut other_game = Engine::new();
    other_game
        .load_audio_downmix_presets(dir.join("game-presets.json"))
        .unwrap();
    assert!(other_game.use_audio_downmix_preset("Room"));
    assert_eq!(other_game.audio_downmix_options(), clean.clone());
    assert!(other_game.audio_downmix_presets().contains("Scene Only"));
    assert!(other_game.scene_audio.use_downmix_preset("Room"));
    assert_eq!(other_game.scene_audio.downmix_options(), clean.clone());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn mix_clips_wide_lfe_bus_handles_51_and_71_targets() {
    let mut samples = Vec::new();
    for (tone, lfe) in [(0.1f32, 0.8f32), (0.2, 0.0), (0.3, 0.6)] {
        samples.extend_from_slice(&[tone, tone * 0.5, tone * 0.25, lfe, tone * 0.75, tone]);
    }
    let clip = AudioClip::new("surround", 1_000, 6, samples).with_channel_mask(0x3F);
    let options = DownmixOptions::new()
        .with_lfe_gain(0.4)
        .with_lfe_crossover_hz(220.0)
        .with_lfe_crossover_filter(CrossoverFilter::LinkwitzRiley4)
        .with_bass_redirect_hz(180.0)
        .with_bass_redirect_filter(CrossoverFilter::LinkwitzRiley4)
        .with_bass_redirect_gain(0.6)
        .with_surround_highpass(140.0, CrossoverFilter::LinkwitzRiley4)
        .with_speaker_highpass_hz(0, Some(0.0))
        .with_speaker_delay_ms(0, 1.0)
        .with_lfe_delay_ms(1.0);

    // mix_clips_to_with_options applies wide bass management to 5.1 and 7.1 target masks.
    for (channels, mask) in [(6u16, 0x3Fu32), (8, 0x63F)] {
        let expected = clip.downmix_to_with_options(channels, mask, options.clone());
        let mixed =
            mix_clips_to_with_options(std::slice::from_ref(&clip), channels, mask, options.clone());
        assert_eq!((mixed.channels, mixed.channel_mask), (channels, mask));
        assert_eq!(mixed.frames(), expected.frames());
        for (actual, want) in mixed.samples.iter().zip(&expected.samples) {
            assert!(
                (actual - want).abs() < 1e-5,
                "wide target {channels}ch: {actual} vs {want}"
            );
        }
    }

    // A widest 7.1 result keeps its layout and runs the wide LFE bus with options.
    let mut samples_71 = Vec::new();
    for (tone, side) in [(0.1f32, 0.5f32), (0.2, 0.0), (0.15, 0.3)] {
        samples_71.extend_from_slice(&[tone, 0.0, 0.0, 0.2, tone, 0.0, side, 0.0]);
    }
    let clip_71 = AudioClip::new("71", 1_000, 8, samples_71).with_channel_mask(0x63F);
    let expected = clip_71.downmix_to_with_options(8, 0x63F, options.clone());
    let mixed = mix_clips_with_options(std::slice::from_ref(&clip_71), options.clone());
    assert_eq!((mixed.channels, mixed.channel_mask), (8, 0x63F));
    for (actual, want) in mixed.samples.iter().zip(&expected.samples) {
        assert!(
            (actual - want).abs() < 1e-5,
            "7.1 mix_clips {actual} vs {want}"
        );
    }
    let defaults = clip_71.downmix_to_with_options(8, 0x63F, DownmixOptions::default());
    let plain = mix_clips_with_options(std::slice::from_ref(&clip_71), DownmixOptions::default());
    for (actual, want) in plain.samples.iter().zip(&defaults.samples) {
        assert!(
            (actual - want).abs() < 1e-5,
            "7.1 default {actual} vs {want}"
        );
    }

    // A 7.1 source folded to a 5.1 target drops side main lanes but keeps side bass in LFE.
    let expected = clip_71.downmix_to_with_options(6, 0x3F, options.clone());
    let narrowed = mix_clips_to_with_options(&[clip_71], 6, 0x3F, options.clone());
    assert_eq!((narrowed.channels, narrowed.channel_mask), (6, 0x3F));
    for (actual, want) in narrowed.samples.iter().zip(&expected.samples) {
        assert!(
            (actual - want).abs() < 1e-5,
            "7.1 to 5.1 {actual} vs {want}"
        );
    }
    assert!(narrowed.samples.iter().any(|sample| sample.abs() > 0.01));
}

#[test]
fn downmix_preset_definitions_embed_in_scenes_and_projects() {
    use crate::assets::{load_scene, save_scene, ProjectSettings};
    use crate::core::Scene;
    use crate::engine::Engine;

    let custom = DownmixOptions::new()
        .with_lfe_gain(0.6)
        .with_lfe_crossover_hz(120.0)
        .with_lfe_crossover_filter(CrossoverFilter::LinkwitzRiley4)
        .with_bass_redirect(90.0, 0.4)
        .with_front_highpass(100.0, CrossoverFilter::LinkwitzRiley2)
        .with_speaker_highpass_hz(4, Some(0.0));
    let clean = custom.sanitized();
    let mut game = Engine::new();
    assert_eq!(
        game.define_audio_downmix_preset("Embedded", custom.clone()),
        None
    );
    assert!(!game.set_scene_audio_downmix_preset("Missing"));
    assert!(!game.set_project_audio_downmix_preset(
        &mut ProjectSettings::new("Demo", "3d").unwrap(),
        "Missing"
    ));
    assert_eq!(game.scene.audio_downmix_preset(), None);
    assert!(game.scene.audio_downmix_presets().is_empty());

    assert!(game.set_scene_audio_downmix_preset("Embedded"));
    assert_eq!(game.scene.audio_downmix_preset(), Some("Embedded"));
    assert_eq!(
        game.scene.audio_downmix_presets().get("Embedded"),
        Some(clean.clone())
    );
    assert_eq!(game.audio_downmix_options(), clean.clone());
    assert_eq!(game.scene_audio.downmix_options(), clean.clone());
    assert_eq!(
        game.audio.downmix_presets().get("Embedded"),
        Some(clean.clone())
    );

    let mut settings = ProjectSettings::new("Demo", "3d").unwrap();
    assert!(game.set_project_audio_downmix_preset(&mut settings, "Embedded"));
    assert_eq!(settings.audio_downmix_preset(), Some("Embedded"));
    assert_eq!(
        settings.audio_downmix_presets().get("Embedded"),
        Some(clean.clone())
    );
    assert_eq!(game.audio_downmix_options(), clean.clone());
    assert_eq!(game.scene_audio.downmix_options(), clean.clone());

    let dir = std::env::temp_dir().join(format!("runity_embedded_presets_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let scene_path = dir.join("scene.json");
    save_scene(&game.scene, &scene_path).unwrap();
    let scene_text = std::fs::read_to_string(&scene_path).unwrap();
    assert!(scene_text.contains("\"audio_downmix_presets\""));
    assert!(scene_text.contains("Embedded"));
    assert!(!scene_text.contains("\"Cinema\""));

    // A fresh engine with no custom library loads and applies the embedded scene preset.
    let restored_scene = load_scene(&scene_path).unwrap();
    assert!(restored_scene.audio_downmix_presets().is_empty() == false);
    assert_eq!(
        restored_scene.audio_downmix_presets().get("Embedded"),
        Some(clean.clone())
    );
    let mut fresh = Engine::new();
    assert!(!fresh.audio.downmix_presets().contains("Embedded"));
    fresh.scene = restored_scene;
    assert!(fresh.apply_scene_audio_downmix_preset());
    assert_eq!(fresh.audio_downmix_options(), clean.clone());
    assert_eq!(
        fresh.audio.downmix_presets().get("Embedded"),
        Some(clean.clone())
    );
    assert_eq!(fresh.scene_audio.downmix_options(), clean.clone());

    // Project settings likewise carry the definition and resolve in a fresh engine.
    let settings_path = dir.join("ProjectSettings.json");
    settings.save(&settings_path).unwrap();
    let settings_text = std::fs::read_to_string(&settings_path).unwrap();
    assert!(settings_text.contains("\"audio_downmix_presets\""));
    assert!(settings_text.contains("Embedded"));
    let loaded_settings = ProjectSettings::load(&settings_path).unwrap();
    assert_eq!(
        loaded_settings.audio_downmix_presets().get("Embedded"),
        Some(clean.clone())
    );
    let mut fresh_project = Engine::new();
    assert!(fresh_project.apply_project_audio_downmix_preset(&loaded_settings));
    assert_eq!(fresh_project.audio_downmix_options(), clean.clone());
    assert_eq!(
        fresh_project.audio.downmix_presets().get("Embedded"),
        Some(clean.clone())
    );

    // Old scene files with only a preset name still resolve from the engine library.
    let mut legacy_scene_value: serde_json::Value = serde_json::from_str(&scene_text).unwrap();
    legacy_scene_value
        .as_object_mut()
        .unwrap()
        .remove("audio_downmix_presets");
    legacy_scene_value["audio_downmix_preset"] = serde_json::json!("Legacy");
    let legacy_scene = Scene::from_json(&legacy_scene_value.to_string()).unwrap();
    assert!(legacy_scene.audio_downmix_presets().is_empty());
    assert_eq!(legacy_scene.audio_downmix_preset(), Some("Legacy"));
    let mut legacy_engine = Engine::new();
    legacy_engine.define_audio_downmix_preset("Legacy", custom.clone());
    legacy_engine.scene = legacy_scene;
    assert!(legacy_engine.apply_scene_audio_downmix_preset());
    assert_eq!(legacy_engine.audio_downmix_options(), clean.clone());

    // Old project files with only a preset name still resolve from the engine library.
    let mut legacy_settings_value: serde_json::Value =
        serde_json::from_str(&settings_text).unwrap();
    legacy_settings_value
        .as_object_mut()
        .unwrap()
        .remove("audio_downmix_presets");
    legacy_settings_value["audio_downmix_preset"] = serde_json::json!("Legacy");
    let legacy_settings = ProjectSettings::from_json(&legacy_settings_value.to_string()).unwrap();
    assert!(legacy_settings.audio_downmix_presets().is_empty());
    let mut legacy_project = Engine::new();
    legacy_project.define_audio_downmix_preset("Legacy", custom.clone());
    assert!(legacy_project.apply_project_audio_downmix_preset(&legacy_settings));
    assert_eq!(legacy_project.audio_downmix_options(), clean.clone());

    // Embedded definitions reject duplicate or blank names.
    let mut bad_scene: serde_json::Value = serde_json::from_str(&scene_text).unwrap();
    bad_scene["audio_downmix_presets"] = serde_json::json!([
        {"name": "A", "options": {}},
        {"name": " A ", "options": {}}
    ]);
    assert!(Scene::from_json(&bad_scene.to_string()).is_err());
    let mut bad_settings: serde_json::Value = serde_json::from_str(&settings_text).unwrap();
    bad_settings["audio_downmix_presets"] = serde_json::json!([
        {"name": "  ", "options": {}}
    ]);
    assert!(ProjectSettings::from_json(&bad_settings.to_string()).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn embedded_presets_switch_from_loaded_scene_and_project_without_apply() {
    use crate::assets::{load_scene, save_scene, ProjectSettings};
    use crate::core::Scene;
    use crate::engine::Engine;

    let first = DownmixOptions::new()
        .with_lfe_gain(0.2)
        .with_bass_redirect(100.0, 0.3);
    let second = DownmixOptions::new()
        .with_lfe_gain(0.8)
        .with_lfe_crossover_hz(150.0)
        .with_lfe_crossover_filter(CrossoverFilter::LinkwitzRiley4);
    let clean_first = first.sanitized();
    let clean_second = second.sanitized();

    let mut scene = Scene::new("preset-switch");
    assert_eq!(
        scene.set_audio_downmix_preset_with_options("First", first.clone()),
        None
    );
    assert_eq!(scene.audio_downmix_preset(), Some("First"));
    assert_eq!(
        scene.set_audio_downmix_preset_with_options("Second", second.clone()),
        None
    );
    assert_eq!(scene.audio_downmix_preset(), Some("Second"));
    assert_eq!(
        scene.audio_downmix_presets().get("Second"),
        Some(clean_second.clone())
    );
    // Replacing a definition returns the previous one; blank names leave selection unchanged.
    assert_eq!(
        scene.set_audio_downmix_preset_with_options("Second", first.clone()),
        Some(clean_second.clone())
    );
    assert_eq!(
        scene.audio_downmix_presets().get("Second"),
        Some(clean_first.clone())
    );
    assert_eq!(
        scene.set_audio_downmix_preset_with_options("   ", second.clone()),
        None
    );
    assert_eq!(scene.audio_downmix_preset(), Some("Second"));
    scene.define_audio_downmix_preset("Second", second.clone());
    scene.set_audio_downmix_preset("First");

    let dir = std::env::temp_dir().join(format!(
        "runity_embedded_presets_switch_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    let scene_path = dir.join("scene.json");
    save_scene(&scene, &scene_path).unwrap();
    let restored = load_scene(&scene_path).unwrap();
    let mut fresh = Engine::new();
    assert!(!fresh.audio.downmix_presets().contains("First"));
    fresh.scene = restored;

    // A fresh engine can switch between embedded presets before calling apply_scene.
    assert!(fresh.set_scene_audio_downmix_preset("Second"));
    assert_eq!(fresh.audio_downmix_options(), clean_second.clone());
    assert_eq!(fresh.scene_audio.downmix_options(), clean_second.clone());
    assert_eq!(fresh.scene.audio_downmix_preset(), Some("Second"));
    assert_eq!(
        fresh.scene.audio_downmix_presets().get("Second"),
        Some(clean_second.clone())
    );
    assert!(fresh.set_scene_audio_downmix_preset("First"));
    assert_eq!(fresh.audio_downmix_options(), clean_first.clone());
    assert_eq!(fresh.scene.audio_downmix_preset(), Some("First"));
    // Generic preset selection also resolves embedded scene definitions.
    assert!(fresh.use_audio_downmix_preset("Second"));
    assert_eq!(fresh.audio_downmix_options(), clean_second.clone());
    assert_eq!(
        fresh.audio.downmix_presets().get("Second"),
        Some(clean_second.clone())
    );
    assert!(!fresh.set_scene_audio_downmix_preset("Missing"));
    assert_eq!(fresh.audio_downmix_options(), clean_second.clone());

    // Project settings behave the same when loaded into a fresh engine.
    let mut settings = ProjectSettings::new("Demo", "3d").unwrap();
    assert_eq!(
        settings.set_audio_downmix_preset_with_options("First", first.clone()),
        None
    );
    assert_eq!(
        settings.set_audio_downmix_preset_with_options("Second", second.clone()),
        None
    );
    assert_eq!(settings.audio_downmix_preset(), Some("Second"));
    assert_eq!(
        settings.set_audio_downmix_preset_with_options("", first.clone()),
        None
    );
    assert_eq!(settings.audio_downmix_preset(), Some("Second"));
    settings.set_audio_downmix_preset("First");
    let settings_path = dir.join("ProjectSettings.json");
    settings.save(&settings_path).unwrap();
    let mut loaded = ProjectSettings::load(&settings_path).unwrap();
    let mut fresh_project = Engine::new();
    assert!(fresh_project.set_project_audio_downmix_preset(&mut loaded, "Second"));
    assert_eq!(fresh_project.audio_downmix_options(), clean_second.clone());
    assert_eq!(
        fresh_project.scene_audio.downmix_options(),
        clean_second.clone()
    );
    assert_eq!(loaded.audio_downmix_preset(), Some("Second"));
    assert!(fresh_project.set_project_audio_downmix_preset(&mut loaded, "First"));
    assert_eq!(fresh_project.audio_downmix_options(), clean_first.clone());
    assert_eq!(loaded.audio_downmix_preset(), Some("First"));
    assert!(!fresh_project.set_project_audio_downmix_preset(&mut loaded, "Missing"));
    assert_eq!(fresh_project.audio_downmix_options(), clean_first.clone());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn linked_downmix_preset_files_resolve_on_scene_and_project_load() {
    use crate::assets::{load_scene, save_downmix_presets, save_scene, ProjectSettings};
    use crate::audio::{ChannelMatrix, DownmixPresetLibrary};
    use crate::core::Scene;
    use crate::engine::Engine;

    let dir = std::env::temp_dir().join(format!("runity_linked_presets_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let shared = dir.join("presets/shared.json");
    let shared_a = DownmixOptions::new()
        .with_lfe_gain(0.45)
        .with_bass_redirect(110.0, 0.4);
    let shared_b = DownmixOptions::new().with_center_gain(0.25);
    let shared_matrix = DownmixOptions::new().with_channel_matrix(
        ChannelMatrix::new()
            .with_gain(0, 0, 0.5)
            .with_gain(0, 3, 0.25),
    );
    let clean_a = shared_a.sanitized();
    let clean_b = shared_b.sanitized();
    let clean_matrix = shared_matrix.sanitized();
    let mut library = DownmixPresetLibrary::new();
    library.insert("Shared A", shared_a);
    library.insert("Shared B", shared_b);
    library.insert("Shared Matrix", shared_matrix);
    save_downmix_presets(&library, &shared).unwrap();

    let scene_path = dir.join("levels/Level.json");
    let mut scene = Scene::new("linked");
    assert_eq!(scene.audio_downmix_preset_file(), None);
    assert!(!scene
        .to_json()
        .unwrap()
        .contains("audio_downmix_preset_file"));
    scene.set_audio_downmix_preset(" Shared A ");
    scene.set_audio_downmix_preset_file(" ../presets/shared.json ");
    assert_eq!(
        scene.audio_downmix_preset_file(),
        Some("../presets/shared.json")
    );
    let scene_json = scene.to_json().unwrap();
    assert!(scene_json.contains("\"audio_downmix_preset_file\": \"../presets/shared.json\""));
    save_scene(&scene, &scene_path).unwrap();

    // Both asset loading and core Scene::load resolve the relative link and merge definitions.
    let loaded_assets = load_scene(&scene_path).unwrap();
    let loaded_core = Scene::load(&scene_path).unwrap();
    for loaded in [&loaded_assets, &loaded_core] {
        assert_eq!(loaded.audio_downmix_preset(), Some("Shared A"));
        assert_eq!(
            loaded.audio_downmix_preset_file(),
            Some("../presets/shared.json")
        );
        assert!(loaded.audio_downmix_presets().is_empty());
        let resolved = loaded.resolved_audio_downmix_presets();
        assert_eq!(resolved.get("Shared A"), Some(clean_a.clone()));
        assert_eq!(resolved.get("Shared B"), Some(clean_b.clone()));
        assert_eq!(resolved.get("Shared Matrix"), Some(clean_matrix.clone()));
        assert_eq!(
            loaded.audio_downmix_linked_presets().get("Shared A"),
            Some(clean_a.clone())
        );
        assert_eq!(
            loaded.audio_downmix_preset_options("Shared A"),
            Some(clean_a.clone())
        );
    }
    // Saving a loaded scene keeps linked definitions runtime-only and preserves the link.
    save_scene(&loaded_core, &scene_path).unwrap();
    let saved_scene_text = std::fs::read_to_string(&scene_path).unwrap();
    assert!(!saved_scene_text.contains("\"audio_downmix_presets\""));
    assert!(saved_scene_text.contains("\"audio_downmix_preset_file\": \"../presets/shared.json\""));
    let mut fresh = Engine::new();
    fresh.scene = loaded_core;
    assert!(fresh.apply_scene_audio_downmix_preset());
    assert_eq!(fresh.audio_downmix_options(), clean_a.clone());
    assert_eq!(
        fresh.audio.downmix_presets().get("Shared A"),
        Some(clean_a.clone())
    );
    assert_eq!(fresh.scene_audio.downmix_options(), clean_a.clone());
    fresh.scene.set_audio_downmix_preset("Shared Matrix");
    assert!(fresh.apply_scene_audio_downmix_preset());
    assert_eq!(fresh.audio_downmix_options(), clean_matrix.clone());
    assert!(fresh.audio_downmix_options().channel_matrix.is_some());

    // Updating the shared file flows into the next load, because the scene stores only a link.
    let updated_a = DownmixOptions::new()
        .with_lfe_gain(0.9)
        .with_center_gain(0.15);
    let updated_c = DownmixOptions::new().with_left_gain(0.8);
    let clean_updated_a = updated_a.sanitized();
    let clean_updated_c = updated_c.sanitized();
    let mut updated_library = DownmixPresetLibrary::new();
    updated_library.insert("Shared A", updated_a.clone());
    updated_library.insert("Shared C", updated_c.clone());
    save_downmix_presets(&updated_library, &shared).unwrap();
    let reloaded = load_scene(&scene_path).unwrap();
    assert!(reloaded.audio_downmix_presets().is_empty());
    let reloaded_resolved = reloaded.resolved_audio_downmix_presets();
    assert_eq!(
        reloaded_resolved.get("Shared A"),
        Some(clean_updated_a.clone())
    );
    assert_eq!(reloaded_resolved.get("Shared B"), None);
    assert_eq!(
        reloaded_resolved.get("Shared C"),
        Some(clean_updated_c.clone())
    );
    let mut fresh = Engine::new();
    fresh.scene = reloaded;
    assert!(fresh.apply_scene_audio_downmix_preset());
    assert_eq!(fresh.audio_downmix_options(), clean_updated_a.clone());
    // Applying a linked preset mirrors it to backends but does not embed it in the scene.
    assert!(fresh.scene.audio_downmix_presets().is_empty());
    // Reapplying after a shared-file update picks up the new source definition.
    let synced_a = DownmixOptions::new()
        .with_lfe_gain(0.33)
        .with_front_highpass(90.0, CrossoverFilter::LinkwitzRiley4);
    let clean_synced_a = synced_a.sanitized();
    let mut synced_library = DownmixPresetLibrary::new();
    synced_library.insert("Shared A", synced_a);
    synced_library.insert("Shared C", updated_c.clone());
    save_downmix_presets(&synced_library, &shared).unwrap();
    let synced = load_scene(&scene_path).unwrap();
    assert_eq!(
        synced.resolved_audio_downmix_presets().get("Shared A"),
        Some(clean_synced_a.clone())
    );
    let mut synced_engine = Engine::new();
    synced_engine.define_audio_downmix_preset("Shared A", updated_a.clone());
    synced_engine.scene = synced;
    assert!(synced_engine.apply_scene_audio_downmix_preset());
    assert_eq!(
        synced_engine.audio_downmix_options(),
        clean_synced_a.clone()
    );

    // Embedded definitions win: a selected embedded name skips the linked file on load.
    let embedded_a = DownmixOptions::new()
        .with_lfe_gain(0.2)
        .with_front_highpass(150.0, CrossoverFilter::LinkwitzRiley2);
    let clean_embedded_a = embedded_a.sanitized();
    let mut embedded_scene = Scene::new("embedded-wins");
    assert_eq!(
        embedded_scene.set_audio_downmix_preset_with_options("Shared A", embedded_a.clone()),
        None
    );
    embedded_scene.set_audio_downmix_preset_file("../presets/shared.json");
    let embedded_scene_path = dir.join("levels/EmbeddedWins.json");
    save_scene(&embedded_scene, &embedded_scene_path).unwrap();
    let embedded_loaded = load_scene(&embedded_scene_path).unwrap();
    assert_eq!(
        embedded_loaded.audio_downmix_presets().get("Shared A"),
        Some(clean_embedded_a.clone())
    );
    assert_eq!(
        embedded_loaded.audio_downmix_presets().get("Shared C"),
        None
    );
    assert_eq!(
        embedded_loaded
            .resolved_audio_downmix_presets()
            .get("Shared C"),
        None
    );
    // Saving the embedded scene keeps only authored definitions, never linked-only names.
    save_scene(&embedded_loaded, &embedded_scene_path).unwrap();
    let embedded_saved = std::fs::read_to_string(&embedded_scene_path).unwrap();
    assert!(embedded_saved.contains("\"audio_downmix_presets\""));
    assert!(embedded_saved.contains("Shared A"));
    assert!(!embedded_saved.contains("Shared C"));

    // Name-only legacy scenes load unchanged and still resolve from the engine library.
    let mut legacy = Scene::new("legacy-name-only");
    legacy.set_audio_downmix_preset("Engine Only");
    legacy.set_audio_downmix_preset_file("   ");
    assert_eq!(legacy.audio_downmix_preset_file(), None);
    assert!(!legacy
        .to_json()
        .unwrap()
        .contains("audio_downmix_preset_file"));
    let legacy_path = dir.join("levels/Legacy.json");
    save_scene(&legacy, &legacy_path).unwrap();
    let legacy_loaded = load_scene(&legacy_path).unwrap();
    assert!(legacy_loaded.audio_downmix_presets().is_empty());
    assert_eq!(legacy_loaded.audio_downmix_preset(), Some("Engine Only"));
    let mut legacy_engine = Engine::new();
    legacy_engine.define_audio_downmix_preset("Engine Only", updated_c.clone());
    legacy_engine.scene = legacy_loaded;
    assert!(legacy_engine.apply_scene_audio_downmix_preset());
    assert_eq!(
        legacy_engine.audio_downmix_options(),
        clean_updated_c.clone()
    );

    // A linked file without the selected name keeps loading; engine libraries still apply.
    let mut gap = Scene::new("linked-name-gap");
    gap.set_audio_downmix_preset("Engine Only");
    gap.set_audio_downmix_preset_file("../presets/shared.json");
    let gap_path = dir.join("levels/Gap.json");
    save_scene(&gap, &gap_path).unwrap();
    let gap_loaded = load_scene(&gap_path).unwrap();
    assert!(gap_loaded.audio_downmix_presets().is_empty());
    assert_eq!(
        gap_loaded
            .resolved_audio_downmix_presets()
            .get("Engine Only"),
        None
    );
    assert_eq!(
        gap_loaded.resolved_audio_downmix_presets().get("Shared C"),
        Some(clean_updated_c.clone())
    );
    let mut gap_engine = Engine::new();
    gap_engine.define_audio_downmix_preset("Engine Only", updated_c.clone());
    gap_engine.scene = gap_loaded;
    assert!(gap_engine.apply_scene_audio_downmix_preset());
    assert_eq!(gap_engine.audio_downmix_options(), clean_updated_c.clone());

    // Missing or malformed linked files error on load when the selected name is not embedded.
    let mut missing = Scene::new("missing-link");
    missing.set_audio_downmix_preset("Shared A");
    missing.set_audio_downmix_preset_file("../presets/missing.json");
    let missing_path = dir.join("levels/Missing.json");
    save_scene(&missing, &missing_path).unwrap();
    for error in [
        load_scene(&missing_path).unwrap_err(),
        Scene::load(&missing_path).unwrap_err(),
    ] {
        assert!(error.contains("linked downmix presets"), "{error}");
        assert!(error.contains("missing.json"), "{error}");
    }
    std::fs::write(dir.join("presets/bad.json"), "{not valid json").unwrap();
    let mut bad = Scene::new("bad-link");
    bad.set_audio_downmix_preset("Shared A");
    bad.set_audio_downmix_preset_file("../presets/bad.json");
    let bad_path = dir.join("levels/Bad.json");
    save_scene(&bad, &bad_path).unwrap();
    let bad_error = load_scene(&bad_path).unwrap_err();
    assert!(bad_error.contains("linked downmix presets"), "{bad_error}");
    // Embedded definitions and blank selections never open a missing linked file.
    let mut embedded_missing = embedded_scene.clone();
    embedded_missing.set_audio_downmix_preset_file("../presets/missing.json");
    let embedded_missing_path = dir.join("levels/EmbeddedMissing.json");
    save_scene(&embedded_missing, &embedded_missing_path).unwrap();
    let embedded_missing_loaded = load_scene(&embedded_missing_path).unwrap();
    assert_eq!(
        embedded_missing_loaded
            .audio_downmix_presets()
            .get("Shared A"),
        Some(clean_embedded_a.clone())
    );
    let mut blank = Scene::new("blank-link");
    blank.set_audio_downmix_preset_file("../presets/missing.json");
    let blank_path = dir.join("levels/Blank.json");
    save_scene(&blank, &blank_path).unwrap();
    assert!(load_scene(&blank_path)
        .unwrap()
        .audio_downmix_presets()
        .is_empty());

    // Project settings resolve a link relative to the settings file the same way.
    let settings_path = dir.join("ProjectSettings.json");
    let mut settings = ProjectSettings::new("Demo", "3d").unwrap();
    assert_eq!(settings.audio_downmix_preset_file(), None);
    assert!(!settings
        .to_json()
        .unwrap()
        .contains("audio_downmix_preset_file"));
    settings.set_audio_downmix_preset("Shared A");
    settings.set_audio_downmix_preset_file(" presets/shared.json ");
    assert_eq!(
        settings.audio_downmix_preset_file(),
        Some("presets/shared.json")
    );
    settings.save(&settings_path).unwrap();
    let settings_text = std::fs::read_to_string(&settings_path).unwrap();
    assert!(settings_text.contains("\"audio_downmix_preset_file\": \"presets/shared.json\""));
    let loaded_settings = ProjectSettings::load(&settings_path).unwrap();
    assert_eq!(
        loaded_settings.audio_downmix_preset_file(),
        Some("presets/shared.json")
    );
    assert!(loaded_settings.audio_downmix_presets().is_empty());
    assert_eq!(
        loaded_settings
            .resolved_audio_downmix_presets()
            .get("Shared A"),
        Some(clean_synced_a.clone())
    );
    assert_eq!(
        loaded_settings
            .resolved_audio_downmix_presets()
            .get("Shared C"),
        Some(clean_updated_c.clone())
    );
    let mut fresh_project = Engine::new();
    assert!(fresh_project.apply_project_audio_downmix_preset(&loaded_settings));
    assert_eq!(
        fresh_project.audio_downmix_options(),
        clean_synced_a.clone()
    );
    assert_eq!(
        fresh_project.scene_audio.downmix_options(),
        clean_synced_a.clone()
    );
    let settings_json = loaded_settings.to_json().unwrap();
    assert!(settings_json.contains("\"audio_downmix_preset_file\": \"presets/shared.json\""));
    assert!(!settings_json.contains("\"audio_downmix_presets\""));
    // Saving loaded settings keeps linked definitions runtime-only, so a shared-file update
    // after save flows into the next load and apply.
    loaded_settings.save(&settings_path).unwrap();
    let saved_settings = std::fs::read_to_string(&settings_path).unwrap();
    assert!(!saved_settings.contains("\"audio_downmix_presets\""));
    let synced_settings_a = DownmixOptions::new()
        .with_lfe_gain(0.55)
        .with_bass_redirect(95.0, 0.25);
    let clean_synced_settings_a = synced_settings_a.sanitized();
    let mut synced_settings_library = DownmixPresetLibrary::new();
    synced_settings_library.insert("Shared A", synced_settings_a);
    synced_settings_library.insert("Shared C", updated_c.clone());
    save_downmix_presets(&synced_settings_library, &shared).unwrap();
    let synced_settings = ProjectSettings::load(&settings_path).unwrap();
    assert_eq!(
        synced_settings
            .resolved_audio_downmix_presets()
            .get("Shared A"),
        Some(clean_synced_settings_a.clone())
    );
    let mut synced_project = Engine::new();
    synced_project.define_audio_downmix_preset("Shared A", updated_a.clone());
    assert!(synced_project.apply_project_audio_downmix_preset(&synced_settings));
    assert_eq!(
        synced_project.audio_downmix_options(),
        clean_synced_settings_a.clone()
    );
    assert!(
        synced_project.audio_downmix_presets().get("Shared A")
            == Some(clean_synced_settings_a.clone())
    );

    // Embedded project definitions win without reading the linked file.
    let mut embedded_settings = ProjectSettings::new("Demo", "3d").unwrap();
    assert_eq!(
        embedded_settings.set_audio_downmix_preset_with_options("Shared A", embedded_a.clone()),
        None
    );
    embedded_settings.set_audio_downmix_preset_file("presets/shared.json");
    embedded_settings.save(&settings_path).unwrap();
    let loaded_embedded = ProjectSettings::load(&settings_path).unwrap();
    assert_eq!(
        loaded_embedded.audio_downmix_presets().get("Shared A"),
        Some(clean_embedded_a.clone())
    );
    assert_eq!(
        loaded_embedded.audio_downmix_presets().get("Shared C"),
        None
    );
    assert_eq!(
        loaded_embedded
            .resolved_audio_downmix_presets()
            .get("Shared C"),
        None
    );
    loaded_embedded.save(&settings_path).unwrap();
    let embedded_settings_text = std::fs::read_to_string(&settings_path).unwrap();
    assert!(embedded_settings_text.contains("\"audio_downmix_presets\""));
    assert!(embedded_settings_text.contains("Shared A"));
    assert!(!embedded_settings_text.contains("Shared C"));

    // Project linked file failures and legacy name-only settings keep their rules.
    let mut bad_settings = ProjectSettings::new("Demo", "3d").unwrap();
    bad_settings.set_audio_downmix_preset("Shared A");
    bad_settings.set_audio_downmix_preset_file("presets/missing.json");
    bad_settings.save(&settings_path).unwrap();
    let error = ProjectSettings::load(&settings_path).unwrap_err();
    assert!(error.contains("linked downmix presets"), "{error}");
    assert!(error.contains("missing.json"), "{error}");
    let mut legacy_settings = ProjectSettings::new("Demo", "3d").unwrap();
    legacy_settings.set_audio_downmix_preset("Engine Only");
    let legacy_settings_path = dir.join("LegacySettings.json");
    legacy_settings.save(&legacy_settings_path).unwrap();
    let loaded_legacy_settings = ProjectSettings::load(&legacy_settings_path).unwrap();
    assert!(loaded_legacy_settings.audio_downmix_presets().is_empty());
    let mut legacy_project = Engine::new();
    legacy_project.define_audio_downmix_preset("Engine Only", updated_c.clone());
    assert!(legacy_project.apply_project_audio_downmix_preset(&loaded_legacy_settings));
    assert_eq!(
        legacy_project.audio_downmix_options(),
        clean_updated_c.clone()
    );
    let mut gap_settings = ProjectSettings::new("Demo", "3d").unwrap();
    gap_settings.set_audio_downmix_preset("Engine Only");
    gap_settings.set_audio_downmix_preset_file("presets/shared.json");
    gap_settings.save(&settings_path).unwrap();
    let gap_settings = ProjectSettings::load(&settings_path).unwrap();
    assert!(gap_settings.audio_downmix_presets().is_empty());
    assert_eq!(
        gap_settings
            .resolved_audio_downmix_presets()
            .get("Engine Only"),
        None
    );
    assert_eq!(
        gap_settings
            .resolved_audio_downmix_presets()
            .get("Shared C"),
        Some(clean_updated_c.clone())
    );
    let mut gap_project = Engine::new();
    gap_project.define_audio_downmix_preset("Engine Only", updated_c.clone());
    assert!(gap_project.apply_project_audio_downmix_preset(&gap_settings));
    assert_eq!(gap_project.audio_downmix_options(), clean_updated_c.clone());
    let mut blank_settings = ProjectSettings::new("Demo", "3d").unwrap();
    assert_eq!(blank_settings.audio_downmix_preset_file(), None);
    blank_settings.set_audio_downmix_preset_file("  ");
    assert_eq!(blank_settings.audio_downmix_preset_file(), None);
    blank_settings.set_audio_downmix_preset_file("presets/missing.json");
    blank_settings.set_audio_downmix_preset_file("");
    blank_settings.set_audio_downmix_preset_file("presets/missing.json");
    blank_settings.save(&settings_path).unwrap();
    let loaded_blank_settings = ProjectSettings::load(&settings_path).unwrap();
    assert!(loaded_blank_settings
        .resolved_audio_downmix_presets()
        .is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn channel_matrix_routes_through_clip_mix_builtin_and_scene_engines() {
    use crate::audio::{AudioEngine, ChannelMatrix, SceneAudioEngine};
    use crate::core::Scene;

    let frame = [0.5f32, 0.2, 0.1, 0.3, 0.4, 0.0];
    let clip = AudioClip::new("surround", 1_000, 6, frame.to_vec()).with_channel_mask(0x3F);
    let matrix = ChannelMatrix::new()
        .with_gain(0, 0, 0.25)
        .with_gain(0, 3, 0.5)
        .with_gain(1, 1, 0.75)
        .with_gain(2, 4, 0.5)
        .with_gain(3, 5, 0.25);
    let options = DownmixOptions::new()
        .with_center_gain(0.0)
        .with_lfe_gain(0.0)
        .with_bass_redirect(180.0, 1.0)
        .with_channel_matrix(matrix.clone());
    let clean_options = options.sanitized();
    assert_eq!(clean_options.channel_matrix, Some(matrix.sanitized()));

    for (channels, mask) in [(2u16, 0x3u32), (4, 0x33), (6, 0x3F), (8, 0x63F)] {
        let expected = clip.downmix_to_with_options(channels, mask, options.clone());

        let mixed =
            mix_clips_to_with_options(std::slice::from_ref(&clip), channels, mask, options.clone());
        assert_eq!((mixed.channels, mixed.channel_mask), (channels, mask));
        for (actual, want) in mixed.samples.iter().zip(&expected.samples) {
            assert!(
                (actual - want).abs() < 1e-5,
                "matrix mix_clips {channels}ch: {actual} vs {want}"
            );
        }

        let mut builtin_scene = Scene::new("matrix");
        let entity = builtin_scene.create_game_object("Surround");
        builtin_scene
            .get_mut(entity)
            .unwrap()
            .add(AudioSource::new(clip.clone()));
        let mut builtin = AudioEngine::new(1_000)
            .with_channels(channels)
            .with_channel_mask(mask)
            .with_downmix_options(options.clone());
        if channels > 2 {
            assert_eq!(builtin.channel_mask(), Some(mask));
        } else {
            assert_eq!(builtin.channel_mask(), None);
        }
        assert_eq!(builtin.mix(&mut builtin_scene, 1.0 / 1_000.0), 1);
        let builtin_out = builtin.take_buffer();
        for (actual, want) in builtin_out.iter().zip(&expected.samples) {
            assert!(
                (actual - want).abs() < 1e-5,
                "matrix builtin {channels}ch: {actual} vs {want}"
            );
        }
        let expected_mask = if channels > 2 { mask } else { 0 };
        let builtin_offline = builtin
            .render_to_buffer(&builtin_scene, 1.0 / 1_000.0)
            .unwrap();
        assert_eq!(builtin_offline.channel_mask, expected_mask);
        for (actual, want) in builtin_offline.samples.iter().zip(&expected.samples) {
            assert!(
                (actual - want).abs() < 1e-5,
                "matrix builtin offline {channels}ch: {actual} vs {want}"
            );
        }

        let mut core_scene = Scene::new("matrix");
        let entity = core_scene.create_game_object("Surround");
        core_scene
            .get_mut(entity)
            .unwrap()
            .add(AudioSource::new(clip.clone()));
        let mut core = SceneAudioEngine::new(1_000, channels)
            .with_channel_mask(mask)
            .with_downmix_options(options.clone());
        if channels > 2 {
            assert_eq!(core.channel_mask(), Some(mask));
        } else {
            assert_eq!(core.channel_mask(), None);
        }
        assert_eq!(core.mix(&mut core_scene, 1.0 / 1_000.0), 1);
        let core_out = core.take_buffer();
        assert_eq!(core_out.len(), expected.samples.len());
        for (actual, want) in core_out.iter().zip(&expected.samples) {
            assert!(
                (actual - want).abs() < 1e-5,
                "matrix core {channels}ch: {actual} vs {want}"
            );
        }
        for (core_sample, builtin_sample) in core_out.iter().zip(&builtin_out) {
            assert!(
                (core_sample - builtin_sample).abs() < 1e-5,
                "matrix parity {channels}ch: {core_sample} vs {builtin_sample}"
            );
        }
        let core_offline = core.render_to_buffer(&core_scene, 1.0 / 1_000.0).unwrap();
        assert_eq!(core_offline.channel_mask, expected_mask);
        for (actual, want) in core_offline.samples.iter().zip(&expected.samples) {
            assert!(
                (actual - want).abs() < 1e-5,
                "matrix core offline {channels}ch: {actual} vs {want}"
            );
        }
    }
}

#[test]
fn linked_downmix_presets_refresh_live_without_reopening_scene_or_project() {
    use crate::assets::{load_scene, save_downmix_presets, save_scene, ProjectSettings};
    use crate::audio::{ChannelMatrix, DownmixPresetLibrary};
    use crate::core::Scene;
    use crate::engine::Engine;

    let dir =
        std::env::temp_dir().join(format!("runity_live_linked_presets_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let shared = dir.join("presets/shared.json");
    let scene_path = dir.join("Scenes/shot.runity.json");
    let settings_path = dir.join("Settings/ProjectSettings.json");

    let live_v1 = DownmixOptions::new()
        .with_lfe_gain(0.2)
        .with_center_gain(0.4);
    let mut library = DownmixPresetLibrary::new();
    library.insert("Live", live_v1.clone());
    library.insert("Old Only", DownmixOptions::new().with_center_gain(0.1));
    save_downmix_presets(&library, &shared).unwrap();

    let mut scene = Scene::new("LiveScene");
    scene.set_audio_downmix_preset_file("../presets/shared.json");
    scene.set_audio_downmix_preset("Live");
    save_scene(&scene, &scene_path).unwrap();

    let settings = {
        let mut settings = ProjectSettings::new("LiveProject", "3d").unwrap();
        settings.set_audio_downmix_preset_file("../presets/shared.json");
        settings.set_audio_downmix_preset("Live");
        settings.save(&settings_path).unwrap();
        settings
    };

    // Initial load resolves relative links for both Scene::load and assets::load_scene.
    let mut scene = Scene::load(&scene_path).unwrap();
    assert_eq!(
        scene.audio_downmix_preset_options("Live").unwrap().lfe_gain,
        0.2
    );
    assert_eq!(scene.audio_downmix_linked_presets().len(), 2);
    let loaded_asset_scene = load_scene(&scene_path).unwrap();
    assert_eq!(loaded_asset_scene.audio_downmix_linked_presets().len(), 2);

    // Update the shared file and refresh the open scene without reopening it.
    let live_v2 = DownmixOptions::new()
        .with_lfe_gain(0.75)
        .with_center_gain(0.5)
        .with_channel_matrix(ChannelMatrix::new().with_gain(0, 0, 0.5));
    let mut library = DownmixPresetLibrary::new();
    library.insert("Live", live_v2.clone());
    library.insert("Extra", DownmixOptions::new().with_left_gain(0.25));
    save_downmix_presets(&library, &shared).unwrap();
    assert!(scene.refresh_linked_audio_downmix_presets().unwrap());
    assert_eq!(
        scene.audio_downmix_preset_options("Live"),
        Some(live_v2.sanitized())
    );
    assert!(scene.audio_downmix_preset_options("Old Only").is_none());
    assert!(scene.audio_downmix_preset_options("Extra").is_some());
    assert_eq!(scene.audio_downmix_linked_presets().len(), 2);
    assert!(scene.audio_downmix_presets.is_empty());
    scene.save(&scene_path).unwrap();
    assert!(scene.refresh_linked_audio_downmix_presets().unwrap());
    assert_eq!(
        scene.audio_downmix_preset_options("Live"),
        Some(live_v2.sanitized())
    );

    // Engine helper refreshes then reapplies the selected preset on both backends.
    let mut engine = Engine::with_scene(load_scene(&scene_path).unwrap());
    assert!(engine.apply_scene_audio_downmix_preset());
    assert_eq!(engine.audio_downmix_options().lfe_gain, 0.75);
    let live_v3 = DownmixOptions::new()
        .with_lfe_gain(0.35)
        .with_center_gain(0.65);
    let mut library = DownmixPresetLibrary::new();
    library.insert("Live", live_v3.clone());
    save_downmix_presets(&library, &shared).unwrap();
    assert!(scene.refresh_linked_audio_downmix_presets().unwrap());
    assert_eq!(
        scene.audio_downmix_preset_options("Live"),
        Some(live_v3.sanitized())
    );
    assert!(engine.refresh_scene_audio_downmix_preset().unwrap());
    assert_eq!(
        engine.audio_downmix_options().sanitized(),
        live_v3.sanitized()
    );
    assert_eq!(
        engine.scene_audio.downmix_options().sanitized(),
        live_v3.sanitized()
    );
    assert_eq!(
        engine.scene.audio_downmix_preset_options("Live"),
        Some(live_v3.sanitized())
    );
    assert!(engine.scene.audio_downmix_preset_options("Extra").is_none());

    // Removing the selected linked preset clears stale backend mirrors and leaves options.
    let mut library = DownmixPresetLibrary::new();
    library.insert("Extra", DownmixOptions::new().with_left_gain(0.25));
    save_downmix_presets(&library, &shared).unwrap();
    assert!(engine.refresh_scene_audio_downmix_preset().unwrap());
    assert!(engine.scene.audio_downmix_preset_options("Live").is_none());
    assert!(engine.audio.downmix_presets().get("Live").is_none());
    assert!(engine.scene_audio.downmix_presets().get("Live").is_none());
    assert_eq!(
        engine.audio_downmix_options().sanitized(),
        live_v3.sanitized()
    );
    let mut library = DownmixPresetLibrary::new();
    library.insert("Live", live_v3.clone());
    save_downmix_presets(&library, &shared).unwrap();
    assert!(engine.refresh_scene_audio_downmix_preset().unwrap());
    assert_eq!(
        engine.scene.audio_downmix_preset_options("Live"),
        Some(live_v3.sanitized())
    );

    // Broken or missing shared files keep the previous scene cache and backend options.
    std::fs::write(&shared, "{ not json").unwrap();
    let err = engine
        .scene
        .refresh_linked_audio_downmix_presets()
        .unwrap_err();
    assert!(
        err.contains("failed to load linked downmix presets"),
        "{err}"
    );
    assert_eq!(
        engine.scene.audio_downmix_preset_options("Live"),
        Some(live_v3.sanitized())
    );
    let err = engine.refresh_scene_audio_downmix_preset().unwrap_err();
    assert!(
        err.contains("failed to load linked downmix presets"),
        "{err}"
    );
    assert_eq!(
        engine.audio_downmix_options().sanitized(),
        live_v3.sanitized()
    );
    assert_eq!(
        engine.scene_audio.downmix_options().sanitized(),
        live_v3.sanitized()
    );
    std::fs::remove_file(&shared).unwrap();
    assert!(scene.refresh_linked_audio_downmix_presets().is_err());
    assert_eq!(
        scene.audio_downmix_preset_options("Live"),
        Some(live_v3.sanitized())
    );

    // Embedded selection and no selection need no linked file: Ok(false), even when the link
    // points at a missing file, and stale linked entries are cleared.
    let embedded_path = dir.join("Scenes/embedded.runity.json");
    let mut embedded = Scene::new("Embedded");
    embedded.set_audio_downmix_preset_file("../presets/shared.json");
    embedded
        .set_audio_downmix_preset_with_options("Live", DownmixOptions::new().with_lfe_gain(0.9));
    save_scene(&embedded, &embedded_path).unwrap();
    let mut embedded = Scene::load(&embedded_path).unwrap();
    assert!(embedded.audio_downmix_linked_presets().is_empty());
    assert!(!embedded.refresh_linked_audio_downmix_presets().unwrap());
    assert_eq!(
        embedded
            .audio_downmix_preset_options("Live")
            .unwrap()
            .lfe_gain,
        0.9
    );
    let mut embedded_engine = Engine::with_scene(embedded.clone());
    assert!(!embedded_engine
        .refresh_scene_audio_downmix_preset()
        .unwrap());
    assert_eq!(embedded_engine.audio_downmix_options().lfe_gain, 0.9);
    let no_selection_path = dir.join("Scenes/no_selection.runity.json");
    let mut no_selection = Scene::new("NoSelection");
    no_selection.set_audio_downmix_preset_file("../presets/shared.json");
    save_scene(&no_selection, &no_selection_path).unwrap();
    let mut no_selection = Scene::load(&no_selection_path).unwrap();
    assert!(!no_selection.refresh_linked_audio_downmix_presets().unwrap());

    // Scenes without a saved source path need an explicit source file for refresh; the
    // explicit path is remembered for later no-argument refreshes.
    let live_v4 = DownmixOptions::new().with_lfe_gain(0.55);
    let mut library = DownmixPresetLibrary::new();
    library.insert("Live", live_v4.clone());
    save_downmix_presets(&library, &shared).unwrap();
    let mut manual = Scene::new("Manual");
    manual.set_audio_downmix_preset_file("../presets/shared.json");
    manual.set_audio_downmix_preset("Live");
    let err = manual.refresh_linked_audio_downmix_presets().unwrap_err();
    assert!(err.contains("no source file path"), "{err}");
    assert!(manual
        .refresh_linked_audio_downmix_presets_from(&scene_path)
        .unwrap());
    assert_eq!(
        manual.audio_downmix_preset_options("Live"),
        Some(live_v4.sanitized())
    );
    let live_v5 = DownmixOptions::new().with_lfe_gain(0.65);
    let mut library = DownmixPresetLibrary::new();
    library.insert("Live", live_v5.clone());
    save_downmix_presets(&library, &shared).unwrap();
    assert!(manual.refresh_linked_audio_downmix_presets().unwrap());
    assert_eq!(
        manual.audio_downmix_preset_options("Live"),
        Some(live_v5.sanitized())
    );

    // Project settings: load, equality ignoring runtime fields, live refresh, engine reapply.
    let mut project = ProjectSettings::load(&settings_path).unwrap();
    assert_eq!(project, settings);
    assert_eq!(
        project.audio_downmix_preset_options("Live"),
        Some(live_v5.sanitized())
    );
    assert!(project
        .audio_downmix_linked_presets()
        .get("Extra")
        .is_none());
    let live_v6 = DownmixOptions::new()
        .with_lfe_gain(0.85)
        .with_center_gain(0.15);
    let mut library = DownmixPresetLibrary::new();
    library.insert("Live", live_v6.clone());
    save_downmix_presets(&library, &shared).unwrap();
    assert!(project.refresh_linked_audio_downmix_presets().unwrap());
    assert_eq!(
        project.audio_downmix_preset_options("Live"),
        Some(live_v6.sanitized())
    );
    let mut project_engine = Engine::new();
    assert!(project_engine.apply_project_audio_downmix_preset(&project));
    assert_eq!(
        project_engine.audio_downmix_options().sanitized(),
        live_v6.sanitized()
    );
    let live_v7 = DownmixOptions::new().with_lfe_gain(0.3);
    let mut library = DownmixPresetLibrary::new();
    library.insert("Live", live_v7.clone());
    save_downmix_presets(&library, &shared).unwrap();
    assert!(project_engine
        .refresh_project_audio_downmix_preset(&mut project)
        .unwrap());
    assert_eq!(
        project.audio_downmix_preset_options("Live"),
        Some(live_v7.sanitized())
    );
    assert_eq!(
        project_engine.audio_downmix_options().sanitized(),
        live_v7.sanitized()
    );
    assert_eq!(
        project_engine.scene_audio.downmix_options().sanitized(),
        live_v7.sanitized()
    );

    // Broken project link preserves old cache and applied backend options.
    std::fs::write(&shared, "{ not json").unwrap();
    let err = project_engine
        .refresh_project_audio_downmix_preset(&mut project)
        .unwrap_err();
    assert!(
        err.contains("failed to load linked downmix presets"),
        "{err}"
    );
    assert_eq!(
        project.audio_downmix_preset_options("Live"),
        Some(live_v7.sanitized())
    );
    assert_eq!(
        project_engine.audio_downmix_options().sanitized(),
        live_v7.sanitized()
    );
    std::fs::remove_file(&shared).unwrap();
    assert!(project.refresh_linked_audio_downmix_presets().is_err());
    assert_eq!(
        project.audio_downmix_preset_options("Live"),
        Some(live_v7.sanitized())
    );

    // Project settings without a saved source path need an explicit path; equality compares
    // only saved fields, so runtime linked data and source paths do not affect it.
    let live_v8 = DownmixOptions::new().with_lfe_gain(0.45);
    let mut library = DownmixPresetLibrary::new();
    library.insert("Live", live_v8.clone());
    save_downmix_presets(&library, &shared).unwrap();
    let mut manual_project = ProjectSettings::new("ManualProject", "3d").unwrap();
    manual_project.set_audio_downmix_preset_file("../presets/shared.json");
    manual_project.set_audio_downmix_preset("Live");
    let err = manual_project
        .refresh_linked_audio_downmix_presets()
        .unwrap_err();
    assert!(err.contains("no source file path"), "{err}");
    assert!(manual_project
        .refresh_linked_audio_downmix_presets_from(&settings_path)
        .unwrap());
    assert_eq!(
        manual_project.audio_downmix_preset_options("Live"),
        Some(live_v8.sanitized())
    );
    let live_v9 = DownmixOptions::new().with_lfe_gain(0.05);
    let mut library = DownmixPresetLibrary::new();
    library.insert("Live", live_v9.clone());
    save_downmix_presets(&library, &shared).unwrap();
    assert!(manual_project
        .refresh_linked_audio_downmix_presets()
        .unwrap());
    assert_eq!(
        manual_project.audio_downmix_preset_options("Live"),
        Some(live_v9.sanitized())
    );
    let parsed = ProjectSettings::from_json(&manual_project.to_json().unwrap()).unwrap();
    assert_eq!(parsed, manual_project);
    let _ = std::fs::remove_dir_all(&dir);
}
