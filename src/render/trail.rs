//! Per-frame simulation of [`TrailRenderer`](crate::render::TrailRenderer) samples.

use crate::core::{Entity, Scene};
use crate::math::Vec3;

use super::TrailRenderer;

/// Upper bound on samples kept in one trail so very small spacing cannot grow memory without
/// limit. The oldest samples are dropped first.
pub const MAX_TRAIL_POINTS: usize = 4096;

/// Ages and emits samples for every active object with an enabled [`TrailRenderer`].
///
/// When `emitting` is true, the object's current world position is appended before ageing when
/// the trail is empty or the distance from its last sample is at least `min_vertex_distance`.
/// Every sample then ages by `dt`, and samples older than `time` are removed. Non-emitting
/// trails only age and expire. Trails keep at most [`MAX_TRAIL_POINTS`] samples, dropping the
/// oldest first. Inactive objects, disabled trails, and non-positive or non-finite `dt` are
/// ignored.
pub fn step_trails(scene: &mut Scene, dt: f32) {
    if !dt.is_finite() || dt <= 0.0 {
        return;
    }
    let dt = dt.min(3600.0);
    let mut work: Vec<(Entity, Vec3)> = Vec::new();
    scene.walk(|entity, obj| {
        if !scene.is_active(entity) {
            return;
        }
        let Some(trail) = obj.get::<TrailRenderer>() else {
            return;
        };
        if trail.enabled {
            work.push((entity, scene.position(entity)));
        }
    });
    for (entity, position) in work {
        let Some(obj) = scene.get_mut(entity) else {
            continue;
        };
        let Some(trail) = obj.get_mut::<TrailRenderer>() else {
            continue;
        };
        if trail.emitting && position.is_finite() {
            let spacing = if trail.min_vertex_distance.is_finite() {
                trail.min_vertex_distance.max(0.0)
            } else {
                0.0
            };
            let should_emit = match trail.points.last() {
                None => true,
                Some(last) => {
                    let d = position - last.position;
                    d.is_finite() && d.magnitude() >= spacing
                }
            };
            if should_emit {
                trail.points.push(super::TrailPoint { position, age: 0.0 });
            }
        }
        for point in &mut trail.points {
            point.age += dt;
        }
        let lifetime = if trail.time.is_finite() {
            trail.time.max(0.0)
        } else {
            0.0
        };
        trail.points.retain(|point| point.age <= lifetime);
        if trail.points.len() > MAX_TRAIL_POINTS {
            let excess = trail.points.len() - MAX_TRAIL_POINTS;
            trail.points.drain(..excess);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Color;

    fn trail_scene() -> (Scene, Entity) {
        let mut scene = Scene::new("trails");
        let entity = scene.create_game_object("Trail");
        let mut trail = TrailRenderer::default();
        trail.color = Color::GREEN;
        scene.get_mut(entity).unwrap().add(trail);
        (scene, entity)
    }

    #[test]
    fn emits_at_spacing_and_expires_old_samples() {
        let (mut scene, entity) = trail_scene();
        {
            let trail = scene
                .get_mut(entity)
                .unwrap()
                .get_mut::<TrailRenderer>()
                .unwrap();
            trail.time = 1.0;
            trail.min_vertex_distance = 0.5;
        }
        step_trails(&mut scene, 0.25);
        assert_eq!(
            scene
                .get(entity)
                .unwrap()
                .get::<TrailRenderer>()
                .unwrap()
                .points
                .len(),
            1
        );
        scene.set_position(entity, Vec3::new(0.3, 0.0, 0.0));
        step_trails(&mut scene, 0.25);
        assert_eq!(
            scene
                .get(entity)
                .unwrap()
                .get::<TrailRenderer>()
                .unwrap()
                .points
                .len(),
            1,
            "movement below min_vertex_distance must not emit"
        );
        scene.set_position(entity, Vec3::new(0.5, 0.0, 0.0));
        step_trails(&mut scene, 0.25);
        let trail = scene.get(entity).unwrap().get::<TrailRenderer>().unwrap();
        assert_eq!(trail.points.len(), 2);
        assert_eq!(trail.points[0].age, 0.75);
        assert_eq!(trail.points[1].age, 0.25);

        // After enough time, the older sample expires while the newest stays until its lifetime.
        step_trails(&mut scene, 0.5);
        let trail = scene.get(entity).unwrap().get::<TrailRenderer>().unwrap();
        assert_eq!(trail.points.len(), 1);
        assert!((trail.points[0].age - 0.75).abs() < 1e-6);
        step_trails(&mut scene, 0.3);
        let trail = scene.get(entity).unwrap().get::<TrailRenderer>().unwrap();
        assert!(trail.points.is_empty(), "all samples should expire");
    }

    #[test]
    fn non_emitting_fades_and_invalid_dt_is_noop() {
        let (mut scene, entity) = trail_scene();
        {
            let trail = scene
                .get_mut(entity)
                .unwrap()
                .get_mut::<TrailRenderer>()
                .unwrap();
            trail.time = 0.5;
            trail.min_vertex_distance = 0.0;
        }
        step_trails(&mut scene, 0.2);
        step_trails(&mut scene, 0.2);
        let before = scene
            .get(entity)
            .unwrap()
            .get::<TrailRenderer>()
            .unwrap()
            .points
            .clone();
        assert_eq!(before.len(), 2);
        step_trails(&mut scene, f32::NAN);
        step_trails(&mut scene, 0.0);
        step_trails(&mut scene, -1.0);
        let after = &scene
            .get(entity)
            .unwrap()
            .get::<TrailRenderer>()
            .unwrap()
            .points;
        assert_eq!(after.len(), 2);
        assert_eq!(after[0].age, before[0].age);

        scene
            .get_mut(entity)
            .unwrap()
            .get_mut::<TrailRenderer>()
            .unwrap()
            .emitting = false;
        scene.set_position(entity, Vec3::new(9.0, 0.0, 0.0));
        step_trails(&mut scene, 0.05);
        let trail = scene.get(entity).unwrap().get::<TrailRenderer>().unwrap();
        assert_eq!(trail.points.len(), 2, "non-emitting trail must not emit");
        assert!((trail.points[0].age - (before[0].age + 0.05)).abs() < 1e-6);
        assert!((trail.points[1].age - (before[1].age + 0.05)).abs() < 1e-6);
        step_trails(&mut scene, 0.5);
        let trail = scene.get(entity).unwrap().get::<TrailRenderer>().unwrap();
        assert!(trail.points.is_empty());
    }

    #[test]
    fn inactive_disabled_and_unbounded_trails_are_safe() {
        let (mut scene, entity) = trail_scene();
        scene
            .get_mut(entity)
            .unwrap()
            .get_mut::<TrailRenderer>()
            .unwrap()
            .time = 1000.0;
        scene
            .get_mut(entity)
            .unwrap()
            .get_mut::<TrailRenderer>()
            .unwrap()
            .min_vertex_distance = 0.0;
        for _ in 0..(MAX_TRAIL_POINTS + 20) {
            step_trails(&mut scene, 0.01);
        }
        let (count, oldest) = {
            let trail = scene.get(entity).unwrap().get::<TrailRenderer>().unwrap();
            assert_eq!(trail.points.len(), MAX_TRAIL_POINTS);
            (trail.points.len(), trail.points[0].age)
        };

        scene.get_mut(entity).unwrap().active_self = false;
        step_trails(&mut scene, 1.0);
        let trail = scene.get(entity).unwrap().get::<TrailRenderer>().unwrap();
        assert_eq!(trail.points.len(), count);
        assert_eq!(trail.points[0].age, oldest);

        scene.get_mut(entity).unwrap().active_self = true;
        scene
            .get_mut(entity)
            .unwrap()
            .get_mut::<TrailRenderer>()
            .unwrap()
            .enabled = false;
        scene
            .get_mut(entity)
            .unwrap()
            .get_mut::<TrailRenderer>()
            .unwrap()
            .time = 0.5;
        step_trails(&mut scene, 1.0);
        let trail = scene.get(entity).unwrap().get::<TrailRenderer>().unwrap();
        assert_eq!(trail.points.len(), count, "disabled trail is not updated");
    }
}
