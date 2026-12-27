use std::sync::Arc;

use audio::{
    decode_wav, encode_wav, encode_wav_with, load_wav, mix_sources, spatial_lane_gains,
    speaker_lane_map, write_wav, write_wav_with, AudioClip, AudioEngine, AudioMixer, AudioSource,
    ChannelMatrix, ClipHandle, CrossoverFilter, DownmixOptions, DownmixPlan, DownmixPreset,
    DownmixPresetLibrary, DownmixProcessor, NullAudioEngine, PlayState, SpatialListener,
    WavEncoding, WavStream, WideDownmixProcessor, CHANNEL_MATRIX_SIZE, DOWNMIX_PRESET_VERSION,
};

fn wav_bytes(audio_format: u16, channels: u16, rate: u32, bits: u16, data: &[u8]) -> Vec<u8> {
    let block_align = channels * (bits / 8);
    let byte_rate = rate * block_align as u32;
    let data_len = data.len() as u32;
    let mut bytes = Vec::with_capacity(44 + data.len());
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
    bytes.extend_from_slice(b"WAVE");
    bytes.extend_from_slice(b"fmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&audio_format.to_le_bytes());
    bytes.extend_from_slice(&channels.to_le_bytes());
    bytes.extend_from_slice(&rate.to_le_bytes());
    bytes.extend_from_slice(&byte_rate.to_le_bytes());
    bytes.extend_from_slice(&block_align.to_le_bytes());
    bytes.extend_from_slice(&bits.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_len.to_le_bytes());
    bytes.extend_from_slice(data);
    bytes
}

fn riff_with_chunks(chunks: &[(&[u8; 4], &[u8])]) -> Vec<u8> {
    let mut body = Vec::new();
    for (id, data) in chunks {
        body.extend_from_slice(*id);
        body.extend_from_slice(&(data.len() as u32).to_le_bytes());
        body.extend_from_slice(data);
        if data.len() % 2 == 1 {
            body.push(0);
        }
    }
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&((4 + body.len()) as u32).to_le_bytes());
    bytes.extend_from_slice(b"WAVE");
    bytes.extend_from_slice(&body);
    bytes
}

fn approx(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-4
}

fn extend_i24(data: &mut Vec<u8>, values: &[i32]) {
    for &value in values {
        let bytes = value.to_le_bytes();
        data.extend_from_slice(&bytes[..3]);
    }
}

fn float_bytes(values: &[f32]) -> Vec<u8> {
    let mut data = Vec::with_capacity(values.len() * 4);
    for value in values {
        data.extend_from_slice(&value.to_le_bytes());
    }
    data
}

fn extensible_fmt_body(
    subformat: u32,
    channels: u16,
    rate: u32,
    bits: u16,
    valid_bits: u16,
    channel_mask: u32,
) -> Vec<u8> {
    let block_align = channels * (bits / 8);
    let byte_rate = rate * block_align as u32;
    let mut body = Vec::with_capacity(40);
    body.extend_from_slice(&0xFFFEu16.to_le_bytes());
    body.extend_from_slice(&channels.to_le_bytes());
    body.extend_from_slice(&rate.to_le_bytes());
    body.extend_from_slice(&byte_rate.to_le_bytes());
    body.extend_from_slice(&block_align.to_le_bytes());
    body.extend_from_slice(&bits.to_le_bytes());
    body.extend_from_slice(&22u16.to_le_bytes());
    body.extend_from_slice(&valid_bits.to_le_bytes());
    body.extend_from_slice(&channel_mask.to_le_bytes());
    body.extend_from_slice(&subformat.to_le_bytes());
    body.extend_from_slice(&[
        0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71,
    ]);
    body
}

fn assert_samples(actual: &[f32], expected: &[f32]) {
    assert_eq!(actual.len(), expected.len(), "sample count");
    for (index, (a, e)) in actual.iter().zip(expected).enumerate() {
        assert!(approx(*a, *e), "sample {index}: got {a}, expected {e}");
    }
}

#[test]
fn clip_constructor_keeps_whole_frames_and_sanitizes_samples() {
    let clip = AudioClip::new(vec![0.5, -0.5, f32::NAN, 2.0, -2.0], 8_000, 2);
    assert_eq!(clip.channels, 2);
    assert_eq!(clip.frames(), 2);
    assert_eq!(clip.samples, vec![0.5, -0.5, 0.0, 1.0]);
    assert!(approx(clip.duration(), 2.0 / 8_000.0));
    assert_eq!(clip.sample(0, 0), 0.5);
    assert_eq!(clip.sample(1, 1), 1.0);
    assert_eq!(clip.sample(9, 0), 0.0);
    assert_eq!(clip.sample(0, 9), 0.0);

    let mono = AudioClip::from_samples(vec![0.25, 0.75], 8_000, 0);
    assert_eq!(mono.channels, 1);
    assert_eq!(mono.samples, vec![0.25, 0.75]);
    assert!(!mono.is_empty());
    assert!(AudioClip::silence(0, 8_000, 2).is_empty());
    assert_eq!(AudioClip::silence(3, 8_000, 2).samples.len(), 6);
    assert!(AudioClip::mono(vec![0.0], 0).is_empty());

    // Clip handles compare by shared allocation, so equal samples in separate handles differ.
    let handle = ClipHandle::new(mono.clone());
    let handle_clone = handle.clone();
    assert_eq!(handle, handle_clone);
    assert_eq!(handle.clip(), &mono);
    assert_eq!(handle.strong_count(), 2);
    assert_ne!(handle, ClipHandle::new(mono.clone()));
    let from_arc = ClipHandle::from_arc(Arc::new(mono.clone()));
    assert_eq!(from_arc.clip(), &mono);
    assert_eq!(from_arc.strong_count(), 1);
}

#[test]
fn wav_loader_reads_16_bit_mono_and_stereo() {
    let mut mono_data = Vec::new();
    for value in [-32768i16, 0, 16384, 32767] {
        mono_data.extend_from_slice(&value.to_le_bytes());
    }
    let mono = AudioClip::from_wav_bytes(&wav_bytes(1, 1, 8_000, 16, &mono_data)).unwrap();
    assert_eq!(mono.sample_rate, 8_000);
    assert_eq!(mono.channels, 1);
    assert_eq!(mono.frames(), 4);
    assert_samples(&mono.samples, &[-1.0, 0.0, 0.5, 32767.0 / 32768.0]);

    let mut stereo_data = Vec::new();
    for value in [1000i16, -1000, 32767, -32768] {
        stereo_data.extend_from_slice(&value.to_le_bytes());
    }
    let stereo = AudioClip::from_wav_bytes(&wav_bytes(1, 2, 44_100, 16, &stereo_data)).unwrap();
    assert_eq!(stereo.sample_rate, 44_100);
    assert_eq!(stereo.channels, 2);
    assert_eq!(stereo.frames(), 2);
    assert!(approx(stereo.sample(0, 0), 1000.0 / 32768.0));
    assert!(approx(stereo.sample(0, 1), -1000.0 / 32768.0));
    assert!(approx(stereo.sample(1, 0), 32767.0 / 32768.0));
    assert_eq!(stereo.sample(1, 1), -1.0);
}

#[test]
fn wav_loader_reads_8_bit_mono_and_stereo_and_skips_extra_chunks() {
    let mono = decode_wav(&wav_bytes(1, 1, 11_025, 8, &[0, 64, 128, 192, 255])).unwrap();
    assert_eq!(mono.channels, 1);
    assert_eq!(mono.frames(), 5);
    assert_samples(&mono.samples, &[-1.0, -0.5, 0.0, 0.5, 127.0 / 128.0]);

    let stereo = AudioClip::from_wav_bytes(&wav_bytes(1, 2, 8_000, 8, &[255, 0, 128, 64])).unwrap();
    assert_eq!(stereo.channels, 2);
    assert_eq!(stereo.frames(), 2);
    assert_samples(&stereo.samples, &[127.0 / 128.0, -1.0, 0.0, -0.5]);

    // Insert an odd-sized JUNK chunk before fmt and a LIST chunk between fmt and data.
    let base = wav_bytes(1, 1, 8_000, 8, &[128, 192]);
    let fmt_chunk = &base[12..36];
    let data_chunk = &base[36..];
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"RIFF");
    let junk_body = b"abc";
    let list_body = b"INFO";
    let total = 4 + (8 + 4) + fmt_chunk.len() + (8 + list_body.len()) + data_chunk.len();
    bytes.extend_from_slice(&(total as u32).to_le_bytes());
    bytes.extend_from_slice(b"WAVE");
    bytes.extend_from_slice(b"JUNK");
    bytes.extend_from_slice(&(junk_body.len() as u32).to_le_bytes());
    bytes.extend_from_slice(junk_body);
    bytes.push(0);
    bytes.extend_from_slice(fmt_chunk);
    bytes.extend_from_slice(b"LIST");
    bytes.extend_from_slice(&(list_body.len() as u32).to_le_bytes());
    bytes.extend_from_slice(list_body);
    bytes.extend_from_slice(data_chunk);
    let clip = decode_wav(&bytes).unwrap();
    assert_eq!(clip.frames(), 2);
    assert_samples(&clip.samples, &[0.0, 0.5]);
}

#[test]
fn wav_loader_rejects_malformed_headers_and_unsupported_formats() {
    let valid = wav_bytes(1, 1, 8_000, 16, &[0, 0, 0, 0]);
    assert!(decode_wav(b"RIFF").is_err());
    assert!(decode_wav(&[]).is_err());

    let mut bad_riff = valid.clone();
    bad_riff[0..4].copy_from_slice(b"NOPE");
    assert!(decode_wav(&bad_riff).is_err());

    let mut bad_wave = valid.clone();
    bad_wave[8..12].copy_from_slice(b"NOPE");
    assert!(decode_wav(&bad_wave).is_err());

    assert!(decode_wav(&valid[..valid.len() - 1]).is_err());
    let mut huge_riff = valid.clone();
    huge_riff[4..8].copy_from_slice(&999_999u32.to_le_bytes());
    assert!(decode_wav(&huge_riff).is_err());

    // Unsupported float bit depth, format, channel count, bits, sample rate, block align and
    // byte rate are rejected.
    assert!(decode_wav(&wav_bytes(3, 1, 8_000, 16, &[0, 0])).is_err());
    assert!(decode_wav(&wav_bytes(2, 1, 8_000, 16, &[0, 0])).is_err());
    assert!(decode_wav(&wav_bytes(1, 0, 8_000, 16, &[])).is_err());
    assert!(decode_wav(&wav_bytes(1, 33, 8_000, 8, &[0; 33])).is_err());
    assert!(decode_wav(&wav_bytes(1, 1, 8_000, 64, &[0; 8])).is_err());
    assert!(decode_wav(&wav_bytes(1, 1, 0, 16, &[0, 0])).is_err());
    let mut bad_align = valid.clone();
    bad_align[32..34].copy_from_slice(&99u16.to_le_bytes());
    assert!(decode_wav(&bad_align).is_err());
    let mut bad_rate = valid.clone();
    bad_rate[28..32].copy_from_slice(&1u32.to_le_bytes());
    assert!(decode_wav(&bad_rate).is_err());

    // Missing fmt or data chunks.
    let mut only_fmt = Vec::new();
    only_fmt.extend_from_slice(b"RIFF");
    only_fmt.extend_from_slice(&28u32.to_le_bytes());
    only_fmt.extend_from_slice(b"WAVE");
    only_fmt.extend_from_slice(&valid[12..36]);
    assert!(decode_wav(&only_fmt).is_err());

    let mut only_data = Vec::new();
    only_data.extend_from_slice(b"RIFF");
    only_data.extend_from_slice(&20u32.to_le_bytes());
    only_data.extend_from_slice(b"WAVE");
    only_data.extend_from_slice(&valid[36..]);
    assert!(decode_wav(&only_data).is_err());

    // A fmt chunk shorter than 16 bytes and a truncated chunk body.
    let mut short_fmt = Vec::new();
    short_fmt.extend_from_slice(b"RIFF");
    short_fmt.extend_from_slice(&20u32.to_le_bytes());
    short_fmt.extend_from_slice(b"WAVE");
    short_fmt.extend_from_slice(b"fmt ");
    short_fmt.extend_from_slice(&8u32.to_le_bytes());
    short_fmt.extend_from_slice(&[0; 8]);
    assert!(decode_wav(&short_fmt).is_err());

    let mut truncated_body = Vec::new();
    truncated_body.extend_from_slice(b"RIFF");
    truncated_body.extend_from_slice(&40u32.to_le_bytes());
    truncated_body.extend_from_slice(b"WAVE");
    truncated_body.extend_from_slice(b"fmt ");
    truncated_body.extend_from_slice(&80u32.to_le_bytes());
    truncated_body.extend_from_slice(&[0; 16]);
    assert!(decode_wav(&truncated_body).is_err());

    // A stereo 16-bit data chunk with an odd byte count is not a whole frame.
    assert!(decode_wav(&wav_bytes(1, 2, 8_000, 16, &[0, 0, 0])).is_err());

    // Duplicate fmt/data chunks and data before fmt are rejected.
    let fmt_body = &valid[20..36];
    let data_body = &valid[44..];
    assert!(decode_wav(&riff_with_chunks(&[
        (b"fmt ", fmt_body),
        (b"fmt ", fmt_body),
        (b"data", data_body),
    ]))
    .is_err());
    assert!(decode_wav(&riff_with_chunks(&[
        (b"data", data_body),
        (b"fmt ", fmt_body),
    ]))
    .is_err());
    assert!(decode_wav(&riff_with_chunks(&[
        (b"fmt ", fmt_body),
        (b"data", data_body),
        (b"data", data_body),
    ]))
    .is_err());

    // A declared RIFF body with fewer than 8 trailing bytes cannot be a chunk header.
    let mut trailing = valid.clone();
    trailing.extend_from_slice(&[0, 0, 0]);
    let size = (trailing.len() - 8) as u32;
    trailing[4..8].copy_from_slice(&size.to_le_bytes());
    assert!(decode_wav(&trailing).is_err());

    assert!(load_wav("/definitely/missing/audio_core_test.wav").is_err());
}

