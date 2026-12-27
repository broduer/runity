//! Runnable tour of the deterministic audio core crate.

use audio::{
    effective_channel_mask, spatial_lane_gains, AudioClip, AudioEngine, AudioMixer, AudioSource,
    ChannelMatrix, CrossoverFilter, DownmixOptions, DownmixPresetLibrary, NullAudioEngine,
    PlayState, SpatialListener, WavEncoding, WavStream,
};

fn main() {
    let sample_rate = 8_000u32;
    let frames = 2_000usize;
    let samples: Vec<f32> = (0..frames)
        .map(|i| {
            let phase = i as f32 * 220.0 * std::f32::consts::TAU / sample_rate as f32;
            phase.sin() * 0.4
        })
        .collect();
    let clip = AudioClip::mono(samples, sample_rate);

    let wav = clip.to_wav_bytes().expect("encode WAV");
    let decoded = AudioClip::from_wav_bytes(&wav).expect("decode WAV");
    println!(
        "clip: {} Hz, {} channel(s), {} frames, {} WAV bytes",
        decoded.sample_rate,
        decoded.channels,
        decoded.frames(),
        wav.len()
    );

    let mut source = AudioSource::new(decoded.clone())
        .with_volume(0.5)
        .with_pitch(1.5)
        .with_looping(true);
    let mut engine = NullAudioEngine::new();
    engine.play(&mut source);
    engine.update(0.05);
    println!(
        "play: state={:?}, elapsed={:.3}s, cursor={:.1} frames",
        source.play_state,
        engine.elapsed(),
        source.cursor_frames()
    );

    let mut mixer = AudioMixer::new(sample_rate, 1);
    let buffer = mixer.mix(std::slice::from_mut(&mut source), 400);
    let peak = buffer
        .iter()
        .fold(0.0_f32, |max, value| max.max(value.abs()));
    println!(
        "mix: {} samples, peak={:.3}, cursor={:.1} frames, state={:?}",
        buffer.len(),
        peak,
        source.cursor_frames(),
        source.play_state
    );

    engine.pause(&mut source);
    let paused = mixer.mix(std::slice::from_mut(&mut source), 16);
    println!(
        "pause: state={:?}, silent={} samples, cursor={:.1} frames",
        source.play_state,
        paused.iter().filter(|sample| **sample == 0.0).count(),
        source.cursor_frames()
    );
    engine.play(&mut source);
    engine.set_volume(&mut source, 0.25);
    engine.update(0.05);
    println!(
        "resume: state={:?}, volume={:.2}, elapsed={:.3}s, cursor={:.1} frames",
        source.play_state,
        source.volume,
        engine.elapsed(),
        source.cursor_frames()
    );

    engine.stop(&mut source);
    println!(
        "stop: state={:?}, cursor={:.1} frames",
        source.play_state,
        source.cursor_frames()
    );
    assert_eq!(source.play_state, PlayState::Stopped);
    assert_eq!(source.cursor_frames(), 0.0);

    let stream = WavStream::from_wav_bytes(&wav).expect("parse WAV stream");
    let mut streaming = AudioSource::from_stream(stream.clone());
    streaming.play();
    let mut stream_mixer = AudioMixer::new(sample_rate, 1);
    let streamed = stream_mixer.mix(std::slice::from_mut(&mut streaming), 64);
    println!(
        "stream: {} Hz, {} frame(s), decoded {}/{} frames on demand, mixed {} samples",
        stream.sample_rate(),
        stream.frames(),
        stream.decoded_frames(),
        stream.frames(),
        streamed.len()
    );
    assert_eq!(stream.decoded_frames(), 64);
    assert_eq!(stream.frames(), frames);

    // A 5.1 clip with a speaker mask folds to stereo: left uses FL, FC and BL, right uses
    // FR, FC and BR, and the low-frequency channel is omitted.
    let surround =
        AudioClip::new(vec![0.1, 0.2, 0.3, 0.9, 0.4, 0.5], sample_rate, 6).with_channel_mask(0x3F);
    let mut surround_source = AudioSource::new(surround.clone());
    surround_source.play();
    let mut surround_mixer = AudioMixer::new(sample_rate, 2);
    let folded = surround_mixer.mix(std::slice::from_mut(&mut surround_source), 1);
    println!(
        "downmix: 5.1 with mask -> left={:.3}, right={:.3} (LFE omitted)",
        folded[0], folded[1]
    );
    assert!((folded[0] - (0.1 + 0.3 + 0.4) / 3.0).abs() < 1e-4);
    assert!((folded[1] - (0.2 + 0.3 + 0.5) / 3.0).abs() < 1e-4);

    // WAVE output supports 8/16/24/32-bit PCM, 32-bit and 64-bit float and multichannel
    // extensible headers with the channel mask preserved and the same stereo fold after
    // decoding.
    for (encoding, tolerance) in [
        (WavEncoding::Pcm8, 0.01),
        (WavEncoding::Pcm16, 1e-4),
        (WavEncoding::Pcm24, 1e-4),
        (WavEncoding::Pcm32, 1e-4),
        (WavEncoding::Float32, 1e-4),
        (WavEncoding::Float64, 1e-4),
    ] {
        let bytes = surround.to_wav_bytes_with(encoding).expect("encode WAV");
        let decoded = AudioClip::from_wav_bytes(&bytes).expect("decode WAV");
        println!(
            "encode: {encoding:?} -> {} bytes, {} channels, mask=0x{:X}",
            bytes.len(),
            decoded.channels,
            decoded.channel_mask().unwrap_or(0)
        );
        assert_eq!(decoded.channels, 6);
        assert_eq!(decoded.channel_mask(), Some(0x3F));
        let mut decoded_source = AudioSource::new(decoded);
        decoded_source.play();
        let mut decoded_mixer = AudioMixer::new(sample_rate, 2);
        let round = decoded_mixer.mix(std::slice::from_mut(&mut decoded_source), 1);
        assert!((round[0] - folded[0]).abs() < tolerance);
        assert!((round[1] - folded[1]).abs() < tolerance);
    }

    // Per-speaker gains and LFE mix-in apply through the shared downmix options.
    let options = DownmixOptions::new()
        .with_center_gain(0.5)
        .with_lfe_gain(0.5);
    let mut bass_source = AudioSource::new(surround.clone());
    bass_source.play();
    let mut bass_mixer = AudioMixer::new(sample_rate, 2).with_downmix_options(options);
    let bass = bass_mixer.mix(std::slice::from_mut(&mut bass_source), 1);
    println!(
        "downmix options: center=0.5, lfe=0.5 -> left={:.3}, right={:.3}",
        bass[0], bass[1]
    );
    assert!((bass[0] - ((0.1 + 0.15 + 0.4) / 3.0 + 0.45)).abs() < 1e-4);
    assert!((bass[1] - ((0.2 + 0.15 + 0.5) / 3.0 + 0.45)).abs() < 1e-4);

    // Per-speaker bit trims and LFE crossover/delay on a 7.1 layout with a pulsed LFE frame.
    let mut wide_bass = Vec::new();
    for lfe in [0.8f32, 0.0, 0.8, 0.0] {
        wide_bass.extend_from_slice(&[1.0, 1.0, 1.0, lfe, 1.0, 1.0, 1.0, 1.0]);
    }
    let wide_clip = AudioClip::new(wide_bass, 1_000, 8).with_channel_mask(0x63F);
    let wide_options = DownmixOptions::new()
        .with_lfe_gain(0.5)
        .with_front_gain(1.0)
        .with_surround_gain(0.5)
        .with_back_gain(0.25)
        .with_lfe_crossover_hz(250.0)
        .with_lfe_delay_ms(1.0);
    let wide_stereo = wide_clip.to_stereo_with_options(wide_options);
    println!(
        "bass management: trimmed 7.1 -> left frame0={:.3}, frame1={:.3}, frame2={:.3}",
        wide_stereo.sample(0, 0),
        wide_stereo.sample(1, 0),
        wide_stereo.sample(2, 0),
    );
    assert!((wide_stereo.sample(0, 0) - (1.0 + 0.25 + 0.5 + 1.0) / 4.0).abs() < 1e-4);
    assert!(wide_stereo.sample(1, 0) > wide_stereo.sample(0, 0));

    // Bass redirection, Linkwitz-Riley filters and per-speaker delays share one stateful path.
    let mut redirect_samples = Vec::new();
    for _ in 0..3 {
        redirect_samples.extend_from_slice(&[0.5, 0.0, 0.0, 0.2, 0.0, 0.0]);
    }
    let redirect_clip = AudioClip::new(redirect_samples, 1_000, 6).with_channel_mask(0x3F);
    let redirect_options = DownmixOptions::new()
        .with_lfe_gain(0.5)
        .with_bass_redirect(200.0, 0.5)
        .with_bass_redirect_filter(CrossoverFilter::LinkwitzRiley2)
        .with_lfe_crossover_hz(200.0)
        .with_lfe_crossover_filter(CrossoverFilter::LinkwitzRiley2)
        .with_speaker_delay_ms(0, 1.0)
        .with_speaker_delay_ms(3, 1.0)
        .with_lfe_delay_ms(1.0);
    let redirected = redirect_clip.to_stereo_with_options(redirect_options.clone());
    println!(
        "bass redirect: LR2 + delays -> left frame0={:.3}, frame1={:.3}, frame2={:.3}",
        redirected.sample(0, 0),
        redirected.sample(1, 0),
        redirected.sample(2, 0),
    );
    assert_eq!(redirected.sample(0, 0), 0.0);
    assert!(redirected.sample(1, 0) > 0.0);
    assert!(redirected.sample(2, 0) > redirected.sample(1, 0));

    // Fourth-order Linkwitz-Riley crossovers and per-speaker high-pass choices let each
    // speaker use its own bass-management cutoff; Some(0.0) disables a speaker.
    let advanced = DownmixOptions::new()
        .with_lfe_gain(0.5)
        .with_lfe_crossover_hz(200.0)
        .with_lfe_crossover_filter(CrossoverFilter::LinkwitzRiley4)
        .with_bass_redirect(180.0, 0.5)
        .with_bass_redirect_filter(CrossoverFilter::LinkwitzRiley4)
        .with_front_highpass(120.0, CrossoverFilter::LinkwitzRiley4)
        .with_back_highpass(160.0, CrossoverFilter::LinkwitzRiley2)
        .with_speaker_highpass_hz(0, Some(0.0));
    let advanced_stereo = redirect_clip.to_stereo_with_options(advanced.clone());
    println!(
        "crossover routing: LR4 + per-speaker high-pass -> left frame0={:.3}, frame1={:.3}",
        advanced_stereo.sample(0, 0),
        advanced_stereo.sample(1, 0),
    );
    assert!(advanced_stereo.sample(1, 0) > 0.0);

    // Wide 5.1/7.1 targets get a real LFE output lane: bass management runs and the LFE lane
    // carries redirected bass without stereo lfe_gain scaling.
    let wide_target =
        redirect_clip.downmix_to_with_options(8, 0x63F, advanced.clone().with_lfe_gain(0.1));
    let wide_unscaled =
        redirect_clip.downmix_to_with_options(8, 0x63F, advanced.with_lfe_gain(1.0));
    println!(
        "wide LFE bus: 5.1 -> 7.1 mask=0x{:X} lfe frame1={:.3} frame2={:.3}, side lanes={:.3}/{:.3}",
        wide_target.channel_mask().unwrap_or(0),
        wide_target.sample(1, 3),
        wide_target.sample(2, 3),
        wide_target.sample(0, 6),
        wide_target.sample(0, 7),
    );
    assert_eq!(wide_target.channels, 8);
    assert_eq!(wide_target.channel_mask(), Some(0x63F));
    assert!(wide_target.sample(2, 3).abs() > 0.0);
    assert!((wide_target.sample(1, 3) - wide_unscaled.sample(1, 3)).abs() < 1e-6);
    assert_eq!(wide_target.sample(0, 6), 0.0);
    assert_eq!(wide_target.sample(0, 7), 0.0);

    // A per-channel gain matrix overrides automatic category and speaker-bit routing for
    // stereo and wide targets, including layouts without an LFE lane.
    let matrix = ChannelMatrix::new()
        .with_gain(0, 0, 0.5)
        .with_gain(0, 3, 0.25)
        .with_gain(1, 1, 0.75)
        .with_gain(1, 4, 0.1)
        .with_gain(2, 4, 0.5)
        .with_gain(3, 5, 0.25);
    let matrix_options = DownmixOptions::new()
        .with_center_gain(0.0)
        .with_lfe_gain(0.0)
        .with_channel_matrix(matrix.clone());
    let matrix_quad = surround.downmix_to_with_options(4, 0x33, matrix_options.clone());
    println!(
        "gain matrix: 5.1 -> quad mask=0x{:X} lanes={:.3}/{:.3}/{:.3}/{:.3}",
        matrix_quad.channel_mask().unwrap_or(0),
        matrix_quad.sample(0, 0),
        matrix_quad.sample(0, 1),
        matrix_quad.sample(0, 2),
        matrix_quad.sample(0, 3),
    );
    assert!((matrix_quad.sample(0, 0) - 0.275).abs() < 1e-4);
    assert!((matrix_quad.sample(0, 1) - 0.19).abs() < 1e-4);
    assert!((matrix_quad.sample(0, 2) - 0.2).abs() < 1e-4);
    assert!((matrix_quad.sample(0, 3) - 0.125).abs() < 1e-4);
    assert_eq!(matrix_quad.channel_mask(), Some(0x33));
    assert_eq!(matrix_options.channel_matrix, Some(matrix.sanitized()));
    assert_eq!(matrix.len(), 6);
    assert_eq!(effective_channel_mask(10, 0x3FF), 0x3FF);
    assert_eq!(effective_channel_mask(6, 0), 0x3F);
    assert_eq!(effective_channel_mask(8, 0), 0x63F);
    println!(
        "shared wide rule: default 5.1={:#X}, 7.1={:#X}, 10ch explicit={:#X}; sparse matrix entries={}",
        effective_channel_mask(6, 0),
        effective_channel_mask(8, 0),
        effective_channel_mask(10, 0x3FF),
        matrix.len()
    );

    // The core mixer keeps the wide 5.1 LFE output lane with the same category gains.
    let mut wide_target_source = AudioSource::new(surround.clone());
    wide_target_source.play();
    let mut wide_mixer = AudioMixer::new(sample_rate, 6).with_downmix_options(
        DownmixOptions::new()
            .with_center_gain(0.5)
            .with_lfe_gain(0.5),
    );
    assert_eq!(wide_mixer.channel_mask(), Some(0x3F));
    let wide_frame = wide_mixer.mix(std::slice::from_mut(&mut wide_target_source), 1);
    println!(
        "wide mixer: mask=0x{:X} lanes={:.2}/{:.2}/{:.2}/{:.2}/{:.2}/{:.2}",
        wide_mixer.channel_mask().unwrap_or(0),
        wide_frame[0],
        wide_frame[1],
        wide_frame[2],
        wide_frame[3],
        wide_frame[4],
        wide_frame[5],
    );
    assert_eq!(wide_frame.len(), 6);
    assert!((wide_frame[2] - 0.15).abs() < 1e-4);
    assert!((wide_frame[3] - 0.9).abs() < 1e-4);

    // Named bass-management profiles save as versioned JSON and load with defaults intact.
    let mut presets = DownmixPresetLibrary::with_builtins();
    assert_eq!(presets.insert("Example", redirect_options.clone()), None);
    assert_eq!(presets.insert("Matrix", matrix_options.clone()), None);
    let preset_json = presets.to_json().expect("serialize presets");
    let loaded_presets = DownmixPresetLibrary::from_json(&preset_json).expect("parse presets");
    assert_eq!(
        loaded_presets.get("Example"),
        Some(redirect_options.sanitized())
    );
    assert_eq!(
        loaded_presets.get("Matrix"),
        Some(matrix_options.sanitized())
    );
    assert!(preset_json.contains("channel_matrix"));
    println!(
        "presets: {} profiles, {} JSON bytes, Cinema center={:.1}",
        loaded_presets.len(),
        preset_json.len(),
        loaded_presets.get("Cinema").expect("Cinema").center_gain
    );

    // Explicit target bounces render masked clips into a chosen layout.
    let stereo_bounce = surround.to_stereo();
    let mono_bounce = surround.to_mono();
    println!(
        "bounce: stereo mask=0x{:X} left={:.3} right={:.3}; mono mask=0x{:X} value={:.3}",
        stereo_bounce.channel_mask().unwrap_or(0),
        stereo_bounce.sample(0, 0),
        stereo_bounce.sample(0, 1),
        mono_bounce.channel_mask().unwrap_or(0),
        mono_bounce.sample(0, 0)
    );
    assert!((stereo_bounce.sample(0, 0) - folded[0]).abs() < 1e-4);
    assert!((mono_bounce.sample(0, 0) - 0.3).abs() < 1e-4);

    let mut spatial = AudioSource::new(AudioClip::mono(vec![0.5; 4], sample_rate))
        .with_position([6.0, 0.0, 0.0])
        .with_spatial(1.0, 1.0, 11.0);
    spatial.play();
    let listener = SpatialListener::new([0.0, 0.0, 0.0], [1.0, 0.0, 0.0]);
    let lane_gains = spatial_lane_gains(
        1.0,
        Some([6.0, 0.0, 0.0]),
        1.0,
        1.0,
        11.0,
        Some(listener),
        6,
        0x3F,
    );
    println!(
        "spatial lanes: FL={:.2} FR={:.2} C={:.2} LFE={:.2} BL={:.2} BR={:.2}",
        lane_gains[0], lane_gains[1], lane_gains[2], lane_gains[3], lane_gains[4], lane_gains[5]
    );
    assert!((lane_gains[0] - 0.25).abs() < 1e-4);
    assert!((lane_gains[1] - 0.75).abs() < 1e-4);
    assert!((lane_gains[2] - 0.5).abs() < 1e-4);
    assert!((lane_gains[3] - 0.5).abs() < 1e-4);
    let mut stereo = AudioMixer::new(sample_rate, 2);
    let panned = stereo.mix_with_listener(std::slice::from_mut(&mut spatial), 1, Some(listener));
    println!("spatial: left={:.3}, right={:.3}", panned[0], panned[1]);
    assert!((panned[0] - 0.125).abs() < 1e-4);
    assert!((panned[1] - 0.375).abs() < 1e-4);
}
