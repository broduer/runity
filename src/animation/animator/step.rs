use std::collections::BTreeSet;

use crate::animation::clip::{
    collect_events_advanced, resolve_entity_path, AnimationClip, AnimationEvent,
};
use crate::animation::root_motion::RootMotion;
use crate::core::{Entity, Scene};

use super::component::{Animator, LayerState};
use super::parameters::AnimatorCondition;
use super::pose::{
    apply_blended_pose, apply_blended_pose_stripping_root, apply_layer_pose, Crossfade,
};

fn advance_time(
    clip: Option<&AnimationClip>,
    current: f32,
    delta: f32,
) -> (f32, Vec<AnimationEvent>) {
    let Some(clip) = clip else {
        return (0.0, Vec::new());
    };
    let dur = clip.duration();
    if dur <= 0.0 {
        return (0.0, Vec::new());
    }
    let cur = if current.is_finite() {
        if clip.looped {
            current.rem_euclid(dur)
        } else {
            current.clamp(0.0, dur)
        }
    } else {
        0.0
    };
    if !delta.is_finite() || delta <= 0.0 {
        return (cur, Vec::new());
    }
    let raw_next = cur + delta;
    let events = collect_events_advanced(clip, cur, raw_next);
    let next = if clip.looped {
        if raw_next.is_finite() {
            raw_next.rem_euclid(dur)
        } else {
            0.0
        }
    } else {
        raw_next.min(dur)
    };
    (next, events)
}

fn extract_clip_root_motion(
    clip: &AnimationClip,
    from: f32,
    to: f32,
    root_name: Option<&str>,
) -> RootMotion {
    match root_name {
        Some(name) if !name.is_empty() => clip.extract_root_motion_named(name, from, to),
        _ => clip.extract_root_motion(from, to),
    }
}

fn step_clip_playback(
    animator: &mut Animator,
    scene: &mut Scene,
    root_entity: Entity,
    delta_time: f32,
    anim_speed: f32,
) -> Vec<AnimationEvent> {
    let mut events = Vec::new();
    let Some(current_name) = animator.current_clip.clone() else {
        animator.clip_crossfade = None;
        return events;
    };
    let Some(current_clip) = animator.clips.get(&current_name).cloned() else {
        animator.current_clip = None;
        animator.clip_time = 0.0;
        animator.clip_crossfade = None;
        return events;
    };
    let advance = delta_time * anim_speed;
    let (time, advanced_events) = advance_time(Some(&current_clip), animator.clip_time, advance);
    events.extend(advanced_events);

    let root_name = if animator.root_motion_enabled {
        scene.get(root_entity).map(|object| object.name.clone())
    } else {
        None
    };
    let current_root_delta = if animator.root_motion_enabled {
        extract_clip_root_motion(
            &current_clip,
            animator.clip_time,
            animator.clip_time + advance,
            root_name.as_deref(),
        )
    } else {
        RootMotion::ZERO
    };
    let mut root_delta = current_root_delta;

    let mut crossfade = animator.clip_crossfade.take();
    let from_missing = crossfade
        .as_ref()
        .is_some_and(|cf| !animator.clips.contains_key(&cf.from_clip));
    if from_missing {
        crossfade = None;
    }
    if let Some(cf) = crossfade.as_mut() {
        if let Some(from_clip) = animator.clips.get(&cf.from_clip).cloned() {
            let old_from_time = cf.from_time;
            let (from_time, _) = advance_time(Some(&from_clip), old_from_time, advance);
            cf.from_time = from_time;
            cf.elapsed += advance;
            if animator.root_motion_enabled {
                let from_delta = extract_clip_root_motion(
                    &from_clip,
                    old_from_time,
                    old_from_time + advance,
                    root_name.as_deref(),
                );
                let alpha = if cf.duration <= 0.0 {
                    1.0
                } else {
                    (cf.elapsed / cf.duration).clamp(0.0, 1.0)
                };
                root_delta = RootMotion::blend(from_delta, current_root_delta, alpha);
            }
        }
    }
    if animator.root_motion_enabled {
        animator.root_motion_delta = root_delta;
        animator.root_motion_total = animator.root_motion_total.then(root_delta);
    }
    let finished = match &crossfade {
        Some(cf) => cf.elapsed >= cf.duration || cf.duration <= 0.0,
        None => true,
    };

    // Sample the final blended pose at alpha 1 before dropping the crossfade, so tracks that
    // exist only in the outgoing clip still reach their value at the end of the fade.
    if let Some(cf) = &crossfade {
        let alpha = if cf.duration <= 0.0 {
            1.0
        } else {
            (cf.elapsed / cf.duration).clamp(0.0, 1.0)
        };
        if animator.root_motion_enabled {
            apply_blended_pose_stripping_root(
                scene,
                root_entity,
                &animator.clips[&cf.from_clip],
                cf.from_time,
                &current_clip,
                time,
                alpha,
            );
        } else {
            apply_blended_pose(
                scene,
                root_entity,
                &animator.clips[&cf.from_clip],
                cf.from_time,
                &current_clip,
                time,
                alpha,
            );
        }
    } else if animator.root_motion_enabled {
        current_clip.evaluate_filtered(scene, root_entity, time, None, true);
    } else {
        current_clip.evaluate(scene, root_entity, time);
    }
    animator.clip_time = time;
    animator.clip_crossfade = if finished { None } else { crossfade };
    events
}

