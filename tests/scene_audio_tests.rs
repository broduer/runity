//! Scene playback through the standalone `audio` core crate.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use runity::audio::{
    spatial_lane_gains, AudioClip, AudioCommands, AudioEngine, AudioListener, AudioSource,
    BusEffect, CoreAudioClip, CoreAudioEngine, CoreAudioSource, CoreWavStream, CrossoverFilter,
    DownmixOptions, NullAudioEngine, SceneAudioBackend, SceneAudioEngine,
};
use runity::core::{Entity, Scene};
use runity::ecs::{
    EcsEntity, SceneCommands, STAGE_FIXED_UPDATE, STAGE_INIT, STAGE_LATE_UPDATE, STAGE_UPDATE,
};
use runity::engine::Engine;
use runity::math::{Quat, Vec3};

fn approx(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-4
}

fn assert_samples(actual: &[f32], expected: &[f32]) {
    assert_eq!(actual.len(), expected.len(), "sample count");
    for (index, (a, e)) in actual.iter().zip(expected).enumerate() {
        assert!(approx(*a, *e), "sample {index}: got {a}, expected {e}");
    }
}

fn source(scene: &Scene, entity: Entity) -> &AudioSource {
    scene
        .get(entity)
        .expect("scene object")
        .get::<AudioSource>()
        .expect("AudioSource")
}

fn source_mut(scene: &mut Scene, entity: Entity) -> &mut AudioSource {
    scene
        .get_mut(entity)
        .expect("scene object")
        .get_mut::<AudioSource>()
        .expect("AudioSource")
}

fn edit_clip(scene: &mut Scene, entity: Entity, edit: impl FnOnce(&mut AudioClip)) {
    let clip = source_mut(scene, entity)
        .clip
        .as_mut()
        .expect("AudioSource has a clip");
    edit(clip);
}

#[derive(Clone, Default)]
struct RecordingBackend {
    events: Rc<RefCell<Vec<String>>>,
    inner: NullAudioEngine,
}

impl CoreAudioEngine for RecordingBackend {
    fn play(&mut self, source: &mut CoreAudioSource) {
        self.events.borrow_mut().push("play".to_string());
        self.inner.play(source);
    }

    fn pause(&mut self, source: &mut CoreAudioSource) {
        self.events.borrow_mut().push("pause".to_string());
        self.inner.pause(source);
    }

    fn stop(&mut self, source: &mut CoreAudioSource) {
        self.events.borrow_mut().push("stop".to_string());
        self.inner.stop(source);
    }

    fn set_volume(&mut self, source: &mut CoreAudioSource, volume: f32) {
        self.events.borrow_mut().push(format!("volume:{volume}"));
        self.inner.set_volume(source, volume);
    }

    fn set_pitch(&mut self, source: &mut CoreAudioSource, pitch: f32) {
        self.events.borrow_mut().push(format!("pitch:{pitch}"));
        self.inner.set_pitch(source, pitch);
    }

    fn update(&mut self, dt: f32) {
        self.events.borrow_mut().push(format!("update:{dt}"));
        self.inner.update(dt);
    }
}

#[test]
fn clip_conversion_roundtrips_core_clips() {
    let clip = AudioClip::new("stereo", 8_000, 2, vec![0.25, -0.25, 0.5, -0.5]);
    let core = clip.to_core();
    assert_eq!(core.sample_rate, 8_000);
    assert_eq!(core.channels, 2);
    assert_eq!(core.samples, vec![0.25, -0.25, 0.5, -0.5]);

    let back = AudioClip::from_core("copy", &core);
    assert_eq!(back.name, "copy");
    assert_eq!(back.sample_rate, clip.sample_rate);
    assert_eq!(back.channels, clip.channels);
    assert_eq!(back.samples, clip.samples);
    assert_eq!(back.channel_mask, 0);

    // Speaker-mask metadata survives conversion in both directions.
    let surround =
        AudioClip::new("surround", 8_000, 3, vec![0.25, -0.5, 0.9]).with_channel_mask(0xB);
    assert_eq!(surround.channel_mask, 0xB);
    let core = surround.to_core();
    assert_eq!(core.channel_mask(), Some(0xB));
    let back = AudioClip::from_core("copy", &core);
    assert_eq!(back.channel_mask, 0xB);
    assert_eq!(surround.with_channel_mask(0xF).channel_mask, 0);

    let default = SceneAudioEngine::default();
    assert_eq!(default.sample_rate(), 44_100);
    assert_eq!(default.channels(), 2);
    assert_eq!(default.buffered_frames(), 0);
    assert_eq!(default.backend().elapsed(), 0.0);
    assert_eq!(default.backend().updates(), 0);
}

#[test]
fn scene_core_mix_uses_channel_mask_metadata() {
    let mut scene = Scene::new("core-mask");
    let entity = scene.create_game_object("Surround");
    scene.get_mut(entity).unwrap().add(
        AudioSource::new(
            AudioClip::new("surround", 8_000, 3, vec![0.25, -0.5, 0.9]).with_channel_mask(0xB),
        )
        .with_looping(true),
    );
    let mut stereo = SceneAudioEngine::new(8_000, 2);
    assert_eq!(stereo.mix(&mut scene, 1.0 / 8_000.0), 1);
    // 2.1 (FL, FR, LFE): low frequency is dropped, so FL and FR stay separate.
    assert_samples(&stereo.take_buffer(), &[0.25, -0.5]);
    let mut mono = SceneAudioEngine::new(8_000, 1);
    assert_eq!(mono.mix(&mut scene, 1.0 / 8_000.0), 1);
    assert_samples(&mono.take_buffer(), &[-0.125]);

    // Editing the channel mask in place refreshes the cached core clip automatically.
    source_mut(&mut scene, entity)
        .clip
        .as_mut()
        .unwrap()
        .channel_mask = 0;
    assert_eq!(stereo.mix(&mut scene, 1.0 / 8_000.0), 1);
    assert_samples(&stereo.take_buffer(), &[0.575, -0.5]);
}

#[test]
fn scene_sources_mix_loops_and_finish_through_core_mixer() {
    let mut scene = Scene::new("mix");
    let loop_entity = scene.create_game_object("Loop");
    scene.get_mut(loop_entity).unwrap().add(
        AudioSource::new(AudioClip::from_mono("loop", 8_000, vec![0.25; 4]))
            .with_volume(0.5)
            .with_looping(true),
    );
    let shot_entity = scene.create_game_object("Shot");
    scene
        .get_mut(shot_entity)
        .unwrap()
        .add(AudioSource::new(AudioClip::from_mono(
            "shot",
            8_000,
            vec![0.5, -0.5, 0.0, 0.0],
        )));

    let mut engine = SceneAudioEngine::new(8_000, 1);
    assert_eq!(engine.mix(&mut scene, 4.0 / 8_000.0), 4);
    assert_eq!(engine.buffered_frames(), 4);
    let first = engine.take_buffer();
    assert_samples(&first, &[0.625, -0.375, 0.125, 0.125]);
    assert!(engine.take_buffer().is_empty());
    assert_eq!(engine.backend().updates(), 1);
    assert!(approx(engine.backend().elapsed() as f32, 4.0 / 8_000.0));

    let shot = source(&scene, shot_entity);
    assert!(!shot.playing, "non-looping source finished");
    assert_eq!(shot.time, 0.0);
    assert!(shot.started);
    let looper = source(&scene, loop_entity);
    assert!(looper.playing);
    assert!(approx(looper.time, 0.0), "looped cursor wrapped to start");

    assert_eq!(engine.mix(&mut scene, 2.0 / 8_000.0), 2);
    let second = engine.take_buffer();
    assert_samples(&second, &[0.125, 0.125]);
    assert_eq!(engine.backend().updates(), 2);
    assert!(approx(engine.backend().elapsed() as f32, 6.0 / 8_000.0));
    let looper = source(&scene, loop_entity);
    assert!(looper.playing);
    assert!(approx(looper.time, 2.0 / 8_000.0));

    assert_eq!(engine.mix(&mut scene, 1.0 / 8_000.0), 1);
    assert_eq!(engine.buffered_frames(), 1);
    engine.clear_buffer();
    assert_eq!(engine.buffered_frames(), 0);
    assert!(engine.take_buffer().is_empty());
}

#[test]
fn scene_mix_converts_channels_and_clips_output() {
    let mut scene = Scene::new("stereo");
    for name in ["A", "B"] {
        let entity = scene.create_game_object(name);
        scene.get_mut(entity).unwrap().add(
            AudioSource::new(AudioClip::from_mono(
                name,
                8_000,
                vec![0.75, 0.75, 0.75, 0.75],
            ))
            .with_looping(true),
        );
    }

    let mut engine = SceneAudioEngine::new(16_000, 2);
    assert_eq!(engine.mix(&mut scene, 2.0 / 16_000.0), 2);
    let buf = engine.take_buffer();
    // Output rate is double the clip rate; both frames interpolate to 0.75 per source.
    // Two sources sum to 1.5 and clip to 1.0; mono clips copy to both stereo channels.
    assert_samples(&buf, &[1.0, 1.0, 1.0, 1.0]);

    assert_eq!(engine.mix(&mut scene, 0.0), 0);
    assert_eq!(engine.mix(&mut scene, f32::NAN), 0);
    assert_eq!(engine.mix(&mut scene, -1.0), 0);
    assert!(engine.take_buffer().is_empty());

    engine.mixer_mut().channels = 0;
    assert_eq!(engine.channels(), 1);
    engine.mixer_mut().sample_rate = 0;
    assert_eq!(engine.sample_rate(), 1);
}

#[test]
fn scene_mix_caps_clock_to_rendered_duration() {
    let mut scene = Scene::new("clock");
    let mut engine = SceneAudioEngine::new(800, 1);
    assert_eq!(engine.mix(&mut scene, 100.0), 24_000);
    assert_eq!(engine.backend().updates(), 1);
    assert_eq!(engine.backend_mut().updates(), 1);
    assert!(approx(engine.backend().elapsed() as f32, 30.0));
    assert_eq!(engine.buffered_frames(), 24_000);
    assert_eq!(engine.take_buffer().len(), 24_000);
}

#[test]
fn scene_buffer_format_change_clears_old_frames() {
    let mut scene = Scene::new("format");
    let entity = scene.create_game_object("Voice");
    scene.get_mut(entity).unwrap().add(
        AudioSource::new(AudioClip::from_mono("tone", 8_000, vec![0.5; 8])).with_looping(true),
    );
    let mut engine = SceneAudioEngine::new(8_000, 2);
    assert_eq!(engine.mix(&mut scene, 1.0 / 8_000.0), 1);
    assert_eq!(engine.take_buffer().len(), 2);

    // One buffered stereo frame; changing to mono keeps the reported frame count until the
    // next mix clears the old format.
    assert_eq!(engine.mix(&mut scene, 1.0 / 8_000.0), 1);
    engine.mixer_mut().channels = 1;
    assert_eq!(engine.buffered_frames(), 1);
    assert_eq!(engine.mix(&mut scene, 1.0 / 8_000.0), 1);
    let mono = engine.take_buffer();
    assert_eq!(mono.len(), 1, "old stereo frames were cleared");
    assert_samples(&mono, &[0.5]);

    // A sample-rate change also starts a fresh buffer.
    assert_eq!(engine.mix(&mut scene, 1.0 / 8_000.0), 1);
    engine.mixer_mut().sample_rate = 16_000;
    assert_eq!(engine.mix(&mut scene, 1.0 / 16_000.0), 1);
    let resampled = engine.take_buffer();
    assert_eq!(resampled.len(), 1);
    assert_samples(&resampled, &[0.5]);
}

#[test]
fn scene_source_volume_pitch_and_looping() {
    let mut scene = Scene::new("pitch");
    let entity = scene.create_game_object("Voice");
    let mut src = AudioSource::new(AudioClip::from_mono(
        "ramp",
        8_000,
        vec![0.0, 0.25, 0.5, 0.25],
    ))
    .with_volume(0.5)
    .with_pitch(2.0)
    .with_looping(true);
    src.started = true;
    src.playing = true;
    scene.get_mut(entity).unwrap().add(src);

    let mut engine = SceneAudioEngine::new(8_000, 1);
    assert_eq!(engine.mix(&mut scene, 6.0 / 8_000.0), 6);
    assert_samples(&engine.take_buffer(), &[0.0, 0.25, 0.0, 0.25, 0.0, 0.25]);
    let src = source(&scene, entity);
    assert!(src.playing);
    assert!(approx(src.time, 0.0), "looping cursor wraps back to start");
}

#[test]
fn scene_playback_skips_inactive_muted_and_empty_sources() {
    let mut scene = Scene::new("skip");
    let inactive = scene.create_game_object("Inactive");
    scene
        .get_mut(inactive)
        .unwrap()
        .add(AudioSource::new(AudioClip::from_mono(
            "inactive",
            8_000,
            vec![0.5; 16],
        )));
    scene.set_active(inactive, false);

    let muted = scene.create_game_object("Muted");
    scene.get_mut(muted).unwrap().add(
        AudioSource::new(AudioClip::from_mono("muted", 8_000, vec![0.5; 16])).with_looping(true),
    );
    source_mut(&mut scene, muted).mute = true;

    let empty = scene.create_game_object("Empty");
    scene
        .get_mut(empty)
        .unwrap()
        .add(AudioSource::new(AudioClip::from_mono(
            "empty",
            8_000,
            Vec::new(),
        )));

    let mut engine = SceneAudioEngine::new(8_000, 1);
    assert_eq!(engine.mix(&mut scene, 4.0 / 8_000.0), 4);
    assert_samples(&engine.take_buffer(), &[0.0, 0.0, 0.0, 0.0]);

    let inactive_src = source(&scene, inactive);
    assert!(!inactive_src.started);
    assert!(!inactive_src.playing);
    assert_eq!(inactive_src.time, 0.0);

    let muted_src = source(&scene, muted);
    assert!(muted_src.started);
    assert!(muted_src.playing);
    assert_eq!(muted_src.time, 0.0);

    let empty_src = source(&scene, empty);
    assert!(!empty_src.playing);
    assert_eq!(empty_src.time, 0.0);
}