#[test]
fn wav_writer_round_trips_and_writes_files() {
    let mono = AudioClip::mono(vec![0.0, 0.25, -0.5, 1.0], 8_000);
    let bytes = encode_wav(&mono).unwrap();
    assert_eq!(bytes.len(), 44 + mono.samples.len() * 2);
    let decoded = AudioClip::from_wav_bytes(&bytes).unwrap();
    assert_eq!(decoded.sample_rate, 8_000);
    assert_eq!(decoded.channels, 1);
    assert_eq!(decoded.frames(), 4);
    for (actual, expected) in decoded.samples.iter().zip(&mono.samples) {
        assert!(
            approx(*actual, *expected),
            "got {actual}, expected {expected}"
        );
    }

    let stereo = AudioClip::stereo(vec![0.5, -0.5, 0.25, -0.25], 22_050);
    let decoded = stereo.to_wav_bytes().unwrap();
    let stereo_roundtrip = AudioClip::from_wav_bytes(&decoded).unwrap();
    assert_eq!(stereo_roundtrip.channels, 2);
    assert_eq!(stereo_roundtrip.sample_rate, 22_050);
    for (actual, expected) in stereo_roundtrip.samples.iter().zip(&stereo.samples) {
        assert!(
            approx(*actual, *expected),
            "got {actual}, expected {expected}"
        );
    }

    let path = std::env::temp_dir().join(format!("audio_core_wav_test_{}.wav", std::process::id()));
    write_wav(&mono, &path).unwrap();
    let loaded = load_wav(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    assert_eq!(loaded.channels, 1);
    assert_eq!(loaded.frames(), 4);

    let surround = encode_wav(&AudioClip::new(vec![0.0; 6], 8_000, 3)).unwrap();
    assert_eq!(decode_wav(&surround).unwrap().channels, 3);
    assert!(encode_wav(&AudioClip::new(vec![0.0; 33], 8_000, 33)).is_err());
    assert!(encode_wav(&AudioClip::mono(vec![0.0], 0)).is_err());
}

#[test]
fn null_engine_tracks_state_and_trait_commands() {
    let clip = AudioClip::mono(vec![0.1, 0.2, 0.3, 0.4], 8_000);
    let silent = AudioSource::silent();
    assert_eq!(silent.clip, None);
    assert!(silent.is_stopped());
    assert_eq!(silent.cursor_seconds(), 0.0);
    let mut with_clip = AudioSource::silent().with_clip(clip.clone());
    assert_eq!(
        with_clip.clip.as_ref().map(|handle| handle.clip()),
        Some(&clip)
    );
    with_clip.play();
    assert!(with_clip.is_playing());
    with_clip.set_clip(None);
    assert!(with_clip.is_stopped());
    assert_eq!(with_clip.clip, None);

    let mut source = AudioSource::new(clip);
    let mut null = NullAudioEngine::new();

    {
        let engine: &mut dyn AudioEngine = &mut null;
        engine.play(&mut source);
        assert_eq!(source.play_state, PlayState::Playing);
        assert_eq!(source.state(), PlayState::Playing);
        assert!(source.is_playing());

        source.seek_frames(3.0);
        assert!((source.cursor_seconds() - 3.0 / 8_000.0).abs() < 1e-12);
        source.set_looping(true);
        assert!(source.looping);
        source.set_looping(false);
        assert!(!source.looping);
        engine.pause(&mut source);
        assert_eq!(source.play_state, PlayState::Paused);
        assert!(source.is_paused());
        assert_eq!(source.cursor_frames(), 3.0);
        engine.play(&mut source);
        assert_eq!(source.play_state, PlayState::Playing);
        assert_eq!(source.cursor_frames(), 3.0, "play resumes a paused source");

        engine.set_volume(&mut source, 0.35);
        assert_eq!(source.volume, 0.35);
        engine.set_volume(&mut source, f32::NAN);
        assert_eq!(source.volume, 0.0);
        engine.set_volume(&mut source, 99.0);
        assert_eq!(source.volume, 8.0);
        engine.set_pitch(&mut source, 2.0);
        assert_eq!(source.pitch, 2.0);
        engine.set_pitch(&mut source, 0.0);
        assert_eq!(source.pitch, 1.0);
        engine.set_pitch(&mut source, f32::INFINITY);
        assert_eq!(source.pitch, 1.0);

        engine.update(0.1);
        engine.update(-1.0);
        engine.update(f32::NAN);
        engine.stop(&mut source);
        assert_eq!(source.play_state, PlayState::Stopped);
        assert!(source.is_stopped());
        assert_eq!(source.cursor_frames(), 0.0);
    }

    assert_eq!(null.updates(), 3);
    assert_eq!(null.last_delta(), 0.0);
    assert!((null.elapsed() - 0.1).abs() < 1e-6);
    assert_eq!(null.play_calls(), 2);
    assert_eq!(null.pause_calls(), 1);
    assert_eq!(null.stop_calls(), 1);
    null.reset();
    assert_eq!(null.elapsed(), 0.0);
    assert_eq!(null.updates(), 0);
    assert_eq!(null.play_calls(), 0);
}

#[test]
fn mixer_mixes_two_sources_and_clips_the_sum() {
    let clip_a = AudioClip::mono(vec![0.4; 4], 8_000);
    let clip_b = AudioClip::mono(vec![0.3; 4], 8_000);
    let mut source_a = AudioSource::new(clip_a).with_volume(0.5);
    let mut source_b = AudioSource::new(clip_b).with_volume(1.0);
    source_a.play();
    source_b.play();
    let mut mixer = AudioMixer::new(8_000, 1);
    let mut pair = [source_a, source_b];

    let output = mixer.mix(&mut pair, 4);
    assert_samples(&output, &[0.5; 4]);
    assert_eq!(pair[0].play_state, PlayState::Stopped);
    assert_eq!(pair[1].play_state, PlayState::Stopped);

    let output = mixer.mix(&mut pair, 4);
    assert_samples(&output, &[0.0; 4]);

    // Two loud sources sum above 1.0 and are clipped. The cursor advances while playing.
    let loud = AudioClip::mono(vec![0.8, -0.8, 0.8, -0.8], 8_000);
    let mut a = AudioSource::new(loud.clone());
    let mut b = AudioSource::new(loud);
    a.play();
    b.play();
    let mut loud_pair = [a, b];
    let clipped = mix_sources(&mut loud_pair, 8_000, 1, 2);
    assert_samples(&clipped, &[1.0, -1.0]);
    assert_eq!(loud_pair[0].play_state, PlayState::Playing);

    // Paused and stopped sources contribute silence, and clipping happens after all sources mix.
    let single = AudioClip::mono(vec![0.6, 0.6], 8_000);
    let mut paused = AudioSource::new(single.clone());
    paused.play();
    paused.pause();
    let mut stopped = AudioSource::new(single.clone());
    stopped.stop();
    let mut playing = AudioSource::new(single);
    playing.play();
    let mix = mixer.mix(&mut [paused, stopped, playing], 2);
    assert_samples(&mix, &[0.6, 0.6]);
}

#[test]
fn mixer_applies_volume_and_pitch_playback_rate() {
    let ramp = AudioClip::mono(vec![0.0, 0.25, 0.5, 0.75], 8_000);
    let mut mixer = AudioMixer::new(8_000, 1);

    let mut normal = AudioSource::new(ramp.clone());
    normal.play();
    let output = mixer.mix(std::slice::from_mut(&mut normal), 4);
    assert_samples(&output, &[0.0, 0.25, 0.5, 0.75]);
    assert_eq!(normal.play_state, PlayState::Stopped);
    assert_eq!(normal.cursor_frames(), 0.0);

    let mut fast = AudioSource::new(ramp.clone()).with_pitch(2.0);
    fast.play();
    let output = mixer.mix(std::slice::from_mut(&mut fast), 4);
    assert_samples(&output, &[0.0, 0.5, 0.0, 0.0]);
    assert_eq!(fast.play_state, PlayState::Stopped);

    let mut slow = AudioSource::new(ramp.clone()).with_pitch(0.5);
    slow.play();
    let output = mixer.mix(std::slice::from_mut(&mut slow), 4);
    assert_samples(&output, &[0.0, 0.125, 0.25, 0.375]);
    assert_eq!(slow.play_state, PlayState::Playing);
    assert!(approx(slow.cursor_frames() as f32, 2.0));
    let rest = mixer.mix(std::slice::from_mut(&mut slow), 4);
    assert_samples(&rest, &[0.5, 0.625, 0.75, 0.75]);
    assert_eq!(slow.play_state, PlayState::Stopped);

    let mut quiet = AudioSource::new(ramp.clone());
    quiet.set_volume(0.5);
    quiet.play();
    let output = mixer.mix(std::slice::from_mut(&mut quiet), 1);
    assert_samples(&output, &[0.0]);
    quiet.set_volume(0.25);
    let output = mixer.mix(std::slice::from_mut(&mut quiet), 1);
    assert_samples(&output, &[0.0625]);

    // Zero volume still advances the cursor so unmuting resumes at the right position.
    quiet.set_volume(0.0);
    let output = mixer.mix(std::slice::from_mut(&mut quiet), 1);
    assert_samples(&output, &[0.0]);
    assert!(approx(quiet.cursor_frames() as f32, 3.0));
    quiet.set_volume(1.0);
    let output = mixer.mix(std::slice::from_mut(&mut quiet), 1);
    assert_samples(&output, &[0.75]);
}

#[test]
fn mixer_loops_with_wrap_around() {
    let clip = AudioClip::mono(vec![0.1, 0.2, 0.3, 0.4], 8_000);
    let mut source = AudioSource::new(clip).with_looping(true);
    source.play();
    let mut mixer = AudioMixer::new(8_000, 1);

    let output = mixer.mix(std::slice::from_mut(&mut source), 6);
    assert_samples(&output, &[0.1, 0.2, 0.3, 0.4, 0.1, 0.2]);
    assert_eq!(source.play_state, PlayState::Playing);
    assert!((source.cursor_frames() - 2.0).abs() < 1e-6);

    let output = mixer.mix(std::slice::from_mut(&mut source), 2);
    assert_samples(&output, &[0.3, 0.4]);
    assert!((source.cursor_frames() - 0.0).abs() < 1e-6);
    assert_eq!(source.play_state, PlayState::Playing);

    // Pitch and looping combine: a step of 2.0 visits frames 0 and 2 and wraps back to 0.
    let mut fast = AudioSource::new(AudioClip::mono(vec![0.1, 0.2, 0.3, 0.4], 8_000))
        .with_looping(true)
        .with_pitch(2.0);
    fast.play();
    let output = mixer.mix(std::slice::from_mut(&mut fast), 4);
    assert_samples(&output, &[0.1, 0.3, 0.1, 0.3]);
    assert_eq!(fast.play_state, PlayState::Playing);

    // Fractional pitch interpolates across the loop seam.
    let mut half = AudioSource::new(AudioClip::mono(vec![0.1, 0.2, 0.3, 0.4], 8_000))
        .with_looping(true)
        .with_pitch(1.5);
    half.play();
    let output = mixer.mix(std::slice::from_mut(&mut half), 4);
    assert_samples(&output, &[0.1, 0.25, 0.4, 0.15]);
    assert_eq!(half.play_state, PlayState::Playing);
}

#[test]
fn mixer_pause_resume_and_stop_control_playback() {
    let clip = AudioClip::mono(vec![0.1, 0.2, 0.3, 0.4], 8_000);
    let mut source = AudioSource::new(clip);
    let mut engine = NullAudioEngine::new();
    let mut mixer = AudioMixer::new(8_000, 1);

    engine.play(&mut source);
    let first = mixer.mix(std::slice::from_mut(&mut source), 2);
    assert_samples(&first, &[0.1, 0.2]);
    assert!(approx(source.cursor_frames() as f32, 2.0));

    engine.pause(&mut source);
    let paused = mixer.mix(std::slice::from_mut(&mut source), 3);
    assert_samples(&paused, &[0.0, 0.0, 0.0]);
    assert_eq!(source.play_state, PlayState::Paused);
    assert!(
        approx(source.cursor_frames() as f32, 2.0),
        "pause keeps the cursor"
    );

    engine.play(&mut source);
    assert_eq!(source.play_state, PlayState::Playing);
    let resumed = mixer.mix(std::slice::from_mut(&mut source), 2);
    assert_samples(&resumed, &[0.3, 0.4]);
    assert_eq!(
        source.play_state,
        PlayState::Stopped,
        "non-looping clip ends"
    );

    engine.play(&mut source);
    assert_eq!(
        source.cursor_frames(),
        0.0,
        "play restarts a stopped source"
    );
    let restarted = mixer.mix(std::slice::from_mut(&mut source), 1);
    assert_samples(&restarted, &[0.1]);
    engine.stop(&mut source);
    assert_eq!(source.play_state, PlayState::Stopped);
    assert_eq!(source.cursor_frames(), 0.0);
    let stopped = mixer.mix(std::slice::from_mut(&mut source), 2);
    assert_samples(&stopped, &[0.0, 0.0]);
}

#[test]
fn mixer_converts_channels_and_sample_rates() {
    let stereo = AudioClip::stereo(vec![0.2, 0.4, 0.6, 0.8], 8_000);
    let mut source = AudioSource::new(stereo.clone());
    source.play();
    let mut stereo_mixer = AudioMixer::new(8_000, 2);
    let output = stereo_mixer.mix(std::slice::from_mut(&mut source), 2);
    assert_samples(&output, &[0.2, 0.4, 0.6, 0.8]);

    let mut mono_source = AudioSource::new(AudioClip::mono(vec![0.5, -0.5], 8_000));
    mono_source.play();
    let output = stereo_mixer.mix(std::slice::from_mut(&mut mono_source), 2);
    assert_samples(&output, &[0.5, 0.5, -0.5, -0.5]);

    let mut stereo_source = AudioSource::new(stereo);
    stereo_source.play();
    let mut mono_mixer = AudioMixer::new(8_000, 1);
    let output = mono_mixer.mix(std::slice::from_mut(&mut stereo_source), 2);
    assert_samples(&output, &[0.3, 0.7]);

    // Clip rate 4000 Hz mixed at 8000 Hz advances half a clip frame per output frame.
    let low_rate = AudioClip::mono(vec![0.2, 0.4, 0.8, 1.0], 4_000);
    let mut source = AudioSource::new(low_rate);
    source.play();
    let mut mixer = AudioMixer::new(8_000, 1);
    let output = mixer.mix(std::slice::from_mut(&mut source), 2);
    assert_samples(&output, &[0.2, 0.3]);
    assert!(approx(source.cursor_frames() as f32, 1.0));
    assert_eq!(source.play_state, PlayState::Playing);

    let mut timed = AudioSource::new(AudioClip::mono(vec![0.2; 8], 8_000));
    timed.play();
    let output = mono_mixer.mix_for(std::slice::from_mut(&mut timed), 0.001);
    assert_samples(&output, &[0.2; 8]);
    assert!(mono_mixer
        .mix_for(std::slice::from_mut(&mut timed), 0.0)
        .is_empty());
    assert!(mono_mixer
        .mix_for(std::slice::from_mut(&mut timed), f32::NAN)
        .is_empty());
    assert!(mono_mixer
        .mix_for(std::slice::from_mut(&mut timed), f32::MAX)
        .is_empty());
    assert!(mono_mixer
        .mix(std::slice::from_mut(&mut timed), usize::MAX)
        .is_empty());
}

#[test]
fn null_engine_commands_drive_mixer_output() {
    let clip = AudioClip::mono(vec![0.8; 8], 8_000);
    let mut source = AudioSource::new(clip);
    let mut engine = NullAudioEngine::new();
    let mut mixer = AudioMixer::new(8_000, 1);

    engine.play(&mut source);
    engine.set_volume(&mut source, 0.5);
    let output = mixer.mix(std::slice::from_mut(&mut source), 1);
    assert_samples(&output, &[0.4]);
    assert!((source.cursor_frames() - 1.0).abs() < 1e-6);

    engine.pause(&mut source);
    let output = mixer.mix(std::slice::from_mut(&mut source), 2);
    assert_samples(&output, &[0.0, 0.0]);
    assert!((source.cursor_frames() - 1.0).abs() < 1e-6);

    engine.play(&mut source);
    engine.set_pitch(&mut source, 2.0);
    let output = mixer.mix(std::slice::from_mut(&mut source), 1);
    assert_samples(&output, &[0.4]);
    assert!((source.cursor_frames() - 3.0).abs() < 1e-6);

    engine.set_volume(&mut source, 0.25);
    let output = mixer.mix(std::slice::from_mut(&mut source), 1);
    assert_samples(&output, &[0.2]);

    engine.stop(&mut source);
    assert_eq!(source.cursor_frames(), 0.0);
    let output = mixer.mix(std::slice::from_mut(&mut source), 1);
    assert_samples(&output, &[0.0]);
}

#[test]
fn mixer_applies_spatial_attenuation_and_stereo_panning() {
    let clip = AudioClip::mono(vec![0.5; 4], 8_000);
    let listener = SpatialListener::new([0.0, 0.0, 0.0], [1.0, 0.0, 0.0]);
    let mut mixer = AudioMixer::new(8_000, 2);

    // Halfway between min (1) and max (11): attenuation 0.5 and full right pan.
    let mut right = AudioSource::new(clip.clone())
        .with_position([6.0, 0.0, 0.0])
        .with_spatial(1.0, 1.0, 11.0);
    right.play();
    let output = mixer.mix_with_listener(std::slice::from_mut(&mut right), 2, Some(listener));
    assert_samples(&output, &[0.125, 0.375, 0.125, 0.375]);
    assert!(right.is_playing());

    // A source on the listener's left pans left.
    let mut left = AudioSource::new(clip.clone())
        .with_position([-6.0, 0.0, 0.0])
        .with_spatial(1.0, 1.0, 11.0);
    left.play();
    let output = mixer.mix_with_listener(std::slice::from_mut(&mut left), 1, Some(listener));
    assert_samples(&output, &[0.375, 0.125]);

    // A source straight ahead is centered, and a source inside min_distance is full gain.
    let mut ahead = AudioSource::new(clip.clone())
        .with_position([0.0, 0.0, 6.0])
        .with_spatial(1.0, 1.0, 11.0);
    ahead.play();
    let output = mixer.mix_with_listener(std::slice::from_mut(&mut ahead), 1, Some(listener));
    assert_samples(&output, &[0.25, 0.25]);

    let mut near = AudioSource::new(clip.clone())
        .with_position([0.5, 0.0, 0.0])
        .with_spatial(1.0, 1.0, 11.0);
    near.play();
    let output = mixer.mix_with_listener(std::slice::from_mut(&mut near), 1, Some(listener));
    assert_samples(&output, &[0.25, 0.75]);

    // Blend mixes spatial gain and pan with the 2D result: gain 0.75, pan 0.5.
    let mut blended = AudioSource::new(clip.clone())
        .with_position([6.0, 0.0, 0.0])
        .with_spatial(0.5, 1.0, 11.0);
    blended.play();
    let output = mixer.mix_with_listener(std::slice::from_mut(&mut blended), 1, Some(listener));
    assert_samples(&output, &[0.28125, 0.46875]);

    // At max_distance the source is silent but its cursor still advances.
    let mut far = AudioSource::new(clip.clone())
        .with_position([11.0, 0.0, 0.0])
        .with_spatial(1.0, 1.0, 11.0);
    far.play();
    let output = mixer.mix_with_listener(std::slice::from_mut(&mut far), 1, Some(listener));
    assert_samples(&output, &[0.0, 0.0]);
    assert!(far.is_playing());
    assert!(approx(far.cursor_frames() as f32, 1.0));

    // Moving the listener onto the source gives full volume and center pan.
    let moved = SpatialListener::new([6.0, 0.0, 0.0], [1.0, 0.0, 0.0]);
    let mut at_listener = AudioSource::new(clip.clone())
        .with_position([6.0, 0.0, 0.0])
        .with_spatial(1.0, 1.0, 11.0);
    at_listener.play();
    let output = mixer.mix_with_listener(std::slice::from_mut(&mut at_listener), 1, Some(moved));
    assert_samples(&output, &[0.5, 0.5]);

    // A rotated listener flips the pan side; non-unit right vectors are normalized.
    let rotated = SpatialListener::new([0.0, 0.0, 0.0], [-1.0, 0.0, 0.0]);
    let mut flipped = AudioSource::new(clip.clone())
        .with_position([6.0, 0.0, 0.0])
        .with_spatial(1.0, 1.0, 11.0);
    flipped.play();
    let output = mixer.mix_with_listener(std::slice::from_mut(&mut flipped), 1, Some(rotated));
    assert_samples(&output, &[0.375, 0.125]);

    let scaled = SpatialListener::new([0.0, 0.0, 0.0], [10.0, 0.0, 0.0]);
    let mut scaled_source = AudioSource::new(clip.clone())
        .with_position([6.0, 0.0, 0.0])
        .with_spatial(1.0, 1.0, 11.0);
    scaled_source.play();
    let output = mixer.mix_with_listener(std::slice::from_mut(&mut scaled_source), 1, Some(scaled));
    assert_samples(&output, &[0.125, 0.375]);

    // Timed and in-place spatial wrappers produce the same mix.
    let mut timed = AudioSource::new(clip.clone())
        .with_position([6.0, 0.0, 0.0])
        .with_spatial(1.0, 1.0, 11.0);
    timed.play();
    let output = mixer.mix_for_with_listener(
        std::slice::from_mut(&mut timed),
        1.0 / 8_000.0,
        Some(listener),
    );
    assert_samples(&output, &[0.125, 0.375]);

    let mut buffer = vec![0.0; 2];
    let mut into = AudioSource::new(clip)
        .with_position([-6.0, 0.0, 0.0])
        .with_spatial(1.0, 1.0, 11.0);
    into.play();
    mixer.mix_into_with_listener(std::slice::from_mut(&mut into), &mut buffer, Some(listener));
    assert_samples(&buffer, &[0.375, 0.125]);
}

#[test]
fn mixer_spatial_handles_missing_invalid_and_mono_inputs() {
    let clip = AudioClip::mono(vec![0.5; 4], 8_000);
    let listener = SpatialListener::new([0.0, 0.0, 0.0], [1.0, 0.0, 0.0]);
    let mut stereo = AudioMixer::new(8_000, 2);
    let mut mono = AudioMixer::new(8_000, 1);

    let default_listener = SpatialListener::default();
    assert_eq!(default_listener.position, [0.0, 0.0, 0.0]);
    assert_eq!(default_listener.right, [1.0, 0.0, 0.0]);

    // No listener, no position, or no blend keeps the source centered at full volume.
    let mut plain = AudioSource::new(clip.clone());
    plain.play();
    let output = stereo.mix(std::slice::from_mut(&mut plain), 1);
    assert_samples(&output, &[0.5, 0.5]);

    let mut no_position = AudioSource::new(clip.clone()).with_spatial(1.0, 1.0, 11.0);
    no_position.play();
    let output =
        stereo.mix_with_listener(std::slice::from_mut(&mut no_position), 1, Some(listener));
    assert_samples(&output, &[0.5, 0.5]);

    let mut no_listener = AudioSource::new(clip.clone())
        .with_position([6.0, 0.0, 0.0])
        .with_spatial(1.0, 1.0, 11.0);
    no_listener.play();
    let output = stereo.mix_with_listener(std::slice::from_mut(&mut no_listener), 1, None);
    assert_samples(&output, &[0.5, 0.5]);

    // Distance attenuation still applies with a zero right vector, but panning stays centered.
    let mut zero_right = AudioSource::new(clip.clone())
        .with_position([6.0, 0.0, 0.0])
        .with_spatial(1.0, 1.0, 11.0);
    zero_right.play();
    let silent_right = SpatialListener::new([0.0, 0.0, 0.0], [0.0, 0.0, 0.0]);
    let output =
        stereo.mix_with_listener(std::slice::from_mut(&mut zero_right), 1, Some(silent_right));
    assert_samples(&output, &[0.25, 0.25]);

    // Mono output attenuates by distance without stereo panning.
    let mut mono_source = AudioSource::new(clip.clone())
        .with_position([6.0, 0.0, 0.0])
        .with_spatial(1.0, 1.0, 11.0);
    mono_source.play();
    let output = mono.mix_with_listener(std::slice::from_mut(&mut mono_source), 1, Some(listener));
    assert_samples(&output, &[0.25]);

    // Non-finite spatial fields sanitize like the scene mixer.
    let mut invalid = AudioSource::new(clip.clone());
    invalid.position = Some([f32::NAN, 0.0, 0.0]);
    invalid.spatial_blend = f32::NAN;
    invalid.min_distance = f32::NAN;
    invalid.max_distance = f32::NAN;
    invalid.play();
    let output = stereo.mix_with_listener(std::slice::from_mut(&mut invalid), 1, Some(listener));
    assert_samples(&output, &[0.5, 0.5]);

    let mut infinite_blend = AudioSource::new(clip.clone()).with_position([6.0, 0.0, 0.0]);
    infinite_blend.spatial_blend = f32::INFINITY;
    infinite_blend.play();
    let output =
        stereo.mix_with_listener(std::slice::from_mut(&mut infinite_blend), 1, Some(listener));
    assert_samples(&output, &[0.5, 0.5]);

    let mut clamped = AudioSource::new(clip.clone()).with_position([6.0, 0.0, 0.0]);
    clamped.spatial_blend = 1.0;
    clamped.min_distance = -4.0;
    clamped.max_distance = 2.0;
    clamped.play();
    let output = stereo.mix_with_listener(std::slice::from_mut(&mut clamped), 1, Some(listener));
    assert_samples(&output, &[0.0, 0.0]);

    // Non-finite distance bounds fall back to 1.0 and 500.0.
    let mut fallback = AudioSource::new(clip.clone()).with_position([6.0, 0.0, 0.0]);
    fallback.spatial_blend = 1.0;
    fallback.min_distance = f32::INFINITY;
    fallback.max_distance = f32::NEG_INFINITY;
    fallback.play();
    let output = stereo.mix_with_listener(std::slice::from_mut(&mut fallback), 1, Some(listener));
    let atten = 494.0_f32 / 499.0;
    assert!((output[0] - 0.5 * atten * 0.5).abs() < 1e-4);
    assert!((output[1] - 0.5 * atten * 1.5).abs() < 1e-4);

    // Setter helpers clamp at set time, and clear_position makes the source 2D again.
    let mut set = AudioSource::new(clip);
    set.set_spatial(f32::NAN, -2.0, 0.5);
    assert_eq!(set.spatial_blend, 0.0);
    assert_eq!(set.min_distance, 0.0);
    assert_eq!(set.max_distance, 0.5);
    set.set_spatial(2.0, 5.0, 1.0);
    assert_eq!(set.spatial_blend, 1.0);
    assert_eq!(set.min_distance, 5.0);
    assert!((set.max_distance - 5.0001).abs() < 1e-5);
    set.set_position([1.0, 2.0, 3.0]);
    assert_eq!(set.position, Some([1.0, 2.0, 3.0]));
    set.clear_position();
    assert_eq!(set.position, None);
}

#[test]
fn mixer_spatial_pans_stereo_clips_and_sums_multiple_sources() {
    let stereo = AudioClip::stereo(vec![0.5, 0.25, 0.5, 0.25], 8_000);
    let listener = SpatialListener::new([0.0, 0.0, 0.0], [1.0, 0.0, 0.0]);
    let mut mixer = AudioMixer::new(8_000, 2);

    // At midpoint attenuation 0.5 with right pan: left gain 0.25, right gain 0.75. Stereo clip
    // channels stay separate: 0.5 * 0.25 = 0.125 and 0.25 * 0.75 = 0.1875.
    let mut right = AudioSource::new(stereo.clone())
        .with_position([6.0, 0.0, 0.0])
        .with_spatial(1.0, 1.0, 11.0);
    right.play();
    let output = mixer.mix_with_listener(std::slice::from_mut(&mut right), 1, Some(listener));
    assert_samples(&output, &[0.125, 0.1875]);

    // Mono output folds the stereo clip to 0.375 before applying distance attenuation.
    let mut mono_source = AudioSource::new(stereo)
        .with_position([6.0, 0.0, 0.0])
        .with_spatial(1.0, 1.0, 11.0);
    mono_source.play();
    let mut mono_mixer = AudioMixer::new(8_000, 1);
    let output =
        mono_mixer.mix_with_listener(std::slice::from_mut(&mut mono_source), 1, Some(listener));
    assert_samples(&output, &[0.1875]);

    // Two spatial mono sources sum per channel: left [0.375, 0.125] + right [0.125, 0.375].
    let clip = AudioClip::mono(vec![0.5; 4], 8_000);
    let mut left = AudioSource::new(clip.clone())
        .with_position([-6.0, 0.0, 0.0])
        .with_spatial(1.0, 1.0, 11.0);
    let mut right_source = AudioSource::new(clip)
        .with_position([6.0, 0.0, 0.0])
        .with_spatial(1.0, 1.0, 11.0);
    left.play();
    right_source.play();
    let mut pair = [left, right_source];
    let output = mixer.mix_with_listener(&mut pair, 1, Some(listener));
    assert_samples(&output, &[0.5, 0.5]);
}

#[test]
fn wav_loader_reads_24_and_32_bit_pcm() {
    let mut mono24 = Vec::new();
    extend_i24(&mut mono24, &[-8_388_608, -1, 0, 4_194_304, 8_388_607]);
    let clip = decode_wav(&wav_bytes(1, 1, 8_000, 24, &mono24)).unwrap();
    assert_eq!(clip.sample_rate, 8_000);
    assert_eq!(clip.channels, 1);
    assert_eq!(clip.frames(), 5);
    let expected = [
        -1.0,
        -1.0 / 8_388_608.0,
        0.0,
        0.5,
        8_388_607.0 / 8_388_608.0,
    ];
    for (index, (actual, expected)) in clip.samples.iter().zip(expected).enumerate() {
        assert!(
            (actual - expected).abs() < 1e-6,
            "sample {index}: got {actual}, expected {expected}"
        );
    }

    let mut stereo24 = Vec::new();
    extend_i24(
        &mut stereo24,
        &[-8_388_608, 8_388_607, 2_097_152, -2_097_152],
    );
    let clip = decode_wav(&wav_bytes(1, 2, 44_100, 24, &stereo24)).unwrap();
    assert_eq!(clip.sample_rate, 44_100);
    assert_eq!(clip.channels, 2);
    assert_eq!(clip.frames(), 2);
    assert!((clip.sample(0, 0) + 1.0).abs() < 1e-6);
    assert!((clip.sample(0, 1) - 8_388_607.0 / 8_388_608.0).abs() < 1e-6);
    assert!((clip.sample(1, 0) - 0.25).abs() < 1e-6);
    assert!((clip.sample(1, 1) + 0.25).abs() < 1e-6);

    let mut mono32 = Vec::new();
    for value in [i32::MIN, -1_073_741_824, 0, 1_073_741_824, i32::MAX] {
        mono32.extend_from_slice(&value.to_le_bytes());
    }
    let clip = decode_wav(&wav_bytes(1, 1, 8_000, 32, &mono32)).unwrap();
    assert_eq!(clip.channels, 1);
    assert_eq!(clip.frames(), 5);
    assert_eq!(clip.sample(0, 0), -1.0);
    assert!((clip.sample(1, 0) + 0.5).abs() < 1e-6);
    assert_eq!(clip.sample(2, 0), 0.0);
    assert!((clip.sample(3, 0) - 0.5).abs() < 1e-6);
    assert!((clip.sample(4, 0) - i32::MAX as f32 / 2_147_483_648.0).abs() < 1e-6);
}

#[test]
fn wav_loader_reads_ieee_float_32_and_64_bit() {
    let data = float_bytes(&[
        0.25,
        -0.5,
        2.0,
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        -2.0,
    ]);
    let clip = decode_wav(&wav_bytes(3, 1, 8_000, 32, &data)).unwrap();
    assert_eq!(clip.sample_rate, 8_000);
    assert_eq!(clip.channels, 1);
    assert_eq!(clip.frames(), 7);
    assert_samples(&clip.samples, &[0.25, -0.5, 1.0, 0.0, 0.0, 0.0, -1.0]);

    let stereo_data = float_bytes(&[0.5, -0.5, 1.0, 0.0]);
    let clip = decode_wav(&wav_bytes(3, 2, 16_000, 32, &stereo_data)).unwrap();
    assert_eq!(clip.channels, 2);
    assert_eq!(clip.frames(), 2);
    assert_samples(&clip.samples, &[0.5, -0.5, 1.0, 0.0]);

    let mut data64 = Vec::new();
    for value in [0.125f64, -0.75, 4.0, f64::NAN] {
        data64.extend_from_slice(&value.to_le_bytes());
    }
    let clip = decode_wav(&wav_bytes(3, 1, 8_000, 64, &data64)).unwrap();
    assert_eq!(clip.frames(), 4);
    assert_samples(&clip.samples, &[0.125, -0.75, 1.0, 0.0]);
}

#[test]
fn wav_loader_reads_multichannel_and_extensible_wav() {
    let data = float_bytes(&[0.1, 0.2, 0.3, 0.4, -0.1, -0.2, -0.3, -0.4]);
    let clip = decode_wav(&wav_bytes(3, 4, 8_000, 32, &data)).unwrap();
    assert_eq!(clip.channels, 4);
    assert_eq!(clip.frames(), 2);
    assert_samples(&clip.samples, &[0.1, 0.2, 0.3, 0.4, -0.1, -0.2, -0.3, -0.4]);

    // 24-bit three-channel WAVE_FORMAT_EXTENSIBLE PCM.
    let fmt = extensible_fmt_body(1, 3, 8_000, 24, 24, 0x7);
    let mut data = Vec::new();
    extend_i24(
        &mut data,
        &[8_388_607, 0, -8_388_608, 4_194_304, -4_194_304, 0],
    );
    let wav = riff_with_chunks(&[(b"fmt ", fmt.as_slice()), (b"data", data.as_slice())]);
    let clip = decode_wav(&wav).unwrap();
    assert_eq!(clip.channels, 3);
    assert_eq!(clip.frames(), 2);
    assert!((clip.sample(0, 0) - 1.0).abs() < 1e-6);
    assert_eq!(clip.sample(0, 1), 0.0);
    assert!((clip.sample(0, 2) + 1.0).abs() < 1e-6);
    assert!((clip.sample(1, 0) - 0.5).abs() < 1e-6);
    assert!((clip.sample(1, 1) + 0.5).abs() < 1e-6);
    assert_eq!(clip.sample(1, 2), 0.0);

    // 32-bit IEEE float stereo WAVE_FORMAT_EXTENSIBLE.
    let fmt = extensible_fmt_body(3, 2, 8_000, 32, 32, 0x3);
    let data = float_bytes(&[0.25, -0.5, 0.75, 1.5]);
    let wav = riff_with_chunks(&[(b"fmt ", fmt.as_slice()), (b"data", data.as_slice())]);
    let clip = decode_wav(&wav).unwrap();
    assert_eq!(clip.channels, 2);
    assert_eq!(clip.frames(), 2);
    assert_samples(&clip.samples, &[0.25, -0.5, 0.75, 1.0]);

    // 24 valid bits in a 32-bit PCM container (left aligned) decodes at container scale.
    let fmt = extensible_fmt_body(1, 1, 8_000, 32, 24, 0x4);
    let data = i32::MIN.to_le_bytes().to_vec();
    let wav = riff_with_chunks(&[(b"fmt ", fmt.as_slice()), (b"data", data.as_slice())]);
    let clip = decode_wav(&wav).unwrap();
    assert_eq!(clip.frames(), 1);
    assert_eq!(clip.sample(0, 0), -1.0);

    // Malformed extensible headers: short body, invalid cbSize, invalid valid bits, bad GUID tail
    // and an unsupported subformat. Channel count zero and over 32 are also rejected.
    assert!(decode_wav(&riff_with_chunks(&[
        (b"fmt ", &fmt[..24]),
        (b"data", &[0; 4]),
    ]))
    .is_err());
    let mut bad_cb = fmt.clone();
    bad_cb[16..18].copy_from_slice(&21u16.to_le_bytes());
    assert!(decode_wav(&riff_with_chunks(&[
        (b"fmt ", bad_cb.as_slice()),
        (b"data", &[0; 4]),
    ]))
    .is_err());
    let mut oversized_cb = fmt.clone();
    oversized_cb[16..18].copy_from_slice(&100u16.to_le_bytes());
    assert!(decode_wav(&riff_with_chunks(&[
        (b"fmt ", oversized_cb.as_slice()),
        (b"data", &[0; 4]),
    ]))
    .is_err());
    let mut bad_valid = fmt.clone();
    bad_valid[18..20].copy_from_slice(&33u16.to_le_bytes());
    assert!(decode_wav(&riff_with_chunks(&[
        (b"fmt ", bad_valid.as_slice()),
        (b"data", &[0; 4]),
    ]))
    .is_err());
    let mut bad_guid = fmt.clone();
    bad_guid[39] ^= 0xFF;
    assert!(decode_wav(&riff_with_chunks(&[
        (b"fmt ", bad_guid.as_slice()),
        (b"data", &[0; 4]),
    ]))
    .is_err());
    let adpcm = extensible_fmt_body(2, 1, 8_000, 32, 32, 0x4);
    assert!(decode_wav(&riff_with_chunks(&[
        (b"fmt ", adpcm.as_slice()),
        (b"data", &[0; 4]),
    ]))
    .is_err());
}

#[test]
fn mixer_downmixes_multichannel_clips_by_even_odd_channels() {
    let quad = AudioClip::new(vec![0.1, 0.2, 0.3, 0.4, -0.1, -0.2, -0.3, -0.4], 8_000, 4);
    let mut stereo_source = AudioSource::new(quad.clone());
    stereo_source.play();
    let mut stereo = AudioMixer::new(8_000, 2);
    let output = stereo.mix(std::slice::from_mut(&mut stereo_source), 2);
    assert_samples(&output, &[0.2, 0.3, -0.2, -0.3]);

    let mut mono_source = AudioSource::new(quad);
    mono_source.play();
    let mut mono = AudioMixer::new(8_000, 1);
    let output = mono.mix(std::slice::from_mut(&mut mono_source), 2);
    assert_samples(&output, &[0.25, -0.25]);

    // Three channels: left averages channels 0 and 2, right uses channel 1.
    let mut triple_source = AudioSource::new(AudioClip::new(vec![0.2, 0.4, 0.8], 8_000, 3));
    triple_source.play();
    let output = stereo.mix(std::slice::from_mut(&mut triple_source), 1);
    assert_samples(&output, &[0.5, 0.4]);
}

#[test]
fn wav_stream_decodes_frames_progressively_from_bytes_and_files() {
    let frames = 1_200usize;
    let mut data = Vec::with_capacity(frames * 3);
    for frame in 0..frames {
        let value = ((frame % 16) as i32 - 8) * 524_288;
        extend_i24(&mut data, &[value]);
    }
    let wav = wav_bytes(1, 1, 8_000, 24, &data);
    let stream = WavStream::from_wav_bytes(&wav).unwrap();
    assert_eq!(stream.sample_rate(), 8_000);
    assert_eq!(stream.channels(), 1);
    assert_eq!(stream.frames(), frames);
    assert!(approx(stream.duration(), frames as f32 / 8_000.0));
    assert_eq!(stream.bits_per_sample(), 24);
    assert!(!stream.is_float());
    assert!(!stream.is_empty());
    assert_eq!(stream.decoded_frames(), 0);
    assert_eq!(stream.buffered_bytes(), wav.len());

    let expected = |frame: usize| ((frame % 16) as f32 - 8.0) / 16.0;
    let head = stream.read_frames(0, 3);
    assert_samples(&head, &[expected(0), expected(1), expected(2)]);
    assert_eq!(stream.decoded_frames(), 3);

    let middle = stream.read_frames(600, 2);
    assert_samples(&middle, &[expected(600), expected(601)]);
    assert_eq!(stream.decoded_frames(), 5, "only requested frames decode");

    assert!(stream.read_frames(frames, 1).is_empty());
    assert!(stream.read_frames(0, 0).is_empty());
    assert_eq!(stream.decoded_frames(), 5);
    let tail = stream.read_frames(frames - 2, 10);
    assert_samples(&tail, &[expected(frames - 2), expected(frames - 1)]);
    assert_eq!(stream.decoded_frames(), 7);

    assert!(approx(stream.sample(5, 0), expected(5)));
    assert_eq!(stream.sample(frames, 0), 0.0);
    assert_eq!(stream.sample(0, 1), 0.0);
    assert_eq!(stream.decoded_frames(), 8);
    assert!(approx(stream.sample(5, 0), expected(5)));
    assert_eq!(
        stream.decoded_frames(),
        8,
        "cached frame does not decode again"
    );

    let clone = stream.clone();
    assert_eq!(stream, clone);
    assert_ne!(stream, WavStream::from_wav_bytes(&wav).unwrap());
    assert_eq!(stream.strong_count(), 2);
    assert_eq!(clone.decoded_frames(), 8);

    let shared: Arc<[u8]> = Arc::from(wav.clone());
    let shared_stream = WavStream::from_shared_wav_bytes(shared).unwrap();
    assert_eq!(shared_stream.frames(), frames);
    assert_eq!(shared_stream.read_frames(10, 1), vec![expected(10)]);
    assert_eq!(shared_stream.decoded_frames(), 1);

    let float_wav = wav_bytes(3, 2, 16_000, 32, &float_bytes(&[0.25, -0.5, 0.75, 1.5]));
    let float_stream = WavStream::from_wav_bytes(&float_wav).unwrap();
    assert!(float_stream.is_float());
    assert_eq!(float_stream.bits_per_sample(), 32);
    assert_eq!(float_stream.channels(), 2);
    assert_eq!(float_stream.frames(), 2);
    assert_samples(&float_stream.read_frames(0, 2), &[0.25, -0.5, 0.75, 1.0]);

    let empty = WavStream::from_wav_bytes(&wav_bytes(1, 1, 8_000, 16, &[])).unwrap();
    assert!(empty.is_empty());
    assert_eq!(empty.frames(), 0);
    assert_eq!(empty.duration(), 0.0);
    assert!(empty.read_frames(0, 4).is_empty());

    let path =
        std::env::temp_dir().join(format!("audio_core_stream_test_{}.wav", std::process::id()));
    std::fs::write(&path, &wav).unwrap();
    let from_file = WavStream::from_wav_file(&path).unwrap();
    assert_eq!(from_file.frames(), frames);
    assert_eq!(from_file.decoded_frames(), 0);
    assert_eq!(
        from_file.buffered_bytes(),
        0,
        "header parse caches no audio data"
    );
    assert_eq!(from_file.read_frames(10, 1), vec![expected(10)]);
    assert!(from_file.buffered_bytes() > 0);
    assert!(from_file.buffered_bytes() <= 64 * 1024);
    drop(from_file);
    let _ = std::fs::remove_file(&path);
    let bad_path =
        std::env::temp_dir().join(format!("audio_core_stream_bad_{}.wav", std::process::id()));
    std::fs::write(&bad_path, [0u8; 12]).unwrap();
    assert!(WavStream::from_wav_file(&bad_path).is_err());
    let _ = std::fs::remove_file(&bad_path);
    assert!(WavStream::from_wav_file("/definitely/missing/audio_core_stream.wav").is_err());
    assert!(WavStream::from_wav_bytes(b"RIFF").is_err());
    assert!(WavStream::from_wav_bytes(&wav_bytes(3, 1, 8_000, 16, &[0, 0])).is_err());
}

#[test]
fn streaming_source_matches_clip_mixer_with_progressive_decode() {
    let clip = AudioClip::mono(vec![0.0, 0.25, 0.5, 0.75, 0.0, -0.25, -0.5, -0.75], 8_000);
    let wav = encode_wav(&clip).unwrap();
    let decoded = decode_wav(&wav).unwrap();
    let stream = WavStream::from_wav_bytes(&wav).unwrap();

    let mut stream_source = AudioSource::from_stream(stream.clone());
    assert!(stream_source.is_streaming());
    assert_eq!(stream_source.stream(), Some(&stream));
    assert!(stream_source.clip.is_none());
    assert!(stream_source.is_stopped());

    let mut switched = AudioSource::silent().with_stream(stream.clone());
    assert!(switched.is_streaming());
    switched.set_stream(None);
    assert!(!switched.is_streaming());
    assert_eq!(switched.clip, None);
    switched.set_stream(Some(stream.clone()));
    switched.set_clip(Some(ClipHandle::new(decoded.clone())));
    assert!(!switched.is_streaming());
    assert_eq!(switched.stream(), None);
    assert_eq!(
        switched.clip.as_ref().map(|handle| handle.clip()),
        Some(&decoded)
    );

    let mut reference = AudioSource::new(ClipHandle::new(decoded.clone()));
    stream_source.play();
    reference.play();
    let mut stream_mixer = AudioMixer::new(8_000, 1);
    let mut reference_mixer = AudioMixer::new(8_000, 1);
    let stream_out = stream_mixer.mix(std::slice::from_mut(&mut stream_source), 4);
    let reference_out = reference_mixer.mix(std::slice::from_mut(&mut reference), 4);
    assert_samples(&stream_out, &reference_out);
    assert_samples(&stream_out, &decoded.samples[..4]);
    assert_eq!(stream_source.play_state, PlayState::Playing);
    assert_eq!(stream_source.cursor_frames(), 4.0);
    assert!((stream_source.cursor_seconds() - 4.0 / 8_000.0).abs() < 1e-12);
    assert_eq!(stream.decoded_frames(), 4, "one decode per requested frame");

    stream_source.pause();
    let paused = stream_mixer.mix(std::slice::from_mut(&mut stream_source), 2);
    assert_samples(&paused, &[0.0, 0.0]);
    assert_eq!(stream.decoded_frames(), 4);
    assert_eq!(stream_source.cursor_frames(), 4.0);
    stream_source.play();

    stream_source.seek_frames(6.0);
    let tail = stream_mixer.mix(std::slice::from_mut(&mut stream_source), 4);
    assert_samples(
        &tail,
        &[decoded.sample(6, 0), decoded.sample(7, 0), 0.0, 0.0],
    );
    assert_eq!(stream_source.play_state, PlayState::Stopped);
    assert_eq!(stream_source.cursor_frames(), 0.0);
    assert_eq!(stream.decoded_frames(), 6);

    let listener = SpatialListener::new([0.0, 0.0, 0.0], [1.0, 0.0, 0.0]);
    let mut stream_loop = AudioSource::from_stream(stream.clone())
        .with_looping(true)
        .with_pitch(1.5)
        .with_volume(0.8)
        .with_position([6.0, 0.0, 0.0])
        .with_spatial(1.0, 1.0, 11.0);
    let mut clip_loop = AudioSource::new(ClipHandle::new(decoded.clone()))
        .with_looping(true)
        .with_pitch(1.5)
        .with_volume(0.8)
        .with_position([6.0, 0.0, 0.0])
        .with_spatial(1.0, 1.0, 11.0);
    stream_loop.play();
    clip_loop.play();
    let before = stream.decoded_frames();
    let mut stereo_stream = AudioMixer::new(8_000, 2);
    let stream_loop_out =
        stereo_stream.mix_with_listener(std::slice::from_mut(&mut stream_loop), 12, Some(listener));
    let mut stereo_reference = AudioMixer::new(8_000, 2);
    let clip_loop_out = stereo_reference.mix_with_listener(
        std::slice::from_mut(&mut clip_loop),
        12,
        Some(listener),
    );
    assert_samples(&stream_loop_out, &clip_loop_out);
    assert_eq!(stream_loop.play_state, PlayState::Playing);
    assert_eq!(clip_loop.play_state, PlayState::Playing);
    assert!((stream_loop.cursor_frames() - clip_loop.cursor_frames()).abs() < 1e-9);
    let loop_decodes = stream.decoded_frames() - before;
    assert!(
        (12..=24).contains(&loop_decodes),
        "streaming decode work follows output frames, got {loop_decodes}"
    );

    // Streaming and in-memory sources mix together through the same mixer call.
    let mut clip_voice = AudioSource::new(ClipHandle::new(decoded.clone())).with_volume(0.5);
    let mut stream_voice = AudioSource::from_stream(stream.clone()).with_volume(0.5);
    clip_voice.play();
    stream_voice.play();
    let mut combined_mixer = AudioMixer::new(8_000, 1);
    let combined = combined_mixer.mix(&mut [clip_voice, stream_voice], 2);
    assert_samples(&combined, &[decoded.sample(0, 0), decoded.sample(1, 0)]);

    // Empty streams stop immediately without decoding or panicking.
    let empty_stream = WavStream::from_wav_bytes(&wav_bytes(1, 1, 8_000, 16, &[])).unwrap();
    let mut empty_source = AudioSource::from_stream(empty_stream.clone());
    empty_source.play();
    let silence = combined_mixer.mix(std::slice::from_mut(&mut empty_source), 2);
    assert_samples(&silence, &[0.0, 0.0]);
    assert_eq!(empty_source.play_state, PlayState::Stopped);
    assert_eq!(empty_stream.decoded_frames(), 0);
}

#[test]
fn streaming_source_decodes_long_clips_and_multichannel_wav_with_bounded_work() {
    let frames = 50_000usize;
    let mut data = Vec::with_capacity(frames * 3);
    for frame in 0..frames {
        let value = ((frame % 64) as i32 - 32) * 131_072;
        extend_i24(&mut data, &[value]);
    }
    let wav = wav_bytes(1, 1, 8_000, 24, &data);
    let stream = WavStream::from_wav_bytes(&wav).unwrap();
    let expected = |frame: usize| ((frame % 64) as f32 - 32.0) / 64.0;
    let mut source = AudioSource::from_stream(stream.clone());
    source.play();
    let mut mixer = AudioMixer::new(8_000, 1);
    let output = mixer.mix(std::slice::from_mut(&mut source), 8);
    let expected_head: Vec<f32> = (0..8).map(expected).collect();
    assert_samples(&output, &expected_head);
    assert_eq!(source.cursor_frames(), 8.0);
    assert_eq!(stream.decoded_frames(), 8);

    source.seek_frames((frames - 5) as f64);
    let tail = mixer.mix(std::slice::from_mut(&mut source), 8);
    let mut expected_tail: Vec<f32> = (frames - 5..frames).map(expected).collect();
    expected_tail.extend_from_slice(&[0.0; 3]);
    assert_samples(&tail, &expected_tail);
    assert_eq!(source.play_state, PlayState::Stopped);
    assert_eq!(source.cursor_frames(), 0.0);
    assert_eq!(
        stream.decoded_frames(),
        13,
        "seek decodes only the requested tail, not the full long clip"
    );

    // Loop across the end of the long stream without decoding earlier frames.
    let mut looping = AudioSource::from_stream(stream.clone()).with_looping(true);
    looping.play();
    looping.seek_frames((frames - 2) as f64);
    let before = stream.decoded_frames();
    let wrapped = mixer.mix(std::slice::from_mut(&mut looping), 4);
    assert_samples(
        &wrapped,
        &[
            expected(frames - 2),
            expected(frames - 1),
            expected(0),
            expected(1),
        ],
    );
    assert_eq!(stream.decoded_frames() - before, 4);
    assert_eq!(looping.play_state, PlayState::Playing);

    // Streaming multichannel WAV uses the same even/odd downmix as in-memory clips.
    let quad_wav = wav_bytes(3, 4, 8_000, 32, &float_bytes(&[0.1, 0.2, 0.3, 0.4]));
    let quad_stream = WavStream::from_wav_bytes(&quad_wav).unwrap();
    let mut quad_source = AudioSource::from_stream(quad_stream.clone());
    quad_source.play();
    let mut stereo = AudioMixer::new(8_000, 2);
    let output = stereo.mix(std::slice::from_mut(&mut quad_source), 1);
    assert_samples(&output, &[0.2, 0.3]);
    assert_eq!(quad_stream.decoded_frames(), 1);
    assert_eq!(quad_source.play_state, PlayState::Stopped);
}

#[test]
fn wav_file_stream_uses_bounded_read_ahead_for_long_clips() {
    const READ_AHEAD: usize = 64 * 1024;
    let frames = 200_000usize;
    let mut data = Vec::with_capacity(frames * 3);
    for frame in 0..frames {
        let value = ((frame % 64) as i32 - 32) * 131_072;
        let bytes = value.to_le_bytes();
        data.extend_from_slice(&bytes[..3]);
    }
    let wav = wav_bytes(1, 1, 8_000, 24, &data);
    let wav_len = wav.len();
    let path = std::env::temp_dir().join(format!(
        "audio_core_file_stream_test_{}.wav",
        std::process::id()
    ));
    std::fs::write(&path, &wav).unwrap();
    drop(wav);
    let expected = |frame: usize| ((frame % 64) as f32 - 32.0) / 64.0;

    let stream = WavStream::from_wav_file(&path).unwrap();
    assert_eq!(stream.frames(), frames);
    assert_eq!(stream.decoded_frames(), 0);
    assert_eq!(
        stream.buffered_bytes(),
        0,
        "header parsing does not cache audio data"
    );

    let mut source = AudioSource::from_stream(stream.clone());
    source.play();
    let mut mixer = AudioMixer::new(8_000, 1);
    let head = mixer.mix(std::slice::from_mut(&mut source), 8);
    let expected_head: Vec<f32> = (0..8).map(expected).collect();
    assert_samples(&head, &expected_head);
    assert_eq!(stream.decoded_frames(), 8);
    assert!(stream.buffered_bytes() > 0);
    assert!(stream.buffered_bytes() <= READ_AHEAD);
    assert!(
        stream.buffered_bytes() < wav_len,
        "long file does not load fully"
    );
    assert_eq!(source.cursor_frames(), 8.0);

    source.seek_frames((frames - 4) as f64);
    let tail = mixer.mix(std::slice::from_mut(&mut source), 8);
    let mut expected_tail: Vec<f32> = (frames - 4..frames).map(expected).collect();
    expected_tail.extend_from_slice(&[0.0; 4]);
    assert_samples(&tail, &expected_tail);
    assert_eq!(source.play_state, PlayState::Stopped);
    assert_eq!(source.cursor_frames(), 0.0);
    assert_eq!(stream.decoded_frames(), 12);
    assert!(stream.buffered_bytes() <= READ_AHEAD);
    assert!(stream.buffered_bytes() < wav_len);

    let mut looping = AudioSource::from_stream(stream.clone()).with_looping(true);
    looping.play();
    looping.seek_frames((frames - 2) as f64);
    let wrapped = mixer.mix(std::slice::from_mut(&mut looping), 4);
    assert_samples(
        &wrapped,
        &[
            expected(frames - 2),
            expected(frames - 1),
            expected(0),
            expected(1),
        ],
    );
    assert_eq!(looping.play_state, PlayState::Playing);
    assert_eq!(stream.decoded_frames(), 16);
    assert!(stream.buffered_bytes() <= READ_AHEAD);
    assert!(stream.buffered_bytes() < wav_len);

    drop(looping);
    drop(source);
    drop(stream);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn wav_extensible_channel_mask_metadata_drives_downmix() {
    assert!(audio::is_valid_channel_mask(0, 1));
    assert!(audio::is_valid_channel_mask(0x3F, 6));
    assert!(!audio::is_valid_channel_mask(0x3F, 5));
    assert!(!audio::is_valid_channel_mask(0x0004_0000, 1));

    // 5.1 WAVE_FORMAT_EXTENSIBLE IEEE float: FL, FR, FC, LFE, BL, BR.
    let fmt = extensible_fmt_body(3, 6, 8_000, 32, 32, 0x3F);
    let data = float_bytes(&[
        0.1, 0.2, 0.3, 0.9, 0.4, 0.5, -0.1, -0.2, -0.3, -0.9, -0.4, -0.5,
    ]);
    let wav = riff_with_chunks(&[(b"fmt ", fmt.as_slice()), (b"data", data.as_slice())]);
    let clip = decode_wav(&wav).unwrap();
    assert_eq!(clip.channels, 6);
    assert_eq!(clip.channel_mask(), Some(0x3F));
    assert_eq!(clip.channel_mask, 0x3F);

    // Stereo: left averages FL, FC and BL; right averages FR, FC and BR; LFE is omitted.
    let mut stereo_source = AudioSource::new(clip.clone());
    stereo_source.play();
    let mut stereo = AudioMixer::new(8_000, 2);
    let output = stereo.mix(std::slice::from_mut(&mut stereo_source), 2);
    let left = (0.1 + 0.3 + 0.4) / 3.0;
    let right = (0.2 + 0.3 + 0.5) / 3.0;
    assert_samples(&output, &[left, right, -left, -right]);

    // Mono averages the five non-LFE channels.
    let mut mono_source = AudioSource::new(clip);
    mono_source.play();
    let mut mono = AudioMixer::new(8_000, 1);
    let output = mono.mix(std::slice::from_mut(&mut mono_source), 2);
    assert_samples(&output, &[0.3, -0.3]);

    // Streaming WAV carries the same mask and downmixes identically.
    let stream = WavStream::from_wav_bytes(&wav).unwrap();
    assert_eq!(stream.channel_mask(), Some(0x3F));
    let mut stream_source = AudioSource::from_stream(stream.clone());
    stream_source.play();
    let mut stream_mixer = AudioMixer::new(8_000, 2);
    let streamed = stream_mixer.mix(std::slice::from_mut(&mut stream_source), 2);
    assert_samples(&streamed, &[left, right, -left, -right]);
    assert_eq!(stream.decoded_frames(), 2);

    // 2.1 (FL, FR, LFE): the mask drops LFE. Positional averaging would fold LFE into left.
    let fmt = extensible_fmt_body(3, 3, 8_000, 32, 32, 0xB);
    let data = float_bytes(&[0.25, -0.5, 0.9]);
    let wav = riff_with_chunks(&[(b"fmt ", fmt.as_slice()), (b"data", data.as_slice())]);
    let clip = decode_wav(&wav).unwrap();
    assert_eq!(clip.channel_mask(), Some(0xB));
    let mut masked_stereo = AudioSource::new(clip.clone());
    masked_stereo.play();
    assert_samples(
        &stereo.mix(std::slice::from_mut(&mut masked_stereo), 1),
        &[0.25, -0.5],
    );
    let mut masked_mono = AudioSource::new(clip);
    masked_mono.play();
    assert_samples(
        &mono.mix(std::slice::from_mut(&mut masked_mono), 1),
        &[-0.125],
    );
    let positional = AudioClip::new(vec![0.25, -0.5, 0.9], 8_000, 3);
    assert_eq!(positional.channel_mask(), None);
    let mut positional_stereo = AudioSource::new(positional);
    positional_stereo.play();
    let output = stereo.mix(std::slice::from_mut(&mut positional_stereo), 1);
    assert_samples(&output, &[0.575, -0.5]);

    // Center and single-side layouts feed both outputs; LFE-only falls back to its own level.
    for (mask, value) in [(0x4, 0.4), (0x1, 0.3), (0x8, 0.6)] {
        let clip = AudioClip::new(vec![value], 8_000, 1).with_channel_mask(mask);
        assert_eq!(clip.channel_mask(), Some(mask));
        let mut source = AudioSource::new(clip);
        source.play();
        let output = stereo.mix(std::slice::from_mut(&mut source), 1);
        assert_samples(&output, &[value, value]);
    }

    // Invalid masks are cleared on clips and rejected by WAV parsing.
    let bad = AudioClip::new(vec![0.1, 0.2], 8_000, 2).with_channel_mask(0x7);
    assert_eq!(
        bad.channel_mask(),
        None,
        "three speaker bits for two channels"
    );
    let reserved = AudioClip::new(vec![0.1], 8_000, 1).with_channel_mask(0x8000_0000);
    assert_eq!(reserved.channel_mask(), None);
    let cleared = AudioClip::new(vec![0.1, 0.2], 8_000, 2)
        .with_channel_mask(0x3)
        .with_channel_mask(0);
    assert_eq!(cleared.channel_mask(), None);
    assert_eq!(AudioClip::new(vec![0.1, 0.2], 8_000, 2).channel_mask, 0);

    let fmt = extensible_fmt_body(3, 1, 8_000, 32, 32, 0x3);
    let data = float_bytes(&[0.5]);
    let wav = riff_with_chunks(&[(b"fmt ", fmt.as_slice()), (b"data", data.as_slice())]);
    assert!(decode_wav(&wav).is_err());
    assert!(WavStream::from_wav_bytes(&wav).is_err());
    let fmt = extensible_fmt_body(3, 1, 8_000, 32, 32, 0x8000_0000);
    let wav = riff_with_chunks(&[(b"fmt ", fmt.as_slice()), (b"data", data.as_slice())]);
    assert!(decode_wav(&wav).is_err());

    // A zero extensible mask means unspecified; positional downmix applies.
    let fmt = extensible_fmt_body(3, 4, 8_000, 32, 32, 0);
    let data = float_bytes(&[0.1, 0.2, 0.3, 0.4]);
    let wav = riff_with_chunks(&[(b"fmt ", fmt.as_slice()), (b"data", data.as_slice())]);
    let clip = decode_wav(&wav).unwrap();
    assert_eq!(clip.channel_mask(), None);
    let stream = WavStream::from_wav_bytes(&wav).unwrap();
    assert_eq!(stream.channel_mask(), None);
    let mut source = AudioSource::new(clip);
    source.play();
    let output = stereo.mix(std::slice::from_mut(&mut source), 1);
    assert_samples(&output, &[0.2, 0.3]);
}

#[test]
fn downmix_plan_routes_masked_and_positional_frames() {
    let plan = DownmixPlan::new(0x3F, 6);
    assert!(plan.is_masked());
    let frame = [0.1, 0.2, 0.3, 0.9, 0.4, 0.5];
    let left = (0.1 + 0.3 + 0.4) / 3.0;
    let right = (0.2 + 0.3 + 0.5) / 3.0;
    assert!(approx(plan.sample(&frame, 0, 2), left));
    assert!(approx(plan.sample(&frame, 1, 2), right));
    assert!(approx(plan.sample(&frame, 0, 1), 0.3));
    assert_eq!(plan.sample(&[], 0, 2), 0.0);

    // A frame that does not match the planned channel count folds positionally.
    assert!(approx(plan.sample(&[0.2, 0.4], 0, 2), 0.2));
    assert!(approx(plan.sample(&[0.2, 0.4], 1, 2), 0.4));

    let invalid = DownmixPlan::new(0x7, 2);
    assert!(!invalid.is_masked());
    assert!(approx(invalid.sample(&[0.25, -0.5], 0, 1), -0.125));
    let quad = DownmixPlan::new(0, 4);
    assert!(!quad.is_masked());
    assert!(approx(quad.sample(&[0.1, 0.2, 0.3, 0.4], 0, 2), 0.2));
    assert!(approx(quad.sample(&[0.1, 0.2, 0.3, 0.4], 1, 2), 0.3));
    assert!(approx(quad.sample(&[0.1, 0.2, 0.3, 0.4], 0, 1), 0.25));

    let copy = plan.clone();
    assert_eq!(copy, plan);
}

#[test]
fn wav_writer_encodes_24_bit_pcm_and_round_trips() {
    let clip = AudioClip::mono(vec![-1.0, -0.5, 0.0, 0.25, 1.0], 8_000);
    let bytes = encode_wav_with(&clip, WavEncoding::Pcm24).unwrap();
    assert_eq!(WavEncoding::Pcm24.bits_per_sample(), 24);
    assert_eq!(WavEncoding::Pcm24.bytes_per_sample(), 3);
    // Plain mono fmt chunk, then 3 bytes per sample plus a RIFF pad byte for odd data.
    assert_eq!(
        u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]),
        36 + 5 * 3 + 1
    );
    assert_eq!(
        u32::from_le_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]),
        16
    );
    assert_eq!(u16::from_le_bytes([bytes[20], bytes[21]]), 1);
    assert_eq!(u16::from_le_bytes([bytes[34], bytes[35]]), 24);
    assert_eq!(
        u32::from_le_bytes([bytes[40], bytes[41], bytes[42], bytes[43]]),
        15
    );
    assert_eq!(bytes.len(), 44 + 15 + 1);
    assert_eq!(bytes[59], 0, "odd data chunk ends with a pad byte");
    let decoded = decode_wav(&bytes).unwrap();
    assert_eq!(decoded.channels, 1);
    assert_eq!(decoded.frames(), 5);
    for (actual, expected) in decoded.samples.iter().zip(&clip.samples) {
        assert!(
            (actual - expected).abs() < 1e-6,
            "got {actual}, expected {expected}"
        );
    }

    // 24-bit little-endian signed three-byte samples.
    let mono_bytes =
        encode_wav_with(&AudioClip::mono(vec![-1.0, 1.0], 8_000), WavEncoding::Pcm24).unwrap();
    assert_eq!(&mono_bytes[44..47], &[0x00, 0x00, 0x80]);
    assert_eq!(&mono_bytes[47..50], &[0xFF, 0xFF, 0x7F]);

    let stereo = AudioClip::stereo(vec![0.5, -0.5, -0.25, 0.75], 22_050);
    let path =
        std::env::temp_dir().join(format!("audio_core_wav24_test_{}.wav", std::process::id()));
    write_wav_with(&stereo, WavEncoding::Pcm24, &path).unwrap();
    let loaded = load_wav(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    assert_eq!(loaded.channels, 2);
    assert_eq!(loaded.frames(), 2);
    for (actual, expected) in loaded.samples.iter().zip(&stereo.samples) {
        assert!(
            (actual - expected).abs() < 1e-6,
            "got {actual}, expected {expected}"
        );
    }
}

