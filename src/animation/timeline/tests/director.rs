use super::*;

#[test]
fn timeline_activates_objects_and_plays_clips() {
    let mut scene = Scene::new("timeline");
    let root = scene.create_game_object("Root");
    let door = scene.create_game_object("Door");
    let mover = scene.create_game_object("Mover");
    assert!(scene.set_parent(door, Some(root), false));
    assert!(scene.set_parent(mover, Some(root), false));
    scene.set_active(door, false);

    let clip = moving_clip("Move", 5.0, 1.0, false);
    let mut timeline = TimelineAsset::new("Intro", 2.0);
    timeline.add_track(TimelineTrack::activation(
        "ShowDoor", "Door", 0.5, 1.0, true,
    ));
    timeline.add_track(TimelineTrack::animation(
        "MoveMover",
        "Mover",
        clip,
        0.0,
        1.0,
        false,
    ));
    let director = PlayableDirector::new(timeline);
    scene.get_mut(root).unwrap().add(director);

    // t = 0.25: door hidden, mover at x = 1.25.
    step_director(&mut scene, 0.25);
    assert!(
        !scene.get(door).unwrap().active_self,
        "door should still be hidden"
    );
    let x = scene.local_position(mover).x;
    assert!((x - 1.25).abs() < 1e-4, "mover x at t=0.25: {x}");

    // t = 0.75: door visible, mover at x = 3.75.
    step_director(&mut scene, 0.5);
    assert!(
        scene.get(door).unwrap().active_self,
        "door should be visible inside its window"
    );
    let x = scene.local_position(mover).x;
    assert!((x - 3.75).abs() < 1e-4, "mover x at t=0.75: {x}");

    // t = 1.25: door still visible; animation window ended, pose holds at 5.
    step_director(&mut scene, 0.5);
    assert!(scene.get(door).unwrap().active_self);
    let x = scene.local_position(mover).x;
    assert!(
        (x - 5.0).abs() < 1e-4,
        "mover should hold at 5 after its track, got {x}"
    );

    // t = 1.75: activation window ended, door restored to its original hidden state.
    step_director(&mut scene, 0.5);
    assert!(
        !scene.get(door).unwrap().active_self,
        "door should be restored after its window"
    );

    // t = 2.25: director clamps at the end and stops.
    step_director(&mut scene, 0.5);
    let director = scene.get(root).unwrap().get::<PlayableDirector>().unwrap();
    assert!(
        (director.time - 2.0).abs() < 1e-5,
        "director time {}",
        director.time
    );
    assert!(!director.playing, "non-looping director stops at the end");
}

#[test]
fn timeline_moves_child_by_path_and_loops_with_events() {
    let mut scene = Scene::new("timeline-loop");
    let root = scene.create_game_object("Root");
    let child = scene.create_game_object("Arm");
    scene.set_parent(child, Some(root), false);

    let mut clip = moving_clip("Swing", 10.0, 1.0, false);
    clip.add_event(AnimationEvent::new(0.5, "Creak"));
    let timeline = TimelineAsset::new("Loop", 1.0).with_track(TimelineTrack::animation(
        "Swing", "Arm", clip, 0.0, 1.0, false,
    ));
    let director = PlayableDirector::new(timeline).with_looped(true);
    scene.get_mut(root).unwrap().add(director);

    // t = 0.4: no event yet.
    let ev = step_director(&mut scene, 0.4);
    assert!(ev.is_empty(), "no event before 0.5s: {ev:?}");
    let x = scene.local_position(child).x;
    assert!((x - 4.0).abs() < 1e-4, "child x at 0.4s: {x}");

    // t = 0.7: crosses the 0.5s event.
    let ev = step_director(&mut scene, 0.3);
    assert!(
        ev.iter().any(|e| e.function == "Creak"),
        "expected Creak event, got {ev:?}"
    );
    let x = scene.local_position(child).x;
    assert!((x - 7.0).abs() < 1e-4, "child x at 0.7s: {x}");

    // t = 1.2 wraps to 0.2; looping director keeps playing.
    step_director(&mut scene, 0.5);
    let director = scene.get(root).unwrap().get::<PlayableDirector>().unwrap();
    assert!(director.playing, "looping director keeps playing");
    assert!(
        (director.time - 0.2).abs() < 1e-4,
        "wrapped time {}",
        director.time
    );
    let x = scene.local_position(child).x;
    assert!((x - 2.0).abs() < 1e-4, "child x after wrap: {x}");

    // t = 0.6: crosses 0.5 again in the second pass.
    let ev = step_director(&mut scene, 0.4);
    assert!(
        ev.iter().any(|e| e.function == "Creak"),
        "event should fire again on the second loop: {ev:?}"
    );
}