#[test]
fn scene_transport_commands_use_audio_engine_trait() {
    let events = Rc::new(RefCell::new(Vec::new()));
    let backend = RecordingBackend {
        events: events.clone(),
        inner: NullAudioEngine::new(),
    };
    let mut scene = Scene::new("transport");
    let entity = scene.create_game_object("Voice");
    let clip = AudioClip::from_mono(
        "ramp",
        8_000,
        vec![0.0, 0.25, 0.5, 0.75, 1.0, 0.75, 0.5, 0.25],
    );
    scene
        .get_mut(entity)
        .unwrap()
        .add(AudioSource::new(clip).with_play_on_awake(false));

    let mut engine = SceneAudioEngine::new(8_000, 1).with_backend(backend);

    // First mix marks the source started without playing because play_on_awake is false.
    assert_eq!(engine.mix(&mut scene, 4.0 / 8_000.0), 4);
    assert_samples(&engine.take_buffer(), &[0.0; 4]);
    let src = source(&scene, entity);
    assert!(src.started);
    assert!(!src.playing);
    assert_eq!(src.time, 0.0);

    assert!(engine.play(&mut scene, entity));
    let src = source(&scene, entity);
    assert!(src.playing);
    assert_eq!(src.time, 0.0);
    assert_eq!(engine.mix(&mut scene, 2.0 / 8_000.0), 2);
    assert_samples(&engine.take_buffer(), &[0.0, 0.25]);
    let src = source(&scene, entity);
    assert!(approx(src.time, 2.0 / 8_000.0));

    assert!(engine.pause(&mut scene, entity));
    let paused_time = source(&scene, entity).time;
    let src = source(&scene, entity);
    assert!(!src.playing);
    assert!(approx(paused_time, 2.0 / 8_000.0));
    assert_eq!(engine.mix(&mut scene, 2.0 / 8_000.0), 2);
    assert_samples(&engine.take_buffer(), &[0.0, 0.0]);
    let src = source(&scene, entity);
    assert!(!src.playing);
    assert!(approx(src.time, paused_time), "pause keeps the cursor");

    assert!(engine.play(&mut scene, entity));
    assert_eq!(engine.mix(&mut scene, 2.0 / 8_000.0), 2);
    assert_samples(&engine.take_buffer(), &[0.5, 0.75]);
    let src = source(&scene, entity);
    assert!(approx(src.time, 4.0 / 8_000.0));

    assert!(engine.set_volume(&mut scene, entity, 0.5));
    assert_eq!(source(&scene, entity).volume, 0.5);
    assert_eq!(engine.mix(&mut scene, 1.0 / 8_000.0), 1);
    assert_samples(&engine.take_buffer(), &[0.5]);

    assert!(engine.set_pitch(&mut scene, entity, 2.0));
    assert_eq!(source(&scene, entity).pitch, 2.0);
    assert_eq!(engine.mix(&mut scene, 1.0 / 8_000.0), 1);
    assert_samples(&engine.take_buffer(), &[0.375]);
    let src = source(&scene, entity);
    assert!(approx(src.time, 7.0 / 8_000.0));

    assert!(engine.stop(&mut scene, entity));
    let src = source(&scene, entity);
    assert!(!src.playing);
    assert_eq!(src.time, 0.0);
    assert!(engine.play(&mut scene, entity));
    let src = source(&scene, entity);
    assert!(src.playing);
    assert_eq!(src.time, 0.0);
    assert_eq!(engine.mix(&mut scene, 1.0 / 8_000.0), 1);
    assert_samples(&engine.take_buffer(), &[0.0]);
    let src = source(&scene, entity);
    assert!(approx(src.time, 2.0 / 8_000.0));

    // Core setters sanitize values that are written back to the scene component.
    assert!(engine.set_volume(&mut scene, entity, 99.0));
    assert_eq!(source(&scene, entity).volume, 8.0);
    assert!(engine.set_volume(&mut scene, entity, f32::NAN));
    assert_eq!(source(&scene, entity).volume, 0.0);
    assert!(engine.set_pitch(&mut scene, entity, 0.0));
    assert_eq!(source(&scene, entity).pitch, 1.0);

    // Missing entities and objects without an AudioSource are rejected without commands.
    assert!(!engine.play(&mut scene, 999));
    let plain = scene.create_game_object("Plain");
    assert!(!engine.play(&mut scene, plain));
    assert!(!engine.pause(&mut scene, plain));
    assert!(!engine.stop(&mut scene, plain));
    assert!(!engine.set_volume(&mut scene, plain, 1.0));
    assert!(!engine.set_pitch(&mut scene, plain, 1.0));

    let recorded = events.borrow();
    let count = |needle: &str| recorded.iter().filter(|event| *event == needle).count();
    assert_eq!(count("play"), 3);
    assert_eq!(count("pause"), 1);
    assert_eq!(count("stop"), 1);
    assert_eq!(count("volume:0.5"), 1);
    assert_eq!(count("volume:99"), 1);
    assert_eq!(count("pitch:2"), 1);
    assert_eq!(count("pitch:0"), 1);
    assert_eq!(
        recorded
            .iter()
            .filter(|event| event.starts_with("update:"))
            .count(),
        7
    );
}

#[test]
fn scene_non_looping_source_finishes_and_restarts() {
    let mut scene = Scene::new("finish");
    let entity = scene.create_game_object("Voice");
    scene
        .get_mut(entity)
        .unwrap()
        .add(AudioSource::new(AudioClip::from_mono(
            "short",
            8_000,
            vec![0.25, 0.25, 0.25, 0.25],
        )));

    let mut engine = SceneAudioEngine::new(8_000, 1);
    assert_eq!(engine.mix(&mut scene, 2.0 / 8_000.0), 2);
    assert_samples(&engine.take_buffer(), &[0.25, 0.25]);
    let src = source(&scene, entity);
    assert!(src.playing);
    assert!(approx(src.time, 2.0 / 8_000.0));

    // Two remaining frames play, then the source stops and resets its cursor.
    assert_eq!(engine.mix(&mut scene, 4.0 / 8_000.0), 4);
    assert_samples(&engine.take_buffer(), &[0.25, 0.25, 0.0, 0.0]);
    let src = source(&scene, entity);
    assert!(!src.playing);
    assert_eq!(src.time, 0.0);

    assert_eq!(engine.mix(&mut scene, 2.0 / 8_000.0), 2);
    assert_samples(&engine.take_buffer(), &[0.0, 0.0]);
    assert!(engine.play(&mut scene, entity));
    assert_eq!(engine.mix(&mut scene, 1.0 / 8_000.0), 1);
    assert_samples(&engine.take_buffer(), &[0.25]);
}

#[test]
fn scene_clip_cache_refreshes_when_clip_changes() {
    let mut scene = Scene::new("cache");
    let entity = scene.create_game_object("Voice");
    scene
        .get_mut(entity)
        .unwrap()
        .add(AudioSource::new(AudioClip::from_mono("a", 8_000, vec![0.25; 4])).with_looping(true));

    let mut engine = SceneAudioEngine::new(8_000, 1);
    assert_eq!(engine.mix(&mut scene, 4.0 / 8_000.0), 4);
    assert_samples(&engine.take_buffer(), &[0.25; 4]);

    // Replacing the clip gives a new sample buffer, so the cache refreshes automatically.
    {
        let src = source_mut(&mut scene, entity);
        src.clip = Some(AudioClip::from_mono("b", 8_000, vec![0.5; 4]));
    }
    assert_eq!(engine.mix(&mut scene, 4.0 / 8_000.0), 4);
    assert_samples(&engine.take_buffer(), &[0.5; 4]);

    // Editing samples outside the probe positions keeps the identity, so the cached clip stays
    // in use until refresh_clip is called.
    edit_clip(&mut scene, entity, |clip| clip.samples[1] = 0.75);
    assert_eq!(engine.mix(&mut scene, 4.0 / 8_000.0), 4);
    assert_samples(&engine.take_buffer(), &[0.5; 4]);
    assert!(engine.refresh_clip(entity));
    assert_eq!(engine.mix(&mut scene, 4.0 / 8_000.0), 4);
    assert_samples(&engine.take_buffer(), &[0.5, 0.75, 0.5, 0.5]);

    // A second in-place edit uses the global refresh path.
    edit_clip(&mut scene, entity, |clip| clip.samples[1] = 0.25);
    assert_eq!(engine.mix(&mut scene, 4.0 / 8_000.0), 4);
    assert_samples(&engine.take_buffer(), &[0.5, 0.75, 0.5, 0.5]);
    engine.refresh_clips();
    assert_eq!(engine.mix(&mut scene, 4.0 / 8_000.0), 4);
    assert_samples(&engine.take_buffer(), &[0.5, 0.25, 0.5, 0.5]);
    assert!(!engine.refresh_clip(999));

    // Transport commands pick up the refreshed clip too.
    edit_clip(&mut scene, entity, |clip| clip.samples[1] = 0.125);
    assert!(engine.stop(&mut scene, entity));
    assert!(engine.refresh_clip(entity));
    assert!(engine.play(&mut scene, entity));
    assert_eq!(engine.mix(&mut scene, 4.0 / 8_000.0), 4);
    assert_samples(&engine.take_buffer(), &[0.5, 0.125, 0.5, 0.5]);

    {
        let src = source_mut(&mut scene, entity);
        src.clip = None;
    }
    assert_eq!(engine.mix(&mut scene, 2.0 / 8_000.0), 2);
    assert_samples(&engine.take_buffer(), &[0.0, 0.0]);
    let src = source(&scene, entity);
    assert!(!src.playing, "a source with no clip stops when mixed");
    assert!(
        !engine.refresh_clip(entity),
        "pruning drops the cached clip"
    );
}

#[test]
fn scene_clip_cache_tracks_buffer_and_format_changes() {
    let mut scene = Scene::new("cache-key");
    let entity = scene.create_game_object("Voice");
    scene
        .get_mut(entity)
        .unwrap()
        .add(AudioSource::new(AudioClip::from_mono("a", 8_000, vec![0.25; 4])).with_looping(true));

    let mut engine = SceneAudioEngine::new(8_000, 1);
    assert_eq!(engine.mix(&mut scene, 4.0 / 8_000.0), 4);
    assert_samples(&engine.take_buffer(), &[0.25; 4]);

    // A new sample buffer of the same length changes the buffer identity.
    edit_clip(&mut scene, entity, |clip| clip.samples = vec![0.5; 4]);
    assert_eq!(engine.mix(&mut scene, 4.0 / 8_000.0), 4);
    assert_samples(&engine.take_buffer(), &[0.5; 4]);

    // Growing the buffer changes the sample count.
    edit_clip(&mut scene, entity, |clip| {
        clip.samples.extend_from_slice(&[0.75, 0.75]);
    });
    assert_eq!(engine.mix(&mut scene, 6.0 / 8_000.0), 6);
    assert_samples(&engine.take_buffer(), &[0.5, 0.5, 0.5, 0.5, 0.75, 0.75]);

    // Replacing the samples updates the cache; sample-rate and channel edits refresh it too.
    edit_clip(&mut scene, entity, |clip| {
        clip.samples = vec![0.1, 0.2, 0.3, 0.4];
    });
    assert_eq!(engine.mix(&mut scene, 4.0 / 8_000.0), 4);
    assert_samples(&engine.take_buffer(), &[0.1, 0.2, 0.3, 0.4]);
    edit_clip(&mut scene, entity, |clip| clip.sample_rate = 16_000);
    assert_eq!(engine.mix(&mut scene, 4.0 / 8_000.0), 4);
    assert_samples(&engine.take_buffer(), &[0.1, 0.3, 0.1, 0.3]);
    edit_clip(&mut scene, entity, |clip| clip.sample_rate = 8_000);
    assert_eq!(engine.mix(&mut scene, 4.0 / 8_000.0), 4);
    assert_samples(&engine.take_buffer(), &[0.1, 0.2, 0.3, 0.4]);
    edit_clip(&mut scene, entity, |clip| clip.channels = 2);
    assert_eq!(engine.mix(&mut scene, 4.0 / 8_000.0), 4);
    assert_samples(&engine.take_buffer(), &[0.15, 0.35, 0.15, 0.35]);
}

#[test]
fn scene_clip_cache_handles_cleared_and_replaced_buffers() {
    let mut scene = Scene::new("cache-reuse");
    let entity = scene.create_game_object("Voice");
    scene
        .get_mut(entity)
        .unwrap()
        .add(AudioSource::new(AudioClip::from_mono("a", 8_000, vec![0.5; 4])).with_looping(true));

    let mut engine = SceneAudioEngine::new(8_000, 1);
    assert_eq!(engine.mix(&mut scene, 4.0 / 8_000.0), 4);
    assert_samples(&engine.take_buffer(), &[0.5; 4]);

    // Clearing and replacing a clip between mixes can let the allocator reuse the same sample
    // buffer address; the sample probe still detects the new content.
    for step in 1..=16 {
        let value = step as f32 * 0.05;
        {
            let src = source_mut(&mut scene, entity);
            let _ = src.clip.take();
            src.clip = Some(AudioClip::from_mono("replaced", 8_000, vec![value; 4]));
        }
        assert_eq!(engine.mix(&mut scene, 4.0 / 8_000.0), 4);
        assert_samples(&engine.take_buffer(), &[value; 4]);
    }
}