#[test]
fn wav_writer_encodes_32_bit_float_and_round_trips() {
    let mut raw = AudioClip::stereo(vec![0.0, 0.0, 0.0, 0.0], 16_000);
    raw.samples[0] = 2.5;
    raw.samples[1] = f32::NAN;
    raw.samples[2] = f32::INFINITY;
    raw.samples[3] = -0.5;
    let bytes = encode_wav_with(&raw, WavEncoding::Float32).unwrap();
    assert_eq!(WavEncoding::Float32.bits_per_sample(), 32);
    assert_eq!(WavEncoding::Float32.bytes_per_sample(), 4);
    assert_eq!(
        u32::from_le_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]),
        16
    );
    assert_eq!(u16::from_le_bytes([bytes[20], bytes[21]]), 3);
    assert_eq!(u16::from_le_bytes([bytes[34], bytes[35]]), 32);
    assert_eq!(bytes.len(), 44 + 16);
    let decoded = decode_wav(&bytes).unwrap();
    assert_eq!(decoded.channels, 2);
    assert_samples(&decoded.samples, &[1.0, 0.0, 0.0, -0.5]);

    // Finite samples round trip as exact IEEE float words.
    let clip = AudioClip::stereo(vec![0.25, -0.75, 1.0, -1.0], 16_000);
    let bytes = clip.to_wav_bytes_with(WavEncoding::Float32).unwrap();
    let first = f32::from_le_bytes([bytes[44], bytes[45], bytes[46], bytes[47]]);
    assert_eq!(first, 0.25);
    let decoded = decode_wav(&bytes).unwrap();
    assert_eq!(decoded.samples, clip.samples);

    let path =
        std::env::temp_dir().join(format!("audio_core_wavf_test_{}.wav", std::process::id()));
    write_wav_with(&clip, WavEncoding::Float32, &path).unwrap();
    let loaded = load_wav(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    assert_eq!(loaded.samples, clip.samples);
    assert_eq!(WavEncoding::default(), WavEncoding::Pcm16);
}

