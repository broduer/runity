use super::*;

#[test]
fn playback_advances_frames() {
    let mut player = VideoPlayer::new(clip4(10.0, false));
    assert!(player.is_playing() == false);
    player.play();
    assert!(player.is_playing());
    // 10 fps, 4 frames: 0.05s stays on frame 0, 0.06 more reaches frame 1 at t=0.11.
    assert_eq!(player.step(0.05), Some(0));
    assert_eq!(player.current_frame, 0);
    assert_eq!(player.step(0.06), Some(1));
    assert_eq!(player.current_frame, 1);
    assert!((player.time - 0.11).abs() < 1e-5);
    assert_eq!(player.current_texture().unwrap().name, "f1");
    // Accumulate to frame 3.
    assert_eq!(player.step(0.15), Some(2));
    assert_eq!(player.step(0.05), Some(3));
    assert!(player.is_playing());
    assert_eq!(player.current_texture().unwrap().name, "f3");
}

#[test]
fn looping_wraps_and_non_looping_stops_at_end() {
    // Looping.
    let mut looping = VideoPlayer::new(clip4(10.0, true));
    looping.play();
    // Duration is 0.4s. 0.45s wraps to 0.05 -> frame 0; then 0.1s -> 0.15 -> frame 1.
    assert_eq!(looping.step(0.45), Some(0));
    assert!((looping.time - 0.05).abs() < 1e-5);
    assert!(looping.is_playing());
    assert_eq!(looping.step(0.1), Some(1));
    // Wrap several times in one large step (t = 0.15 + 1.27 = 1.42 -> 0.22 -> frame 2).
    assert_eq!(looping.step(1.27), Some(2));
    assert!(looping.time >= 0.0 && looping.time < 0.4);
    assert!(looping.current_frame < 4);
    assert!(looping.is_playing());

    // Non-looping.
    let mut once = VideoPlayer::new(clip4(10.0, false)).with_looping(false);
    once.play();
    assert_eq!(once.step(0.25), Some(2));
    assert!(once.is_playing());
    assert_eq!(once.step(1.0), Some(3));
    assert!(!once.playing);
    assert!(!once.paused);
    assert!(!once.is_playing());
    assert_eq!(once.current_frame, 3);
    assert!((once.time - 0.4).abs() < 1e-5);
    // Further steps do not advance.
    assert_eq!(once.step(5.0), Some(3));
    assert_eq!(once.current_frame, 3);
    // play() after finishing restarts from the beginning.
    once.play();
    assert!(once.is_playing());
    assert_eq!(once.current_frame, 0);
    assert_eq!(once.time, 0.0);
    assert_eq!(once.step(0.01), Some(0));
}

#[test]
fn pause_resume_and_stop() {
    let mut player = VideoPlayer::new(clip4(10.0, false));
    player.play();
    player.step(0.15);
    assert_eq!(player.current_frame, 1);

    player.pause();
    assert!(!player.playing && player.paused);
    assert!(!player.is_playing());
    assert_eq!(player.step(1.0), Some(1));
    assert_eq!(player.current_frame, 1);
    assert!((player.time - 0.15).abs() < 1e-5);

    // play() resumes rather than restarting.
    player.play();
    assert!(player.is_playing() && !player.paused);
    assert_eq!(player.step(0.1), Some(2));
    assert_eq!(player.current_frame, 2);

    player.stop();
    assert!(!player.playing && !player.paused);
    assert_eq!(player.time, 0.0);
    assert_eq!(player.current_frame, 0);
    assert_eq!(player.current_texture().unwrap().name, "f0");
    assert_eq!(
        player.step(0.05),
        Some(0),
        "stopped player does not advance"
    );
    assert_eq!(player.time, 0.0);
}

