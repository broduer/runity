use super::*;

#[test]
fn clip_constructors_validate_and_sanitize() {
    let c = VideoClip::new("test", 30.0, vec![frame("a", Color::WHITE)]);
    assert_eq!(c.frame_count(), 1);
    assert!(!c.is_empty());
    assert!((c.duration() - 1.0 / 30.0).abs() < 1e-6);
    assert!(c.validate().is_ok());

    // Invalid fps is clamped to the default instead of producing NaN durations.
    for bad in [0.0, -10.0, f32::NAN, f32::INFINITY] {
        let c = VideoClip::new("bad", bad, vec![frame("a", Color::WHITE)]);
        assert_eq!(c.sanitized_fps(), DEFAULT_VIDEO_FPS);
        assert!(c.duration().is_finite() && c.duration() > 0.0);
        assert!(c.validate().is_ok());
    }
    let extreme = VideoClip::new("extreme", 1e9, vec![]).sanitized_fps();
    assert!(extreme.is_finite() && extreme <= 240.0 && extreme > 0.0);

    // Empty clips are valid.
    let empty = VideoClip::default();
    assert!(empty.is_empty());
    assert_eq!(empty.duration(), 0.0);
    assert!(empty.frame_at(0.0).is_none());
    assert!(empty.validate().is_ok());

    // Broken frames are rejected by validate and repaired by sanitized().
    let mut broken = clip4(10.0, true);
    broken.fps = -1.0;
    broken.frames[0].pixels.clear();
    assert!(broken.validate().is_err());
    let fixed = broken.sanitized();
    assert_eq!(fixed.sanitized_fps(), DEFAULT_VIDEO_FPS);
    assert!(fixed.validate().is_err(), "sanitized only repairs fps");

    // frame_at semantics.
    let c = clip4(10.0, false);
    assert_eq!(c.frame_index_at(0.0), Some(0));
    assert_eq!(c.frame_index_at(0.05), Some(0));
    assert_eq!(c.frame_index_at(0.15), Some(1));
    assert_eq!(c.frame_index_at(99.0), Some(3));
    assert_eq!(c.frame_index_at(-5.0), Some(0));
    assert_eq!(c.frame_index_at(f32::NAN), None);
    let looping = clip4(10.0, true);
    assert_eq!(looping.frame_index_at(0.45), Some(0));
    assert_eq!(looping.frame_index_at(0.55), Some(1));
    assert_eq!(looping.frame_at(0.15).unwrap().name, "f1");
    assert_eq!(looping.first_frame().unwrap().name, "f0");
    assert_eq!(looping.last_frame().unwrap().name, "f3");
    assert!(looping.memory_bytes() > 0);
}

#[test]
fn video_player_and_clip_round_trip_through_json() {
    let mut scene = Scene::new("serialize-video");
    let entity = scene.create_game_object("Player");
    scene
        .get_mut(entity)
        .unwrap()
        .add(RectTransform::stretch_full());
    scene
        .get_mut(entity)
        .unwrap()
        .add(RawImage::new(frame("initial", Color::BLACK)));
    scene
        .get_mut(entity)
        .unwrap()
        .add(VideoPlayer::new(clip4(12.0, true)).with_playback_speed(1.5));
    step_video(&mut scene, 0.1);

    let json = scene.to_json().unwrap();
    assert!(json.contains("VideoPlayer"));
    let mut back = Scene::from_json(&json).unwrap();
    let objects: Vec<_> = back.objects.keys().copied().collect();
    assert_eq!(objects.len(), 1);
    let obj = back.objects.values().next().unwrap();
    let player = obj.get::<VideoPlayer>().expect("VideoPlayer survives JSON");
    assert_eq!(player.clip.as_ref().unwrap().frame_count(), 4);
    assert_eq!(player.clip.as_ref().unwrap().fps, 12.0);
    assert_eq!(player.current_frame, 1);
    assert!(player.looped);
    assert_eq!(player.playback_speed, 1.5);
    assert!(!player.started, "runtime flags reset on load");
    assert_eq!(
        obj.get::<RawImage>()
            .unwrap()
            .texture
            .as_ref()
            .unwrap()
            .name,
        "f1",
        "RawImage was stepped before saving"
    );

    // The loaded player resumes stepping from its saved position and updates RawImage.
    let entity = objects[0];
    let raw_before = back
        .get(entity)
        .unwrap()
        .get::<RawImage>()
        .unwrap()
        .texture
        .clone();
    assert_eq!(raw_before.unwrap().name, "f1");
    // Saved at t=0.1s (frame 1) with speed 1.5; stepping 0.05s advances 0.075s to
    // t=0.175s, and floor(0.175 * 12) = 2.
    step_video(&mut back, 0.05);
    let raw = back.get(entity).unwrap().get::<RawImage>().unwrap();
    let tex = raw.texture.as_ref().unwrap();
    assert_eq!(
        tex.name, "f2",
        "saved frame 1 at t=0.1 advanced by 0.075s at 12fps -> frame 2"
    );

    // Direct serde round-trip of the component also works.
    let player = back.get(entity).unwrap().get::<VideoPlayer>().unwrap();
    let s = serde_json::to_string(player).unwrap();
    let mut restored: VideoPlayer = serde_json::from_str(&s).unwrap();
    assert_eq!(restored.clip.as_ref().unwrap().frames.len(), 4);
    assert!(!restored.started);
    restored.play();
    assert!(restored.is_playing());
}

#[test]
fn gameobject_helper_compiles() {
    // Light sanity check that VideoPlayer + RawImage can live on a GameObject builder.
    let mut obj = GameObject::new(1, "Builder");
    obj.add(VideoPlayer::new(clip4(24.0, true)));
    obj.add(RawImage::default());
    assert!(obj.get::<VideoPlayer>().is_some());
    assert!(obj.get::<RawImage>().is_some());
}