#[test]
fn wav_writer_encodes_multichannel_extensible_with_channel_mask() {
    let surround = AudioClip::new(
        vec![
            0.1, 0.2, 0.3, 0.9, 0.4, 0.5, -0.1, -0.2, -0.3, -0.9, -0.4, -0.5,
        ],
        8_000,
        6,
    )
    .with_channel_mask(0x3F);
    let bytes = encode_wav(&surround).unwrap();
    // 40-byte WAVE_FORMAT_EXTENSIBLE fmt chunk with the 5.1 mask and PCM subformat.
    assert_eq!(
        u32::from_le_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]),
        40
    );
    assert_eq!(u16::from_le_bytes([bytes[20], bytes[21]]), 0xFFFE);
    assert_eq!(u16::from_le_bytes([bytes[22], bytes[23]]), 6);
    assert_eq!(u16::from_le_bytes([bytes[32], bytes[33]]), 12);
    assert_eq!(u16::from_le_bytes([bytes[34], bytes[35]]), 16);
    assert_eq!(u16::from_le_bytes([bytes[36], bytes[37]]), 22);
    assert_eq!(u16::from_le_bytes([bytes[38], bytes[39]]), 16);
    assert_eq!(
        u32::from_le_bytes([bytes[40], bytes[41], bytes[42], bytes[43]]),
        0x3F
    );
    assert_eq!(
        u32::from_le_bytes([bytes[44], bytes[45], bytes[46], bytes[47]]),
        1
    );
    assert_eq!(
        &bytes[48..60],
        &[0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71]
    );
    assert_eq!(&bytes[60..64], b"data");
    assert_eq!(bytes.len(), 60 + 8 + 12 * 2);

    // Every encoding round trips the 5.1 layout and folds like the original clip.
    for (encoding, tag, tolerance) in [
        (WavEncoding::Pcm16, 1u32, 1e-4),
        (WavEncoding::Pcm24, 1, 1e-6),
        (WavEncoding::Float32, 3, 1e-6),
    ] {
        let bytes = encode_wav_with(&surround, encoding).unwrap();
        assert_eq!(u16::from_le_bytes([bytes[20], bytes[21]]), 0xFFFE);
        assert_eq!(
            u32::from_le_bytes([bytes[40], bytes[41], bytes[42], bytes[43]]),
            0x3F
        );
        assert_eq!(
            u32::from_le_bytes([bytes[44], bytes[45], bytes[46], bytes[47]]),
            tag
        );
        let decoded = decode_wav(&bytes).unwrap();
        assert_eq!(decoded.channels, 6);
        assert_eq!(decoded.channel_mask(), Some(0x3F));
        for (actual, expected) in decoded.samples.iter().zip(&surround.samples) {
            assert!(
                (actual - expected).abs() < tolerance,
                "got {actual}, expected {expected}"
            );
        }
        let mut expected_source = AudioSource::new(surround.clone());
        expected_source.play();
        let mut expected_mixer = AudioMixer::new(8_000, 2);
        let expected = expected_mixer.mix(std::slice::from_mut(&mut expected_source), 2);
        let mut source = AudioSource::new(decoded);
        source.play();
        let mut mixer = AudioMixer::new(8_000, 2);
        let folded = mixer.mix(std::slice::from_mut(&mut source), 2);
        assert_samples(&folded, &expected);
    }

    // Multichannel without a mask writes extensible with mask 0; the layout stays unspecified.
    let plain = AudioClip::new(vec![0.1, 0.2, 0.3, 0.4], 8_000, 4);
    let bytes = encode_wav_with(&plain, WavEncoding::Float32).unwrap();
    assert_eq!(u16::from_le_bytes([bytes[20], bytes[21]]), 0xFFFE);
    assert_eq!(
        u32::from_le_bytes([bytes[40], bytes[41], bytes[42], bytes[43]]),
        0
    );
    assert_eq!(
        u32::from_le_bytes([bytes[44], bytes[45], bytes[46], bytes[47]]),
        3
    );
    let decoded = decode_wav(&bytes).unwrap();
    assert_eq!(decoded.channels, 4);
    assert_eq!(decoded.channel_mask(), None);
    assert_samples(&decoded.samples, &[0.1, 0.2, 0.3, 0.4]);

    // Mono and stereo clips with a mask use extensible so the mask survives the round trip.
    let stereo_masked = AudioClip::stereo(vec![0.5, -0.5], 8_000).with_channel_mask(0x3);
    let bytes = stereo_masked.to_wav_bytes().unwrap();
    assert_eq!(
        u32::from_le_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]),
        40
    );
    assert_eq!(u16::from_le_bytes([bytes[20], bytes[21]]), 0xFFFE);
    let decoded = decode_wav(&bytes).unwrap();
    assert_eq!(decoded.channel_mask(), Some(0x3));
    assert_samples(&decoded.samples, &[0.5, -0.5]);
    let mono_masked = AudioClip::mono(vec![0.25], 8_000).with_channel_mask(0x4);
    let decoded = decode_wav(&mono_masked.to_wav_bytes_with(WavEncoding::Pcm24).unwrap()).unwrap();
    assert_eq!(decoded.channel_mask(), Some(0x4));
    assert!((decoded.sample(0, 0) - 0.25).abs() < 1e-6);

    // Invalid masks, partial frames and rates outside the supported range fail cleanly.
    let mut bad_mask = AudioClip::new(vec![0.0, 0.0], 8_000, 2);
    bad_mask.channel_mask = 0x7;
    assert!(encode_wav(&bad_mask).is_err());
    let mut partial = AudioClip::new(vec![0.0, 0.0], 8_000, 2);
    partial.samples.push(0.5);
    assert!(encode_wav(&partial).is_err());
    assert!(encode_wav(&AudioClip::new(vec![0.0; 33], 8_000, 33)).is_err());
    assert!(encode_wav_with(&AudioClip::mono(vec![0.0], 8_000), WavEncoding::Pcm24).is_ok());
    assert!(encode_wav_with(&AudioClip::mono(vec![0.0], 0), WavEncoding::Float32).is_err());
}

#[test]
fn downmix_options_apply_speaker_gains_and_lfe() {
    let frame = [0.1, 0.2, 0.3, 0.9, 0.4, 0.5];
    let default = DownmixOptions::default();
    assert_eq!(default.left_gain, 1.0);
    assert_eq!(default.right_gain, 1.0);
    assert_eq!(default.center_gain, 1.0);
    assert_eq!(default.lfe_gain, 0.0);
    assert_eq!(DownmixOptions::new(), default);

    let lfe = DownmixOptions::new()
        .with_center_gain(0.5)
        .with_lfe_gain(0.5);
    let plan = DownmixPlan::with_options(0x3F, 6, lfe.clone());
    assert!(plan.is_masked());
    assert_eq!(plan.options(), lfe.clone());
    let left = (0.1 + 0.15 + 0.4) / 3.0 + 0.45;
    let right = (0.2 + 0.15 + 0.5) / 3.0 + 0.45;
    let mono = (0.1 + 0.2 + 0.15 + 0.4 + 0.5) / 5.0 + 0.45;
    assert!(approx(plan.sample(&frame, 0, 2), left));
    assert!(approx(plan.sample(&frame, 1, 2), right));
    assert!(approx(plan.sample(&frame, 0, 1), mono));
    assert!(plan != DownmixPlan::new(0x3F, 6));

    let sides = DownmixOptions::new()
        .with_left_gain(0.5)
        .with_right_gain(0.25);
    let plan = DownmixPlan::with_options(0x3F, 6, sides);
    assert!(approx(plan.sample(&frame, 0, 2), (0.05 + 0.3 + 0.2) / 3.0));
    assert!(approx(
        plan.sample(&frame, 1, 2),
        (0.05 + 0.3 + 0.125) / 3.0
    ));
    assert!(approx(
        plan.sample(&frame, 0, 1),
        (0.05 + 0.05 + 0.3 + 0.2 + 0.125) / 5.0
    ));

    // Invalid gains sanitize to zero; options do not change positional folds or LFE-only
    // fallback layouts.
    let bad = DownmixOptions::new()
        .with_left_gain(-1.0)
        .with_right_gain(f32::NAN)
        .with_center_gain(f32::INFINITY)
        .with_lfe_gain(f32::NEG_INFINITY);
    assert_eq!(
        bad.sanitized(),
        DownmixOptions {
            left_gain: 0.0,
            right_gain: 0.0,
            center_gain: 0.0,
            lfe_gain: 0.0,
            ..DownmixOptions::default()
        }
    );
    let sanitized_plan = DownmixPlan::with_options(0x3F, 6, bad.clone());
    assert_eq!(sanitized_plan.options(), bad.sanitized());
    assert_eq!(sanitized_plan.sample(&frame, 0, 2), 0.0);

    let positional = DownmixPlan::with_options(0, 4, lfe.clone());
    let plain = DownmixPlan::new(0, 4);
    let quad = [0.1, 0.2, 0.3, 0.4];
    for channel in 0..2 {
        assert_eq!(
            positional.sample(&quad, channel, 2),
            plain.sample(&quad, channel, 2)
        );
    }
    let lfe_only = DownmixPlan::with_options(0x8, 1, lfe.clone());
    assert!(approx(lfe_only.sample(&[0.9], 0, 2), 0.9));
    assert!(approx(lfe_only.sample(&[0.9], 1, 2), 0.9));
    assert!(approx(lfe_only.sample(&[0.9], 0, 1), 0.9));
}