#[test]
fn scene_offline_render_uses_core_clip_and_wav() {
    let mut scene = Scene::new("offline");
    let entity = scene.create_game_object("Voice");
    let mut voice = AudioSource::new(AudioClip::from_mono("tone", 8_000, vec![0.5; 8]));
    voice.started = true;
    voice.playing = true;
    voice.time = 3.0 / 8_000.0;
    scene.get_mut(entity).unwrap().add(voice);

    let engine = SceneAudioEngine::new(8_000, 1);
    let clip = engine.render_to_buffer(&scene, 4.0 / 8_000.0).unwrap();
    assert_eq!(clip.sample_rate, 8_000);
    assert_eq!(clip.channels, 1);
    assert_eq!(clip.frames(), 4);
    assert_samples(&clip.samples, &[0.5; 4]);

    let again = engine.render_to_buffer(&scene, 4.0 / 8_000.0).unwrap();
    assert_eq!(
        clip.samples, again.samples,
        "offline render is deterministic"
    );

    // Scene runtime state is untouched by offline rendering.
    let src = source(&scene, entity);
    assert!(src.started);
    assert!(src.playing);
    assert!(approx(src.time, 3.0 / 8_000.0));

    let wav = engine.render_to_wav_bytes(&scene, 4.0 / 8_000.0).unwrap();
    let decoded = CoreAudioClip::from_wav_bytes(&wav).unwrap();
    assert_eq!(decoded.sample_rate, 8_000);
    assert_eq!(decoded.channels, 1);
    assert_eq!(decoded.frames(), 4);
    assert!(decoded.samples.iter().all(|sample| approx(*sample, 0.5)));

    let dir = std::env::temp_dir().join(format!("runity_scene_audio_test_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("scene.wav");
    engine.render_to_wav(&scene, 4.0 / 8_000.0, &path).unwrap();
    let loaded = CoreAudioClip::load_wav(&path).unwrap();
    assert_eq!(loaded.frames(), 4);
    let _ = std::fs::remove_dir_all(&dir);

    assert!(engine.render_to_buffer(&scene, 0.0).is_err());
    assert!(engine.render_to_buffer(&scene, f32::NAN).is_err());
    assert!(engine.render_to_wav_bytes(&scene, -1.0).is_err());
}

#[test]
fn engine_core_backend_plays_scene_sources() {
    // The default built-in backend fills `audio`, not the core bridge buffer.
    let mut builtin = Engine::new();
    assert_eq!(builtin.audio_backend, SceneAudioBackend::Builtin);
    let builtin_speaker = builtin.scene.create_game_object("Builtin");
    builtin.scene.get_mut(builtin_speaker).unwrap().add(
        AudioSource::new(AudioClip::from_mono("builtin", 8_000, vec![0.25; 8])).with_looping(true),
    );
    builtin.update(0.01);
    assert!(builtin.audio.buffered_frames() > 0);
    assert!(builtin
        .audio
        .take_buffer()
        .iter()
        .any(|sample| *sample != 0.0));
    assert!(builtin.scene_audio.take_buffer().is_empty());

    // Core backend fills `scene_audio`; the built-in buffer stays empty.
    let mut engine = Engine::new();
    engine.scene_audio = SceneAudioEngine::new(8_000, 1);
    engine.audio_backend = SceneAudioBackend::Core;
    let speaker = engine.scene.create_game_object("Core");
    engine
        .scene
        .get_mut(speaker)
        .unwrap()
        .add(AudioSource::new(AudioClip::from_mono(
            "core",
            8_000,
            vec![0.0, 0.5, 0.5, 0.0],
        )));
    engine.update(0.0005);
    assert_eq!(engine.scene_audio.take_buffer(), vec![0.0, 0.5, 0.5, 0.0]);
    assert!(engine.audio.take_buffer().is_empty());
    let src = source(&engine.scene, speaker);
    assert!(!src.playing);
    assert_eq!(src.time, 0.0);

    // Core transport commands work through the engine's scene and bridge.
    let loop_speaker = engine.scene.create_game_object("Loop");
    engine.scene.get_mut(loop_speaker).unwrap().add(
        AudioSource::new(AudioClip::from_mono("loop", 8_000, vec![0.25; 4]))
            .with_looping(true)
            .with_play_on_awake(false),
    );
    assert!(engine.scene_audio.play(&mut engine.scene, loop_speaker));
    engine.update(0.00025);
    assert_eq!(engine.scene_audio.take_buffer(), vec![0.25, 0.25]);
    let time_after_play = source(&engine.scene, loop_speaker).time;
    assert!(approx(time_after_play, 2.0 / 8_000.0));
    assert!(engine.scene_audio.pause(&mut engine.scene, loop_speaker));
    engine.update(0.00025);
    assert_eq!(engine.scene_audio.take_buffer(), vec![0.0, 0.0]);
    let src = source(&engine.scene, loop_speaker);
    assert!(!src.playing);
    assert!(approx(src.time, time_after_play));

    // Switching backends keeps the scene cursor: the built-in engine continues from it.
    engine.audio_backend = SceneAudioBackend::Builtin;
    engine.audio = AudioEngine::new(8_000);
    assert!(engine.scene_audio.play(&mut engine.scene, loop_speaker));
    engine.update(0.00025);
    let src = source(&engine.scene, loop_speaker);
    assert!(src.playing);
    assert!(
        src.time < 1e-5,
        "built-in engine wraps the looped cursor near zero: {}",
        src.time
    );
    assert_eq!(engine.audio.buffered_frames(), 2);
    assert_samples(&engine.audio.take_buffer(), &[0.25; 4]);
    assert!(engine.scene_audio.take_buffer().is_empty());
}

#[test]
fn ecs_audio_commands_control_scene_source_with_builtin_backend() {
    let mut engine = Engine::new();
    engine.audio = AudioEngine::new(8_000).with_channels(1);
    let speaker = engine.scene.create_game_object("Speaker");
    engine.scene.get_mut(speaker).unwrap().add(
        AudioSource::new(AudioClip::from_mono("tone", 8_000, vec![0.5; 32]))
            .with_looping(true)
            .with_play_on_awake(false),
    );
    let linked = engine.ecs.spawn();
    assert!(engine.link_ecs_entity(linked, speaker));

    let step = Rc::new(Cell::new(0u32));
    let step_system = Rc::clone(&step);
    engine
        .ecs
        .add_named_system(STAGE_UPDATE, "control_audio", move |world| {
            let Some(commands) = world.resource_mut::<AudioCommands>() else {
                return;
            };
            match step_system.get() {
                0 => {
                    commands.play(linked);
                    commands.set_volume(linked, 0.5);
                    commands.set_pitch(linked, 1.5);
                    assert_eq!(commands.len(), 3);
                }
                1 => {
                    commands.pause(linked);
                    assert_eq!(commands.len(), 1);
                }
                2 => commands.play(linked),
                3 => {
                    commands.set_volume(linked, f32::NAN);
                    commands.set_pitch(linked, 0.0);
                }
                4 => commands.stop(linked),
                _ => {}
            }
        });

    // Play, volume and pitch apply before the mix.
    engine.update(4.0 / 8_000.0);
    assert_samples(&engine.audio.take_buffer(), &[0.25; 4]);
    let src = source(&engine.scene, speaker);
    assert!(src.playing);
    assert!(src.started);
    assert_eq!(src.volume, 0.5);
    assert_eq!(src.pitch, 1.5);
    assert!(approx(src.time, 6.0 / 8_000.0));
    assert!(engine.ecs.resource::<AudioCommands>().unwrap().is_empty());

    // Pause keeps the cursor and silences the next mix.
    step.set(1);
    engine.update(4.0 / 8_000.0);
    assert_samples(&engine.audio.take_buffer(), &[0.0; 4]);
    let src = source(&engine.scene, speaker);
    assert!(!src.playing);
    assert!(approx(src.time, 6.0 / 8_000.0));

    // Play resumes from the paused cursor.
    step.set(2);
    engine.update(4.0 / 8_000.0);
    assert_samples(&engine.audio.take_buffer(), &[0.25; 4]);
    let src = source(&engine.scene, speaker);
    assert!(src.playing);
    assert!(approx(src.time, 12.0 / 8_000.0));

    // Volume and pitch are sanitized like the built-in mixer.
    step.set(3);
    engine.update(4.0 / 8_000.0);
    assert_samples(&engine.audio.take_buffer(), &[0.0; 4]);
    let src = source(&engine.scene, speaker);
    assert_eq!(src.volume, 0.0);
    assert_eq!(src.pitch, 1.0);
    assert!(approx(src.time, 16.0 / 8_000.0));

    // Stop rewinds to zero and silences the source.
    step.set(4);
    engine.update(4.0 / 8_000.0);
    assert_samples(&engine.audio.take_buffer(), &[0.0; 4]);
    let src = source(&engine.scene, speaker);
    assert!(!src.playing);
    assert!(src.started);
    assert_eq!(src.time, 0.0);
}

#[test]
fn ecs_audio_commands_route_through_active_backend() {
    let mut engine = Engine::new();
    engine.scene_audio = SceneAudioEngine::new(8_000, 1);
    engine.audio_backend = SceneAudioBackend::Core;
    engine.audio = AudioEngine::new(8_000).with_channels(1);
    let speaker = engine.scene.create_game_object("Speaker");
    engine.scene.get_mut(speaker).unwrap().add(
        AudioSource::new(AudioClip::from_mono("tone", 8_000, vec![0.5; 32]))
            .with_looping(true)
            .with_play_on_awake(false),
    );
    let linked = engine.ecs.spawn();
    assert!(engine.link_ecs_entity(linked, speaker));

    let phase = Rc::new(Cell::new(0u32));
    let phase_system = Rc::clone(&phase);
    engine
        .ecs
        .add_named_system(STAGE_UPDATE, "control_audio", move |world| {
            let Some(commands) = world.resource_mut::<AudioCommands>() else {
                return;
            };
            match phase_system.get() {
                0 => {
                    commands.play(linked);
                    commands.set_volume(linked, 99.0);
                    commands.set_pitch(linked, 0.0);
                    assert_eq!(commands.len(), 3);
                }
                1 => commands.pause(linked),
                2 => commands.set_volume(linked, 0.25),
                3 => commands.play(linked),
                4 => commands.stop(linked),
                _ => {}
            }
        });

    // The core bridge sends play, volume and pitch through its backend before the mix.
    engine.update(4.0 / 8_000.0);
    assert_samples(&engine.scene_audio.take_buffer(), &[1.0; 4]);
    assert_eq!(engine.scene_audio.backend().play_calls(), 1);
    let src = source(&engine.scene, speaker);
    assert!(src.playing);
    assert_eq!(src.volume, 8.0);
    assert_eq!(src.pitch, 1.0);
    assert!(approx(src.time, 4.0 / 8_000.0));

    // Core pause keeps the scene cursor.
    phase.set(1);
    engine.update(4.0 / 8_000.0);
    assert_samples(&engine.scene_audio.take_buffer(), &[0.0; 4]);
    assert_eq!(engine.scene_audio.backend().pause_calls(), 1);
    let src = source(&engine.scene, speaker);
    assert!(!src.playing);
    assert!(approx(src.time, 4.0 / 8_000.0));

    // Switching to the built-in backend routes later commands away from the core bridge.
    engine.audio_backend = SceneAudioBackend::Builtin;
    phase.set(2);
    engine.update(4.0 / 8_000.0);
    assert!(engine.scene_audio.take_buffer().is_empty());
    assert_samples(&engine.audio.take_buffer(), &[0.0; 4]);
    assert_eq!(engine.scene_audio.backend().play_calls(), 1);
    assert_eq!(engine.scene_audio.backend().pause_calls(), 1);
    assert_eq!(engine.scene_audio.backend().stop_calls(), 0);
    let src = source(&engine.scene, speaker);
    assert_eq!(src.volume, 0.25);
    assert!(!src.playing);
    assert!(approx(src.time, 4.0 / 8_000.0));

    // Built-in play resumes the paused scene cursor and renders through the built-in engine.
    phase.set(3);
    engine.update(4.0 / 8_000.0);
    assert!(engine.scene_audio.take_buffer().is_empty());
    assert_samples(&engine.audio.take_buffer(), &[0.125; 4]);
    assert_eq!(engine.scene_audio.backend().play_calls(), 1);
    assert_eq!(engine.scene_audio.backend().pause_calls(), 1);
    assert_eq!(engine.scene_audio.backend().stop_calls(), 0);
    let src = source(&engine.scene, speaker);
    assert!(src.playing);
    assert!(approx(src.time, 8.0 / 8_000.0));

    // Switching back to the core backend routes stop through the core bridge backend.
    engine.audio_backend = SceneAudioBackend::Core;
    phase.set(4);
    engine.update(4.0 / 8_000.0);
    assert_eq!(engine.scene_audio.backend().stop_calls(), 1);
    assert_samples(&engine.scene_audio.take_buffer(), &[0.0; 4]);
    let src = source(&engine.scene, speaker);
    assert!(!src.playing);
    assert_eq!(src.time, 0.0);
}

#[test]
fn ecs_audio_commands_apply_in_each_stage_and_ignore_invalid_targets() {
    let mut engine = Engine::new();
    engine.time.fixed_delta_time = 4.0 / 8_000.0;
    engine.audio = AudioEngine::new(8_000).with_channels(1);
    let speaker = engine.scene.create_game_object("Speaker");
    let ramp: Vec<f32> = (0..32).map(|frame| frame as f32 * 0.02).collect();
    engine.scene.get_mut(speaker).unwrap().add(
        AudioSource::new(AudioClip::from_mono("ramp", 8_000, ramp))
            .with_looping(true)
            .with_play_on_awake(false),
    );
    let linked = engine.ecs.spawn();
    assert!(engine.link_ecs_entity(linked, speaker));
    let plain = engine.ecs.spawn();
    let plain_scene = engine.scene.create_game_object("Plain");
    let plain_linked = engine.ecs.spawn();
    assert!(engine.link_ecs_entity(plain_linked, plain_scene));

    let init_done = Rc::new(Cell::new(false));
    let init_flag = Rc::clone(&init_done);
    engine
        .ecs
        .add_named_system(STAGE_INIT, "init_audio", move |world| {
            if init_flag.replace(true) {
                return;
            }
            let Some(commands) = world.resource_mut::<AudioCommands>() else {
                return;
            };
            commands.play(linked);
            commands.set_volume(linked, 0.5);
            commands.play(EcsEntity::new(999, 1));
            commands.set_volume(plain, 0.25);
            commands.pause(plain_linked);
        });

    let fixed_done = Rc::new(Cell::new(false));
    let fixed_flag = Rc::clone(&fixed_done);
    engine
        .ecs
        .add_named_system(STAGE_FIXED_UPDATE, "fixed_audio", move |world| {
            if fixed_flag.replace(true) {
                return;
            }
            if let Some(commands) = world.resource_mut::<AudioCommands>() {
                commands.set_pitch(linked, 2.0);
            }
        });

    let stop_late = Rc::new(Cell::new(false));
    let stop_late_system = Rc::clone(&stop_late);
    let late_done = Rc::new(Cell::new(false));
    let late_flag = Rc::clone(&late_done);
    engine
        .ecs
        .add_named_system(STAGE_LATE_UPDATE, "late_audio", move |world| {
            if !stop_late_system.get() || late_flag.replace(true) {
                return;
            }
            if let Some(commands) = world.resource_mut::<AudioCommands>() {
                commands.stop(linked);
            }
        });

    // Init play/volume and FixedUpdate pitch apply before the mix. With pitch 2 the ramp plays
    // frames 0, 2, 4 and 6 at volume 0.5.
    engine.update(4.0 / 8_000.0);
    assert_samples(&engine.audio.take_buffer(), &[0.0, 0.02, 0.04, 0.06]);
    let src = source(&engine.scene, speaker);
    assert!(src.playing);
    assert_eq!(src.volume, 0.5);
    assert_eq!(src.pitch, 2.0);
    assert!(approx(src.time, 8.0 / 8_000.0));
    assert!(engine.ecs.resource::<AudioCommands>().unwrap().is_empty());
    assert!(init_done.get() && fixed_done.get());
    assert!(!late_done.get());

    // The LateUpdate stop applies after the mix: this frame still plays frames 8, 10, 12, 14,
    // then the source rewinds and stops.
    stop_late.set(true);
    engine.update(4.0 / 8_000.0);
    assert_samples(&engine.audio.take_buffer(), &[0.08, 0.10, 0.12, 0.14]);
    let src = source(&engine.scene, speaker);
    assert!(!src.playing);
    assert_eq!(src.time, 0.0);
    assert_eq!(src.volume, 0.5);
    assert_eq!(src.pitch, 2.0);
    assert!(late_done.get());

    // The next frame has no new commands and stays silent after the late stop.
    engine.update(4.0 / 8_000.0);
    assert_samples(&engine.audio.take_buffer(), &[0.0; 4]);

    // Clearing the ECS removes the resource; the next update restores it.
    engine.ecs.clear();
    assert!(engine.ecs.resource::<AudioCommands>().is_none());
    engine.update(4.0 / 8_000.0);
    assert!(engine.ecs.resource::<AudioCommands>().is_some());
}

#[test]
fn ecs_audio_commands_can_target_object_spawned_in_same_stage() {
    let mut engine = Engine::new();
    engine.audio = AudioEngine::new(8_000).with_channels(1);
    let spawned = engine.ecs.spawn();
    let queued = Rc::new(Cell::new(false));
    let queued_flag = Rc::clone(&queued);
    engine
        .ecs
        .add_named_system(STAGE_UPDATE, "spawn_and_play", move |world| {
            if queued_flag.replace(true) {
                return;
            }
            {
                let Some(commands) = world.resource_mut::<SceneCommands>() else {
                    return;
                };
                commands.spawn(spawned, "SpawnedSpeaker", |engine, entity| {
                    engine.scene.get_mut(entity).unwrap().add(
                        AudioSource::new(AudioClip::from_mono("spawned", 8_000, vec![0.5; 32]))
                            .with_looping(true)
                            .with_play_on_awake(false),
                    );
                });
            }
            if let Some(commands) = world.resource_mut::<AudioCommands>() {
                commands.play(spawned);
                commands.set_volume(spawned, 0.5);
            }
        });

    // SceneCommands links the new object before AudioCommands runs in the same stage.
    engine.update(4.0 / 8_000.0);
    assert_samples(&engine.audio.take_buffer(), &[0.25; 4]);
    let scene_entity = engine
        .ecs_scene_entity(spawned)
        .expect("spawn command links the new scene object");
    let src = source(&engine.scene, scene_entity);
    assert!(src.playing);
    assert_eq!(src.volume, 0.5);
    assert!(approx(src.time, 4.0 / 8_000.0));
    assert!(queued.get());
}

#[test]
fn builtin_audio_engine_scene_transport_methods() {
    let mut scene = Scene::new("builtin-transport");
    let entity = scene.create_game_object("Voice");
    scene.get_mut(entity).unwrap().add(
        AudioSource::new(AudioClip::from_mono("tone", 8_000, vec![0.5; 32]))
            .with_looping(true)
            .with_play_on_awake(false),
    );
    let plain = scene.create_game_object("Plain");
    let mut engine = AudioEngine::new(8_000).with_channels(1);

    // First mix marks the source started without playing because play_on_awake is false.
    assert_eq!(engine.mix(&mut scene, 4.0 / 8_000.0), 4);
    assert_samples(&engine.take_buffer(), &[0.0; 4]);
    assert!(!source(&scene, entity).playing);

    // Invalid cursors sanitize to zero on play and pause.
    source_mut(&mut scene, entity).time = f32::NAN;
    assert!(engine.play(&mut scene, entity));
    assert_eq!(source(&scene, entity).time, 0.0);
    assert_eq!(engine.mix(&mut scene, 4.0 / 8_000.0), 4);
    assert_samples(&engine.take_buffer(), &[0.5; 4]);
    let cursor = source(&scene, entity).time;
    assert!(approx(cursor, 4.0 / 8_000.0));

    assert!(engine.pause(&mut scene, entity));
    let src = source(&scene, entity);
    assert!(!src.playing);
    assert!(approx(src.time, cursor));
    assert_eq!(engine.mix(&mut scene, 4.0 / 8_000.0), 4);
    assert_samples(&engine.take_buffer(), &[0.0; 4]);
    assert!(approx(source(&scene, entity).time, cursor));

    // Play resumes a paused source from its cursor.
    assert!(engine.play(&mut scene, entity));
    assert_eq!(engine.mix(&mut scene, 4.0 / 8_000.0), 4);
    assert_samples(&engine.take_buffer(), &[0.5; 4]);
    assert!(approx(source(&scene, entity).time, 8.0 / 8_000.0));

    // Volume and pitch sanitize like rendering.
    assert!(engine.set_volume(&mut scene, entity, 99.0));
    assert_eq!(source(&scene, entity).volume, 8.0);
    assert!(engine.set_volume(&mut scene, entity, f32::NAN));
    assert_eq!(source(&scene, entity).volume, 0.0);
    assert!(engine.set_pitch(&mut scene, entity, 0.0));
    assert_eq!(source(&scene, entity).pitch, 1.0);
    assert!(engine.set_pitch(&mut scene, entity, 0.001));
    assert_eq!(source(&scene, entity).pitch, 0.01);
    assert!(engine.set_pitch(&mut scene, entity, 99.0));
    assert_eq!(source(&scene, entity).pitch, 16.0);

    assert!(engine.stop(&mut scene, entity));
    let src = source(&scene, entity);
    assert!(!src.playing);
    assert_eq!(src.time, 0.0);

    source_mut(&mut scene, entity).time = -1.0;
    assert!(engine.play(&mut scene, entity));
    assert_eq!(source(&scene, entity).time, 0.0);
    source_mut(&mut scene, entity).time = f32::NAN;
    assert!(engine.pause(&mut scene, entity));
    assert_eq!(source(&scene, entity).time, 0.0);

    // Missing entities and objects without an AudioSource are rejected.
    assert!(!engine.play(&mut scene, 999));
    assert!(!engine.pause(&mut scene, 999));
    assert!(!engine.stop(&mut scene, 999));
    assert!(!engine.set_volume(&mut scene, 999, 1.0));
    assert!(!engine.set_pitch(&mut scene, 999, 1.0));
    assert!(!engine.play(&mut scene, plain));
    assert!(!engine.pause(&mut scene, plain));
    assert!(!engine.stop(&mut scene, plain));
    assert!(!engine.set_volume(&mut scene, plain, 1.0));
    assert!(!engine.set_pitch(&mut scene, plain, 1.0));
}

#[test]
fn scene_core_mix_applies_spatial_fields_and_listener() {
    let mut scene = Scene::new("core-spatial");
    let listener = scene.create_game_object("Listener");
    scene.get_mut(listener).unwrap().add(AudioListener::new());
    let speaker = scene.create_game_object("Speaker");
    scene.set_position(speaker, Vec3::new(6.0, 0.0, 0.0));
    scene.get_mut(speaker).unwrap().add(
        AudioSource::new(AudioClip::from_mono("tone", 8_000, vec![0.5; 16]))
            .with_spatial(1.0, 1.0, 11.0)
            .with_looping(true),
    );

    let mut engine = SceneAudioEngine::new(8_000, 2);
    assert_eq!(engine.mix(&mut scene, 2.0 / 8_000.0), 2);
    // Halfway attenuation (0.5) with full right pan: left 0.125, right 0.375.
    assert_samples(&engine.take_buffer(), &[0.125, 0.375, 0.125, 0.375]);
    let src = source(&scene, speaker);
    assert!(src.playing);
    assert!(approx(src.time, 2.0 / 8_000.0));
    assert_eq!(
        src.spatial_blend, 1.0,
        "the bridge keeps scene spatial fields"
    );

    // Rotating the listener 180 degrees around Y swaps left and right.
    scene.set_rotation(listener, Quat::from_euler(Vec3::new(0.0, 180.0, 0.0)));
    assert_eq!(engine.mix(&mut scene, 1.0 / 8_000.0), 1);
    assert_samples(&engine.take_buffer(), &[0.375, 0.125]);

    // Moving the listener onto the source gives full volume and center pan.
    scene.set_position(listener, Vec3::new(6.0, 0.0, 0.0));
    assert_eq!(engine.mix(&mut scene, 1.0 / 8_000.0), 1);
    assert_samples(&engine.take_buffer(), &[0.5, 0.5]);

    // A zero blend stays full volume and centered far from the listener.
    scene.set_position(listener, Vec3::new(0.0, 0.0, 0.0));
    scene.set_position(speaker, Vec3::new(50.0, 0.0, 0.0));
    source_mut(&mut scene, speaker).spatial_blend = 0.0;
    assert_eq!(engine.mix(&mut scene, 1.0 / 8_000.0), 1);
    assert_samples(&engine.take_buffer(), &[0.5, 0.5]);

    // Beyond max_distance the source is silent but its cursor still advances.
    let src = source_mut(&mut scene, speaker);
    src.spatial_blend = 1.0;
    src.min_distance = 1.0;
    src.max_distance = 20.0;
    assert_eq!(engine.mix(&mut scene, 1.0 / 8_000.0), 1);
    assert_samples(&engine.take_buffer(), &[0.0, 0.0]);
    assert!(approx(source(&scene, speaker).time, 6.0 / 8_000.0));
}

#[test]
fn scene_core_spatial_listener_selection_mono_and_offline() {
    let mut scene = Scene::new("core-spatial-selection");
    let speaker = scene.create_game_object("Speaker");
    scene.set_position(speaker, Vec3::new(6.0, 0.0, 0.0));
    scene.get_mut(speaker).unwrap().add(
        AudioSource::new(AudioClip::from_mono("tone", 8_000, vec![0.5; 16]))
            .with_spatial(1.0, 1.0, 11.0)
            .with_looping(true),
    );
    let mut stereo = SceneAudioEngine::new(8_000, 2);

    // Without a listener the spatial source keeps full volume and center pan.
    assert_eq!(stereo.mix(&mut scene, 1.0 / 8_000.0), 1);
    assert_samples(&stereo.take_buffer(), &[0.5, 0.5]);

    // Mono output attenuates by distance without panning.
    let listener = scene.create_game_object("Listener");
    scene.get_mut(listener).unwrap().add(AudioListener::new());
    let mut mono = SceneAudioEngine::new(8_000, 1);
    assert_eq!(mono.mix(&mut scene, 1.0 / 8_000.0), 1);
    assert_samples(&mono.take_buffer(), &[0.25]);

    // Inactive listeners are skipped; the first active listener in walk order wins.
    scene.set_active(listener, false);
    let listener_b = scene.create_game_object("ListenerB");
    scene.set_position(listener_b, Vec3::new(6.0, 0.0, 0.0));
    scene.get_mut(listener_b).unwrap().add(AudioListener::new());
    let listener_c = scene.create_game_object("ListenerC");
    scene.get_mut(listener_c).unwrap().add(AudioListener::new());
    assert_eq!(stereo.mix(&mut scene, 1.0 / 8_000.0), 1);
    assert_samples(&stereo.take_buffer(), &[0.5, 0.5]);

    // Disabling the first active listener lets the next active listener apply at the origin.
    scene.set_active(listener_b, false);
    assert_eq!(stereo.mix(&mut scene, 1.0 / 8_000.0), 1);
    assert_samples(&stereo.take_buffer(), &[0.125, 0.375]);

    // Offline rendering applies listener and spatial fields without touching scene playback state.
    let before = source(&scene, speaker).time;
    let clip = stereo.render_to_buffer(&scene, 1.0 / 8_000.0).unwrap();
    assert_eq!(clip.channels, 2);
    assert_samples(&clip.samples, &[0.125, 0.375]);
    assert!(approx(source(&scene, speaker).time, before));
    assert!(approx(before, 4.0 / 8_000.0));
}

fn parity_scene() -> (Scene, Entity, Entity) {
    let mut scene = Scene::new("parity");
    let inactive = scene.create_game_object("InactiveListener");
    scene.set_position(inactive, Vec3::new(-30.0, 0.0, 0.0));
    scene.get_mut(inactive).unwrap().add(AudioListener::new());
    scene.set_active(inactive, false);
    let listener = scene.create_game_object("Listener");
    scene.set_position(listener, Vec3::new(2.0, 1.0, 0.0));
    scene.set_rotation(listener, Quat::from_euler(Vec3::new(0.0, 90.0, 0.0)));
    scene.get_mut(listener).unwrap().add(AudioListener::new());

    let mono = scene.create_game_object("Mono");
    scene.set_position(mono, Vec3::new(5.0, 1.0, 3.0));
    scene.get_mut(mono).unwrap().add(
        AudioSource::new(AudioClip::from_mono(
            "mono",
            8_000,
            vec![0.4, -0.2, 0.3, 0.1],
        ))
        .with_spatial(0.6, 1.0, 9.0)
        .with_looping(true),
    );

    let stereo = scene.create_game_object("Stereo");
    scene.set_position(stereo, Vec3::new(-4.0, 1.0, 1.0));
    scene.get_mut(stereo).unwrap().add(
        AudioSource::new(AudioClip::new(
            "stereo",
            8_000,
            2,
            vec![0.25, -0.35, 0.15, 0.45, 0.1, -0.2, 0.3, 0.05],
        ))
        .with_volume(0.8)
        .with_spatial(1.0, 0.5, 12.0)
        .with_looping(true),
    );
    (scene, mono, stereo)
}

#[test]
fn scene_core_spatial_mix_matches_builtin_backend() {
    let frames = 6.0 / 8_000.0;
    for channels in [1u16, 2u16] {
        let (mut builtin_scene, builtin_mono, builtin_stereo) = parity_scene();
        let (mut core_scene, core_mono, core_stereo) = parity_scene();
        let mut builtin = AudioEngine::new(8_000).with_channels(channels);
        let mut core = SceneAudioEngine::new(8_000, channels);

        assert_eq!(builtin.mix(&mut builtin_scene, frames), 6);
        assert_eq!(core.mix(&mut core_scene, frames), 6);
        let expected = builtin.take_buffer();
        let actual = core.take_buffer();
        assert_eq!(expected.len(), 6 * channels as usize);
        assert_eq!(actual.len(), expected.len());
        assert!(
            expected.iter().any(|sample| sample.abs() > 1e-3),
            "parity scene produces audible output"
        );
        assert_samples(&actual, &expected);

        for (builtin_entity, core_entity) in
            [(builtin_mono, core_mono), (builtin_stereo, core_stereo)]
        {
            let builtin_src = source(&builtin_scene, builtin_entity);
            let core_src = source(&core_scene, core_entity);
            assert_eq!(builtin_src.playing, core_src.playing);
            assert!(
                approx(builtin_src.time, core_src.time),
                "time mismatch: builtin {} core {}",
                builtin_src.time,
                core_src.time
            );
            assert!(
                approx(core_src.time, 2.0 / 8_000.0),
                "looped cursor wraps: {} / {}",
                core_src.time,
                builtin_src.time
            );
        }
    }
}

#[test]
fn scene_streaming_source_plays_pauses_and_renders_offline() {
    let wav = CoreAudioClip::mono(vec![0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8], 8_000)
        .to_wav_bytes()
        .unwrap();
    let stream = CoreWavStream::from_wav_bytes(&wav).unwrap();
    let mut scene = Scene::new("core-stream");
    let entity = scene.create_game_object("Stream");
    scene
        .get_mut(entity)
        .unwrap()
        .add(AudioSource::from_stream(stream.clone()).with_looping(true));
    assert_eq!(stream.decoded_frames(), 0);

    let mut engine = SceneAudioEngine::new(8_000, 1);
    assert_eq!(engine.mix(&mut scene, 4.0 / 8_000.0), 4);
    assert_samples(&engine.take_buffer(), &[0.1, 0.2, 0.3, 0.4]);
    assert_eq!(stream.decoded_frames(), 4, "only mixed frames decode");
    let src = source(&scene, entity);
    assert!(src.playing);
    assert!(approx(src.time, 4.0 / 8_000.0));

    // Pause keeps the cursor and decodes nothing while paused.
    assert!(engine.pause(&mut scene, entity));
    assert_eq!(engine.mix(&mut scene, 2.0 / 8_000.0), 2);
    assert_samples(&engine.take_buffer(), &[0.0, 0.0]);
    assert_eq!(stream.decoded_frames(), 4);
    assert!(approx(source(&scene, entity).time, 4.0 / 8_000.0));

    // Play resumes from the cursor and loops over the end.
    assert!(engine.play(&mut scene, entity));
    assert_eq!(engine.mix(&mut scene, 6.0 / 8_000.0), 6);
    assert_samples(&engine.take_buffer(), &[0.5, 0.6, 0.7, 0.8, 0.1, 0.2]);
    // The scene cursor round-trips through an f32 time in seconds, so one boundary frame can
    // decode its interpolated neighbor; the work stays proportional to the mixed frames.
    let decoded = stream.decoded_frames();
    assert!((10..=12).contains(&decoded), "decoded {decoded} frames");
    assert!(approx(source(&scene, entity).time, 2.0 / 8_000.0));

    // Offline rendering reads the stream from the start and leaves scene state alone.
    let before = source(&scene, entity).time;
    let rendered = engine.render_to_buffer(&scene, 4.0 / 8_000.0).unwrap();
    assert_samples(&rendered.samples, &[0.1, 0.2, 0.3, 0.4]);
    assert!(approx(source(&scene, entity).time, before));

    // Clip and stream voices sum through the core mixer.
    let clip_entity = scene.create_game_object("Clip");
    scene.get_mut(clip_entity).unwrap().add(
        AudioSource::new(AudioClip::from_mono("clip", 8_000, vec![0.05; 8]))
            .with_looping(true)
            .with_play_on_awake(false),
    );
    assert!(engine.play(&mut scene, clip_entity));
    assert!(engine.stop(&mut scene, entity));
    assert!(engine.play(&mut scene, entity));
    assert_eq!(engine.mix(&mut scene, 2.0 / 8_000.0), 2);
    assert_samples(&engine.take_buffer(), &[0.15, 0.25]);

    // Stop rewinds the stream and play restarts from frame zero.
    assert!(engine.stop(&mut scene, entity));
    assert_eq!(source(&scene, entity).time, 0.0);
    assert!(engine.play(&mut scene, entity));
    assert_eq!(engine.mix(&mut scene, 1.0 / 8_000.0), 1);
    assert_samples(&engine.take_buffer(), &[0.15]);
}

#[test]
fn scene_streaming_source_finishes_and_handles_empty_and_invalid_media() {
    let wav = CoreAudioClip::mono(vec![0.2, 0.4], 8_000)
        .to_wav_bytes()
        .unwrap();
    let stream = CoreWavStream::from_wav_bytes(&wav).unwrap();
    let mut scene = Scene::new("core-stream-finish");
    let entity = scene.create_game_object("Short");
    scene
        .get_mut(entity)
        .unwrap()
        .add(AudioSource::from_stream(stream.clone()));

    let mut engine = SceneAudioEngine::new(8_000, 1);
    assert_eq!(engine.mix(&mut scene, 4.0 / 8_000.0), 4);
    assert_samples(&engine.take_buffer(), &[0.2, 0.4, 0.0, 0.0]);
    let src = source(&scene, entity);
    assert!(!src.playing, "non-looping stream finishes");
    assert_eq!(src.time, 0.0);
    assert_eq!(stream.decoded_frames(), 2);

    // Play restarts a finished stream from frame zero.
    assert!(engine.play(&mut scene, entity));
    assert_eq!(engine.mix(&mut scene, 1.0 / 8_000.0), 1);
    assert_samples(&engine.take_buffer(), &[0.2]);
    assert!(source(&scene, entity).playing);
    assert!(engine.stop(&mut scene, entity));

    // An empty stream stops without decoding.
    let empty_wav = CoreAudioClip::mono(Vec::new(), 8_000)
        .to_wav_bytes()
        .unwrap();
    let empty = CoreWavStream::from_wav_bytes(&empty_wav).unwrap();
    let empty_entity = scene.create_game_object("Empty");
    scene
        .get_mut(empty_entity)
        .unwrap()
        .add(AudioSource::from_stream(empty.clone()));
    assert_eq!(engine.mix(&mut scene, 2.0 / 8_000.0), 2);
    assert_samples(&engine.take_buffer(), &[0.0, 0.0]);
    let src = source(&scene, empty_entity);
    assert!(!src.playing);
    assert_eq!(src.time, 0.0);
    assert_eq!(empty.decoded_frames(), 0);

    // set_stream clears any clip and resets runtime playback state.
    let switch_entity = scene.create_game_object("Switch");
    let mut switched = AudioSource::new(AudioClip::from_mono("clip", 8_000, vec![0.5; 8]));
    switched.play();
    switched.set_stream(Some(stream.clone()));
    assert!(switched.clip.is_none());
    assert!(!switched.playing);
    assert!(!switched.started);
    assert_eq!(switched.time, 0.0);
    assert_eq!(switched.stream.as_ref(), Some(&stream));
    scene.get_mut(switch_entity).unwrap().add(switched);
    assert_eq!(engine.mix(&mut scene, 1.0 / 8_000.0), 1);
    assert_samples(&engine.take_buffer(), &[0.2]);

    let mut resumed = AudioSource::default().with_stream(stream.clone());
    assert!(resumed.stream.is_some());
    assert!(resumed.clip.is_none());
    resumed.resume();
    assert!(resumed.playing);

    // The built-in backend ignores stream-only sources and leaves them silent.
    let mut builtin = AudioEngine::new(8_000).with_channels(1);
    let builtin_entity = scene.create_game_object("BuiltinStream");
    scene
        .get_mut(builtin_entity)
        .unwrap()
        .add(AudioSource::from_stream(stream.clone()).with_looping(true));
    builtin.mix(&mut scene, 2.0 / 8_000.0);
    assert_samples(&builtin.take_buffer(), &[0.0, 0.0]);
    assert!(!source(&scene, builtin_entity).playing);
}

#[test]
fn scene_streaming_source_applies_pitch_and_spatial_mix() {
    let wav = CoreAudioClip::mono(vec![0.1, 0.2, 0.3, 0.4], 8_000)
        .to_wav_bytes()
        .unwrap();
    let stream = CoreWavStream::from_wav_bytes(&wav).unwrap();
    let mut scene = Scene::new("core-stream-spatial");
    let listener = scene.create_game_object("Listener");
    scene.get_mut(listener).unwrap().add(AudioListener::new());
    let entity = scene.create_game_object("Stream");
    scene.set_position(entity, Vec3::new(6.0, 0.0, 0.0));
    scene.get_mut(entity).unwrap().add(
        AudioSource::from_stream(stream.clone())
            .with_pitch(2.0)
            .with_spatial(1.0, 1.0, 11.0)
            .with_looping(true),
    );
    let mut engine = SceneAudioEngine::new(8_000, 2);
    assert_eq!(engine.mix(&mut scene, 2.0 / 8_000.0), 2);
    // Pitch 2 visits frames 0 and 2. Spatial gain: attenuation 0.5, right pan gains 0.25/0.75.
    assert_samples(&engine.take_buffer(), &[0.025, 0.075, 0.075, 0.225]);
}

#[test]
fn streaming_sources_survive_backend_switches() {
    let wav = CoreAudioClip::mono(vec![0.1, 0.2, 0.3, 0.4], 8_000)
        .to_wav_bytes()
        .unwrap();
    let stream = CoreWavStream::from_wav_bytes(&wav).unwrap();
    let mut scene = Scene::new("stream-backend-switch");
    let entity = scene.create_game_object("Stream");
    scene
        .get_mut(entity)
        .unwrap()
        .add(AudioSource::from_stream(stream.clone()).with_looping(true));

    // The built-in backend skips stream-only sources without consuming play_on_awake.
    let mut builtin = AudioEngine::new(8_000).with_channels(1);
    builtin.mix(&mut scene, 2.0 / 8_000.0);
    assert_samples(&builtin.take_buffer(), &[0.0, 0.0]);
    let src = source(&scene, entity);
    assert!(!src.started);
    assert!(!src.playing);
    assert_eq!(src.time, 0.0);

    // Switching to the core bridge still auto-starts and advances the stream.
    let mut core = SceneAudioEngine::new(8_000, 1);
    assert_eq!(core.mix(&mut scene, 2.0 / 8_000.0), 2);
    assert_samples(&core.take_buffer(), &[0.1, 0.2]);
    assert!(source(&scene, entity).playing);
    assert!(approx(source(&scene, entity).time, 2.0 / 8_000.0));

    // Switching back to the built-in backend leaves stream playback state untouched.
    let before = source(&scene, entity).time;
    builtin.mix(&mut scene, 1.0 / 8_000.0);
    assert_samples(&builtin.take_buffer(), &[0.0]);
    let src = source(&scene, entity);
    assert!(src.playing);
    assert!(approx(src.time, before));

    // The core bridge resumes from the saved cursor.
    assert_eq!(core.mix(&mut scene, 2.0 / 8_000.0), 2);
    assert_samples(&core.take_buffer(), &[0.3, 0.4]);
}

#[test]
fn scene_empty_clip_takes_precedence_over_stream() {
    let wav = CoreAudioClip::mono(vec![0.2, 0.4], 8_000)
        .to_wav_bytes()
        .unwrap();
    let stream = CoreWavStream::from_wav_bytes(&wav).unwrap();
    let mut scene = Scene::new("clip-precedence");
    let entity = scene.create_game_object("EmptyClipStream");
    let mut src = AudioSource::from_stream(stream.clone());
    src.clip = Some(AudioClip::new("empty", 8_000, 1, Vec::new()));
    scene.get_mut(entity).unwrap().add(src);

    let mut engine = SceneAudioEngine::new(8_000, 1);
    assert_eq!(engine.mix(&mut scene, 2.0 / 8_000.0), 2);
    assert_samples(&engine.take_buffer(), &[0.0, 0.0]);
    let src = source(&scene, entity);
    assert!(!src.playing);
    assert_eq!(src.time, 0.0);
    assert_eq!(stream.decoded_frames(), 0);

    // Transport commands agree: an empty clip wins over the stream and stays silent.
    assert!(engine.play(&mut scene, entity));
    assert_eq!(engine.mix(&mut scene, 1.0 / 8_000.0), 1);
    assert_samples(&engine.take_buffer(), &[0.0]);
    assert!(!source(&scene, entity).playing);
    assert_eq!(stream.decoded_frames(), 0);
}

#[test]
fn engine_core_backend_streams_scene_wav_sources() {
    let mut engine = Engine::new();
    engine.scene_audio = SceneAudioEngine::new(8_000, 1);
    engine.audio_backend = SceneAudioBackend::Core;
    let wav = CoreAudioClip::mono(vec![0.25, 0.5, 0.25, 0.0], 8_000)
        .to_wav_bytes()
        .unwrap();
    let stream = CoreWavStream::from_wav_bytes(&wav).unwrap();
    let speaker = engine.scene.create_game_object("Stream");
    engine
        .scene
        .get_mut(speaker)
        .unwrap()
        .add(AudioSource::from_stream(stream.clone()).with_looping(true));
    engine.update(0.0005);
    assert_samples(&engine.scene_audio.take_buffer(), &[0.25, 0.5, 0.25, 0.0]);
    assert_eq!(stream.decoded_frames(), 4);
    let src = source(&engine.scene, speaker);
    assert!(src.playing);
    assert!(approx(src.time, 0.0), "looped cursor wrapped to start");
    assert!(engine.audio.take_buffer().is_empty());
}

#[test]
fn engine_core_backend_applies_scene_spatial_mix() {
    let mut engine = Engine::new();
    engine.scene_audio = SceneAudioEngine::new(8_000, 2);
    engine.audio_backend = SceneAudioBackend::Core;
    let listener = engine.scene.create_game_object("Listener");
    engine
        .scene
        .get_mut(listener)
        .unwrap()
        .add(AudioListener::new());
    let speaker = engine.scene.create_game_object("Speaker");
    engine.scene.set_position(speaker, Vec3::new(6.0, 0.0, 0.0));
    engine.scene.get_mut(speaker).unwrap().add(
        AudioSource::new(AudioClip::from_mono("tone", 8_000, vec![0.5; 16]))
            .with_spatial(1.0, 1.0, 11.0)
            .with_looping(true),
    );

    engine.update(1.0 / 8_000.0);
    assert_samples(&engine.scene_audio.take_buffer(), &[0.125, 0.375]);
    assert!(engine.audio.take_buffer().is_empty());
}

#[test]
fn builtin_and_core_backends_fold_masked_clips_identically() {
    // A 2.1 clip (FL, FR, LFE) drops LFE in stereo and averages FL/FR in mono.
    let front = AudioClip::new("front", 8_000, 3, vec![0.25, -0.5, 0.9, 0.4, -0.1, 0.75])
        .with_channel_mask(0xB);
    for channels in [1u16, 2u16] {
        let make = || {
            let mut scene = Scene::new("front-parity");
            let entity = scene.create_game_object("Front");
            scene
                .get_mut(entity)
                .unwrap()
                .add(AudioSource::new(front.clone()).with_looping(true));
            (scene, entity)
        };
        let (mut builtin_scene, builtin_entity) = make();
        let (mut core_scene, core_entity) = make();
        let mut builtin = AudioEngine::new(8_000).with_channels(channels);
        let mut core = SceneAudioEngine::new(8_000, channels);
        assert_eq!(builtin.mix(&mut builtin_scene, 2.0 / 8_000.0), 2);
        assert_eq!(core.mix(&mut core_scene, 2.0 / 8_000.0), 2);
        let expected = builtin.take_buffer();
        let actual = core.take_buffer();
        if channels == 2 {
            assert_samples(&expected, &[0.25, -0.5, 0.4, -0.1]);
        } else {
            assert_samples(&expected, &[-0.125, 0.15]);
        }
        assert_samples(&actual, &expected);
        assert!(approx(
            source(&builtin_scene, builtin_entity).time,
            source(&core_scene, core_entity).time
        ));
    }

    // Mix 5.1, 2.1 and unmasked quad clips with spatial panning and compare both backends.
    let surround = AudioClip::new(
        "surround",
        8_000,
        6,
        vec![
            0.1, 0.2, 0.3, 0.9, 0.4, 0.5, -0.1, -0.2, -0.3, -0.9, -0.4, -0.5,
        ],
    )
    .with_channel_mask(0x3F);
    let quad = AudioClip::new(
        "quad",
        8_000,
        4,
        vec![0.1, 0.2, 0.3, 0.4, -0.1, -0.2, -0.3, -0.4],
    );
    for channels in [1u16, 2u16] {
        let make = || {
            let mut scene = Scene::new("masked-parity");
            let listener = scene.create_game_object("Listener");
            scene.get_mut(listener).unwrap().add(AudioListener::new());
            let surround_entity = scene.create_game_object("Surround");
            scene.get_mut(surround_entity).unwrap().add(
                AudioSource::new(surround.clone())
                    .with_volume(1.0)
                    .with_looping(true),
            );
            let front_entity = scene.create_game_object("Front");
            scene.get_mut(front_entity).unwrap().add(
                AudioSource::new(front.clone())
                    .with_volume(0.8)
                    .with_looping(true),
            );
            let quad_entity = scene.create_game_object("Quad");
            scene.set_position(quad_entity, Vec3::new(6.0, 0.0, 0.0));
            scene.get_mut(quad_entity).unwrap().add(
                AudioSource::new(quad.clone())
                    .with_volume(1.0)
                    .with_spatial(1.0, 1.0, 11.0)
                    .with_looping(true),
            );
            (scene, [surround_entity, front_entity, quad_entity])
        };
        let (mut builtin_scene, builtin_entities) = make();
        let (mut core_scene, core_entities) = make();
        let mut builtin = AudioEngine::new(8_000).with_channels(channels);
        let mut core = SceneAudioEngine::new(8_000, channels);
        assert_eq!(builtin.mix(&mut builtin_scene, 4.0 / 8_000.0), 4);
        assert_eq!(core.mix(&mut core_scene, 4.0 / 8_000.0), 4);
        let expected = builtin.take_buffer();
        let actual = core.take_buffer();
        assert_eq!(actual.len(), 4 * channels as usize);
        assert!(
            expected.iter().any(|sample| sample.abs() > 1e-3),
            "masked parity scene produces audible output"
        );
        assert_samples(&actual, &expected);
        for (builtin_entity, core_entity) in builtin_entities.into_iter().zip(core_entities) {
            let builtin_src = source(&builtin_scene, builtin_entity);
            let core_src = source(&core_scene, core_entity);
            assert_eq!(builtin_src.playing, core_src.playing);
            assert!(
                approx(builtin_src.time, core_src.time),
                "time mismatch: builtin {} core {}",
                builtin_src.time,
                core_src.time
            );
        }
    }
}

#[test]
fn builtin_and_core_backends_fold_masked_resampled_clips_identically() {
    // A 4 kHz 5.1 clip played at 8 kHz hits fractional source positions and the loop seam.
    let surround = AudioClip::new(
        "surround",
        4_000,
        6,
        vec![
            0.1, 0.2, 0.3, 0.9, 0.4, 0.5, -0.1, -0.2, -0.3, -0.9, -0.4, -0.5,
        ],
    )
    .with_channel_mask(0x3F);
    for (channels, looping, frames) in [(1u16, false, 4usize), (2, false, 4), (2, true, 8)] {
        let make = || {
            let mut scene = Scene::new("resampled-parity");
            let entity = scene.create_game_object("Surround");
            scene
                .get_mut(entity)
                .unwrap()
                .add(AudioSource::new(surround.clone()).with_looping(looping));
            (scene, entity)
        };
        let (mut builtin_scene, builtin_entity) = make();
        let (mut core_scene, core_entity) = make();
        let mut builtin = AudioEngine::new(8_000).with_channels(channels);
        let mut core = SceneAudioEngine::new(8_000, channels);
        assert_eq!(
            builtin.mix(&mut builtin_scene, frames as f32 / 8_000.0),
            frames
        );
        assert_eq!(core.mix(&mut core_scene, frames as f32 / 8_000.0), frames);
        let expected = builtin.take_buffer();
        let actual = core.take_buffer();
        assert_eq!(actual.len(), frames * channels as usize);
        assert!(
            expected.iter().any(|sample| sample.abs() > 1e-3),
            "resampled masked clip produces audible output"
        );
        assert_samples(&actual, &expected);
        if looping {
            let builtin_src = source(&builtin_scene, builtin_entity);
            let core_src = source(&core_scene, core_entity);
            assert_eq!(builtin_src.playing, core_src.playing);
            assert!(approx(builtin_src.time, core_src.time));
            assert!(approx(core_src.time, 0.0), "looped cursor wraps to zero");
        }
    }
}

#[test]
fn downmix_options_apply_on_both_backends_and_offline_renders() {
    let clip = AudioClip::new("surround", 8_000, 6, vec![0.1, 0.2, 0.3, 0.9, 0.4, 0.5])
        .with_channel_mask(0x3F);
    let options = DownmixOptions::new()
        .with_center_gain(0.5)
        .with_lfe_gain(0.5);
    let left = (0.1 + 0.15 + 0.4) / 3.0 + 0.45;
    let right = (0.2 + 0.15 + 0.5) / 3.0 + 0.45;
    let mono = 0.72;

    for channels in [1u16, 2u16] {
        let make = || {
            let mut scene = Scene::new("downmix-options");
            let entity = scene.create_game_object("Surround");
            scene
                .get_mut(entity)
                .unwrap()
                .add(AudioSource::new(clip.clone()).with_looping(true));
            scene
        };
        let expected = if channels == 2 {
            vec![left, right]
        } else {
            vec![mono]
        };
        let default = if channels == 2 {
            vec![(0.1 + 0.3 + 0.4) / 3.0, (0.2 + 0.3 + 0.5) / 3.0]
        } else {
            vec![0.3]
        };

        let mut builtin_scene = make();
        let mut builtin = AudioEngine::new(8_000)
            .with_channels(channels)
            .with_downmix_options(options.clone());
        assert_eq!(builtin.downmix_options(), options.sanitized());
        assert_eq!(builtin.mix(&mut builtin_scene, 1.0 / 8_000.0), 1);
        assert_samples(&builtin.take_buffer(), &expected);
        let rendered = builtin
            .render_to_buffer(&builtin_scene, 1.0 / 8_000.0)
            .unwrap();
        assert_samples(&rendered.samples, &expected);
        builtin.set_downmix_options(DownmixOptions::default());
        assert_eq!(builtin.mix(&mut builtin_scene, 1.0 / 8_000.0), 1);
        assert_samples(&builtin.take_buffer(), &default);

        let mut core_scene = make();
        let mut core = SceneAudioEngine::new(8_000, channels).with_downmix_options(options.clone());
        assert_eq!(core.downmix_options(), options.sanitized());
        assert_eq!(core.mix(&mut core_scene, 1.0 / 8_000.0), 1);
        assert_samples(&core.take_buffer(), &expected);
        let rendered = core.render_to_buffer(&core_scene, 1.0 / 8_000.0).unwrap();
        assert_samples(&rendered.samples, &expected);
        core.set_downmix_options(DownmixOptions::default());
        assert_eq!(core.mix(&mut core_scene, 1.0 / 8_000.0), 1);
        assert_samples(&core.take_buffer(), &default);
    }

    let bad = DownmixOptions::new()
        .with_left_gain(-2.0)
        .with_lfe_gain(f32::NAN);
    let builtin = AudioEngine::new(8_000).with_downmix_options(bad.clone());
    assert_eq!(builtin.downmix_options().left_gain, 0.0);
    assert_eq!(builtin.downmix_options().lfe_gain, 0.0);
    let core = SceneAudioEngine::new(8_000, 2).with_downmix_options(bad.clone());
    assert_eq!(core.downmix_options().left_gain, 0.0);
    assert_eq!(core.downmix_options().lfe_gain, 0.0);
}

#[test]
fn engine_downmix_options_apply_to_both_backends_and_one_shots() {
    let clip = AudioClip::new("surround", 8_000, 6, vec![0.1, 0.2, 0.3, 0.9, 0.4, 0.5])
        .with_channel_mask(0x3F);
    let options = DownmixOptions::new()
        .with_center_gain(0.5)
        .with_lfe_gain(0.5);
    let left = (0.1 + 0.15 + 0.4) / 3.0 + 0.45;
    let right = (0.2 + 0.15 + 0.5) / 3.0 + 0.45;

    let mut engine = Engine::new();
    engine.audio = AudioEngine::new(8_000).with_channels(2);
    engine.scene_audio = SceneAudioEngine::new(8_000, 2);
    engine.audio_backend = SceneAudioBackend::Builtin;
    engine.set_audio_downmix_options(options.clone());
    assert_eq!(engine.audio_downmix_options(), options.sanitized());
    assert_eq!(engine.audio.downmix_options(), options.sanitized());
    assert_eq!(engine.scene_audio.downmix_options(), options.sanitized());

    let entity = engine.scene.create_game_object("Surround");
    engine
        .scene
        .get_mut(entity)
        .unwrap()
        .add(AudioSource::new(clip.clone()).with_looping(true));
    assert_eq!(engine.audio.mix(&mut engine.scene, 1.0 / 8_000.0), 1);
    assert_samples(&engine.audio.take_buffer(), &[left, right]);
    engine.audio_backend = SceneAudioBackend::Core;
    assert_eq!(engine.audio_downmix_options(), options.sanitized());
    assert_eq!(engine.scene_audio.mix(&mut engine.scene, 1.0 / 8_000.0), 1);
    assert_samples(&engine.scene_audio.take_buffer(), &[left, right]);

    // One-shots use the same downmix options in the built-in engine.
    let mut one_shot = AudioEngine::new(8_000)
        .with_channels(2)
        .with_downmix_options(options.clone());
    one_shot.play_one_shot(clip.clone(), 1.0, 1.0);
    let mut empty = Scene::new("one-shot");
    assert_eq!(one_shot.mix(&mut empty, 1.0 / 8_000.0), 1);
    assert_samples(&one_shot.take_buffer(), &[left, right]);

    // The core scene bridge applies the same downmix options to one-shot voices.
    let mut core_one_shot = SceneAudioEngine::new(8_000, 2).with_downmix_options(options.clone());
    core_one_shot.play_one_shot(clip.clone(), 1.0, 1.0);
    assert_eq!(core_one_shot.mix(&mut empty, 1.0 / 8_000.0), 1);
    assert_samples(&core_one_shot.take_buffer(), &[left, right]);

    // Six-channel output defaults to 5.1: wide bass management applies the center gain to
    // its lane, keeps the dedicated LFE lane, and ignores the stereo lfe_gain mix-in level.
    let mut wide = AudioEngine::new(8_000)
        .with_channels(6)
        .with_downmix_options(options.clone());
    assert_eq!(wide.channel_mask(), Some(0x3F));
    wide.play_one_shot(clip.clone(), 1.0, 1.0);
    assert_eq!(wide.mix(&mut empty, 1.0 / 8_000.0), 1);
    assert_samples(&wide.take_buffer(), &[0.1, 0.2, 0.15, 0.9, 0.4, 0.5]);
    let mut core_wide = SceneAudioEngine::new(8_000, 6).with_downmix_options(options.clone());
    assert_eq!(core_wide.channel_mask(), Some(0x3F));
    core_wide.play_one_shot(clip, 1.0, 1.0);
    assert_eq!(core_wide.mix(&mut empty, 1.0 / 8_000.0), 1);
    assert_samples(&core_wide.take_buffer(), &[0.1, 0.2, 0.15, 0.9, 0.4, 0.5]);
}

#[test]
fn bass_management_matches_core_clip_bounce_across_backends_and_chunks() {
    let mut samples = Vec::new();
    for value in [0.8f32, 0.0, 0.8, 0.0] {
        samples.extend_from_slice(&[0.1, 0.2, 0.3, value, 0.4, 0.5]);
    }
    let clip = AudioClip::new("surround", 1_000, 6, samples).with_channel_mask(0x3F);
    let options = bass_management_options();
    let expected = clip.to_stereo_with_options(options.clone());
    let expected_samples = &expected.samples;
    assert_eq!(expected_samples.len(), 8);

    let make_scene = || {
        let mut scene = Scene::new("bass-management");
        let entity = scene.create_game_object("Surround");
        scene
            .get_mut(entity)
            .unwrap()
            .add(AudioSource::new(clip.clone()));
        scene
    };
    let dt = 2.0 / 1_000.0;

    // Built-in engine keeps filter and delay state across mix calls.
    let mut builtin_scene = make_scene();
    let mut builtin = AudioEngine::new(1_000)
        .with_channels(2)
        .with_downmix_options(options.clone());
    assert_eq!(builtin.mix(&mut builtin_scene, dt), 2);
    let mut builtin_out = builtin.take_buffer();
    assert_eq!(builtin.mix(&mut builtin_scene, dt), 2);
    builtin_out.extend_from_slice(&builtin.take_buffer());
    assert_eq!(builtin_out.len(), expected_samples.len());
    for (actual, want) in builtin_out.iter().zip(expected_samples) {
        assert!(approx(*actual, *want), "built-in {actual} vs {want}");
    }
    let offline_builtin = builtin
        .render_to_buffer(&builtin_scene, 4.0 / 1_000.0)
        .unwrap();
    assert_eq!(offline_builtin.samples.len(), expected_samples.len());
    for (actual, want) in offline_builtin.samples.iter().zip(expected_samples) {
        assert!(
            approx(*actual, *want),
            "built-in offline {actual} vs {want}"
        );
    }

    // Core scene bridge keeps the same state through its core mixer.
    let mut core_scene = make_scene();
    let mut core = SceneAudioEngine::new(1_000, 2).with_downmix_options(options.clone());
    assert_eq!(core.mix(&mut core_scene, dt), 2);
    let mut core_out = core.take_buffer();
    assert_eq!(core.mix(&mut core_scene, dt), 2);
    core_out.extend_from_slice(&core.take_buffer());
    assert_eq!(core_out.len(), expected_samples.len());
    for (actual, want) in core_out.iter().zip(expected_samples) {
        assert!(approx(*actual, *want), "core {actual} vs {want}");
    }
    for (a, b) in core_out.iter().zip(&builtin_out) {
        assert!(approx(*a, *b), "backend parity {a} vs {b}");
    }
    let offline_core = core.render_to_buffer(&core_scene, 4.0 / 1_000.0).unwrap();
    assert_eq!(offline_core.samples.len(), expected_samples.len());
    for (actual, want) in offline_core.samples.iter().zip(expected_samples) {
        assert!(approx(*actual, *want), "core offline {actual} vs {want}");
    }

    // Built-in one-shots keep per-voice filter and delay state across calls too.
    let mut one_shots = AudioEngine::new(1_000)
        .with_channels(2)
        .with_downmix_options(options.clone());
    one_shots.play_one_shot(clip, 1.0, 1.0);
    let mut empty = Scene::new("shots");
    assert_eq!(one_shots.mix(&mut empty, dt), 2);
    let mut shot_out = one_shots.take_buffer();
    assert_eq!(one_shots.mix(&mut empty, dt), 2);
    shot_out.extend_from_slice(&one_shots.take_buffer());
    for (actual, want) in shot_out.iter().zip(expected_samples) {
        assert!(approx(*actual, *want), "one-shot {actual} vs {want}");
    }
}

fn lfe_management_clip(values: &[f32]) -> AudioClip {
    let mut samples = Vec::new();
    for (index, &value) in values.iter().enumerate() {
        let tone = 0.1 + index as f32 * 0.01;
        samples.extend_from_slice(&[tone, tone * 0.5, tone * 0.25, value, tone * 0.75, tone]);
    }
    AudioClip::new("bass", 1_000, 6, samples).with_channel_mask(0x3F)
}

fn bass_management_options() -> DownmixOptions {
    DownmixOptions::new()
        .with_lfe_gain(0.5)
        .with_center_gain(0.5)
        .with_surround_gain(0.5)
        .with_lfe_crossover_hz(200.0)
        .with_lfe_crossover_filter(CrossoverFilter::LinkwitzRiley4)
        .with_lfe_delay_ms(2.0)
        .with_bass_redirect(180.0, 0.6)
        .with_bass_redirect_filter(CrossoverFilter::LinkwitzRiley2)
        .with_back_highpass(220.0, CrossoverFilter::LinkwitzRiley4)
        .with_speaker_delay_ms(0, 1.0)
        .with_speaker_delay_ms(4, 1.0)
        .with_speaker_delay_ms(3, 1.0)
}

#[test]
fn bass_management_keeps_filter_state_when_a_source_pauses_or_is_reordered() {
    let clip_a = lfe_management_clip(&[0.8, 0.0, 0.6, 0.0, 0.8, 0.0, 0.4, 0.0]);
    let clip_b = lfe_management_clip(&[0.0, 0.7, 0.0, 0.5, 0.0, 0.9, 0.0, 0.3]);
    let options = bass_management_options();
    let dt = 2.0 / 1_000.0;
    let make_scene = || {
        let mut scene = Scene::new("pause-parity");
        let a = scene.create_game_object("A");
        scene
            .get_mut(a)
            .unwrap()
            .add(AudioSource::new(clip_a.clone()));
        let b = scene.create_game_object("B");
        scene
            .get_mut(b)
            .unwrap()
            .add(AudioSource::new(clip_b.clone()));
        (scene, a)
    };

    let (mut builtin_scene, builtin_a) = make_scene();
    let mut builtin = AudioEngine::new(1_000)
        .with_channels(2)
        .with_downmix_options(options.clone());
    assert_eq!(builtin.mix(&mut builtin_scene, dt), 2);
    let mut builtin_out = builtin.take_buffer();
    assert!(builtin.pause(&mut builtin_scene, builtin_a));
    assert_eq!(builtin.mix(&mut builtin_scene, dt), 2);
    builtin_out.extend_from_slice(&builtin.take_buffer());
    assert!(builtin.play(&mut builtin_scene, builtin_a));
    assert_eq!(builtin.mix(&mut builtin_scene, dt), 2);
    builtin_out.extend_from_slice(&builtin.take_buffer());

    let (mut core_scene, core_a) = make_scene();
    let mut core = SceneAudioEngine::new(1_000, 2).with_downmix_options(options.clone());
    assert_eq!(core.mix(&mut core_scene, dt), 2);
    let mut core_out = core.take_buffer();
    assert!(core.pause(&mut core_scene, core_a));
    assert_eq!(core.mix(&mut core_scene, dt), 2);
    core_out.extend_from_slice(&core.take_buffer());
    assert!(core.play(&mut core_scene, core_a));
    assert_eq!(core.mix(&mut core_scene, dt), 2);
    core_out.extend_from_slice(&core.take_buffer());

    assert_eq!(builtin_out.len(), 12);
    assert_samples(&builtin_out, &core_out);
    assert!(builtin_out.iter().any(|sample| sample.abs() > 0.01));
}

#[test]
fn bass_management_stop_restart_and_long_offline_renders_match_backends() {
    let clip = lfe_management_clip(&[0.8, 0.0, 0.8, 0.0]);
    let options = bass_management_options();
    let make_scene = || {
        let mut scene = Scene::new("stop-restart");
        let entity = scene.create_game_object("Loop");
        let obj = scene.get_mut(entity).unwrap();
        let mut source = AudioSource::new(clip.clone());
        source.looped = true;
        obj.add(source);
        (scene, entity)
    };
    let dt = 4.0 / 1_000.0;

    let (mut builtin_scene, builtin_entity) = make_scene();
    let mut builtin = AudioEngine::new(1_000)
        .with_channels(2)
        .with_downmix_options(options.clone());
    assert_eq!(builtin.mix(&mut builtin_scene, dt), 4);
    let first_builtin = builtin.take_buffer();
    assert!(builtin.stop(&mut builtin_scene, builtin_entity));
    assert!(builtin.play(&mut builtin_scene, builtin_entity));
    assert_eq!(builtin.mix(&mut builtin_scene, dt), 4);
    let restarted_builtin = builtin.take_buffer();
    assert_samples(&restarted_builtin, &first_builtin);

    let (mut core_scene, core_entity) = make_scene();
    let mut core = SceneAudioEngine::new(1_000, 2).with_downmix_options(options.clone());
    assert_eq!(core.mix(&mut core_scene, dt), 4);
    let first_core = core.take_buffer();
    assert!(core.stop(&mut core_scene, core_entity));
    assert!(core.play(&mut core_scene, core_entity));
    assert_eq!(core.mix(&mut core_scene, dt), 4);
    let restarted_core = core.take_buffer();
    assert_samples(&restarted_core, &first_core);
    assert_samples(&restarted_core, &restarted_builtin);

    // Long offline renders cross the 1024-frame chunk boundary in both engines.
    let (builtin_scene, _) = make_scene();
    let builtin_offline = builtin.render_to_buffer(&builtin_scene, 1.5).unwrap();
    let (core_scene, _) = make_scene();
    let core_offline = core.render_to_buffer(&core_scene, 1.5).unwrap();
    assert_eq!(builtin_offline.samples.len(), 3_000);
    assert_eq!(core_offline.samples.len(), builtin_offline.samples.len());
    for (index, (a, b)) in core_offline
        .samples
        .iter()
        .zip(&builtin_offline.samples)
        .enumerate()
    {
        assert!(
            (a - b).abs() < 1e-3,
            "offline sample {index}: core {a} vs built-in {b}"
        );
    }
    assert!(core_offline
        .samples
        .iter()
        .any(|sample| sample.abs() > 0.01));
}

#[test]
fn builtin_engine_wide_lfe_bus_applies_bass_management_and_matches_clip_bounce() {
    let mut samples = Vec::new();
    for (tone, lfe) in [(0.1f32, 0.8f32), (0.2, 0.0), (0.3, 0.6), (0.4, 0.0)] {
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
        .with_speaker_delay_ms(4, 1.0)
        .with_lfe_delay_ms(1.0);

    for (channels, mask) in [(6u16, 0x3Fu32), (8, 0x63F)] {
        let expected = clip.downmix_to_with_options(channels, mask, options.clone());
        let mut scene = Scene::new("wide-bass");
        let entity = scene.create_game_object("Surround");
        scene
            .get_mut(entity)
            .unwrap()
            .add(AudioSource::new(clip.clone()));
        let dt = 2.0 / 1_000.0;
        let mut builtin = AudioEngine::new(1_000)
            .with_channels(channels)
            .with_downmix_options(options.clone());
        assert_eq!(builtin.channel_mask(), Some(mask));
        assert_eq!(builtin.mix(&mut scene, dt), 2);
        let mut output = builtin.take_buffer();
        assert_eq!(builtin.mix(&mut scene, dt), 2);
        output.extend_from_slice(&builtin.take_buffer());
        assert_eq!(output.len(), expected.samples.len());
        for (actual, want) in output.iter().zip(&expected.samples) {
            assert!(
                approx(*actual, *want),
                "wide built-in {channels}ch: {actual} vs {want}"
            );
        }
        let offline = builtin.render_to_buffer(&scene, 4.0 / 1_000.0).unwrap();
        assert_eq!(offline.channels, channels);
        assert_eq!(offline.channel_mask, mask);
        assert_eq!(offline.samples.len(), expected.samples.len());
        for (actual, want) in offline.samples.iter().zip(&expected.samples) {
            assert!(
                approx(*actual, *want),
                "wide offline {channels}ch: {actual} vs {want}"
            );
        }
    }

    // Explicit masks override defaults, and an invalid explicit mask disables wide handling.
    let mut explicit_71 = AudioEngine::new(1_000)
        .with_channels(8)
        .with_channel_mask(0x63F);
    assert_eq!(explicit_71.channel_mask(), Some(0x63F));
    assert_eq!(
        AudioEngine::new(1_000)
            .with_channels(8)
            .with_channel_mask(0x3F)
            .channel_mask(),
        None
    );
    assert_eq!(
        AudioEngine::new(1_000)
            .with_channels(6)
            .with_channel_mask(0x63F)
            .channel_mask(),
        None
    );

    // One-shots use the same wide LFE bus and keep state across mix calls.
    explicit_71.set_downmix_options(options.clone());
    let expected = clip.downmix_to_with_options(8, 0x63F, options.clone());
    explicit_71.play_one_shot(clip, 1.0, 1.0);
    let mut empty = Scene::new("wide-shot");
    let mut shot_out = Vec::new();
    for _ in 0..2 {
        assert_eq!(explicit_71.mix(&mut empty, 2.0 / 1_000.0), 2);
        shot_out.extend_from_slice(&explicit_71.take_buffer());
    }
    assert_eq!(shot_out.len(), expected.samples.len());
    for (actual, want) in shot_out.iter().zip(&expected.samples) {
        assert!(approx(*actual, *want), "wide one-shot {actual} vs {want}");
    }
}

#[test]
fn scene_audio_core_wide_output_matches_builtin_and_clip_bounce() {
    let mut samples = Vec::new();
    for (tone, lfe) in [(0.1f32, 0.8f32), (0.2, 0.0), (0.3, 0.6), (0.4, 0.0)] {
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
        .with_speaker_delay_ms(4, 1.0)
        .with_lfe_delay_ms(1.0);
    let make_scene = || {
        let mut scene = Scene::new("core-wide-lfe");
        let entity = scene.create_game_object("Surround");
        scene
            .get_mut(entity)
            .unwrap()
            .add(AudioSource::new(clip.clone()));
        scene
    };

    // Default masks for both backends and channel clamps.
    assert_eq!(SceneAudioEngine::new(1_000, 2).channel_mask(), None);
    assert_eq!(SceneAudioEngine::new(1_000, 6).channel_mask(), Some(0x3F));
    assert_eq!(SceneAudioEngine::new(1_000, 8).channel_mask(), Some(0x63F));
    assert_eq!(SceneAudioEngine::new(1_000, 40).channels(), 32);
    assert_eq!(SceneAudioEngine::new(1_000, 0).channels(), 1);
    assert_eq!(SceneAudioEngine::new(0, 6).sample_rate(), 1);
    assert_eq!(SceneAudioEngine::new(0, 6).channels(), 6);

    let dt = 2.0 / 1_000.0;
    for (channels, mask) in [(6u16, 0x3Fu32), (8, 0x63F)] {
        let expected = clip.downmix_to_with_options(channels, mask, options.clone());
        let mut core_scene = make_scene();
        let mut core = SceneAudioEngine::new(1_000, channels).with_downmix_options(options.clone());
        assert_eq!(core.channel_mask(), Some(mask));
        assert_eq!(core.mix(&mut core_scene, dt), 2);
        let mut core_out = core.take_buffer();
        assert_eq!(core.mix(&mut core_scene, dt), 2);
        core_out.extend_from_slice(&core.take_buffer());
        assert_eq!(core_out.len(), expected.samples.len());
        for (actual, want) in core_out.iter().zip(&expected.samples) {
            assert!(
                approx(*actual, *want),
                "wide core {channels}ch: {actual} vs {want}"
            );
        }
        let core_offline = core.render_to_buffer(&core_scene, 4.0 / 1_000.0).unwrap();
        assert_eq!(core_offline.channels, channels);
        assert_eq!(core_offline.channel_mask, mask);
        assert_eq!(core_offline.samples.len(), expected.samples.len());
        for (actual, want) in core_offline.samples.iter().zip(&expected.samples) {
            assert!(
                approx(*actual, *want),
                "wide core offline {channels}ch: {actual} vs {want}"
            );
        }

        let mut builtin_scene = make_scene();
        let mut builtin = AudioEngine::new(1_000)
            .with_channels(channels)
            .with_downmix_options(options.clone());
        assert_eq!(builtin.channel_mask(), Some(mask));
        assert_eq!(builtin.mix(&mut builtin_scene, dt), 2);
        let mut builtin_out = builtin.take_buffer();
        assert_eq!(builtin.mix(&mut builtin_scene, dt), 2);
        builtin_out.extend_from_slice(&builtin.take_buffer());
        assert_samples(&core_out, &builtin_out);
        let builtin_offline = builtin
            .render_to_buffer(&builtin_scene, 4.0 / 1_000.0)
            .unwrap();
        assert_samples(&core_offline.samples, &builtin_offline.samples);
    }

    // Explicit masks override defaults, and invalid masks disable wide LFE handling.
    let mut explicit = SceneAudioEngine::new(1_000, 8).with_channel_mask(0x63F);
    assert_eq!(explicit.channel_mask(), Some(0x63F));
    explicit.set_channel_mask(0x3F);
    assert_eq!(explicit.channel_mask(), None);
    explicit.set_channel_mask(0x63F);
    assert_eq!(explicit.channel_mask(), Some(0x63F));
    let invalid = SceneAudioEngine::new(1_000, 6).with_channel_mask(0x63F);
    assert_eq!(invalid.channel_mask(), None);
    let mut core_scene = make_scene();
    let mut core_invalid = invalid.with_downmix_options(options.clone());
    assert_eq!(core_invalid.mix(&mut core_scene, 1.0 / 1_000.0), 1);
    let core_invalid_out = core_invalid.take_buffer();
    let mut builtin_scene = make_scene();
    let mut builtin_invalid = AudioEngine::new(1_000)
        .with_channels(6)
        .with_channel_mask(0x63F)
        .with_downmix_options(options.clone());
    assert_eq!(builtin_invalid.channel_mask(), None);
    assert_eq!(builtin_invalid.mix(&mut builtin_scene, 1.0 / 1_000.0), 1);
    assert_samples(&core_invalid_out, &builtin_invalid.take_buffer());
}

#[test]
fn scene_audio_core_wide_spatial_lanes_match_builtin() {
    let tones = [0.1f32, 0.2, 0.3, 0.4, 0.5, 0.6];
    let surround = AudioClip::new("surround", 1_000, 6, tones.to_vec()).with_channel_mask(0x3F);
    let make_scene = |clip: AudioClip| {
        let mut scene = Scene::new("wide-spatial");
        let listener = scene.create_game_object("Listener");
        scene.get_mut(listener).unwrap().add(AudioListener::new());
        let speaker = scene.create_game_object("Speaker");
        scene.set_position(speaker, Vec3::new(6.0, 0.0, 0.0));
        scene.get_mut(speaker).unwrap().add(
            AudioSource::new(clip)
                .with_volume(1.0)
                .with_spatial(1.0, 1.0, 11.0),
        );
        scene
    };

    // Halfway attenuation 0.5; full right pan gives left 0.25, right 0.75, center/LFE 0.5.
    // Front left, front right, center, LFE, back left, back right.
    let direct = spatial_lane_gains(
        1.0,
        Some([6.0, 0.0, 0.0]),
        1.0,
        1.0,
        11.0,
        Some(runity::audio::SpatialListener::new(
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
        )),
        6,
        0x3F,
    );
    assert!(approx(direct[0], 0.25));
    assert!(approx(direct[1], 0.75));
    assert!(approx(direct[2], 0.5));
    assert!(approx(direct[3], 0.5));
    assert!(approx(direct[4], 0.25));
    assert!(approx(direct[5], 0.75));
    let expected = [0.025f32, 0.15, 0.15, 0.2, 0.125, 0.45];
    let mut core_scene = make_scene(surround.clone());
    let mut core = SceneAudioEngine::new(1_000, 6);
    assert_eq!(core.mix(&mut core_scene, 1.0 / 1_000.0), 1);
    assert_samples(&core.take_buffer(), &expected);
    let mut builtin_scene = make_scene(surround.clone());
    let mut builtin = AudioEngine::new(1_000).with_channels(6);
    assert_eq!(builtin.mix(&mut builtin_scene, 1.0 / 1_000.0), 1);
    let builtin_out = builtin.take_buffer();
    assert_samples(&builtin_out, &expected);

    // 5.1 to 7.1 keeps the same lane gains and leaves the side lanes silent.
    let mut expected_71 = expected.to_vec();
    expected_71.extend_from_slice(&[0.0, 0.0]);
    let mut core_scene = make_scene(surround);
    let mut core = SceneAudioEngine::new(1_000, 8);
    assert_eq!(core.channel_mask(), Some(0x63F));
    assert_eq!(core.mix(&mut core_scene, 1.0 / 1_000.0), 1);
    assert_samples(&core.take_buffer(), &expected_71);
    let mut builtin_scene = make_scene(make_scene_clip(tones.to_vec(), 6, 0x3F));
    let mut builtin = AudioEngine::new(1_000).with_channels(8);
    assert_eq!(builtin.mix(&mut builtin_scene, 1.0 / 1_000.0), 1);
    assert_samples(&builtin.take_buffer(), &expected_71);

    // A 7.1 source uses left gain on front-left, back-left and side-left lanes, right
    // gain on front-right, back-right and side-right lanes, and center gain on center/LFE.
    let tones_71 = [0.1f32, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8];
    let clip_71 = AudioClip::new("71", 1_000, 8, tones_71.to_vec()).with_channel_mask(0x63F);
    let gains_71 = [0.25f32, 0.75, 0.5, 0.5, 0.25, 0.75, 0.25, 0.75];
    let expected_71: Vec<f32> = tones_71
        .iter()
        .zip(gains_71)
        .map(|(tone, gain)| tone * gain)
        .collect();
    let mut core_scene = make_scene(clip_71.clone());
    let mut core = SceneAudioEngine::new(1_000, 8);
    assert_eq!(core.mix(&mut core_scene, 1.0 / 1_000.0), 1);
    let core_out = core.take_buffer();
    assert_samples(&core_out, &expected_71);
    let mut builtin_scene = make_scene(clip_71);
    let mut builtin = AudioEngine::new(1_000).with_channels(8);
    assert_eq!(builtin.mix(&mut builtin_scene, 1.0 / 1_000.0), 1);
    let builtin_out = builtin.take_buffer();
    assert_samples(&core_out, &builtin_out);
    assert_samples(&builtin_out, &expected_71);
}

fn make_scene_clip(samples: Vec<f32>, channels: u16, mask: u32) -> AudioClip {
    AudioClip::new("clip", 1_000, channels, samples).with_channel_mask(mask)
}

#[test]
fn builtin_and_core_engines_share_wide_masks_up_to_32_channels() {
    use runity::audio::effective_channel_mask;

    let layouts = [
        (0u16, 0u32),
        (1, 0),
        (2, 0),
        (3, 0),
        (4, 0),
        (5, 0),
        (6, 0),
        (7, 0),
        (8, 0),
        (9, 0),
        (10, 0),
        (12, 0),
        (16, 0),
        (18, 0),
        (31, 0),
        (32, 0),
        (40, 0),
    ];
    for (channels, mask) in layouts {
        let expected = effective_channel_mask(channels, mask);
        let builtin = AudioEngine::new(1_000)
            .with_channels(channels)
            .with_channel_mask(mask);
        let core = SceneAudioEngine::new(1_000, channels).with_channel_mask(mask);
        let want = (expected != 0).then_some(expected);
        assert_eq!(builtin.channels, channels.clamp(1, 32));
        assert_eq!(
            builtin.channel_mask(),
            want,
            "builtin {channels}ch mask {mask:#X}"
        );
        assert_eq!(
            core.channel_mask(),
            want,
            "core {channels}ch mask {mask:#X}"
        );
    }
    for (channels, mask) in [
        (6u16, 0x3Fu32),
        (8, 0x63F),
        (10, 0x3FF),
        (12, 0xFFF),
        (16, 0xFFFF),
        (18, 0x3FFFF),
    ] {
        let expected = effective_channel_mask(channels, mask);
        assert_eq!(expected, mask);
        let builtin = AudioEngine::new(1_000)
            .with_channels(channels)
            .with_channel_mask(mask);
        let core = SceneAudioEngine::new(1_000, channels).with_channel_mask(mask);
        assert_eq!(builtin.channel_mask(), Some(mask));
        assert_eq!(core.channel_mask(), Some(mask));
    }
    for (channels, mask) in [
        (6u16, 0x3u32),
        (8, 0x3F),
        (10, 0x7F),
        (16, 0x7F),
        (32, 0x3F),
    ] {
        assert_eq!(effective_channel_mask(channels, mask), 0);
        let builtin = AudioEngine::new(1_000)
            .with_channels(channels)
            .with_channel_mask(mask);
        let core = SceneAudioEngine::new(1_000, channels).with_channel_mask(mask);
        assert_eq!(
            builtin.channel_mask(),
            None,
            "builtin {channels}ch invalid {mask:#X}"
        );
        assert_eq!(
            core.channel_mask(),
            None,
            "core {channels}ch invalid {mask:#X}"
        );
    }

    // A 10-channel layout with a valid mask mixes identically on both backends.
    let tones: Vec<f32> = (0..10).map(|index| 0.05 + index as f32 * 0.03).collect();
    let clip = make_scene_clip(tones.clone(), 10, 0x3FF);
    let mut builtin_scene = Scene::new("wide");
    let entity = builtin_scene.create_game_object("Wide");
    builtin_scene
        .get_mut(entity)
        .unwrap()
        .add(AudioSource::new(clip.clone()));
    let mut builtin = AudioEngine::new(1_000)
        .with_channels(10)
        .with_channel_mask(0x3FF);
    assert_eq!(builtin.channel_mask(), Some(0x3FF));
    assert_eq!(builtin.mix(&mut builtin_scene, 1.0 / 1_000.0), 1);
    assert_eq!(builtin.buffered_frames(), 1);
    let builtin_out = builtin.take_buffer();
    assert_eq!(builtin_out, tones);

    let mut core_scene = Scene::new("wide");
    let entity = core_scene.create_game_object("Wide");
    core_scene
        .get_mut(entity)
        .unwrap()
        .add(AudioSource::new(clip.clone()));
    let mut core = SceneAudioEngine::new(1_000, 10).with_channel_mask(0x3FF);
    assert_eq!(core.channel_mask(), Some(0x3FF));
    assert_eq!(core.mix(&mut core_scene, 1.0 / 1_000.0), 1);
    assert_samples(&core.take_buffer(), &tones);
    assert_samples(&builtin_out, &tones);

    // One-shots and offline renders keep the same 10-channel mask and lanes.
    let mut one_shot = AudioEngine::new(1_000)
        .with_channels(10)
        .with_channel_mask(0x3FF);
    one_shot.play_one_shot(clip.clone(), 1.0, 1.0);
    let mut empty = Scene::new("empty-shot");
    assert_eq!(one_shot.mix(&mut empty, 1.0 / 1_000.0), 1);
    assert_eq!(one_shot.take_buffer(), tones);

    let mut offline_scene = Scene::new("offline");
    let entity = offline_scene.create_game_object("Wide");
    offline_scene
        .get_mut(entity)
        .unwrap()
        .add(AudioSource::new(clip.clone()));
    let offline = AudioEngine::new(1_000)
        .with_channels(10)
        .with_channel_mask(0x3FF)
        .render_to_buffer(&offline_scene, 1.0 / 1_000.0)
        .unwrap();
    assert_eq!(offline.channels, 10);
    assert_eq!(offline.channel_mask, 0x3FF);
    assert_eq!(offline.samples, tones);

    let mut core_offline_scene = Scene::new("offline");
    let entity = core_offline_scene.create_game_object("Wide");
    core_offline_scene
        .get_mut(entity)
        .unwrap()
        .add(AudioSource::new(clip));
    let core_offline = SceneAudioEngine::new(1_000, 10)
        .with_channel_mask(0x3FF)
        .render_to_buffer(&core_offline_scene, 1.0 / 1_000.0)
        .unwrap();
    assert_eq!(core_offline.channels, 10);
    assert_eq!(core_offline.channel_mask, 0x3FF);
    assert_eq!(core_offline.samples, offline.samples);

    // 32-channel output without a mask renders positionally with the requested channel count.
    let clip32 = AudioClip::new("wide32", 1_000, 32, vec![0.25; 32]);
    let mut scene32 = Scene::new("wide32");
    let entity = scene32.create_game_object("Wide32");
    scene32
        .get_mut(entity)
        .unwrap()
        .add(AudioSource::new(clip32));
    let mut builtin32 = AudioEngine::new(1_000).with_channels(32);
    assert_eq!(builtin32.channel_mask(), None);
    assert_eq!(builtin32.mix(&mut scene32, 1.0 / 1_000.0), 1);
    assert_eq!(builtin32.buffered_frames(), 1);
    let out32 = builtin32.take_buffer();
    assert_eq!(out32.len(), 32);
    assert!(out32.iter().all(|sample| (*sample - 0.25).abs() < 1e-6));
}

#[test]
fn core_scene_engine_buses_effects_and_one_shots_match_builtin() {
    let tone = AudioClip::sine("tone", 220.0, 1.0, 8_000, 0.5);
    let shot_clip = AudioClip::square("shot", 440.0, 0.25, 8_000, 0.4);
    let make_scene = || {
        let mut scene = Scene::new("core-bus-parity");
        let listener = scene.create_game_object("Listener");
        scene.get_mut(listener).unwrap().add(AudioListener::new());
        let sfx = scene.create_game_object("Sfx");
        scene.set_position(sfx, Vec3::new(4.0, 0.0, 0.0));
        scene.get_mut(sfx).unwrap().add(
            AudioSource::new(tone.clone())
                .with_bus("SFX")
                .with_spatial(1.0, 1.0, 30.0)
                .with_looping(true),
        );
        let music = scene.create_game_object("Music");
        scene
            .get_mut(music)
            .unwrap()
            .add(AudioSource::new(tone.clone()).with_looping(true));
        (scene, sfx, music)
    };
    fn configure_builtin(engine: &mut AudioEngine, shot: &AudioClip) {
        engine.mixer.add_bus("SFX");
        assert!(engine
            .mixer
            .add_effect("SFX", BusEffect::LowPass { cutoff_hz: 500.0 }));
        assert!(engine
            .mixer
            .add_effect("SFX", BusEffect::Distortion { drive: 0.5 }));
        assert!(engine.mixer.set_volume_db("SFX", -3.0));
        assert!(engine
            .mixer
            .add_effect("Master", BusEffect::HighPass { cutoff_hz: 80.0 }));
        engine.master_volume = 0.7;
        engine.play_one_shot_on(shot.clone(), 0.6, 1.0, "SFX");
        engine.play_one_shot_with(
            shot.clone(),
            0.5,
            1.5,
            "SFX",
            Some(Vec3::new(-6.0, 0.0, 0.0)),
            1.0,
            1.0,
            20.0,
        );
        engine.play_one_shot_at(shot.clone(), 0.4, 0.8, Vec3::new(3.0, 0.0, 0.0), 1.0, 20.0);
    }
    fn configure_core(engine: &mut SceneAudioEngine, shot: &AudioClip) {
        engine.mixer.add_bus("SFX");
        assert!(engine
            .mixer
            .add_effect("SFX", BusEffect::LowPass { cutoff_hz: 500.0 }));
        assert!(engine
            .mixer
            .add_effect("SFX", BusEffect::Distortion { drive: 0.5 }));
        assert!(engine.mixer.set_volume_db("SFX", -3.0));
        assert!(engine
            .mixer
            .add_effect("Master", BusEffect::HighPass { cutoff_hz: 80.0 }));
        engine.master_volume = 0.7;
        engine.play_one_shot_on(shot.clone(), 0.6, 1.0, "SFX");
        engine.play_one_shot_with(
            shot.clone(),
            0.5,
            1.5,
            "SFX",
            Some(Vec3::new(-6.0, 0.0, 0.0)),
            1.0,
            1.0,
            20.0,
        );
        engine.play_one_shot_at(shot.clone(), 0.4, 0.8, Vec3::new(3.0, 0.0, 0.0), 1.0, 20.0);
    }

    let (mut builtin_scene, builtin_sfx, builtin_music) = make_scene();
    let (mut core_scene, core_sfx, core_music) = make_scene();
    let mut builtin = AudioEngine::new(8_000).with_channels(2);
    configure_builtin(&mut builtin, &shot_clip);
    let mut core = SceneAudioEngine::new(8_000, 2);
    configure_core(&mut core, &shot_clip);

    for dt in [0.05, 0.05] {
        let frames = (dt * 8_000.0) as usize;
        assert_eq!(builtin.mix(&mut builtin_scene, dt), frames);
        assert_eq!(core.mix(&mut core_scene, dt), frames);
        let expected = builtin.take_buffer();
        let actual = core.take_buffer();
        assert!(expected.iter().any(|sample| sample.abs() > 0.02));
        assert_samples(&actual, &expected);
        for (builtin_entity, core_entity) in [(builtin_sfx, core_sfx), (builtin_music, core_music)]
        {
            assert_eq!(
                source(&builtin_scene, builtin_entity).playing,
                source(&core_scene, core_entity).playing
            );
            assert!(
                approx(
                    source(&builtin_scene, builtin_entity).time,
                    source(&core_scene, core_entity).time
                ),
                "source cursor differs"
            );
        }
        assert_eq!(core.one_shots.len(), builtin.one_shots.len());
        for (core_shot, builtin_shot) in core.one_shots.iter().zip(builtin.one_shots.iter()) {
            assert_eq!(core_shot.bus, builtin_shot.bus);
            assert!(
                approx(core_shot.time, builtin_shot.time),
                "one-shot cursor {} vs {}",
                core_shot.time,
                builtin_shot.time
            );
        }
    }

    // Bus mute and Master mute match the built-in output.
    builtin.mixer.set_muted("SFX", true);
    core.mixer.set_muted("SFX", true);
    assert_eq!(builtin.mix(&mut builtin_scene, 0.01), 80);
    assert_eq!(core.mix(&mut core_scene, 0.01), 80);
    assert_samples(&core.take_buffer(), &builtin.take_buffer());
    builtin.mixer.set_muted("Master", true);
    core.mixer.set_muted("Master", true);
    assert_eq!(builtin.mix(&mut builtin_scene, 0.01), 80);
    assert_eq!(core.mix(&mut core_scene, 0.01), 80);
    let expected = builtin.take_buffer();
    let actual = core.take_buffer();
    assert!(expected.iter().all(|sample| sample.abs() < 1e-6));
    assert_samples(&actual, &expected);

    // Offline renders include buses, effects, master volume and queued one-shots.
    let offline_builtin = {
        let mut engine = AudioEngine::new(8_000).with_channels(2);
        configure_builtin(&mut engine, &shot_clip);
        engine.render_to_buffer(&make_scene().0, 0.12).unwrap()
    };
    let offline_core = {
        let mut engine = SceneAudioEngine::new(8_000, 2);
        configure_core(&mut engine, &shot_clip);
        engine.render_to_buffer(&make_scene().0, 0.12).unwrap()
    };
    assert_eq!(offline_core.channels, offline_builtin.channels);
    assert_samples(&offline_core.samples, &offline_builtin.samples);

    // Unknown buses are created on demand; one-shots finish and can be stopped.
    let mut one_shot_scene = Scene::new("one-shot-core");
    let entity = one_shot_scene.create_game_object("Weapons");
    one_shot_scene.get_mut(entity).unwrap().add(
        AudioSource::new(tone.clone())
            .with_bus("Weapons")
            .with_looping(true),
    );
    let mut core_shots = SceneAudioEngine::new(8_000, 2);
    core_shots.play_one_shot(shot_clip.clone(), 0.5, 1.0);
    assert_eq!(core_shots.mix(&mut one_shot_scene, 0.01), 80);
    assert!(core_shots.mixer.bus("Weapons").is_some());
    let _ = core_shots.take_buffer();
    assert_eq!(core_shots.one_shots.len(), 1);
    core_shots.stop_all_one_shots();
    assert!(core_shots.one_shots.is_empty());
    assert_eq!(core_shots.mix(&mut one_shot_scene, 0.01), 80);
    let _ = core_shots.take_buffer();

    let mut empty = Scene::new("empty-core-shot");
    let mut shots = SceneAudioEngine::new(8_000, 2);
    shots.play_one_shot(shot_clip.clone(), 0.5, 1.0);
    assert_eq!(shots.mix(&mut empty, 0.25), 2_000);
    let _ = shots.take_buffer();
    assert!(shots.one_shots.is_empty(), "finished one-shot is removed");
}
