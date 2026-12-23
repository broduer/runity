//! Runnable tour of the deterministic audio core crate.

use audio::{
    AudioClip, AudioEngine, AudioMixer, AudioSource, NullAudioEngine, PlayState, SpatialListener,
    WavStream,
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

    let mut spatial = AudioSource::new(AudioClip::mono(vec![0.5; 4], sample_rate))
        .with_position([6.0, 0.0, 0.0])
        .with_spatial(1.0, 1.0, 11.0);
    spatial.play();
    let listener = SpatialListener::new([0.0, 0.0, 0.0], [1.0, 0.0, 0.0]);
    let mut stereo = AudioMixer::new(sample_rate, 2);
    let panned = stereo.mix_with_listener(std::slice::from_mut(&mut spatial), 1, Some(listener));
    println!("spatial: left={:.3}, right={:.3}", panned[0], panned[1]);
    assert!((panned[0] - 0.125).abs() < 1e-4);
    assert!((panned[1] - 0.375).abs() < 1e-4);
}