#[test]
fn downmix_speaker_bit_gains_scale_front_surround_and_back() {
    // 7.1 channel order: FL, FR, FC, LFE, BL, BR, SL, SR.
    let frame = [1.0f32, 1.0, 1.0, 0.8, 1.0, 1.0, 1.0, 1.0];
    let options = DownmixOptions::new()
        .with_lfe_gain(0.5)
        .with_front_gain(1.0)
        .with_surround_gain(0.5)
        .with_back_gain(0.25);
    assert_eq!(options.speaker_gains[0], 1.0);
    assert_eq!(options.speaker_gains[4], 0.25);
    assert_eq!(options.speaker_gains[9], 0.5);
    assert_eq!(options.speaker_gains[10], 0.5);

    // Front stays 1.0, back uses 0.25 and side uses 0.5; each stereo side also includes the
    // center speaker, and LFE averages 0.8 * 0.5 mix level.
    let lfe_mix = 0.4;
    let side = (1.0 + 0.25 + 0.5 + 1.0) / 4.0 + lfe_mix;
    let mono = (3.0 + 2.0 * 0.25 + 2.0 * 0.5) / 7.0 + lfe_mix;
    let plan = DownmixPlan::with_options(0x63F, 8, options.clone());
    let actual_left = plan.sample(&frame, 0, 2);
    let actual_mono = plan.sample(&frame, 0, 1);
    assert!(
        approx(actual_left, side),
        "left {actual_left} expected {side}"
    );
    assert!(approx(plan.sample(&frame, 1, 2), side));
    assert!(
        approx(actual_mono, mono),
        "mono {actual_mono} expected {mono}"
    );

    // The stateful processor uses the same gains when filter and delay are bypassed.
    let mut processor = DownmixProcessor::new(0x63F, 8, 8_000, options.clone());
    let mut folded = [0.0f32; 2];
    processor.fold_frame(&frame, 2, &mut folded);
    assert!(approx(folded[0], side));
    assert!(approx(folded[1], side));

    // Per-bit overrides beat the group helpers; the LFE bit trim scales the LFE signal.
    let tuned = options
        .clone()
        .with_speaker_gain(3, 0.5)
        .with_speaker_gain(4, 1.0);
    let left = (1.0 + 1.0 + 0.5 + 1.0) / 4.0 + 0.5 * (0.8 * 0.5);
    let right = (1.0 + 0.25 + 0.5 + 1.0) / 4.0 + 0.5 * (0.8 * 0.5);
    let plan = DownmixPlan::with_options(0x63F, 8, tuned);
    assert!(approx(plan.sample(&frame, 0, 2), left));
    assert!(approx(plan.sample(&frame, 1, 2), right));

    // A front group trim affects front speakers only.
    let front = options.clone().with_front_gain(0.5);
    let plan = DownmixPlan::with_options(0x63F, 8, front);
    let expected_left = (0.5 + 0.25 + 0.5 + 0.5) / 4.0 + lfe_mix;
    assert!(approx(plan.sample(&frame, 0, 2), expected_left));

    // Invalid trims sanitize to zero, out-of-range bits are ignored, delay clamps to 500 ms.
    let bad = DownmixOptions::new()
        .with_speaker_gain(0, -1.0)
        .with_speaker_gain(1, f32::NAN)
        .with_lfe_crossover_hz(f32::INFINITY)
        .with_lfe_delay_ms(900.0)
        .with_speaker_gain(18, 0.5);
    let clean = bad.sanitized();
    assert_eq!(clean.speaker_gains[0], 0.0);
    assert_eq!(clean.speaker_gains[1], 0.0);
    assert_eq!(clean.speaker_gains[2], 1.0);
    assert_eq!(clean.lfe_crossover_hz, 0.0);
    assert_eq!(clean.lfe_delay_ms, 500.0);
    assert_eq!(
        DownmixOptions::new().with_speaker_gain(18, 0.5),
        DownmixOptions::default()
    );
}

#[test]
fn lfe_lowpass_delay_and_chunk_consistency() {
    let lfe_input = [0.8f32, 0.0, 0.8, 0.0];
    let mut samples = Vec::new();
    for value in lfe_input {
        samples.extend_from_slice(&[0.0, 0.0, 0.0, value, 0.0, 0.0]);
    }
    let clip = AudioClip::new(samples, 1_000, 6).with_channel_mask(0x3F);
    let cutoff = 250.0f32;
    let options = DownmixOptions::new()
        .with_lfe_gain(1.0)
        .with_lfe_crossover_hz(cutoff)
        .with_lfe_delay_ms(1.0);
    let alpha = (-std::f64::consts::TAU * cutoff as f64 / 1_000.0).exp() as f32;
    let mut lowpass = 0.0f32;
    let mut filtered = Vec::new();
    for input in lfe_input {
        lowpass = (1.0 - alpha) * input + alpha * lowpass;
        filtered.push(lowpass);
    }
    // One-pole low-pass first, then a one-frame delay.
    let expected = [0.0, filtered[0], filtered[1], filtered[2]];

    let stereo = clip.to_stereo_with_options(options.clone());
    let mono = clip.to_mono_with_options(options.clone());
    for frame in 0..4 {
        for channel in 0..2 {
            assert!(
                (stereo.sample(frame, channel) - expected[frame]).abs() < 1e-5,
                "stereo frame {frame} channel {channel}"
            );
        }
        assert!((mono.sample(frame, 0) - expected[frame]).abs() < 1e-5);
    }
    assert!(filtered[0] > 0.0 && filtered[0] < 0.8);
    assert!(filtered[1] < filtered[0]);

    // Stateful processor matches, persists across frames, and reset clears filter and delay.
    let mut processor = DownmixProcessor::new(0x3F, 6, 1_000, options.clone());
    assert_eq!(processor.options(), options.clone());
    assert!(processor.matches(0x3F, 6, 1_000, options.clone()));
    assert!(!processor.matches(0x3F, 6, 1_000, options.clone().with_lfe_delay_ms(2.0)));
    assert!(!processor.matches(0x3F, 8, 1_000, options.clone()));
    let frame = [0.0, 0.0, 0.0, 0.8, 0.0, 0.0];
    let mut out = [1.0f32; 2];
    processor.fold_frame(&frame, 2, &mut out);
    assert_eq!(out, [0.0, 0.0], "first delayed frame is silent");
    processor.fold_frame(&[0.0; 6], 2, &mut out);
    assert!((out[0] - filtered[0]).abs() < 1e-5);
    processor.reset();
    processor.fold_frame(&frame, 2, &mut out);
    assert_eq!(out, [0.0, 0.0], "reset clears filter and delay history");

    // Positional folds ignore options, including filter and delay.
    let plain = AudioClip::new(vec![0.2, 0.4, 0.6, 0.8], 1_000, 4);
    let positional = plain.downmix_to_with_options(2, 0x3, options.clone());
    assert_eq!(positional.samples, plain.to_stereo().samples);

    // The mixer keeps filter and delay state across calls and matches one long mix.
    let mut single_mixer = AudioMixer::new(1_000, 2).with_downmix_options(options.clone());
    let mut single_source = AudioSource::new(clip.clone());
    single_source.play();
    let single = single_mixer.mix(std::slice::from_mut(&mut single_source), 4);
    assert_eq!(single.len(), 8);
    for frame in 0..4 {
        for channel in 0..2 {
            let mixed = single[frame * 2 + channel];
            let bounced = stereo.sample(frame, channel);
            assert!(
                (mixed - bounced).abs() < 1e-5,
                "mixer frame {frame} channel {channel}: {mixed} vs {bounced}"
            );
        }
    }
    let mut chunk_mixer = AudioMixer::new(1_000, 2).with_downmix_options(options.clone());
    let mut chunk_source = AudioSource::new(clip.clone());
    chunk_source.play();
    let mut chunked = chunk_mixer.mix(std::slice::from_mut(&mut chunk_source), 2);
    chunked.extend_from_slice(&chunk_mixer.mix(std::slice::from_mut(&mut chunk_source), 2));
    assert_eq!(chunked.len(), single.len());
    for (a, b) in single.iter().zip(&chunked) {
        assert!((a - b).abs() < 1e-5, "chunked mix {a} vs {b}");
    }

    // Stopping and replaying resets the filter and delay state.
    let mut restart_mixer = AudioMixer::new(1_000, 2).with_downmix_options(options.clone());
    let mut restart_source = AudioSource::new(clip.clone());
    restart_source.play();
    let first = restart_mixer.mix(std::slice::from_mut(&mut restart_source), 2);
    assert!((first[2] - filtered[0]).abs() < 1e-5);
    restart_source.stop();
    restart_source.play();
    let restarted = restart_mixer.mix(std::slice::from_mut(&mut restart_source), 2);
    for (a, b) in first.iter().zip(&restarted) {
        assert!((a - b).abs() < 1e-5, "restarted mix {a} vs {b}");
    }

    // Streaming sources share the same stateful fold.
    let bytes = encode_wav(&clip).unwrap();
    let stream = WavStream::from_wav_bytes(&bytes).unwrap();
    let mut stream_mixer = AudioMixer::new(1_000, 2).with_downmix_options(options.clone());
    let mut stream_source = AudioSource::from_stream(stream);
    stream_source.play();
    let streamed = stream_mixer.mix(std::slice::from_mut(&mut stream_source), 4);
    for (a, b) in single.iter().zip(&streamed) {
        assert!((a - b).abs() < 1e-4, "streamed mix {a} vs {b}");
    }

    // A looping clip that wraps to frame zero still resets on stop and play because the
    // playback epoch changes even when the cursor matches the saved expected position.
    let mut loop_mixer = AudioMixer::new(1_000, 2).with_downmix_options(options.clone());
    let mut loop_source = AudioSource::new(clip.clone());
    loop_source.set_looping(true);
    loop_source.play();
    let looped = loop_mixer.mix(std::slice::from_mut(&mut loop_source), 4);
    assert_eq!(loop_source.cursor_frames(), 0.0);
    loop_source.stop();
    loop_source.play();
    let looped_restart = loop_mixer.mix(std::slice::from_mut(&mut loop_source), 4);
    for (a, b) in looped.iter().zip(&looped_restart) {
        assert!((a - b).abs() < 1e-5, "looped restart {a} vs {b}");
    }

    // Stable voice keys keep state when the source slice is reordered or rebuilt.
    let mut key_mixer = AudioMixer::new(1_000, 2).with_downmix_options(options.clone());
    let mut keyed = AudioSource::new(clip.clone()).with_voice_key(42);
    keyed.play();
    let first_half = key_mixer.mix(std::slice::from_mut(&mut keyed), 2);
    let mut other = AudioSource::silent().with_voice_key(99);
    other.play();
    let mut rebuilt = [other, keyed];
    let second_half = key_mixer.mix(&mut rebuilt, 2);
    let combined: Vec<f32> = first_half
        .iter()
        .chain(second_half.iter())
        .copied()
        .collect();
    for (a, b) in single.iter().zip(&combined) {
        assert!((a - b).abs() < 1e-5, "keyed mix {a} vs {b}");
    }
    let mut clear_mixer = AudioMixer::new(1_000, 2).with_downmix_options(options.clone());
    let mut clear_source = AudioSource::new(clip.clone()).with_voice_key(42);
    clear_source.play();
    clear_mixer.mix(std::slice::from_mut(&mut clear_source), 2);
    assert!(clear_mixer.clear_voice_state(42));
    assert!(!clear_mixer.clear_voice_state(42));

    // A layout with only low-frequency channels returns the processed average and ignores
    // lfe_gain; the initial delay makes the first frame silent.
    let lfe_only = AudioClip::new(vec![0.8, 0.0, 0.8, 0.0], 1_000, 1).with_channel_mask(0x8);
    let ungained = lfe_only.to_stereo_with_options(options.clone().with_lfe_gain(0.0));
    let gained = lfe_only.to_stereo_with_options(options.clone());
    for (a, b) in ungained.samples.iter().zip(&gained.samples) {
        assert!((a - b).abs() < 1e-6);
    }
    for frame in 0..4 {
        for channel in 0..2 {
            assert!(
                (gained.sample(frame, channel) - expected[frame]).abs() < 1e-5,
                "lfe-only frame {frame} channel {channel}"
            );
        }
    }
}

#[test]
fn downmix_options_flow_through_the_mixer() {
    let clip = AudioClip::new(
        vec![
            0.1, 0.2, 0.3, 0.9, 0.4, 0.5, -0.1, -0.2, -0.3, -0.9, -0.4, -0.5,
        ],
        8_000,
        6,
    )
    .with_channel_mask(0x3F);
    let options = DownmixOptions::new()
        .with_center_gain(0.5)
        .with_lfe_gain(0.5);
    let mut mixer = AudioMixer::new(8_000, 2).with_downmix_options(options.clone());
    assert_eq!(mixer.downmix_options(), options.clone());
    let mut source = AudioSource::new(clip.clone());
    source.play();
    let output = mixer.mix(std::slice::from_mut(&mut source), 1);
    assert!(approx(output[0], (0.1 + 0.15 + 0.4) / 3.0 + 0.45));
    assert!(approx(output[1], (0.2 + 0.15 + 0.5) / 3.0 + 0.45));

    mixer.set_downmix_options(options.clone());
    let mut mono_mixer = AudioMixer::new(8_000, 1).with_downmix_options(options.clone());
    let mut source = AudioSource::new(clip.clone());
    source.play();
    let mono = mono_mixer.mix(std::slice::from_mut(&mut source), 1);
    assert!(approx(mono[0], 0.72));

    // Replacing options applies to masks only; unmasked clips stay positional.
    let quad = AudioClip::new(vec![0.1, 0.2, 0.3, 0.4], 8_000, 4);
    let mut unmasked_mixer = AudioMixer::new(8_000, 2).with_downmix_options(options.clone());
    let mut source = AudioSource::new(quad);
    source.play();
    assert_samples(
        &unmasked_mixer.mix(std::slice::from_mut(&mut source), 1),
        &[0.2, 0.3],
    );
    mixer.set_downmix_options(DownmixOptions::default());
    assert_eq!(mixer.downmix_options(), DownmixOptions::default());

    // Streaming sources fold decoded frames with the same options.
    let bytes = encode_wav_with(&clip, WavEncoding::Pcm16).unwrap();
    let stream = WavStream::from_wav_bytes(&bytes).unwrap();
    let mut stream_source = AudioSource::from_stream(stream);
    stream_source.play();
    let mut stream_mixer = AudioMixer::new(8_000, 2).with_downmix_options(options.clone());
    let stream_out = stream_mixer.mix(std::slice::from_mut(&mut stream_source), 1);
    assert!(approx(stream_out[0], (0.1 + 0.15 + 0.4) / 3.0 + 0.45));
    assert!(approx(stream_out[1], (0.2 + 0.15 + 0.5) / 3.0 + 0.45));
}

#[test]
fn downmix_to_and_bounce_helpers_render_target_layouts() {
    let surround =
        AudioClip::new(vec![0.1, 0.2, 0.3, 0.9, 0.4, 0.5], 8_000, 6).with_channel_mask(0x3F);
    let options = DownmixOptions::new()
        .with_center_gain(0.5)
        .with_lfe_gain(0.5);

    let stereo = surround.to_stereo();
    assert_eq!(stereo.channels, 2);
    assert_eq!(stereo.channel_mask(), Some(0x3));
    assert_eq!(stereo.sample_rate, 8_000);
    assert!(approx(stereo.sample(0, 0), (0.1 + 0.3 + 0.4) / 3.0));
    assert!(approx(stereo.sample(0, 1), (0.2 + 0.3 + 0.5) / 3.0));

    let mono = surround.to_mono();
    assert_eq!(mono.channels, 1);
    assert_eq!(mono.channel_mask(), Some(0x4));
    assert!(approx(mono.sample(0, 0), 0.3));

    let with_lfe = surround.to_stereo_with_options(options.clone());
    assert_eq!(with_lfe.channel_mask(), Some(0x3));
    assert!(approx(
        with_lfe.sample(0, 0),
        (0.1 + 0.15 + 0.4) / 3.0 + 0.45
    ));
    assert!(approx(
        with_lfe.sample(0, 1),
        (0.2 + 0.15 + 0.5) / 3.0 + 0.45
    ));
    let mono_with_lfe = surround.to_mono_with_options(options.clone());
    assert_eq!(mono_with_lfe.channel_mask(), Some(0x4));
    assert!(approx(mono_with_lfe.sample(0, 0), 0.72));

    // Wider targets map matching speaker bits and drop missing source speakers.
    let quad = surround.downmix_to(4, 0x33);
    assert_eq!(quad.channels, 4);
    assert_eq!(quad.channel_mask(), Some(0x33));
    assert_samples(&quad.samples, &[0.1, 0.2, 0.4, 0.5]);

    // Unmasked sources use positional routing: mono duplicates, stereo clamps and truncates.
    let front = AudioClip::new(vec![0.25, -0.5, 0.9], 8_000, 3).with_channel_mask(0xB);
    let stereo = front.downmix_to(2, 0x3);
    assert_samples(&stereo.samples, &[0.25, -0.5]);
    let plain_quad = AudioClip::new(vec![0.1, 0.2, 0.3, 0.4], 8_000, 4);
    let folded = plain_quad.downmix_to(2, 0x3);
    assert_samples(&folded.samples, &[0.2, 0.3]);
    let stereo_plain = AudioClip::new(vec![0.25, -0.5], 8_000, 2);
    let wide = stereo_plain.downmix_to(6, 0);
    assert_eq!(wide.channels, 6);
    assert_eq!(wide.channel_mask(), None);
    assert_samples(&wide.samples, &[0.25, -0.5, -0.5, -0.5, -0.5, -0.5]);
    let mono_wide = AudioClip::mono(vec![0.25], 8_000).downmix_to(4, 0);
    assert_samples(&mono_wide.samples, &[0.25; 4]);
    let narrow = plain_quad.downmix_to(3, 0);
    assert_samples(&narrow.samples, &[0.1, 0.2, 0.3]);

    // A masked mono center clip lands on the center lane of a 5.1 target.
    let center = AudioClip::mono(vec![0.5], 8_000).with_channel_mask(0x4);
    let wide = center.downmix_to(6, 0x3F);
    assert_samples(&wide.samples, &[0.0, 0.0, 0.5, 0.0, 0.0, 0.0]);

    // Target masks validate against the target channel count; channel counts clamp to 1..=32.
    let invalid_mask = surround.downmix_to(2, 0x7);
    assert_eq!(invalid_mask.channel_mask(), None);
    assert_eq!(surround.downmix_to(0, 0).channels, 1);
    assert_eq!(surround.downmix_to(40, 0).channels, 32);
    let empty = AudioClip::mono(Vec::new(), 8_000).downmix_to(2, 0x3);
    assert_eq!(empty.channels, 2);
    assert_eq!(empty.channel_mask(), Some(0x3));
    assert!(empty.samples.is_empty());

    assert_eq!(
        speaker_lane_map(0x3F, 0x33, 6),
        Some(vec![Some(0), Some(1), None, None, Some(2), Some(3)])
    );
    assert_eq!(speaker_lane_map(0x600, 0x3F, 2), Some(vec![None, None]));
    assert_eq!(speaker_lane_map(0x3, 0, 2), None);
    assert_eq!(speaker_lane_map(0x3, 0x8000_0001, 2), None);
    assert_eq!(speaker_lane_map(0x7, 0x3, 2), None);
}

#[test]
fn wav_writer_encodes_8_and_32_bit_pcm_and_round_trips() {
    let clip = AudioClip::mono(vec![-1.0, -0.5, 0.0, 0.5, 1.0], 8_000);
    let bytes = encode_wav_with(&clip, WavEncoding::Pcm8).unwrap();
    assert_eq!(WavEncoding::Pcm8.bits_per_sample(), 8);
    assert_eq!(WavEncoding::Pcm8.bytes_per_sample(), 1);
    assert_eq!(u16::from_le_bytes([bytes[20], bytes[21]]), 1);
    assert_eq!(u16::from_le_bytes([bytes[34], bytes[35]]), 8);
    assert_eq!(bytes.len(), 44 + 5 + 1);
    assert_eq!(&bytes[44..49], &[0x00, 0x40, 0x80, 0xC0, 0xFF]);
    assert_eq!(bytes[49], 0, "odd 8-bit data chunk ends with a pad byte");
    let decoded = decode_wav(&bytes).unwrap();
    assert_eq!((decoded.channels, decoded.frames()), (1, 5));
    for (actual, expected) in decoded
        .samples
        .iter()
        .zip([-1.0, -0.5, 0.0, 0.5, 127.0 / 128.0])
    {
        assert!(
            (actual - expected).abs() <= 1.0 / 128.0 + 1e-6,
            "got {actual}, expected {expected}"
        );
    }

    let pcm32 = AudioClip::stereo(vec![-1.0, -0.5, 0.25, 1.0], 16_000);
    let bytes = encode_wav_with(&pcm32, WavEncoding::Pcm32).unwrap();
    assert_eq!(WavEncoding::Pcm32.bits_per_sample(), 32);
    assert_eq!(WavEncoding::Pcm32.bytes_per_sample(), 4);
    assert_eq!(u16::from_le_bytes([bytes[20], bytes[21]]), 1);
    assert_eq!(u16::from_le_bytes([bytes[32], bytes[33]]), 8);
    assert_eq!(u16::from_le_bytes([bytes[34], bytes[35]]), 32);
    assert_eq!(bytes.len(), 44 + 16);
    assert_eq!(&bytes[44..48], &[0x00, 0x00, 0x00, 0x80]);
    assert_eq!(&bytes[56..60], &[0xFF, 0xFF, 0xFF, 0x7F]);
    let decoded = decode_wav(&bytes).unwrap();
    assert_eq!(decoded.channels, 2);
    for (actual, expected) in decoded.samples.iter().zip(&pcm32.samples) {
        assert!(
            (actual - expected).abs() < 1e-6,
            "got {actual}, expected {expected}"
        );
    }

    // Multichannel extensible output carries the mask, bits and PCM subformat for both types.
    let surround =
        AudioClip::new(vec![0.1, 0.2, 0.3, 0.9, 0.4, 0.5], 8_000, 6).with_channel_mask(0x3F);
    for (encoding, bits, tolerance) in [
        (WavEncoding::Pcm8, 8u16, 0.01),
        (WavEncoding::Pcm32, 32, 1e-6),
    ] {
        let bytes = encode_wav_with(&surround, encoding).unwrap();
        assert_eq!(u16::from_le_bytes([bytes[20], bytes[21]]), 0xFFFE);
        assert_eq!(u16::from_le_bytes([bytes[34], bytes[35]]), bits);
        assert_eq!(u16::from_le_bytes([bytes[38], bytes[39]]), bits);
        assert_eq!(
            u32::from_le_bytes([bytes[40], bytes[41], bytes[42], bytes[43]]),
            0x3F
        );
        assert_eq!(
            u32::from_le_bytes([bytes[44], bytes[45], bytes[46], bytes[47]]),
            1
        );
        let decoded = decode_wav(&bytes).unwrap();
        assert_eq!(decoded.channels, 6);
        assert_eq!(decoded.channel_mask(), Some(0x3F));
        for (actual, expected) in decoded.samples.iter().zip(&surround.samples) {
            assert!(
                (actual - expected).abs() < tolerance,
                "got {actual}, expected {expected}"
            );
        }
    }
}

