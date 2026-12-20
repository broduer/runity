//! Audio runtime tests.

use super::*;

#[test]
fn source_plays_loops_and_stops() {
    let mut scene = Scene::new("audio");
    let clip = AudioClip::square("beep", 100.0, 0.1, 8_000, 0.5);
    let e = scene.create_game_object("Speaker");
    let mut src = AudioSource::new(clip).with_looping(true);
    src.started = true;
    src.playing = true;
    scene.get_mut(e).unwrap().add(src);
    let mut engine = AudioEngine::new(8_000);
    engine.mix(&mut scene, 0.15);
    let buf = engine.take_buffer();
    assert_eq!(buf.len(), 0.15f32.mul_add(8000.0, 0.5) as usize * 2);
    assert!(
        peak(&buf) > 0.4,
        "looping source should still be sounding past clip length"
    );
    let src = scene.get(e).unwrap().get::<AudioSource>().unwrap();
    assert!(src.playing, "looping source keeps playing");
    assert!(src.time < 0.1, "cursor wraps within the clip");

    // Stopping silences it and it stays stopped on later mixes.
    let src_mut = scene.get_mut(e).unwrap().get_mut::<AudioSource>().unwrap();
    src_mut.stop();
    assert!(!src_mut.is_playing());
    engine.mix(&mut scene, 0.05);
    let buf = engine.take_buffer();
    assert!(peak(&buf) < 1e-6, "stopped source is silent");

    // Non-looping source finishes and stops by itself.
    let e2 = scene.create_game_object("OneShotSource");
    let short = AudioSource::new(AudioClip::square("short", 100.0, 0.05, 8_000, 0.5))
        .with_play_on_awake(true);
    scene.get_mut(e2).unwrap().add(short);
    engine.mix(&mut scene, 0.02);
    let first = engine.take_buffer();
    assert!(peak(&first) > 0.3, "play_on_awake starts the source");
    engine.mix(&mut scene, 0.1);
    let _ = engine.take_buffer();
    assert!(
        !scene.get(e2).unwrap().get::<AudioSource>().unwrap().playing,
        "clip should finish"
    );
    engine.mix(&mut scene, 0.05);
    assert!(peak(&engine.take_buffer()) < 1e-6);

    // Inactive objects do not sound, and play_on_awake=false waits for play().
    let e3 = scene.create_game_object("Muted");
    scene.get_mut(e3).unwrap().add(
        AudioSource::new(AudioClip::square("x", 50.0, 1.0, 8_000, 0.9)).with_play_on_awake(false),
    );
    engine.mix(&mut scene, 0.05);
    assert!(peak(&engine.take_buffer()) < 1e-6);
    scene
        .get_mut(e3)
        .unwrap()
        .get_mut::<AudioSource>()
        .unwrap()
        .play();
    engine.mix(&mut scene, 0.05);
    assert!(peak(&engine.take_buffer()) > 0.5);
}

#[test]
fn spatial_falloff_and_listener() {
    let mut scene = Scene::new("spatial");
    let listener = scene.create_game_object("Listener");
    scene.get_mut(listener).unwrap().add(AudioListener::new());
    let clip = || AudioClip::sine("hum", 440.0, 2.0, 8_000, 0.8);
    let near = scene.create_game_object("Near");
    scene.set_position(near, Vec3::new(0.0, 0.0, 1.0));
    scene.get_mut(near).unwrap().add(
        AudioSource::new(clip())
            .with_spatial(1.0, 1.0, 21.0)
            .with_looping(true),
    );
    let far = scene.create_game_object("Far");
    scene.set_position(far, Vec3::new(0.0, 0.0, 11.0));
    scene.get_mut(far).unwrap().add(
        AudioSource::new(clip())
            .with_spatial(1.0, 1.0, 21.0)
            .with_looping(true),
    );

    let mut engine = AudioEngine::new(8_000);
    engine.mix(&mut scene, 0.05);
    let buf = engine.take_buffer();
    let left: Vec<f32> = buf.iter().step_by(2).copied().collect();
    let right: Vec<f32> = buf.iter().skip(1).step_by(2).copied().collect();
    let combined = rms(&left) + rms(&right);
    assert!(combined > 0.05, "near source should be audible");

    // Only near source active.
    scene
        .get_mut(far)
        .unwrap()
        .get_mut::<AudioSource>()
        .unwrap()
        .stop();
    let mut engine2 = AudioEngine::new(8_000);
    engine2.mix(&mut scene, 0.05);
    let only_near = engine2.take_buffer();
    // Only far source active.
    scene
        .get_mut(near)
        .unwrap()
        .get_mut::<AudioSource>()
        .unwrap()
        .stop();
    let far_src = scene
        .get_mut(far)
        .unwrap()
        .get_mut::<AudioSource>()
        .unwrap();
    far_src.play();
    let mut engine3 = AudioEngine::new(8_000);
    engine3.mix(&mut scene, 0.05);
    let only_far = engine3.take_buffer();
    assert!(
        rms(&only_near) > rms(&only_far) * 1.8,
        "near {} should be louder than far {}",
        rms(&only_near),
        rms(&only_far)
    );
    assert!(
        rms(&only_far) > 0.01,
        "far source is attenuated but present"
    );
    assert!(rms(&only_far) < 0.8 * 0.5 / 2.0_f32.sqrt() + 0.05);

    // Panning: a source to the listener's right is louder on the right channel.
    let mut scene_r = Scene::new("pan");
    let l = scene_r.create_game_object("L");
    scene_r.get_mut(l).unwrap().add(AudioListener::new());
    let s = scene_r.create_game_object("S");
    scene_r.set_position(s, Vec3::new(5.0, 0.0, 0.0));
    scene_r.get_mut(s).unwrap().add(
        AudioSource::new(AudioClip::sine("p", 300.0, 1.0, 8_000, 0.6))
            .with_spatial(1.0, 1.0, 20.0)
            .with_looping(true),
    );
    let mut eng = AudioEngine::new(8_000);
    eng.mix(&mut scene_r, 0.05);
    let b = eng.take_buffer();
    let rl: Vec<f32> = b.iter().step_by(2).copied().collect();
    let rr: Vec<f32> = b.iter().skip(1).step_by(2).copied().collect();
    assert!(
        rms(&rr) > rms(&rl) * 1.3,
        "right channel {} should exceed left {}",
        rms(&rr),
        rms(&rl)
    );

    // One-shot with no listener is full volume, non-spatial.
    let mut scene_empty = Scene::new("empty");
    let mut e = AudioEngine::new(8_000);
    e.play_one_shot(AudioClip::sine("shot", 440.0, 0.05, 8_000, 0.7), 1.0, 1.0);
    e.mix(&mut scene_empty, 0.05);
    let shot = e.take_buffer();
    assert!(
        (rms(&shot) - 0.7 / 2.0_f32.sqrt()).abs() < 0.03,
        "one-shot rms {}",
        rms(&shot)
    );
    assert!(e.one_shots.is_empty(), "finished one-shot is removed");
}

