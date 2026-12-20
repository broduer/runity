use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::animation::clip::{collect_events_advanced, resolve_entity_path, AnimationEvent};
use crate::core::{Entity, Scene};

use super::asset::TimelineAsset;
use super::track::TimelineKind;

/// Component that plays a [`TimelineAsset`] on the scene it is attached to.
///
/// Track paths are resolved relative to the GameObject carrying the director. Runtime
/// bookkeeping (saved activation states) is skipped during serialization.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PlayableDirector {
    /// Timeline asset played by this director.
    pub timeline: TimelineAsset,
    /// When true, playback starts automatically the first time the director is stepped. Explicit
    /// calls to [`PlayableDirector::pause`], [`PlayableDirector::stop`], [`PlayableDirector::play`]
    /// or [`PlayableDirector::seek`] before the first step disable that automatic start.
    pub play_on_awake: bool,
    /// Restart from zero when the end is reached instead of stopping.
    pub looped: bool,
    /// Playback speed multiplier (non-positive or invalid values pause advancement).
    pub speed: f32,
    /// True while playback is advancing. Cleared by [`PlayableDirector::pause`],
    /// [`PlayableDirector::stop`] and when a non-looping timeline reaches the end.
    pub playing: bool,
    /// Current timeline position in seconds.
    pub time: f32,
    #[serde(skip)]
    activation_prev: BTreeMap<usize, bool>,
    #[serde(skip)]
    clip_times: BTreeMap<usize, f32>,
    #[serde(skip)]
    initialized: bool,
}

impl PlayableDirector {
    /// Creates a director for `timeline` with playback enabled (`playing` and
    /// `play_on_awake` are `true`), looping off and speed `1.0`. The timeline is sanitized.
    pub fn new(timeline: TimelineAsset) -> Self {
        Self {
            timeline: timeline.sanitized(),
            play_on_awake: true,
            looped: false,
            speed: 1.0,
            playing: true,
            time: 0.0,
            activation_prev: BTreeMap::new(),
            clip_times: BTreeMap::new(),
            initialized: false,
        }
    }

    /// Sets whether playback restarts from zero at the end (builder style).
    pub fn with_looped(mut self, looped: bool) -> Self {
        self.looped = looped;
        self
    }

    /// Sets `play_on_awake` and the current `playing` state to the same value (builder style).
    pub fn with_play_on_awake(mut self, play_on_awake: bool) -> Self {
        self.play_on_awake = play_on_awake;
        self.playing = play_on_awake;
        self
    }

    /// Sets the playback speed multiplier (builder style). Non-finite values become `1.0` and
    /// negative values clamp to `0.0`.
    pub fn with_speed(mut self, speed: f32) -> Self {
        self.speed = if speed.is_finite() {
            speed.max(0.0)
        } else {
            1.0
        };
        self
    }

    /// Starts or resumes playback from the current time.
    pub fn play(&mut self) {
        self.playing = true;
        self.initialized = true;
    }

    /// Pauses playback without changing the current time.
    pub fn pause(&mut self) {
        self.playing = false;
        self.initialized = true;
    }

    /// Resumes playback after [`PlayableDirector::pause`].
    pub fn resume(&mut self) {
        self.playing = true;
        self.initialized = true;
    }

    /// Stops playback and rewinds to time zero. Runtime bookkeeping is cleared; activation
    /// states already applied to the scene are not restored by this call.
    pub fn stop(&mut self) {
        self.playing = false;
        self.time = 0.0;
        self.activation_prev.clear();
        self.clip_times.clear();
        self.initialized = true;
    }

    /// Moves the playhead and clears per-track event history so scrubbing behaves cleanly.
    pub fn seek(&mut self, time: f32) {
        let dur = self.timeline.sanitized().effective_duration();
        self.time = if time.is_finite() && dur > 0.0 {
            time.clamp(0.0, dur)
        } else {
            0.0
        };
        self.clip_times.clear();
        self.initialized = true;
    }

    /// Current time of an animation track that is inside its window, if it was sampled.
    pub fn track_local_time(&self, track_index: usize) -> Option<f32> {
        self.clip_times.get(&track_index).copied()
    }

    fn ensure_initialized(&mut self) {
        if self.initialized {
            return;
        }
        self.initialized = true;
        if self.play_on_awake {
            self.playing = true;
        }
    }
}

crate::impl_component!(PlayableDirector, "PlayableDirector");

fn path_of(scene: &Scene, root: Entity, path: &str) -> Option<Entity> {
    resolve_entity_path(scene, root, path)
}