#[test]
fn play_on_awake_starts_once_unless_paused_explicitly() {
    let mut scene = Scene::new("timeline-awake");
    let root = scene.create_game_object("Root");
    let timeline = TimelineAsset::new("T", 1.0);
    let mut director = PlayableDirector::new(timeline);
    director.playing = false;
    director.play_on_awake = true;
    scene.get_mut(root).unwrap().add(director);

    step_director(&mut scene, 0.25);
    let d = scene.get(root).unwrap().get::<PlayableDirector>().unwrap();
    assert!(d.playing, "play_on_awake starts playback on the first step");
    assert!((d.time - 0.25).abs() < 1e-5, "auto-started time {}", d.time);

    // Disabling automatic start keeps the initial state stopped.
    let root_b = scene.create_game_object("RootB");
    let timeline_b = TimelineAsset::new("T", 1.0);
    let stopped = PlayableDirector::new(timeline_b).with_play_on_awake(false);
    scene.get_mut(root_b).unwrap().add(stopped);
    step_director(&mut scene, 0.25);
    let d_b = scene
        .get(root_b)
        .unwrap()
        .get::<PlayableDirector>()
        .unwrap();
    assert!(!d_b.playing, "play_on_awake=false does not auto-start");
    assert_eq!(d_b.time, 0.0);
    scene
        .get_mut(root_b)
        .unwrap()
        .get_mut::<PlayableDirector>()
        .unwrap()
        .play();
    step_director(&mut scene, 0.25);
    let d_b = scene
        .get(root_b)
        .unwrap()
        .get::<PlayableDirector>()
        .unwrap();
    assert!(
        d_b.playing && (d_b.time - 0.25).abs() < 1e-5,
        "explicit play still works"
    );
}

#[test]
fn timeline_handles_pause_inactive_and_bad_dt() {
    let mut scene = Scene::new("timeline-guards");
    let root = scene.create_game_object("Root");
    let timeline =
        TimelineAsset::new("T", 1.0).with_track(TimelineTrack::activation("A", "", 0.0, 1.0, true));
    let mut director = PlayableDirector::new(timeline);
    director.pause();
    scene.get_mut(root).unwrap().add(director);

    step_director(&mut scene, 0.5);
    assert_eq!(
        scene
            .get(root)
            .unwrap()
            .get::<PlayableDirector>()
            .unwrap()
            .time,
        0.0
    );
    step_director(&mut scene, f32::NAN);
    step_director(&mut scene, -1.0);
    assert_eq!(
        scene
            .get(root)
            .unwrap()
            .get::<PlayableDirector>()
            .unwrap()
            .time,
        0.0
    );

    scene
        .get_mut(root)
        .unwrap()
        .get_mut::<PlayableDirector>()
        .unwrap()
        .resume();
    scene.set_active(root, false);
    step_director(&mut scene, 0.5);
    assert_eq!(
        scene
            .get(root)
            .unwrap()
            .get::<PlayableDirector>()
            .unwrap()
            .time,
        0.0,
        "inactive director does not advance"
    );

    scene.set_active(root, true);
    step_director(&mut scene, 0.25);
    assert!(
        (scene
            .get(root)
            .unwrap()
            .get::<PlayableDirector>()
            .unwrap()
            .time
            - 0.25)
            .abs()
            < 1e-5
    );

    // Degenerate timelines never panic.
    let empty = TimelineAsset::new("Empty", 0.0);
    let mut d = PlayableDirector::new(empty);
    let ev = step_playable_director(&mut d, &mut scene, root, 0.1);
    assert!(ev.is_empty());
    assert!(!d.playing, "zero-length timeline stops immediately");
}

#[test]
fn director_round_trips_through_scene_json() {
    let mut scene = Scene::new("timeline-json");
    let root = scene.create_game_object("Root");
    let clip = moving_clip("Move", 3.0, 0.5, false);
    let timeline = TimelineAsset::new("T", 0.5)
        .with_track(TimelineTrack::animation("M", "", clip, 0.0, 0.0, false));
    let director = PlayableDirector::new(timeline).with_looped(true);
    scene.get_mut(root).unwrap().add(director);
    let json = scene.to_json().unwrap();
    let mut loaded = Scene::from_json(&json).unwrap();
    let missing_path_still_safe = step_director(&mut loaded, 0.25);
    assert!(missing_path_still_safe.is_empty());
    assert!(scene.get(root).unwrap().get::<PlayableDirector>().is_some());
    let loaded_root = loaded.find_game_object("Root").unwrap();
    let d = loaded
        .get(loaded_root)
        .unwrap()
        .get::<PlayableDirector>()
        .unwrap();
    assert!(d.looped);
    assert!((d.time - 0.25).abs() < 1e-4);
}