#[test]
fn play_on_awake_and_explicit_controls() {
    // play_on_awake defaults to true.
    let mut auto = VideoPlayer::new(clip4(10.0, true));
    assert!(!auto.playing);
    assert_eq!(auto.step(0.15), Some(1));
    assert!(auto.is_playing());

    // Explicit play_on_awake(false) stays stopped until play().
    let mut manual = VideoPlayer::new(clip4(10.0, true)).with_play_on_awake(false);
    assert_eq!(manual.step(0.5), Some(0));
    assert!(!manual.playing);
    assert_eq!(manual.time, 0.0);
    manual.play();
    assert_eq!(manual.step(0.15), Some(1));

    // A player paused before its first step is not auto-started.
    let mut pre_paused = VideoPlayer::new(clip4(10.0, true));
    pre_paused.pause();
    assert!(pre_paused.paused);
    assert_eq!(pre_paused.step(0.5), Some(0));
    assert!(!pre_paused.playing && pre_paused.paused);

    // Manual play() before the first step is not reset by awake logic.
    let mut pre_played = VideoPlayer::new(clip4(10.0, true));
    pre_played.play();
    assert_eq!(pre_played.step(0.15), Some(1));
}

#[test]
fn playback_speed_seek_and_dt_guards() {
    let mut fast = VideoPlayer::new(clip4(10.0, true)).with_playback_speed(2.0);
    fast.play();
    assert_eq!(
        fast.step(0.1),
        Some(2),
        "2x speed reaches t=0.2s -> frame 2"
    );

    let mut slow = VideoPlayer::new(clip4(10.0, true)).with_playback_speed(-3.0);
    assert_eq!(slow.playback_speed, 0.0, "invalid speed clamps to zero");
    slow.playback_speed = f32::NAN;
    slow.play();
    // NaN speed falls back to 1.0.
    assert_eq!(slow.step(0.15), Some(1));

    let mut seekable = VideoPlayer::new(clip4(10.0, false));
    seekable.seek(0.25);
    assert_eq!(seekable.current_frame, 2);
    seekable.seek(-10.0);
    assert_eq!(seekable.current_frame, 0);
    seekable.seek(100.0);
    assert_eq!(seekable.current_frame, 3);
    seekable.seek(f32::NAN);
    assert_eq!(seekable.current_frame, 0);
    assert_eq!(seekable.time, 0.0);

    // Zero, negative, NaN and infinite dt never advance time.
    let mut player = VideoPlayer::new(clip4(10.0, false));
    player.play();
    for bad in [0.0, -1.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        player.step(bad);
        assert_eq!(player.time, 0.0, "dt={bad} must not advance");
        assert_eq!(player.current_frame, 0);
        assert!(player.is_playing());
    }
    // Huge dt is safe (non-looping clamps at the last frame).
    player.step(1e30);
    assert_eq!(player.current_frame, 3);
    assert!(!player.playing);
    assert!(player.time.is_finite());

    // Huge dt on a looping player stays in range.
    let mut looper = VideoPlayer::new(clip4(10.0, true));
    looper.play();
    let frame = looper.step(1e30).unwrap();
    assert!(frame < 4);
    assert!(looper.time.is_finite() && (0.0..0.4).contains(&looper.time));
    assert!(looper.is_playing());
}

#[test]
fn empty_or_missing_clip_is_safe() {
    let mut scene = Scene::new("empty-video");
    let entity = scene.create_game_object("Empty");
    scene.get_mut(entity).unwrap().add(RawImage::default());
    let mut player = VideoPlayer::empty();
    player.play();
    assert!(!player.playing);
    player.pause();
    player.stop();
    player.seek(1.0);
    assert_eq!(player.step(1.0), None);
    assert!(player.current_texture().is_none());
    assert_eq!(player.duration(), 0.0);
    assert_eq!(player.frame_count(), 0);
    assert!(step_video(&mut scene, 1.0).is_empty());

    let empty_clip = VideoClip::new("empty", 10.0, vec![]);
    let mut p2 = VideoPlayer::new(empty_clip);
    p2.play();
    assert!(!p2.playing);
    p2.playing = true; // force-flag robustness
    assert_eq!(p2.step(1.0), None);
    assert!(!p2.playing);
    assert_eq!(p2.current_frame, 0);
    assert!(scene
        .get(entity)
        .unwrap()
        .get::<RawImage>()
        .unwrap()
        .texture
        .is_none());
}