#[test]
fn wav_encode_and_decode_share_the_sample_rate_limit() {
    let high = AudioClip::new(vec![0.0, 0.5, 1.0], 1_536_000, 1);
    let bytes = encode_wav(&high).expect("maximum sample rate encodes");
    let decoded = decode_wav(&bytes).expect("maximum sample rate decodes");
    assert_eq!(decoded.sample_rate, 1_536_000);
    assert_samples(&decoded.samples, &[0.0, 0.5, 1.0]);

    let over = AudioClip::new(vec![0.0], 1_536_001, 1);
    assert!(encode_wav(&over).is_err());
    let mut patched = bytes.clone();
    patched[24..28].copy_from_slice(&1_536_001u32.to_le_bytes());
    assert!(decode_wav(&patched).is_err());
    let zero = AudioClip::new(vec![0.0], 0, 1);
    assert!(encode_wav(&zero).is_err());
}

#[test]
fn wav_writer_encodes_64_bit_float_and_round_trips() {
    let clip = AudioClip::mono(vec![-1.0, -0.5, 0.25, 1.0], 16_000);
    let bytes = encode_wav_with(&clip, WavEncoding::Float64).unwrap();
    assert_eq!(WavEncoding::Float64.bits_per_sample(), 64);
    assert_eq!(WavEncoding::Float64.bytes_per_sample(), 8);
    assert_eq!(u16::from_le_bytes([bytes[20], bytes[21]]), 3);
    assert_eq!(u16::from_le_bytes([bytes[34], bytes[35]]), 64);
    assert_eq!(bytes.len(), 44 + 32);
    assert_eq!(&bytes[44..52], &(-1.0f64).to_le_bytes());
    assert_eq!(&bytes[52..60], &(-0.5f64).to_le_bytes());
    let decoded = decode_wav(&bytes).unwrap();
    for (actual, expected) in decoded.samples.iter().zip(&clip.samples) {
        assert!((actual - expected).abs() < 1e-6);
    }

    // Non-finite samples sanitize to zero before widening.
    let bad = AudioClip::mono(
        vec![f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.5],
        16_000,
    );
    let decoded = decode_wav(&encode_wav_with(&bad, WavEncoding::Float64).unwrap()).unwrap();
    for (actual, expected) in decoded.samples.iter().zip([0.0, 0.0, 0.0, 0.5]) {
        assert!((actual - expected).abs() < 1e-6);
    }

    // Multichannel extensible output writes 64-bit valid bits and the float subformat.
    let surround =
        AudioClip::new(vec![0.1, 0.2, 0.3, 0.9, 0.4, 0.5], 8_000, 6).with_channel_mask(0x3F);
    let bytes = encode_wav_with(&surround, WavEncoding::Float64).unwrap();
    assert_eq!(u16::from_le_bytes([bytes[20], bytes[21]]), 0xFFFE);
    assert_eq!(u16::from_le_bytes([bytes[34], bytes[35]]), 64);
    assert_eq!(u16::from_le_bytes([bytes[38], bytes[39]]), 64);
    assert_eq!(
        u32::from_le_bytes([bytes[40], bytes[41], bytes[42], bytes[43]]),
        0x3F
    );
    assert_eq!(
        u32::from_le_bytes([bytes[44], bytes[45], bytes[46], bytes[47]]),
        3
    );
    let decoded = decode_wav(&bytes).unwrap();
    assert_eq!(decoded.channels, 6);
    assert_eq!(decoded.channel_mask(), Some(0x3F));
    for (actual, expected) in decoded.samples.iter().zip(&surround.samples) {
        assert!((actual - expected).abs() < 1e-6);
    }
}

#[test]
fn bass_redirection_extracts_non_lfe_bass_for_every_layout() {
    let rate = 1_000u32;
    let alpha = (-std::f64::consts::TAU * 250.0 / 1_000.0).exp() as f32;
    let options = DownmixOptions::new()
        .with_lfe_gain(1.0)
        .with_bass_redirect(250.0, 1.0)
        .with_bass_redirect_highpass(false);
    assert!(DownmixOptions::new().bass_redirect_highpass);
    assert_eq!(options.sanitized(), options.clone());
    assert_eq!(options.lfe_crossover_filter, CrossoverFilter::OnePole);
    assert_eq!(options.bass_redirect_filter, CrossoverFilter::OnePole);

    // 5.1: left-position FL feeds the fold and the redirected bass; all speakers count in
    // the weighted average, so the non-LFE average is 0.5 / 5.
    let surround =
        AudioClip::new(vec![0.5, 0.0, 0.0, 0.0, 0.0, 0.0], rate, 6).with_channel_mask(0x3F);
    let bass = (1.0 - alpha) * (0.5 / 5.0);
    let stereo = surround.to_stereo_with_options(options.clone());
    let mono = surround.to_mono_with_options(options.clone());
    assert!((stereo.sample(0, 0) - (0.5 / 3.0 + bass)).abs() < 1e-5);
    assert!((stereo.sample(0, 1) - bass).abs() < 1e-5);
    assert!((mono.sample(0, 0) - (0.5 / 5.0 + bass)).abs() < 1e-5);
    // Default options keep redirection off.
    let plain = surround.to_stereo_with_options(DownmixOptions::new().with_lfe_gain(1.0));
    assert!((plain.sample(0, 0) - 0.5 / 3.0).abs() < 1e-5);
    assert_eq!(plain.sample(0, 1), 0.0);

    // 5.0 has no LFE channel, but redirected bass still works on the same LFE path.
    let no_lfe = AudioClip::new(vec![0.5, 0.0, 0.0, 0.0, 0.0], rate, 5).with_channel_mask(0x37);
    let no_lfe_stereo = no_lfe.to_stereo_with_options(options.clone());
    let no_lfe_mono = no_lfe.to_mono_with_options(options.clone());
    for (a, b) in stereo.samples.iter().zip(&no_lfe_stereo.samples) {
        assert!((a - b).abs() < 1e-6, "5.0 vs 5.1 {a} vs {b}");
    }
    for (a, b) in mono.samples.iter().zip(&no_lfe_mono.samples) {
        assert!((a - b).abs() < 1e-6, "5.0 mono vs 5.1 mono {a} vs {b}");
    }

    // Stereo layout: FL and FR count in the non-LFE average (0.5 / 2).
    let stereo_clip = AudioClip::new(vec![0.5, 0.0], rate, 2).with_channel_mask(0x3);
    let stereo_bass = (1.0 - alpha) * 0.25;
    let folded = stereo_clip.to_stereo_with_options(options.clone());
    let folded_mono = stereo_clip.to_mono_with_options(options.clone());
    assert!((folded.sample(0, 0) - (0.5 + stereo_bass)).abs() < 1e-5);
    assert!((folded.sample(0, 1) - stereo_bass).abs() < 1e-5);
    assert!((folded_mono.sample(0, 0) - (0.25 + stereo_bass)).abs() < 1e-5);

    // Mono front-center layout: the center speaker feeds bass redirection too.
    let center = AudioClip::new(vec![0.5], rate, 1).with_channel_mask(0x4);
    let center_bass = (1.0 - alpha) * 0.5;
    assert!(
        (center.to_mono_with_options(options.clone()).sample(0, 0) - (0.5 + center_bass)).abs()
            < 1e-5
    );

    // LFE-only layout has no bass to redirect and keeps its processed LFE average.
    let lfe_only = AudioClip::new(vec![0.8], rate, 1).with_channel_mask(0x8);
    let lfe_out = lfe_only.to_stereo_with_options(options.clone());
    assert!((lfe_out.sample(0, 0) - 0.8).abs() < 1e-6);
    assert!((lfe_out.sample(0, 1) - 0.8).abs() < 1e-6);

    // 7.1: side-left feeds the left output and all seven non-LFE speakers count in the
    // redirected-bass average; the LFE channel joins the same path.
    let wide = AudioClip::new(vec![0.0, 0.0, 0.0, 0.2, 0.0, 0.0, 0.4, 0.0], rate, 8)
        .with_channel_mask(0x63F);
    let wide_bass = (1.0 - alpha) * (0.4 / 7.0);
    let lfe_path = 0.2 + wide_bass;
    let wide_stereo = wide.to_stereo_with_options(options.clone());
    let wide_mono = wide.to_mono_with_options(options.clone());
    assert!((wide_stereo.sample(0, 0) - (0.4 / 4.0 + lfe_path)).abs() < 1e-5);
    assert!((wide_stereo.sample(0, 1) - lfe_path).abs() < 1e-5);
    assert!((wide_mono.sample(0, 0) - (0.4 / 7.0 + lfe_path)).abs() < 1e-5);

    // Default high-pass mode removes redirected bass from the non-LFE main speakers, so a
    // one-pole redirect with unity LFE gain and no LFE crossover or delay preserves the mono
    // fold exactly while moving bass into the LFE path.
    let split = DownmixOptions::new()
        .with_lfe_gain(1.0)
        .with_bass_redirect(250.0, 1.0);
    assert!(split.bass_redirect_highpass);
    let split_stereo = surround.to_stereo_with_options(split.clone());
    let split_mono = surround.to_mono_with_options(split);
    let low = (1.0 - alpha) * 0.5;
    let high = 0.5 - low;
    assert!((split_mono.sample(0, 0) - 0.5 / 5.0).abs() < 1e-6);
    assert!((split_stereo.sample(0, 0) - (high / 3.0 + low / 5.0)).abs() < 1e-5);
    assert!((split_stereo.sample(0, 1) - low / 5.0).abs() < 1e-5);
    let added = surround.to_stereo_with_options(options.clone());
    let added_mono = surround.to_mono_with_options(options.clone());
    assert!((added_mono.sample(0, 0) - (0.5 / 5.0 + low / 5.0)).abs() < 1e-5);
    assert!(split_stereo.sample(0, 0) < added.sample(0, 0));
    assert!((split_stereo.sample(0, 1) - added.sample(0, 1)).abs() < 1e-6);

    // Sanitizing clears negative redirect cutoff and clamps speaker delays to 500 ms.
    let dirty = DownmixOptions::new()
        .with_bass_redirect_hz(-10.0)
        .with_bass_redirect_gain(f32::NAN)
        .with_speaker_delay_ms(0, 9_000.0)
        .with_speaker_delay_ms(1, f32::INFINITY)
        .with_speaker_delay_ms(3, 12.5)
        .with_speaker_delay_ms(99, 4.0);
    let clean = dirty.sanitized();
    assert_eq!(clean.bass_redirect_hz, 0.0);
    assert_eq!(clean.bass_redirect_gain, 0.0);
    assert_eq!(clean.speaker_delays_ms[0], 500.0);
    assert_eq!(clean.speaker_delays_ms[1], 0.0);
    assert_eq!(clean.speaker_delays_ms[3], 12.5);
    assert_eq!(&clean.speaker_delays_ms[..3], &[500.0, 0.0, 0.0]);
    assert_eq!(clean.speaker_delays_ms[17], 0.0);
}

#[test]
fn linkwitz_riley_lfe_crossover_math_bypass_and_reset() {
    let rate = 1_000u32;
    let cutoff = 250.0f32;
    let alpha = (-std::f64::consts::TAU * cutoff as f64 / rate as f64).exp() as f32;
    let options = DownmixOptions::new()
        .with_lfe_gain(1.0)
        .with_lfe_crossover_hz(cutoff)
        .with_lfe_crossover_filter(CrossoverFilter::LinkwitzRiley2);
    let clip = AudioClip::new(vec![1.0, 0.0, 0.0, 0.0], rate, 1).with_channel_mask(0x8);
    let folded = clip.to_stereo_with_options(options.clone());
    let expected = [
        (1.0 - alpha) * (1.0 - alpha),
        2.0 * alpha * (1.0 - alpha) * (1.0 - alpha),
        3.0 * alpha * alpha * (1.0 - alpha) * (1.0 - alpha),
        4.0 * alpha * alpha * alpha * (1.0 - alpha) * (1.0 - alpha),
    ];
    for (frame, want) in expected.iter().enumerate() {
        assert!(
            (folded.sample(frame, 0) - want).abs() < 1e-6,
            "LR2 frame {frame}: {} vs {want}",
            folded.sample(frame, 0)
        );
        assert!((folded.sample(frame, 0) - folded.sample(frame, 1)).abs() < 1e-6);
    }
    let one_pole = clip.to_stereo_with_options(
        options
            .clone()
            .with_lfe_crossover_filter(CrossoverFilter::OnePole),
    );
    assert!((one_pole.sample(0, 0) - (1.0 - alpha)).abs() < 1e-6);
    assert!(folded.sample(0, 0) < one_pole.sample(0, 0));

    // Linkwitz-Riley bass redirection low-passes with two sections and removes bass from the
    // main speakers with two complementary high-pass sections.
    let stereo_clip = AudioClip::new(vec![0.5, 0.0], rate, 2).with_channel_mask(0x3);
    let split = DownmixOptions::new()
        .with_lfe_gain(1.0)
        .with_bass_redirect_hz(cutoff)
        .with_bass_redirect_filter(CrossoverFilter::LinkwitzRiley2);
    let redirected = stereo_clip.to_stereo_with_options(split);
    let low = (1.0 - alpha) * (1.0 - alpha) * 0.5;
    let high = alpha * alpha * 0.5;
    assert!((redirected.sample(0, 0) - (high + low / 2.0)).abs() < 1e-6);
    assert!((redirected.sample(0, 1) - low / 2.0).abs() < 1e-6);

    // A cutoff at half the sample rate bypasses either filter shape.
    for filter in [
        CrossoverFilter::OnePole,
        CrossoverFilter::LinkwitzRiley2,
        CrossoverFilter::LinkwitzRiley4,
    ] {
        let bypass = clip.to_stereo_with_options(
            options
                .clone()
                .with_lfe_crossover_hz(rate as f32 * 0.5)
                .with_lfe_crossover_filter(filter),
        );
        assert!((bypass.sample(0, 0) - 1.0).abs() < 1e-6);
        assert!((bypass.sample(1, 0) - 0.0).abs() < 1e-6);
    }

    // Processor reset clears both Linkwitz-Riley filter sections and matches sees the filter.
    let mut processor = DownmixProcessor::new(0x8, 1, rate, options.clone());
    assert!(processor.matches(0x8, 1, rate, options.clone()));
    assert!(!processor.matches(
        0x8,
        1,
        rate,
        options
            .clone()
            .with_lfe_crossover_filter(CrossoverFilter::OnePole)
    ));
    assert!(!processor.matches(0x8, 1, rate, options.clone().with_speaker_delay_ms(3, 1.0)));
    let mut out = [0.0f32; 2];
    processor.fold_frame(&[1.0], 2, &mut out);
    let first = out[0];
    assert!((first - expected[0]).abs() < 1e-6);
    processor.fold_frame(&[0.0], 2, &mut out);
    assert!((out[0] - expected[1]).abs() < 1e-6);
    processor.reset();
    processor.fold_frame(&[1.0], 2, &mut out);
    assert!((out[0] - first).abs() < 1e-6);
}

#[test]
fn speaker_delays_bass_redirection_order_and_mixer_chunk_consistency() {
    let rate = 1_000u32;
    // 7.1 impulses arrive on different speakers; each speaker bit has its own delay and the
    // LFE speaker delay stacks with the global LFE delay.
    let mut samples = vec![0.0f32; 6 * 8];
    samples[0 * 8] = 1.0; // FL at frame 0
    samples[1 * 8 + 6] = 1.0; // SL (bit 9) at frame 1
    samples[2 * 8 + 4] = 1.0; // BL (bit 4) at frame 2
    samples[3 * 8 + 3] = 0.8; // LFE (bit 3) at frame 3
    let clip = AudioClip::new(samples, rate, 8).with_channel_mask(0x63F);
    let options = DownmixOptions::new()
        .with_lfe_gain(1.0)
        .with_speaker_delay_ms(9, 1.0)
        .with_speaker_delay_ms(4, 2.0)
        .with_speaker_delay_ms(3, 1.0)
        .with_lfe_delay_ms(1.0);
    let stereo = clip.to_stereo_with_options(options.clone());
    let mono = clip.to_mono_with_options(options.clone());
    let expected_left = [0.25, 0.0, 0.25, 0.0, 0.25, 0.8];
    let expected_right = [0.0, 0.0, 0.0, 0.0, 0.0, 0.8];
    let expected_mono = [1.0 / 7.0, 0.0, 1.0 / 7.0, 0.0, 1.0 / 7.0, 0.8];
    for frame in 0..6 {
        assert!(
            (stereo.sample(frame, 0) - expected_left[frame]).abs() < 1e-5,
            "delayed left frame {frame}: {} vs {}",
            stereo.sample(frame, 0),
            expected_left[frame]
        );
        assert!(
            (stereo.sample(frame, 1) - expected_right[frame]).abs() < 1e-5,
            "delayed right frame {frame}"
        );
        assert!(
            (mono.sample(frame, 0) - expected_mono[frame]).abs() < 1e-5,
            "delayed mono frame {frame}"
        );
    }

    // Combined order: bass redirect LR2 -> add LFE -> LFE crossover LR2 -> global LFE delay ->
    // lfe_gain mix. The 5.1 clip has constant FL=0.5 and LFE=0.2 for three frames.
    let mut surround_samples = Vec::new();
    for _ in 0..3 {
        surround_samples.extend_from_slice(&[0.5, 0.0, 0.0, 0.2, 0.0, 0.0]);
    }
    let surround = AudioClip::new(surround_samples, rate, 6).with_channel_mask(0x3F);
    let combined = DownmixOptions::new()
        .with_lfe_gain(0.5)
        .with_bass_redirect_hz(250.0)
        .with_bass_redirect_gain(0.5)
        .with_bass_redirect_filter(CrossoverFilter::LinkwitzRiley2)
        .with_bass_redirect_highpass(false)
        .with_lfe_crossover_hz(125.0)
        .with_lfe_crossover_filter(CrossoverFilter::LinkwitzRiley2)
        .with_lfe_delay_ms(1.0);
    let alpha_bass = (-std::f64::consts::TAU * 250.0 / 1_000.0).exp() as f32;
    let alpha_lfe = (-std::f64::consts::TAU * 125.0 / 1_000.0).exp() as f32;
    let mut bass_sections = [0.0f32; 2];
    let mut lfe_sections = [0.0f32; 2];
    let mut lfe_processed = [0.0f32; 3];
    for slot in lfe_processed.iter_mut() {
        let bass_in = 0.5 / 5.0;
        bass_sections[0] = (1.0 - alpha_bass) * bass_in + alpha_bass * bass_sections[0];
        bass_sections[1] = (1.0 - alpha_bass) * bass_sections[0] + alpha_bass * bass_sections[1];
        let lfe_in = 0.2 + 0.5 * bass_sections[1];
        lfe_sections[0] = (1.0 - alpha_lfe) * lfe_in + alpha_lfe * lfe_sections[0];
        lfe_sections[1] = (1.0 - alpha_lfe) * lfe_sections[0] + alpha_lfe * lfe_sections[1];
        *slot = lfe_sections[1];
    }
    let bounced = surround.to_stereo_with_options(combined.clone());
    for frame in 0..3 {
        let lfe_out = if frame == 0 {
            0.0
        } else {
            lfe_processed[frame - 1]
        };
        let lfe_mix = 0.5 * lfe_out;
        assert!(
            (bounced.sample(frame, 0) - (0.5 / 3.0 + lfe_mix)).abs() < 1e-5,
            "combined left frame {frame}"
        );
        assert!((bounced.sample(frame, 1) - lfe_mix).abs() < 1e-5);
    }
    // One long mixer render matches split renders and the clip bounce, keeping every filter,
    // speaker delay and LFE delay state across calls.
    let mut single_mixer = AudioMixer::new(rate, 2).with_downmix_options(combined.clone());
    let mut single_source = AudioSource::new(clip.clone());
    single_source.play();
    let single = single_mixer.mix(std::slice::from_mut(&mut single_source), 4);
    let clip_bounce = clip.to_stereo_with_options(combined.clone());
    for frame in 0..4 {
        for channel in 0..2 {
            assert!(
                (single[frame * 2 + channel] - clip_bounce.sample(frame, channel)).abs() < 1e-5
            );
        }
    }
    for chunks in [1usize, 2] {
        let mut chunk_mixer = AudioMixer::new(rate, 2).with_downmix_options(combined.clone());
        let mut chunk_source = AudioSource::new(clip.clone());
        chunk_source.play();
        let mut out = Vec::new();
        let mut remaining = 4;
        while remaining > 0 {
            let step = remaining.min(chunks);
            out.extend_from_slice(&chunk_mixer.mix(std::slice::from_mut(&mut chunk_source), step));
            remaining -= step;
        }
        for (a, b) in out.iter().zip(&single) {
            assert!((a - b).abs() < 1e-5, "chunk {chunks}: {a} vs {b}");
        }
    }
    // Stable voice key keeps speaker-delay and filter state when another voice is added.
    let mut key_mixer = AudioMixer::new(rate, 2).with_downmix_options(combined.clone());
    let mut keyed = AudioSource::new(clip.clone()).with_voice_key(7);
    keyed.play();
    let first = key_mixer.mix(std::slice::from_mut(&mut keyed), 2);
    let mut other = AudioSource::silent().with_voice_key(8);
    other.play();
    let mut rebuilt = [other, keyed];
    let second = key_mixer.mix(&mut rebuilt, 2);
    let combined_samples: Vec<f32> = first.iter().chain(&second).copied().collect();
    for (a, b) in combined_samples.iter().zip(&single) {
        assert!((a - b).abs() < 1e-5, "keyed combined {a} vs {b}");
    }
}