fn step_controller_playback(
    animator: &mut Animator,
    scene: &mut Scene,
    root_entity: Entity,
    delta_time: f32,
    anim_speed: f32,
) -> Vec<AnimationEvent> {
    let mut events = Vec::new();
    let controller = animator.controller.clone();
    let Some(current) = controller.state(&animator.current_state).cloned() else {
        return events;
    };
    let state_speed = if current.speed.is_finite() {
        current.speed
    } else {
        1.0
    };

    // Advance the active state's time.
    let state_advance = delta_time * anim_speed * state_speed;
    let (time, advanced_events) =
        advance_time(current.clip.as_ref(), animator.current_time, state_advance);
    events.extend(advanced_events);

    let root_name = if animator.root_motion_enabled {
        scene.get(root_entity).map(|object| object.name.clone())
    } else {
        None
    };
    let mut root_delta = if animator.root_motion_enabled {
        current
            .clip
            .as_ref()
            .map(|clip| {
                extract_clip_root_motion(
                    clip,
                    animator.current_time,
                    animator.current_time + state_advance,
                    root_name.as_deref(),
                )
            })
            .unwrap_or(RootMotion::ZERO)
    } else {
        RootMotion::ZERO
    };

    // Advance an in-progress crossfade.
    let mut crossfade = animator.crossfade.take();
    if let Some(cf) = crossfade.as_mut() {
        let from_state = controller.state(&cf.from_state);
        let from_speed = from_state.map(|s| s.speed).unwrap_or(1.0);
        let from_speed = if from_speed.is_finite() {
            from_speed
        } else {
            1.0
        };
        let from_advance = delta_time * anim_speed * from_speed;
        let old_from_time = cf.from_time;
        let (ft, _) = advance_time(
            from_state.and_then(|s| s.clip.as_ref()),
            old_from_time,
            from_advance,
        );
        cf.from_time = ft;
        cf.elapsed += delta_time * anim_speed;
        if animator.root_motion_enabled {
            if let Some(from_clip) = from_state.and_then(|s| s.clip.as_ref()) {
                let from_delta = extract_clip_root_motion(
                    from_clip,
                    old_from_time,
                    old_from_time + from_advance,
                    root_name.as_deref(),
                );
                let alpha = if cf.duration <= 0.0 {
                    1.0
                } else {
                    (cf.elapsed / cf.duration).clamp(0.0, 1.0)
                };
                root_delta = RootMotion::blend(from_delta, root_delta, alpha);
            }
        }
        if cf.duration <= 0.0 || cf.elapsed >= cf.duration {
            crossfade = None;
        }
    }
    if animator.root_motion_enabled {
        animator.root_motion_delta = root_delta;
        animator.root_motion_total = animator.root_motion_total.then(root_delta);
    }

    // Apply the current pose (blended when crossfading).
    if let Some(cf) = &crossfade {
        let from_clip = controller
            .state(&cf.from_state)
            .and_then(|s| s.clip.as_ref());
        if let (Some(from_clip), Some(to_clip)) = (from_clip, current.clip.as_ref()) {
            let alpha = if cf.duration > 0.0 {
                (cf.elapsed / cf.duration).clamp(0.0, 1.0)
            } else {
                1.0
            };
            if animator.root_motion_enabled {
                apply_blended_pose_stripping_root(
                    scene,
                    root_entity,
                    from_clip,
                    cf.from_time,
                    to_clip,
                    time,
                    alpha,
                );
            } else {
                apply_blended_pose(
                    scene,
                    root_entity,
                    from_clip,
                    cf.from_time,
                    to_clip,
                    time,
                    alpha,
                );
            }
        } else if let Some(to_clip) = current.clip.as_ref() {
            if animator.root_motion_enabled {
                to_clip.evaluate_filtered(scene, root_entity, time, None, true);
            } else {
                to_clip.evaluate(scene, root_entity, time);
            }
        } else if let Some(from_clip) = from_clip {
            if animator.root_motion_enabled {
                from_clip.evaluate_filtered(scene, root_entity, cf.from_time, None, true);
            } else {
                from_clip.evaluate(scene, root_entity, cf.from_time);
            }
        }
    } else if let Some(clip) = current.clip.as_ref() {
        if animator.root_motion_enabled {
            clip.evaluate_filtered(scene, root_entity, time, None, true);
        } else {
            clip.evaluate(scene, root_entity, time);
        }
    }

    // Check transitions leaving the active state.
    let dur = current.clip.as_ref().map(|c| c.duration()).unwrap_or(0.0);
    let normalized = if dur > 0.0 {
        (time / dur).clamp(0.0, 1.0)
    } else {
        1.0
    };
    let mut fired: Option<(String, f32, Vec<AnimatorCondition>)> = None;
    for tr in &current.transitions {
        if tr.exit_time > 0.0 {
            if dur <= 0.0 || normalized + 1e-5 < tr.exit_time {
                continue;
            }
        }
        if controller.state(&tr.destination).is_none() {
            continue;
        }
        if !animator.conditions_pass(&controller, &tr.conditions) {
            continue;
        }
        fired = Some((tr.destination.clone(), tr.duration, tr.conditions.clone()));
        break;
    }

    if let Some((destination, fade_duration, conditions)) = fired {
        for cond in &conditions {
            if controller.is_trigger_parameter(&cond.parameter) {
                animator.triggers.remove(&cond.parameter);
            }
        }
        animator.prev_time = animator.current_time;
        animator.current_state = destination.clone();
        animator.current_time = 0.0;
        animator.crossfade = if fade_duration > 0.0 {
            Some(Crossfade {
                from_state: current.name.clone(),
                from_time: time,
                elapsed: 0.0,
                duration: fade_duration,
            })
        } else {
            None
        };
        if fade_duration <= 0.0 {
            if let Some(dest_clip) = controller.state(&destination).and_then(|s| s.clip.as_ref()) {
                if animator.root_motion_enabled {
                    dest_clip.evaluate_filtered(scene, root_entity, 0.0, None, true);
                } else {
                    dest_clip.evaluate(scene, root_entity, 0.0);
                }
            }
        }
    } else {
        let dur_cur = current.clip.as_ref().map(|c| c.duration()).unwrap_or(0.0);
        if dur_cur > 0.0 {
            animator.current_time = time.max(0.0);
        } else {
            animator.current_time = 0.0;
        }
        animator.crossfade = crossfade;
    }
    events
}

