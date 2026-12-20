use super::*;

#[test]
fn raw_image_on_same_object_receives_frames() {
    let mut scene = Scene::new("video-scene");
    let entity = scene.create_game_object("Screen");
    scene
        .get_mut(entity)
        .unwrap()
        .add(RectTransform::stretch_full());
    scene.get_mut(entity).unwrap().add(RawImage::default());
    scene
        .get_mut(entity)
        .unwrap()
        .add(VideoPlayer::new(clip4(10.0, true)));

    // play_on_awake starts on first step; 0.15s -> frame 1.
    let updated = step_video(&mut scene, 0.15);
    assert_eq!(updated, vec![(entity, 1)]);
    let raw = scene.get(entity).unwrap().get::<RawImage>().unwrap();
    let tex = raw
        .texture
        .as_ref()
        .expect("RawImage should hold the current frame");
    assert_eq!(tex.name, "f1");
    assert_eq!(tex.pixels[0], Color::GREEN);

    step_video(&mut scene, 0.1);
    let tex = scene
        .get(entity)
        .unwrap()
        .get::<RawImage>()
        .unwrap()
        .texture
        .clone()
        .unwrap();
    assert_eq!(tex.name, "f2");

    // stop() rewinds, and the next step pushes frame 0 to the RawImage.
    scene
        .get_mut(entity)
        .unwrap()
        .get_mut::<VideoPlayer>()
        .unwrap()
        .stop();
    step_video(&mut scene, 0.2);
    let tex = scene
        .get(entity)
        .unwrap()
        .get::<RawImage>()
        .unwrap()
        .texture
        .clone()
        .unwrap();
    assert_eq!(tex.name, "f0");
}

#[test]
fn inactive_objects_are_skipped_and_multiple_objects_step() {
    let mut scene = Scene::new("multi-video");
    let a = scene.create_game_object("A");
    scene
        .get_mut(a)
        .unwrap()
        .add(VideoPlayer::new(clip4(10.0, true)));
    let b = scene.create_game_object("B");
    scene
        .get_mut(b)
        .unwrap()
        .add(VideoPlayer::new(clip4(10.0, false)).with_looping(false));
    scene.set_active(b, false);

    let updated = step_video(&mut scene, 0.15);
    assert_eq!(updated, vec![(a, 1)]);
    // Inactive object did not auto-start or advance.
    let pb = scene.get(b).unwrap().get::<VideoPlayer>().unwrap();
    assert!(!pb.playing && !pb.started);
    assert_eq!(pb.current_frame, 0);
}