#[test]
fn pitch_changes_duration_and_mixer_bus_routing() {
    let mut scene = Scene::new("pitch");
    let e = scene.create_game_object("Src");
    let mut src =
        AudioSource::new(AudioClip::square("tone", 100.0, 0.2, 8_000, 0.5)).with_pitch(2.0);
    src.started = true;
    src.playing = true;
    scene.get_mut(e).unwrap().add(src);

    let mut engine = AudioEngine::new(8_000);
    engine.mix(&mut scene, 0.05);
    let b = engine.take_buffer();
    assert!(peak(&b) > 0.3, "high-pitched source should sound");
    // After 0.1s of output at pitch 2, the 0.2s clip is finished.
    let src = scene.get(e).unwrap().get::<AudioSource>().unwrap();
    assert!(src.playing);
    assert!(
        (src.time - 0.1).abs() < 1e-3,
        "cursor advanced by pitch*dt: {}",
        src.time
    );
    engine.mix(&mut scene, 0.06);
    let _ = engine.take_buffer();
    assert!(
        !scene.get(e).unwrap().get::<AudioSource>().unwrap().playing,
        "pitch 2 halves playback duration"
    );

    // Bus routing: muted SFX bus silences routed source; Master mute silences everything.
    let mut scene2 = Scene::new("bus");
    let a = scene2.create_game_object("A");
    scene2.get_mut(a).unwrap().add(
        AudioSource::new(AudioClip::sine("a", 300.0, 1.0, 8_000, 0.6))
            .with_bus("SFX")
            .with_looping(true),
    );
    let mut eng2 = AudioEngine::new(8_000);
    eng2.mixer.add_bus("SFX");
    eng2.mixer.set_muted("SFX", true);
    eng2.mix(&mut scene2, 0.05);
    assert!(peak(&eng2.take_buffer()) < 1e-6, "muted SFX bus is silent");
    eng2.mixer.set_muted("SFX", false);
    eng2.mixer.set_volume_db("SFX", -6.0);
    eng2.mix(&mut scene2, 0.05);
    let b = eng2.take_buffer();
    let unbuffered_peak = 0.6;
    assert!(
        peak(&b) < unbuffered_peak && peak(&b) > unbuffered_peak * 0.4,
        "bus volume applied: {}",
        peak(&b)
    );
    eng2.mixer.set_muted("Master", true);
    eng2.mix(&mut scene2, 0.05);
    assert!(peak(&eng2.take_buffer()) < 1e-6, "muted Master is silent");

    // Unknown bus is created on demand and master gain scales the result.
    let mut scene3 = Scene::new("auto-bus");
    let c = scene3.create_game_object("C");
    scene3.get_mut(c).unwrap().add(
        AudioSource::new(AudioClip::sine("c", 200.0, 0.5, 8_000, 0.8))
            .with_bus("Weapons")
            .with_looping(true),
    );
    let mut eng3 = AudioEngine::new(8_000);
    eng3.mix(&mut scene3, 0.05);
    let full = rms(&eng3.take_buffer());
    assert!(eng3.mixer.bus("Weapons").is_some(), "unknown bus created");
    eng3.mixer.set_volume_db("Weapons", -20.0);
    eng3.mix(&mut scene3, 0.05);
    let quiet = rms(&eng3.take_buffer());
    assert!(
        quiet < full * 0.2,
        "bus fader applied: full {full}, quiet {quiet}"
    );
}
