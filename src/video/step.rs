use crate::core::Scene;

use super::player::VideoPlayer;

/// Steps every active [`VideoPlayer`] in hierarchy order and updates the target [`RawImage`](crate::ui::RawImage).
///
/// For each active object with a `VideoPlayer`, the player advances by `dt` (if playing),
/// and its current frame is written into the `RawImage` component on the same object.
/// Inactive objects are skipped. Returns the list of `(entity, frame_index)` pairs that
/// have a frame after the step (empty when no active player has a non-empty clip).
pub fn step_video(scene: &mut Scene, dt: f32) -> Vec<(crate::core::Entity, usize)> {
    let mut entities = Vec::new();
    scene.walk(|entity, obj| {
        if scene.is_active(entity) && obj.get::<VideoPlayer>().is_some() {
            entities.push(entity);
        }
    });
    let mut updated = Vec::new();
    for entity in entities {
        let Some(obj) = scene.get_mut(entity) else {
            continue;
        };
        let Some(player) = obj.get_mut::<VideoPlayer>() else {
            continue;
        };
        let frame = player.step(dt);
        let snapshot = player.clone();
        snapshot.write_frame_to_raw_image(scene, entity);
        if let Some(frame) = frame {
            updated.push((entity, frame));
        }
    }
    updated
}