fn step_layers(
    animator: &mut Animator,
    scene: &mut Scene,
    root_entity: Entity,
    delta_time: f32,
    anim_speed: f32,
) -> Vec<AnimationEvent> {
    let mut events = Vec::new();
    let layers = animator.layers.clone();
    for layer in &layers {
        if !layer.enabled {
            continue;
        }
        let Some(clip) = animator.clips.get(&layer.clip).cloned() else {
            continue;
        };
        let previous = animator
            .layer_states
            .get(&layer.name)
            .filter(|state| state.clip == layer.clip)
            .map(|state| state.time)
            .unwrap_or(0.0);
        let speed = layer.normalized_speed();
        let (time, advanced) = advance_time(Some(&clip), previous, delta_time * anim_speed * speed);
        events.extend(advanced);
        animator.layer_states.insert(
            layer.name.clone(),
            LayerState {
                clip: layer.clip.clone(),
                time,
            },
        );

        let weight = layer.normalized_weight();
        if weight <= 0.0 {
            continue;
        }
        let mask = if layer.mask.is_empty() {
            None
        } else {
            let mut entities = BTreeSet::new();
            for path in &layer.mask {
                if let Some(entity) = resolve_entity_path(scene, root_entity, path) {
                    entities.insert(entity);
                }
            }
            if entities.is_empty() {
                continue;
            }
            Some(entities)
        };
        apply_layer_pose(
            scene,
            root_entity,
            &clip,
            time,
            mask.as_ref(),
            weight,
            animator.root_motion_enabled,
        );
    }
    // Drop clocks for layers that were renamed, removed or pointed at a different clip.
    animator.layer_states.retain(|name, state| {
        layers
            .iter()
            .any(|layer| layer.name == *name && layer.clip == state.clip)
    });
    events
}