/// Advances one playable director by `dt`, applying activation and animation tracks and
/// returning animation events crossed by clip tracks.
///
/// Inactive or missing GameObjects, disabled playback, non-positive speed, and invalid
/// `dt` values do not advance the timeline.
pub fn step_playable_director(
    director: &mut PlayableDirector,
    scene: &mut Scene,
    root_entity: Entity,
    dt: f32,
) -> Vec<AnimationEvent> {
    let mut events = Vec::new();
    if !scene.contains(root_entity) || !scene.is_active(root_entity) {
        return events;
    }
    director.ensure_initialized();
    if !director.playing
        || !dt.is_finite()
        || dt <= 0.0
        || !director.speed.is_finite()
        || director.speed <= 0.0
    {
        return events;
    }
    let timeline = director.timeline.sanitized();
    let total = timeline.effective_duration();
    if !total.is_finite() || total <= 0.0 {
        director.time = 0.0;
        director.playing = false;
        return events;
    }
    let prev_t = if director.time.is_finite() {
        director.time.clamp(0.0, total)
    } else {
        0.0
    };
    let raw_next = prev_t + dt * director.speed.min(1e6);
    let mut next_t = raw_next;
    if raw_next >= total {
        if director.looped {
            next_t = raw_next.rem_euclid(total);
        } else {
            next_t = total;
        }
    }
    let wrapped = raw_next >= total && director.looped;
    let eps = 1e-6;

    for (i, track) in timeline.tracks.iter().enumerate() {
        let Some(target) = path_of(scene, root_entity, &track.path) else {
            continue;
        };
        let start = track.start;
        let end = start + track.effective_duration();
        let inside_prev = prev_t + eps >= start && prev_t <= end + eps;
        let inside_next = next_t + eps >= start && next_t <= end + eps;

        match &track.kind {
            TimelineKind::Activation { active } => {
                if inside_next {
                    if !director.activation_prev.contains_key(&i) {
                        let current = scene.get(target).map(|o| o.active_self).unwrap_or(true);
                        director.activation_prev.insert(i, current);
                        scene.set_active(target, *active);
                    }
                } else if let Some(previous) = director.activation_prev.remove(&i) {
                    scene.set_active(target, previous);
                }
            }
            TimelineKind::Animation { clip, looped } => {
                let cd = clip.duration();
                if !(cd.is_finite() && cd > 0.0) {
                    director.clip_times.remove(&i);
                    continue;
                }
                let clip_loops = *looped || clip.looped;
                if !inside_next {
                    if inside_prev && !clip_loops && scene.contains(target) {
                        // Hold the final pose when a non-looping clip's window ends.
                        clip.sample(scene, target, cd);
                    }
                    director.clip_times.remove(&i);
                    continue;
                }
                let local_prev_raw = if inside_prev {
                    (prev_t - start).max(0.0)
                } else {
                    0.0
                };
                let local_next_raw = (next_t - start).max(0.0);
                let local_t = if clip_loops {
                    local_next_raw.rem_euclid(cd)
                } else {
                    local_next_raw.min(cd)
                };
                if scene.contains(target) {
                    clip.sample(scene, target, local_t);
                }
                if !clip.events.is_empty() {
                    let from = if clip_loops {
                        local_prev_raw
                    } else {
                        local_prev_raw.min(cd)
                    };
                    let to = if clip_loops {
                        local_next_raw
                    } else {
                        local_next_raw.min(cd)
                    };
                    if to > from || (wrapped && clip_loops && to <= from) {
                        let mut event_clip = clip.clone();
                        event_clip.looped = clip_loops;
                        // For a crossing step, collect tail and head events.
                        if to > from {
                            events.extend(collect_events_advanced(&event_clip, from, to));
                        } else {
                            let tail = collect_events_advanced(
                                &event_clip,
                                from,
                                from + (cd - from).max(0.0) + to + 1e-5,
                            );
                            events.extend(tail);
                        }
                    }
                }
                director.clip_times.insert(i, local_t);
            }
        }
    }

    if raw_next >= total && !director.looped {
        director.time = total;
        director.playing = false;
    } else {
        director.time = next_t.clamp(0.0, total);
    }
    events
}

/// Steps every active [`PlayableDirector`] in the scene and returns the animation events
/// they fired, in hierarchy order.
pub fn step_director(scene: &mut Scene, dt: f32) -> Vec<AnimationEvent> {
    let mut events = Vec::new();
    let mut entities: Vec<Entity> = Vec::new();
    scene.walk(|entity, _| entities.push(entity));
    for entity in entities {
        if !scene.is_active(entity) {
            continue;
        }
        let Some(mut director) = scene
            .get(entity)
            .and_then(|o| o.get::<PlayableDirector>())
            .cloned()
        else {
            continue;
        };
        let fired = step_playable_director(&mut director, scene, entity, dt);
        if let Some(obj) = scene.get_mut(entity) {
            if let Some(slot) = obj.get_mut::<PlayableDirector>() {
                *slot = director;
            }
        }
        events.extend(fired);
    }
    events
}
