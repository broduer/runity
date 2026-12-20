//! Audio runtime tests.

use super::*;

#[test]
fn offline_render_to_wav_is_valid_and_deterministic() {
    let mut scene = Scene::new("offline");
    let speaker = scene.create_game_object("Speaker");
    scene
        .get_mut(speaker)
        .unwrap()
        .add(AudioSource::new(AudioClip::sine(
            "a4", 440.0, 0.5, 44_100, 0.5,
        )));
    let listener = scene.create_game_object("Listener");
    scene.get_mut(listener).unwrap().add(AudioListener::new());
    let engine = AudioEngine::new(44_100);
    let clip = engine.render_to_buffer(&scene, 0.25).unwrap();
    assert_eq!(clip.sample_rate, 44_100);
    assert_eq!(clip.channels, 2);
    assert_eq!(clip.frames(), 11_025);
    assert!(
        peak(&clip.samples) > 0.25,
        "offline render contains audio: {}",
        peak(&clip.samples)
    );
    let again = engine.render_to_buffer(&scene, 0.25).unwrap();
    assert_eq!(
        clip.samples, again.samples,
        "offline render is deterministic"
    );
    // The scene's source state is untouched.
    let src = scene.get(speaker).unwrap().get::<AudioSource>().unwrap();
    assert!(!src.started && !src.playing);

    let dir = std::env::temp_dir().join(format!("runity_audio_test_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("offline.wav");
    engine.render_to_wav(&scene, 0.2, &path).unwrap();
    let loaded = AudioClip::load_wav(&path).unwrap();
    assert_eq!(loaded.sample_rate, 44_100);
    assert_eq!(loaded.channels, 2);
    assert_eq!(loaded.frames(), 8_820);
    assert!(peak(&loaded.samples) > 0.25);
    let _ = std::fs::remove_dir_all(&dir);

    assert!(engine.render_to_buffer(&scene, 0.0).is_err());
    assert!(engine.render_to_buffer(&scene, f32::NAN).is_err());

    // Zero/negative dt mix is harmless.
    let mut engine2 = AudioEngine::new(44_100);
    let mut scene2 = Scene::new("dt");
    assert_eq!(engine2.mix(&mut scene2, 0.0), 0);
    assert_eq!(engine2.mix(&mut scene2, -0.5), 0);
    assert_eq!(engine2.mix(&mut scene2, f32::NAN), 0);
    assert!(engine2.take_buffer().is_empty());
}