/// Advances one animator by `dt`, applies its pose to the scene and returns the events fired.
///
/// The animator is attached to `root_entity`; clip track paths resolve relative to that object.
/// Direct clip playback (started with [`Animator::play_clip`] or
/// [`Animator::crossfade_to_clip`], or by an [`Animator::start_clip`] set from a loaded asset)
/// takes priority while a clip is active. Otherwise the controller state machine advances.
/// Enabled animation layers then blend their masked clips over the base pose in insertion order.
/// When [`Animator::root_motion_enabled`] is true, direct clip playback and controller states
/// extract root motion and strip root tracks from the posed transforms; controller state
/// crossfades blend outgoing and incoming root-motion deltas. Inactive objects, disabled
/// animators, and invalid `dt` values do not advance.
pub fn step_animator(
    animator: &mut Animator,
    scene: &mut Scene,
    root_entity: Entity,
    dt: f32,
) -> Vec<AnimationEvent> {
    let mut events = Vec::new();
    if !animator.enabled || !scene.contains(root_entity) || !scene.is_active(root_entity) {
        animator.root_motion_delta = RootMotion::ZERO;
        return events;
    }
    animator.ensure_initialized();
    let delta_time = if dt.is_finite() && dt > 0.0 { dt } else { 0.0 };
    let anim_speed = if animator.speed.is_finite() {
        animator.speed.max(0.0)
    } else {
        0.0
    };
    animator.root_motion_delta = RootMotion::ZERO;
    if !animator.clip_started {
        animator.clip_started = true;
        if animator.current_clip.is_none() {
            if let Some(name) = animator.start_clip.clone() {
                let _ = animator.play_clip(&name);
            }
        }
    }
    if animator.current_clip.is_some() || animator.clip_crossfade.is_some() {
        events.extend(step_clip_playback(
            animator,
            scene,
            root_entity,
            delta_time,
            anim_speed,
        ));
    } else {
        events.extend(step_controller_playback(
            animator,
            scene,
            root_entity,
            delta_time,
            anim_speed,
        ));
    }
    events.extend(step_layers(
        animator,
        scene,
        root_entity,
        delta_time,
        anim_speed,
    ));
    events
}

/// Steps every active Animator in the scene. Returns `(entity, event)` pairs.
pub fn step_animators(scene: &mut Scene, dt: f32) -> Vec<(Entity, AnimationEvent)> {
    let mut all = Vec::new();
    let mut entities: Vec<Entity> = Vec::new();
    scene.walk(|entity, _| entities.push(entity));
    for entity in entities {
        if !scene.is_active(entity) {
            continue;
        }
        let Some(mut animator) = scene.get(entity).and_then(|o| o.get::<Animator>()).cloned()
        else {
            continue;
        };
        let events = step_animator(&mut animator, scene, entity, dt);
        if let Some(obj) = scene.get_mut(entity) {
            if let Some(slot) = obj.get_mut::<Animator>() {
                *slot = animator;
            }
        }
        for ev in events {
            all.push((entity, ev));
        }
    }
    all
}
