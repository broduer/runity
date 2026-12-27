//! Audio runtime tests.

use super::*;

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