#[test]
fn downmix_presets_round_trip_save_load_and_validate() {
    let mut library = DownmixPresetLibrary::with_builtins();
    assert_eq!(library.len(), 3);
    assert_eq!(
        library.names(),
        vec!["Bass Managed Stereo", "Cinema", "Stereo"]
    );
    assert!(library.contains("Cinema"));
    let bass = library.get("Bass Managed Stereo").unwrap();
    assert_eq!(bass.lfe_gain, 1.0);
    assert_eq!(bass.lfe_crossover_hz, 80.0);
    assert_eq!(bass.lfe_crossover_filter, CrossoverFilter::LinkwitzRiley2);
    assert_eq!(bass.bass_redirect_hz, 80.0);
    assert_eq!(bass.bass_redirect_gain, 1.0);
    assert_eq!(bass.bass_redirect_filter, CrossoverFilter::LinkwitzRiley2);
    assert_eq!(library.get("Stereo").unwrap(), DownmixOptions::default());
    let cinema = library.get("Cinema").unwrap();
    assert_eq!(cinema.center_gain, 0.7);
    assert_eq!(cinema.speaker_gains[9], 0.5);
    assert_eq!(cinema.speaker_gains[10], 0.5);
    assert_eq!(cinema.speaker_gains[4], 0.5);

    let custom = DownmixOptions::new()
        .with_left_gain(-2.0)
        .with_bass_redirect_hz(-1.0)
        .with_speaker_delay_ms(0, 900.0)
        .with_lfe_crossover_filter(CrossoverFilter::LinkwitzRiley2);
    assert_eq!(library.insert("  Wide  ", custom), None);
    assert!(library.contains("Wide"));
    let stored = library.get("Wide").unwrap();
    assert_eq!(stored.left_gain, 0.0);
    assert_eq!(stored.bass_redirect_hz, 0.0);
    assert_eq!(stored.speaker_delays_ms[0], 500.0);
    assert_eq!(stored.lfe_crossover_filter, CrossoverFilter::LinkwitzRiley2);
    assert_eq!(library.len(), 4);
    assert_eq!(library.insert("   ", DownmixOptions::default()), None);
    assert_eq!(library.len(), 4);
    let replaced = library.insert("Wide", DownmixOptions::new().with_lfe_gain(0.25));
    assert_eq!(replaced.unwrap().lfe_gain, 0.0);
    assert_eq!(library.get("Wide").unwrap().lfe_gain, 0.25);
    let iterated: Vec<&str> = library.iter().map(|(name, _)| name).collect();
    assert_eq!(iterated, library.names());

    let json = library.to_json().unwrap();
    assert!(json.contains(&format!("\"version\": {DOWNMIX_PRESET_VERSION}")));
    assert!(json.contains("linkwitz_riley_2"));
    assert_eq!(DownmixPresetLibrary::from_json(&json).unwrap(), library);
    let plain_json = serde_json::to_string(&library).unwrap();
    assert!(plain_json.starts_with('['));
    assert_eq!(
        serde_json::from_str::<DownmixPresetLibrary>(&plain_json).unwrap(),
        library
    );
    assert!(serde_json::from_str::<DownmixPresetLibrary>(
        r#"[{"name":"A","options":{}},{"name":" A ","options":{}}]"#
    )
    .is_err());
    assert!(
        serde_json::from_str::<DownmixPresetLibrary>(r#"[{"name":"  ","options":{}}]"#).is_err()
    );

    // Older option JSON without the new fields loads with defaults, and names are trimmed.
    let legacy = DownmixPresetLibrary::from_json(
        r#"{"version":1,"presets":[{"name":" Legacy ","options":{"lfe_gain":0.5}}]}"#,
    )
    .unwrap();
    assert_eq!(legacy.names(), vec!["Legacy"]);
    let legacy_options = legacy.get("Legacy").unwrap();
    assert_eq!(legacy_options.lfe_gain, 0.5);
    assert_eq!(legacy_options.speaker_gains, [1.0; 18]);
    assert_eq!(
        legacy_options.lfe_crossover_filter,
        CrossoverFilter::OnePole
    );
    assert_eq!(legacy_options.bass_redirect_hz, 0.0);
    assert_eq!(legacy_options.bass_redirect_gain, 1.0);
    assert_eq!(
        legacy_options.bass_redirect_filter,
        CrossoverFilter::OnePole
    );
    assert!(legacy_options.bass_redirect_highpass);
    assert_eq!(legacy_options.speaker_highpass_hz, [None; 18]);
    assert_eq!(legacy_options.speaker_highpass_filter, [None; 18]);
    assert_eq!(legacy_options.speaker_delays_ms, [0.0; 18]);

    let full = DownmixOptions::new()
        .with_speaker_delay_ms(5, 2.5)
        .with_bass_redirect(120.0, 0.75)
        .with_bass_redirect_filter(CrossoverFilter::LinkwitzRiley2)
        .with_bass_redirect_highpass(false)
        .with_lfe_crossover_filter(CrossoverFilter::LinkwitzRiley2);
    let options_json = serde_json::to_string(&full).unwrap();
    assert!(options_json.contains("linkwitz_riley_2"));
    let options_round: DownmixOptions = serde_json::from_str(&options_json).unwrap();
    assert_eq!(options_round, full.clone());
    assert_eq!(
        DownmixPreset::new("  Name ", full.clone()).sanitized(),
        DownmixPreset::new("Name", full.clone())
    );

    assert!(DownmixPresetLibrary::from_json("{ nope").is_err());
    assert!(DownmixPresetLibrary::from_json(r#"{"version":99,"presets":[]}"#).is_err());
    assert!(DownmixPresetLibrary::from_json(
        r#"{"version":1,"presets":[{"name":"  ","options":{}}]}"#
    )
    .unwrap_err()
    .contains("empty"));
    assert!(DownmixPresetLibrary::from_json(
        r#"{"version":1,"presets":[{"name":"A"},{"name":" A "}]}"#
    )
    .unwrap_err()
    .contains("duplicate"));
    assert_eq!(library.remove("Wide").unwrap().lfe_gain, 0.25);
    assert_eq!(library.remove("Wide"), None);

    let dir = std::env::temp_dir().join(format!("audio_core_presets_{}", std::process::id()));
    let path = dir.join("nested/presets.json");
    let _ = std::fs::remove_dir_all(&dir);
    library.save(&path).unwrap();
    assert_eq!(DownmixPresetLibrary::load(&path).unwrap(), library);
    assert!(library.save("").is_err());
    assert!(DownmixPresetLibrary::load(dir.join("missing.json")).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn delay_lines_share_a_bounded_memory_budget_at_high_sample_rates() {
    let rate = 1_536_000u32;
    let options = DownmixOptions::new()
        .with_lfe_gain(1.0)
        .with_speaker_delay_ms(0, 500.0)
        .with_speaker_delay_ms(1, 500.0)
        .with_lfe_delay_ms(500.0);
    let mut processor = DownmixProcessor::new(0x3F, 6, rate, options.clone());
    assert!(processor.matches(0x3F, 6, rate, options.clone()));
    let mut out = [0.0f32; 2];
    processor.fold_frame(&[0.5, 0.5, 0.0, 0.0, 0.0, 0.0], 2, &mut out);
    assert_eq!(out, [0.0, 0.0]);
    let mut first_sound = None;
    for frame in 1..=768_000usize {
        processor.fold_frame(&[0.0; 6], 2, &mut out);
        if out[0].abs() > 0.0 || out[1].abs() > 0.0 {
            first_sound = Some(frame);
            break;
        }
    }
    let first_sound = first_sound.expect("scaled speaker delays still deliver audio");
    assert!(first_sound > 100_000, "delay was {first_sound} frames");
    assert!(
        first_sound < 768_000,
        "delay should be scaled below 500 ms at 1.536 MHz"
    );
    assert_eq!(
        processor.options().speaker_delays_ms[0],
        500.0,
        "requested options stay unchanged"
    );
    // All 18 speaker bits at 500 ms near 1.5 MHz share the same budget without huge buffers.
    let all = DownmixOptions::new()
        .with_lfe_gain(1.0)
        .with_speaker_delays_ms([500.0; 18])
        .with_lfe_delay_ms(500.0);
    let mut full = DownmixProcessor::new(0x3FFFF, 18, rate, all);
    let mut full_out = [1.0f32; 2];
    full.fold_frame(&[0.0; 18], 2, &mut full_out);
    assert_eq!(full_out, [0.0, 0.0]);
    full.reset();
    full.fold_frame(&[1.0; 18], 2, &mut full_out);
    assert_eq!(full_out, [0.0, 0.0]);
}

#[test]
fn linkwitz_riley4_and_per_speaker_highpass_choices_work() {
    let rate = 4_000u32;
    let cutoff = 250.0f32;
    let omega = std::f64::consts::TAU * cutoff as f64 / rate as f64;
    let cos = omega.cos();
    let sin = omega.sin();
    let q = std::f64::consts::FRAC_1_SQRT_2;
    let alpha_bq = sin / (2.0 * q);
    let a0 = 1.0 + alpha_bq;
    let lp_b0 = ((1.0 - cos) * 0.5 / a0) as f32;
    let hp_b0 = ((1.0 + cos) * 0.5 / a0) as f32;
    let first_low = lp_b0 * lp_b0;
    let first_high = hp_b0 * hp_b0;

    // LFE-only LR4 crossover: first frame is two cascaded Butterworth low-pass sections.
    let lfe_clip = AudioClip::new(vec![1.0], rate, 1).with_channel_mask(0x8);
    let lfe_options = DownmixOptions::new()
        .with_lfe_gain(1.0)
        .with_lfe_crossover_hz(cutoff)
        .with_lfe_crossover_filter(CrossoverFilter::LinkwitzRiley4);
    let lfe_lr4 = lfe_clip.to_stereo_with_options(lfe_options.clone());
    assert!((lfe_lr4.sample(0, 0) - first_low).abs() < 1e-6);
    assert!((lfe_lr4.sample(0, 1) - first_low).abs() < 1e-6);

    // LR4 bass redirection uses cascaded Butterworth high-pass sections for the mains.
    let stereo = AudioClip::new(vec![0.5, 0.0], rate, 2).with_channel_mask(0x3);
    let split_options = DownmixOptions::new()
        .with_lfe_gain(1.0)
        .with_bass_redirect_hz(cutoff)
        .with_bass_redirect_filter(CrossoverFilter::LinkwitzRiley4);
    let lr4 = stereo.to_stereo_with_options(split_options.clone());
    let low = first_low * 0.5;
    let high = first_high * 0.5;
    assert!((lr4.sample(0, 0) - (high + low / 2.0)).abs() < 1e-6);
    assert!((lr4.sample(0, 1) - low / 2.0).abs() < 1e-6);

    // LR4 bypasses at half the sample rate and reset restores the first-frame response.
    let bypass = lfe_clip.to_stereo_with_options(
        lfe_options
            .with_lfe_crossover_hz(rate as f32 * 0.5)
            .with_lfe_crossover_filter(CrossoverFilter::LinkwitzRiley4),
    );
    assert!((bypass.sample(0, 0) - 1.0).abs() < 1e-6);
    assert_eq!(bypass.sample(0, 1), 1.0);
    let mut processor = DownmixProcessor::new(0x3, 2, rate, split_options.clone());
    let mut out = [0.0f32; 2];
    processor.fold_frame(&[0.5, 0.0], 2, &mut out);
    processor.reset();
    processor.fold_frame(&[0.5, 0.0], 2, &mut out);
    assert!((out[0] - lr4.sample(0, 0)).abs() < 1e-6);
    assert!((out[1] - lr4.sample(0, 1)).abs() < 1e-6);

    // LR4 reaches unity at DC for low-pass and drives the complementary high-pass to zero.
    let dc_samples: Vec<f32> = (0..rate as usize).flat_map(|_| [1.0f32, 0.0]).collect();
    let dc = AudioClip::new(dc_samples, rate, 2).with_channel_mask(0x3);
    let steady = dc.to_stereo_with_options(
        DownmixOptions::new()
            .with_lfe_gain(1.0)
            .with_bass_redirect_hz(cutoff)
            .with_bass_redirect_filter(CrossoverFilter::LinkwitzRiley4),
    );
    let last = steady.frames() - 1;
    assert!((steady.sample(last, 0) - 0.5).abs() < 1e-2);
    assert!((steady.sample(last, 1) - 0.5).abs() < 1e-2);

    // Per-speaker and group builders populate the 18-bit crossover tables.
    let grouped = DownmixOptions::new()
        .with_bass_redirect_hz(250.0)
        .with_front_highpass(80.0, CrossoverFilter::LinkwitzRiley2)
        .with_center_highpass(120.0, CrossoverFilter::LinkwitzRiley4)
        .with_side_highpass(100.0, CrossoverFilter::OnePole)
        .with_back_highpass(90.0, CrossoverFilter::LinkwitzRiley2)
        .with_speaker_highpass(1, 60.0, CrossoverFilter::LinkwitzRiley4);
    assert_eq!(grouped.speaker_highpass_hz[0], Some(80.0));
    assert_eq!(
        grouped.speaker_highpass_filter[0],
        Some(CrossoverFilter::LinkwitzRiley2)
    );
    assert_eq!(grouped.speaker_highpass_hz[1], Some(60.0));
    assert_eq!(
        grouped.speaker_highpass_filter[1],
        Some(CrossoverFilter::LinkwitzRiley4)
    );
    assert_eq!(grouped.speaker_highpass_hz[2], Some(120.0));
    assert_eq!(
        grouped.speaker_highpass_filter[2],
        Some(CrossoverFilter::LinkwitzRiley4)
    );
    assert_eq!(grouped.speaker_highpass_hz[3], None);
    assert_eq!(grouped.speaker_highpass_filter[3], None);
    for bit in [4, 5, 8, 15, 16, 17] {
        assert_eq!(grouped.speaker_highpass_hz[bit], Some(90.0), "bit {bit}");
        assert_eq!(
            grouped.speaker_highpass_filter[bit],
            Some(CrossoverFilter::LinkwitzRiley2),
            "bit {bit}"
        );
    }
    for bit in [6, 7, 12, 14] {
        assert_eq!(grouped.speaker_highpass_hz[bit], Some(80.0), "bit {bit}");
        assert_eq!(
            grouped.speaker_highpass_filter[bit],
            Some(CrossoverFilter::LinkwitzRiley2),
            "bit {bit}"
        );
    }
    for bit in [9, 10] {
        assert_eq!(grouped.speaker_highpass_hz[bit], Some(100.0), "bit {bit}");
        assert_eq!(
            grouped.speaker_highpass_filter[bit],
            Some(CrossoverFilter::OnePole),
            "bit {bit}"
        );
    }
    assert_eq!(grouped.speaker_highpass_hz[11], Some(120.0));
    assert_eq!(grouped.speaker_highpass_hz[13], Some(120.0));
    assert_eq!(grouped.speaker_highpass_hz[12], Some(80.0));
    assert_eq!(grouped.speaker_highpass_hz[14], Some(80.0));
    let cleared = grouped.clone().clear_speaker_highpass(0);
    assert_eq!(cleared.speaker_highpass_hz[0], None);
    assert_eq!(cleared.speaker_highpass_filter[0], None);

    // A Some(0.0) override disables one speaker while another speaker keeps bass management.
    let alpha = (-std::f32::consts::TAU * cutoff / rate as f32).exp();
    let partial = AudioClip::new(vec![0.5, 0.25], rate, 2).with_channel_mask(0x3);
    let partial_out = partial.to_stereo_with_options(
        DownmixOptions::new()
            .with_lfe_gain(1.0)
            .with_bass_redirect_hz(cutoff)
            .with_speaker_highpass_hz(0, Some(0.0)),
    );
    let low_fr = (1.0 - alpha) * 0.25;
    let high_fr = alpha * 0.25;
    assert!((partial_out.sample(0, 0) - (0.5 + low_fr)).abs() < 1e-6);
    assert!((partial_out.sample(0, 1) - (high_fr + low_fr)).abs() < 1e-6);

    // Different active speakers use their own cutoffs and shapes; global redirection is off.
    let per_speaker = AudioClip::new(vec![0.4, 0.6], rate, 2).with_channel_mask(0x3);
    let alpha_fl = (-std::f32::consts::TAU * 250.0 / rate as f32).exp();
    let alpha_fr = (-std::f32::consts::TAU * 125.0 / rate as f32).exp();
    let mixed_out = per_speaker.to_stereo_with_options(
        DownmixOptions::new()
            .with_lfe_gain(1.0)
            .with_speaker_highpass(0, 250.0, CrossoverFilter::OnePole)
            .with_speaker_highpass(1, 125.0, CrossoverFilter::LinkwitzRiley2),
    );
    let low_fl = (1.0 - alpha_fl) * 0.4;
    let high_fl = 0.4 - low_fl;
    let low_fr = (1.0 - alpha_fr) * (1.0 - alpha_fr) * 0.6;
    let high_fr = alpha_fr * alpha_fr * 0.6;
    let redirect = (low_fl + low_fr) / 2.0;
    assert!((mixed_out.sample(0, 0) - (high_fl + redirect)).abs() < 1e-5);
    assert!((mixed_out.sample(0, 1) - (high_fr + redirect)).abs() < 1e-5);

    // Sanitizing clears non-finite per-speaker cutoffs and preserves overrides and filters.
    let dirty = DownmixOptions::new()
        .with_speaker_highpass_hz(0, Some(f32::NAN))
        .with_speaker_highpass_filter(1, Some(CrossoverFilter::LinkwitzRiley4));
    let clean = dirty.sanitized();
    assert_eq!(clean.speaker_highpass_hz[0], Some(0.0));
    assert_eq!(clean.speaker_highpass_hz[1], None);
    assert_eq!(
        clean.speaker_highpass_filter[1],
        Some(CrossoverFilter::LinkwitzRiley4)
    );
}

#[test]
fn wide_lfe_output_bus_applies_bass_management_and_layout_mapping() {
    let rate = 1_000u32;
    let frame = [0.5f32, 0.2, 0.1, 0.3, 0.4, 0.0];
    let clip = AudioClip::new(frame.to_vec(), rate, 6).with_channel_mask(0x3F);

    // Default options keep the 5.1 lanes and add silent 7.1 side lanes when widening.
    let defaults = clip.downmix_to_with_options(6, 0x3F, DownmixOptions::default());
    assert_eq!(
        (defaults.channels, defaults.channel_mask()),
        (6, Some(0x3F))
    );
    for (ch, expected) in frame.iter().enumerate() {
        assert!((defaults.sample(0, ch) - expected).abs() < 1e-6);
    }
    let widened = clip.downmix_to_with_options(8, 0x63F, DownmixOptions::default());
    assert_eq!((widened.channels, widened.channel_mask()), (8, Some(0x63F)));
    for (ch, expected) in [0.5, 0.2, 0.1, 0.3, 0.4, 0.0, 0.0, 0.0].iter().enumerate() {
        assert!((widened.sample(0, ch) - expected).abs() < 1e-6);
    }

    // Bass management writes the processed LFE path to the dedicated LFE lane. lfe_gain is
    // a mono/stereo mix-in level and does not mute or scale the wide LFE lane.
    let cutoff = 250.0f32;
    let alpha = (-std::f32::consts::TAU * cutoff / rate as f32).exp();
    let omega = std::f64::consts::TAU * cutoff as f64 / rate as f64;
    let cos = omega.cos();
    let sin = omega.sin();
    let q = std::f64::consts::FRAC_1_SQRT_2;
    let alpha_bq = sin / (2.0 * q);
    let a0 = 1.0 + alpha_bq;
    let lp_b0 = ((1.0 - cos) * 0.5 / a0) as f32;
    let lfe_first = lp_b0 * lp_b0;
    let options = DownmixOptions::new()
        .with_lfe_gain(0.37)
        .with_lfe_crossover_hz(cutoff)
        .with_lfe_crossover_filter(CrossoverFilter::LinkwitzRiley4)
        .with_bass_redirect_hz(cutoff)
        .with_bass_redirect_filter(CrossoverFilter::OnePole)
        .with_bass_redirect_gain(0.5);
    let wide = clip.downmix_to_with_options(6, 0x3F, options.clone());
    let sum_active = 0.5 + 0.2 + 0.1 + 0.4 + 0.0;
    let redirect = 0.5 * (1.0 - alpha) * sum_active / 5.0;
    let lfe_expected = lfe_first * (0.3 + redirect);
    assert!((wide.sample(0, 0) - alpha * 0.5).abs() < 1e-5);
    assert!((wide.sample(0, 1) - alpha * 0.2).abs() < 1e-5);
    assert!((wide.sample(0, 2) - alpha * 0.1).abs() < 1e-5);
    assert!((wide.sample(0, 3) - lfe_expected).abs() < 1e-6);
    assert!((wide.sample(0, 4) - alpha * 0.4).abs() < 1e-5);
    assert_eq!(wide.sample(0, 5), 0.0);

    // A 5.0 source with no LFE lane still feeds the target 7.1 LFE lane with redirected bass.
    let five_zero = AudioClip::new(vec![0.5, 0.2, 0.1, 0.4, 0.0], rate, 5).with_channel_mask(0x37);
    let to_71 = five_zero.downmix_to_with_options(8, 0x63F, options.clone());
    assert_eq!((to_71.channels, to_71.channel_mask()), (8, Some(0x63F)));
    let redirect_only = 0.5 * (1.0 - alpha) * sum_active / 5.0;
    assert!((to_71.sample(0, 0) - alpha * 0.5).abs() < 1e-5);
    assert!((to_71.sample(0, 3) - lfe_first * redirect_only).abs() < 1e-6);
    assert!(to_71.sample(0, 3) > 0.0);
    assert_eq!(to_71.sample(0, 6), 0.0);
    assert_eq!(to_71.sample(0, 7), 0.0);

    // 7.1 to 5.1 drops side mains while their redirected bass still joins the LFE lane.
    let side_clip = AudioClip::new(vec![0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.4, 0.0], rate, 8)
        .with_channel_mask(0x63F);
    let narrowed = side_clip.downmix_to_with_options(6, 0x3F, options.clone());
    let side_redirect = 0.5 * (1.0 - alpha) * 0.4 / 7.0;
    assert_eq!(
        (narrowed.channels, narrowed.channel_mask()),
        (6, Some(0x3F))
    );
    assert!((narrowed.sample(0, 3) - lfe_first * side_redirect).abs() < 1e-6);
    assert_eq!(narrowed.sample(0, 0), 0.0);
    assert_eq!(narrowed.sample(0, 4), 0.0);

    // Per-speaker high-pass overrides and delays work on wide outputs too.
    let delayed = AudioClip::new(
        vec![0.5, 0.0, 0.0, 0.0, 0.3, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        rate,
        6,
    )
    .with_channel_mask(0x3F);
    let delay_options = DownmixOptions::new()
        .with_lfe_gain(1.0)
        .with_bass_redirect_hz(cutoff)
        .with_speaker_highpass_hz(0, Some(0.0))
        .with_speaker_delay_ms(4, 1.0);
    let delayed_wide = delayed.downmix_to_with_options(6, 0x3F, delay_options);
    // FL is disabled from bass management and stays raw; BL is delayed by one frame.
    assert!((delayed_wide.sample(0, 0) - 0.5).abs() < 1e-6);
    assert_eq!(delayed_wide.sample(0, 4), 0.0);
    assert!((delayed_wide.sample(1, 4) - alpha * 0.3).abs() < 1e-5);

    // The stateful wide processor keeps filter and delay history across fields and matches
    // the full clip bounce.
    let two_frames = AudioClip::new(
        vec![0.5, 0.2, 0.1, 0.3, 0.4, 0.0, 0.2, 0.1, 0.0, 0.4, 0.0, 0.3],
        rate,
        6,
    )
    .with_channel_mask(0x3F);
    let bounce = two_frames.downmix_to_with_options(8, 0x63F, options.clone());
    let mut processor = WideDownmixProcessor::new(0x3F, 6, 0x63F, 8, rate, options.clone())
        .expect("wide processor");
    assert_eq!(processor.target_mask(), 0x63F);
    assert_eq!(processor.target_channels(), 8);
    assert_eq!(processor.options(), options.sanitized());
    assert!(processor.is_masked());
    assert!(processor.matches(0x3F, 6, 0x63F, 8, rate, options.clone()));
    assert!(!processor.matches(0x3F, 6, 0x3F, 6, rate, options.clone()));
    let mut out = [0.0f32; 8];
    for frame_index in 0..two_frames.frames() {
        let mut source = [0.0f32; 6];
        for (ch, slot) in source.iter_mut().enumerate() {
            *slot = two_frames.sample(frame_index, ch);
        }
        processor.fold_frame(&source, &mut out);
        for (ch, sample) in out.iter().enumerate() {
            let expected = bounce.sample(frame_index, ch);
            assert!(
                (*sample - expected).abs() < 1e-6,
                "frame {frame_index} ch {ch}: {sample} vs {expected}"
            );
        }
    }
    processor.reset();
    processor.fold_frame(&[0.5, 0.2, 0.1, 0.3, 0.4, 0.0], &mut out);
    for (ch, sample) in out.iter().enumerate() {
        assert!((sample - bounce.sample(0, ch)).abs() < 1e-6);
    }
    processor.fold_frame(&[0.5], &mut out);
    assert_eq!(out, [0.0; 8]);

    // Wide processing requires a valid source mask and a target with a low-frequency lane.
    assert!(WideDownmixProcessor::new(0x3F, 6, 0x33, 4, rate, options.clone()).is_none());
    assert!(WideDownmixProcessor::new(0, 6, 0x3F, 6, rate, options.clone()).is_none());
    assert!(WideDownmixProcessor::new(0x3F, 6, 0x3F, 7, rate, options.clone()).is_none());
    assert!(WideDownmixProcessor::new(0x3F, 6, 0x3F, 6, 0, options.clone()).is_some());
}

#[test]
fn channel_matrix_routes_overrides_and_serializes() {
    assert_eq!(CHANNEL_MATRIX_SIZE, 32);
    let mut matrix = ChannelMatrix::new();
    assert_eq!(matrix.get(0, 0), 0.0);
    assert!(matrix.set(0, 0, 0.5));
    assert_eq!(matrix.get(0, 0), 0.5);
    assert!(!matrix.set(32, 0, 1.0));
    assert!(!matrix.set(0, 32, 1.0));
    assert_eq!(matrix.get(32, 0), 0.0);
    assert_eq!(matrix.get(0, 32), 0.0);
    let dirty = ChannelMatrix::new()
        .with_gain(0, 0, -1.0)
        .with_gain(0, 1, f32::NAN)
        .with_gain(1, 1, 2.0);
    let clean = dirty.sanitized();
    assert_eq!(clean.get(0, 0), 0.0);
    assert_eq!(clean.get(0, 1), 0.0);
    assert_eq!(clean.get(1, 1), 2.0);
    let identity = ChannelMatrix::identity(6);
    for channel in 0..6 {
        assert_eq!(identity.get(channel, channel), 1.0);
    }
    assert_eq!(identity.get(6, 6), 0.0);
    assert_eq!(ChannelMatrix::identity(40).get(31, 31), 1.0);

    // A 5.1 source uses explicit matrix rows and ignores category, LFE and redirect options.
    let frame = [0.5f32, 0.2, 0.1, 0.3, 0.4, 0.0];
    let clip = AudioClip::new(frame.to_vec(), 1_000, 6).with_channel_mask(0x3F);
    let matrix = ChannelMatrix::new()
        .with_gain(0, 0, 0.25)
        .with_gain(0, 3, 0.5)
        .with_gain(1, 1, 0.75)
        .with_gain(1, 4, 0.1);
    let options = DownmixOptions::new()
        .with_center_gain(0.0)
        .with_lfe_gain(0.0)
        .with_bass_redirect(180.0, 1.0)
        .with_channel_matrix(matrix);
    let expected_left = 0.5 * 0.25 + 0.3 * 0.5;
    let expected_right = 0.2 * 0.75 + 0.4 * 0.1;
    let stereo = clip.to_stereo_with_options(options.clone());
    assert!((stereo.sample(0, 0) - expected_left).abs() < 1e-6);
    assert!((stereo.sample(0, 1) - expected_right).abs() < 1e-6);
    let mono = clip.to_mono_with_options(options.clone());
    assert!((mono.sample(0, 0) - expected_left).abs() < 1e-6);

    let plan = DownmixPlan::with_options(0x3F, 6, options.clone());
    assert!((plan.sample(&frame, 0, 2) - expected_left).abs() < 1e-6);
    assert!((plan.sample(&frame, 1, 2) - expected_right).abs() < 1e-6);
    // Mono output always uses matrix row 0, and rows clamp below the output channel count.
    assert!((plan.sample(&frame, 0, 1) - expected_left).abs() < 1e-6);
    assert!((plan.sample(&frame, 1, 1) - expected_left).abs() < 1e-6);
    let wide_plan = DownmixPlan::with_options(0x3F, 6, options.clone());
    assert!((wide_plan.sample(&frame, 0, 4) - expected_left).abs() < 1e-6);
    assert!((wide_plan.sample(&frame, 1, 4) - expected_right).abs() < 1e-6);
    // A mismatched frame length still uses matrix rows instead of positional folding.
    assert!((plan.sample(&frame[..2], 0, 2) - 0.5 * 0.25).abs() < 1e-6);
    assert_eq!(plan.sample(&frame, 9, 2), plan.sample(&frame, 1, 2));

    // The matrix also applies to unmasked positional sources and to wide targets, including
    // targets without an LFE lane and zero target masks.
    let plain = AudioClip::new(vec![0.2, 0.4, 0.6], 1_000, 3);
    let plain_matrix = ChannelMatrix::new()
        .with_gain(0, 2, 0.4)
        .with_gain(1, 0, 0.3);
    let plain_options = DownmixOptions::new().with_channel_matrix(plain_matrix);
    let plain_stereo = plain.to_stereo_with_options(plain_options);
    assert!((plain_stereo.sample(0, 0) - 0.24).abs() < 1e-6);
    assert!((plain_stereo.sample(0, 1) - 0.06).abs() < 1e-6);

    let quad = clip.downmix_to_with_options(4, 0x33, options.clone());
    assert_eq!((quad.channels, quad.channel_mask()), (4, Some(0x33)));
    assert!((quad.sample(0, 0) - expected_left).abs() < 1e-6);
    assert!((quad.sample(0, 1) - expected_right).abs() < 1e-6);
    assert_eq!(quad.sample(0, 2), 0.0);
    assert_eq!(quad.sample(0, 3), 0.0);
    let unmasked_wide = clip.downmix_to_with_options(4, 0, options.clone());
    assert_eq!(
        (unmasked_wide.channels, unmasked_wide.channel_mask()),
        (4, None)
    );
    assert!((unmasked_wide.sample(0, 0) - expected_left).abs() < 1e-6);
    assert!((unmasked_wide.sample(0, 1) - expected_right).abs() < 1e-6);

    let mut wide =
        WideDownmixProcessor::new(0x3F, 6, 0, 4, 1_000, options.clone()).expect("matrix wide");
    let mut out = [0.0f32; 4];
    wide.fold_frame(&frame, &mut out);
    assert!((out[0] - expected_left).abs() < 1e-6);
    assert!((out[1] - expected_right).abs() < 1e-6);
    assert_eq!(out[2], 0.0);
    assert_eq!(out[3], 0.0);
    assert!(WideDownmixProcessor::new(0x3F, 6, 0x33, 4, 1_000, options.clone()).is_some());

    // A matrix row mixes at most 32 source channels and ignores a higher output row.
    let identity = ChannelMatrix::identity(32);
    assert_eq!(identity.mix_row(&vec![1.0; 40], 31), 1.0);
    assert_eq!(identity.mix_row(&[1.0], 32), 0.0);

    // Options without a matrix skip the field in JSON; matrix options round-trip.
    let default_json = serde_json::to_string(&DownmixOptions::new()).unwrap();
    assert!(!default_json.contains("channel_matrix"));
    let legacy: DownmixOptions = serde_json::from_str("{}").unwrap();
    assert!(legacy.channel_matrix.is_none());
    let matrix_json = serde_json::to_string(&options).unwrap();
    assert!(matrix_json.contains("channel_matrix"));
    assert_eq!(
        serde_json::from_str::<DownmixOptions>(&matrix_json).unwrap(),
        options.sanitized()
    );
    assert_eq!(options.clone().clear_channel_matrix().channel_matrix, None);
}

#[test]
fn core_mixer_wide_lfe_spatial_lanes_and_matrix_work() {
    let rate = 1_000u32;
    let mut samples = Vec::new();
    for (tone, lfe) in [(0.1f32, 0.8f32), (0.2, 0.0), (0.3, 0.6), (0.4, 0.0)] {
        samples.extend_from_slice(&[tone, tone * 0.5, tone * 0.25, lfe, tone * 0.75, tone]);
    }
    let clip = AudioClip::new(samples, rate, 6).with_channel_mask(0x3F);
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

    for (channels, mask) in [(6u16, 0x3Fu32), (8, 0x63F)] {
        let expected = clip.downmix_to_with_options(channels, mask, options.clone());
        let mut mixer = AudioMixer::new(rate, channels).with_downmix_options(options.clone());
        assert_eq!(mixer.channels, channels);
        assert_eq!(mixer.channel_mask(), Some(mask));
        let mut source = AudioSource::new(clip.clone());
        source.play();
        let mut output = mixer.mix(std::slice::from_mut(&mut source), 2);
        output.extend_from_slice(&mixer.mix(std::slice::from_mut(&mut source), 2));
        assert_eq!(output.len(), expected.samples.len());
        for (actual, want) in output.iter().zip(&expected.samples) {
            assert!(
                (actual - want).abs() < 1e-5,
                "core mixer {channels}ch: {actual} vs {want}"
            );
        }
    }

    // Invalid explicit masks disable wide handling; channel counts clamp to 1..=32.
    assert_eq!(
        AudioMixer::new(rate, 8)
            .with_channel_mask(0x3F)
            .channel_mask(),
        None
    );
    assert_eq!(
        AudioMixer::new(rate, 6)
            .with_channel_mask(0x63F)
            .channel_mask(),
        None
    );
    assert_eq!(AudioMixer::new(rate, 0).channels, 1);
    assert_eq!(AudioMixer::new(rate, 40).channels, 32);

    // 7.1 to 5.1 drops side mains and adds their redirected bass to the LFE lane.
    let side_clip = AudioClip::new(
        vec![
            0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.4, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
        ],
        rate,
        8,
    )
    .with_channel_mask(0x63F);
    let expected = side_clip.downmix_to_with_options(6, 0x3F, options.clone());
    let mut narrow_mixer = AudioMixer::new(rate, 6).with_downmix_options(options.clone());
    let mut source = AudioSource::new(side_clip);
    source.play();
    let output = narrow_mixer.mix(std::slice::from_mut(&mut source), 2);
    for (actual, want) in output.iter().zip(&expected.samples) {
        assert!(
            (actual - want).abs() < 1e-5,
            "7.1 to 5.1 {actual} vs {want}"
        );
    }
    assert!(output[6 + 3].abs() > 0.0);

    // Lane-aware spatial gains: left speakers get left gain, right speakers right gain, and
    // center plus LFE lanes get center gain (attenuation without pan).
    let listener = SpatialListener::new([0.0, 0.0, 0.0], [1.0, 0.0, 0.0]);
    let gains = spatial_lane_gains(
        1.0,
        Some([6.0, 0.0, 0.0]),
        1.0,
        1.0,
        11.0,
        Some(listener),
        6,
        0x3F,
    );
    assert!((gains[0] - 0.25).abs() < 1e-5);
    assert!((gains[1] - 0.75).abs() < 1e-5);
    assert!((gains[2] - 0.5).abs() < 1e-5);
    assert!((gains[3] - 0.5).abs() < 1e-5);
    assert!((gains[4] - 0.25).abs() < 1e-5);
    assert!((gains[5] - 0.75).abs() < 1e-5);
    let gains_71 = spatial_lane_gains(
        1.0,
        Some([6.0, 0.0, 0.0]),
        1.0,
        1.0,
        11.0,
        Some(listener),
        8,
        0x63F,
    );
    assert!((gains_71[6] - 0.25).abs() < 1e-5);
    assert!((gains_71[7] - 0.75).abs() < 1e-5);
    let fallback = spatial_lane_gains(
        1.0,
        Some([6.0, 0.0, 0.0]),
        1.0,
        1.0,
        11.0,
        Some(listener),
        6,
        0,
    );
    assert!((fallback[0] - 0.25).abs() < 1e-5);
    assert!((fallback[1] - 0.75).abs() < 1e-5);
    assert!((fallback[2] - 0.5).abs() < 1e-5);

    let surround =
        AudioClip::new(vec![0.1, 0.2, 0.3, 0.4, 0.5, 0.6], rate, 6).with_channel_mask(0x3F);
    let mut source = AudioSource::new(surround)
        .with_position([6.0, 0.0, 0.0])
        .with_spatial(1.0, 1.0, 11.0);
    source.play();
    let mut mixer = AudioMixer::new(rate, 6);
    let output = mixer.mix_with_listener(std::slice::from_mut(&mut source), 1, Some(listener));
    let expected = [
        0.1 * 0.25,
        0.2 * 0.75,
        0.3 * 0.5,
        0.4 * 0.5,
        0.5 * 0.25,
        0.6 * 0.75,
    ];
    for (actual, want) in output.iter().zip(&expected) {
        assert!(
            (actual - want).abs() < 1e-5,
            "spatial wide {actual} vs {want}"
        );
    }

    // Matrix options route through the core mixer for stereo and wide outputs.
    let matrix = ChannelMatrix::new()
        .with_gain(0, 0, 0.25)
        .with_gain(0, 3, 0.5)
        .with_gain(1, 1, 0.75);
    let matrix_options = DownmixOptions::new().with_channel_matrix(matrix);
    let matrix_clip =
        AudioClip::new(vec![0.5, 0.2, 0.1, 0.3, 0.4, 0.0], rate, 6).with_channel_mask(0x3F);
    let mut source = AudioSource::new(matrix_clip.clone());
    source.play();
    let mut stereo = AudioMixer::new(rate, 2).with_downmix_options(matrix_options.clone());
    let output = stereo.mix(std::slice::from_mut(&mut source), 1);
    assert!((output[0] - 0.275).abs() < 1e-6);
    assert!((output[1] - 0.15).abs() < 1e-6);

    let mut source = AudioSource::new(matrix_clip);
    source.play();
    let mut wide = AudioMixer::new(rate, 4).with_downmix_options(matrix_options.clone());
    let output = wide.mix(std::slice::from_mut(&mut source), 1);
    assert_eq!(output.len(), 4);
    assert!((output[0] - 0.275).abs() < 1e-6);
    assert!((output[1] - 0.15).abs() < 1e-6);
    assert_eq!(output[2], 0.0);
    assert_eq!(output[3], 0.0);
}

#[test]
fn effective_channel_mask_shared_defaults_validation_and_bounds() {
    use audio::effective_channel_mask;

    assert_eq!(effective_channel_mask(0, 0), 0);
    assert_eq!(effective_channel_mask(1, 0), 0);
    assert_eq!(effective_channel_mask(2, 0x3), 0);
    assert_eq!(effective_channel_mask(3, 0), 0);
    assert_eq!(effective_channel_mask(6, 0), 0x3F);
    assert_eq!(effective_channel_mask(8, 0), 0x63F);
    assert_eq!(effective_channel_mask(10, 0), 0);
    assert_eq!(effective_channel_mask(6, 0x3F), 0x3F);
    assert_eq!(effective_channel_mask(10, 0x3FF), 0x3FF);
    assert_eq!(effective_channel_mask(16, 0xFFFF), 0xFFFF);
    assert_eq!(effective_channel_mask(18, 0x3FFFF), 0x3FFFF);
    assert_eq!(effective_channel_mask(6, 0x3), 0);
    assert_eq!(effective_channel_mask(6, 0x7F), 0);
    assert_eq!(effective_channel_mask(8, 0x3FFFF), 0);
    assert_eq!(effective_channel_mask(11, (1 << 18) | 0x3FF), 0);
    assert_eq!(effective_channel_mask(32, 0), 0);
    assert_eq!(effective_channel_mask(32, 0x3FFFF), 0);
    assert_eq!(effective_channel_mask(40, 0), 0);
    assert_eq!(effective_channel_mask(40, 0x3FFFF), 0);
}

#[test]
fn sparse_channel_matrix_json_is_compact_and_reads_legacy_dense_arrays() {
    let matrix = ChannelMatrix::new()
        .with_gain(0, 0, 0.5)
        .with_gain(0, 3, 0.25)
        .with_gain(1, 1, 0.75)
        .with_gain(1, 4, 0.125)
        .with_gain(2, 4, 0.5)
        .with_gain(3, 5, 0.25);
    assert_eq!(matrix.len(), 6);
    assert!(!matrix.is_empty());
    let sparse_json = serde_json::to_string(&matrix).unwrap();
    assert_eq!(
        sparse_json,
        "[[0,0,0.5],[0,3,0.25],[1,1,0.75],[1,4,0.125],[2,4,0.5],[3,5,0.25]]"
    );
    assert!(sparse_json.len() < 100);
    let round: ChannelMatrix = serde_json::from_str(&sparse_json).unwrap();
    assert_eq!(round, matrix);
    assert_eq!(round.get(0, 3), 0.25);
    assert_eq!(round.get(3, 5), 0.25);
    assert_eq!(round.get(3, 4), 0.0);

    let mut mutable = matrix.clone();
    assert!(mutable.set(1, 1, 0.0));
    assert_eq!(mutable.len(), 5);
    assert_eq!(mutable.get(1, 1), 0.0);
    assert!(mutable.set(1, 1, f32::NAN));
    assert_eq!(mutable.len(), 5);
    assert!(mutable.set(0, 0, -2.0));
    assert_eq!(mutable.get(0, 0), 0.0);
    assert_eq!(mutable.len(), 4);
    assert!(mutable.set(0, 0, 1.5));
    assert_eq!(mutable.get(0, 0), 1.5);
    assert!(!mutable.set(32, 0, 1.0));
    assert!(!mutable.set(0, 32, 1.0));
    assert_eq!(mutable.get(32, 0), 0.0);
    assert_eq!(ChannelMatrix::new().len(), 0);
    assert!(ChannelMatrix::new().is_empty());
    assert_eq!(ChannelMatrix::identity(6).len(), 6);

    let mut dense = vec![vec![0.0f32; 32]; 32];
    dense[0][1] = 0.25;
    dense[2][5] = 0.5;
    let dense_json = serde_json::to_string(&dense).unwrap();
    assert!(dense_json.len() > 1000);
    let legacy: ChannelMatrix = serde_json::from_str(&dense_json).unwrap();
    assert_eq!(legacy.len(), 2);
    assert_eq!(legacy.get(0, 1), 0.25);
    assert_eq!(legacy.get(2, 5), 0.5);
    assert_eq!(legacy.get(0, 0), 0.0);
    assert_eq!(
        serde_json::to_string(&legacy).unwrap(),
        "[[0,1,0.25],[2,5,0.5]]"
    );
    let mut integer_rows =
        vec!["[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0]"; 32];
    integer_rows[1] = "[0,0,0,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0]";
    let integer_dense_json = format!("[{}]", integer_rows.join(","));
    let legacy_integers: ChannelMatrix = serde_json::from_str(&integer_dense_json).unwrap();
    assert_eq!(legacy_integers.len(), 1);
    assert_eq!(legacy_integers.get(1, 3), 1.0);
    let legacy_options_json = format!("{{\"channel_matrix\":{dense_json}}}");
    let legacy_options: DownmixOptions = serde_json::from_str(&legacy_options_json).unwrap();
    let legacy_options_matrix = legacy_options.channel_matrix.unwrap();
    assert_eq!(legacy_options_matrix.len(), 2);
    assert_eq!(legacy_options_matrix.get(2, 5), 0.5);
    let legacy_preset_json = format!(
        "{{\"version\":1,\"presets\":[{{\"name\":\"Dense\",\"options\":{legacy_options_json}}}]}}"
    );
    let legacy_library = DownmixPresetLibrary::from_json(&legacy_preset_json).unwrap();
    assert_eq!(
        legacy_library
            .get("Dense")
            .unwrap()
            .channel_matrix
            .unwrap()
            .get(2, 5),
        0.5
    );

    let bad_rows = serde_json::to_string(&vec![vec![0.0f32; 32]; 31]).unwrap();
    assert!(serde_json::from_str::<ChannelMatrix>(&bad_rows).is_err());
    let mut short_row = vec![vec![0.0f32; 32]; 32];
    short_row[0].pop();
    let bad_cols = serde_json::to_string(&short_row).unwrap();
    assert!(serde_json::from_str::<ChannelMatrix>(&bad_cols).is_err());
    assert!(serde_json::from_str::<ChannelMatrix>("[[32,0,1.0]]").is_err());
    assert!(serde_json::from_str::<ChannelMatrix>("[[0,32,1.0]]").is_err());

    let options = DownmixOptions::new().with_channel_matrix(matrix.clone());
    let options_json = serde_json::to_string(&options).unwrap();
    let options_round: DownmixOptions = serde_json::from_str(&options_json).unwrap();
    assert_eq!(options_round, options);
    assert_eq!(options_round.channel_matrix, Some(matrix.sanitized()));
    assert!(options_json.contains("\"channel_matrix\":[[0,0,0.5],[0,3,0.25]"));
    assert!(options_json.len() < 4096);
}
