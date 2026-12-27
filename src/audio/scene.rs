//! Scene playback bridge to the standalone `audio` core crate.
//!
//! [`SceneAudioEngine`] walks active scene objects with an [`AudioSource`] component, converts
//! each clip into a shared [`ClipHandle`], controls a core [`CoreAudioSource`] through an
//! [`CoreAudioEngine`] backend, and renders the mix with a core [`CoreAudioMixer`]. Scene
//! components stay the source of truth for clip, volume, pitch, looping, play state and cursor,
//! so the bridge can be enabled or disabled between frames without losing position.
//!
//! The core mixer applies volume, pitch resampling, looping, channel conversion with
//! channel-mask-aware multichannel downmixing, spatial attenuation and lane-aware panning on
//! mono, stereo and wide masked output up to 32 channels (5.1 and 7.1 defaults). During
//! each mix, the first active object with an [`AudioListener`](crate::audio::AudioListener)
//! supplies the listener position and right direction, and every active scene
//! [`AudioSource`] contributes its world position plus `spatial_blend`, `min_distance` and
//! `max_distance` to the core [`SpatialListener`] and core source. Scene sources with a
//! `stream` handle and no clip stream WAV audio on demand through the core mixer.
//! Scene sources route to the bus named by `AudioSource::mixer_bus` (unknown buses are created
//! on demand), one-shot voices added with `play_one_shot*` mix through the same buses, and the
//! engine applies each bus's volume, mute and effects before the Master bus and
//! `master_volume`, matching the built-in [`crate::audio::AudioEngine`].

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::audio::clip::clip_probe;
use crate::audio::runtime::{listener_from_scene, SceneMedia};
use crate::audio::{
    process_bus, AudioClip, AudioMixer, AudioSource, ClipHandle, CoreAudioClip, CoreAudioEngine,
    CoreAudioMixer, CoreAudioSource, MixerBus, MixerRuntime, NullAudioEngine, OneShot,
    SpatialListener,
};
use crate::core::{Entity, Scene};
use crate::math::Vec3;

#[derive(Copy, Clone, PartialEq, Eq)]
struct ClipIdentity {
    ptr: usize,
    len: usize,
    sample_rate: u32,
    channels: u16,
    channel_mask: u32,
    probe: [u32; 3],
}

impl ClipIdentity {
    fn new(clip: &AudioClip) -> Self {
        let channels = clip.channels.max(1);
        let channel_count = channels as usize;
        let len = clip.samples.len() - clip.samples.len() % channel_count;
        Self {
            ptr: clip.samples.as_ptr() as usize,
            len,
            sample_rate: clip.sample_rate,
            channels,
            channel_mask: clip.channel_mask,
            probe: clip_probe(clip),
        }
    }
}

struct CachedClip {
    identity: ClipIdentity,
    handle: ClipHandle,
}

impl CachedClip {
    fn from_clip(clip: &AudioClip) -> Self {
        Self {
            identity: ClipIdentity::new(clip),
            handle: ClipHandle::new(clip.to_core()),
        }
    }
}

const ONE_SHOT_KEY_FLAG: u64 = 1u64 << 63;

fn normalize_bus_name(name: &str) -> String {
    if name.is_empty() {
        "Master".to_string()
    } else {
        name.to_string()
    }
}

#[derive(Default)]
struct ClipCache {
    clips: BTreeMap<Entity, CachedClip>,
}

impl ClipCache {
    fn handle(&mut self, entity: Entity, clip: &AudioClip) -> ClipHandle {
        let identity = ClipIdentity::new(clip);
        if let Some(cached) = self.clips.get(&entity) {
            if cached.identity == identity {
                return cached.handle.clone();
            }
        }
        let handle = ClipHandle::new(clip.to_core());
        self.clips.insert(
            entity,
            CachedClip {
                identity,
                handle: handle.clone(),
            },
        );
        handle
    }

    fn prune(&mut self, scene: &Scene) {
        self.clips.retain(|entity, _| {
            scene
                .get(*entity)
                .and_then(|obj| obj.get::<AudioSource>())
                .and_then(|src| src.clip.as_ref())
                .map(|clip| !clip.is_empty())
                .unwrap_or(false)
        });
    }

    fn refresh(&mut self, entity: Entity) -> bool {
        self.clips.remove(&entity).is_some()
    }

    fn refresh_all(&mut self) {
        self.clips.clear();
    }
}

/// Selects which engine renders active scene [`AudioSource`] components during
/// [`Engine::update`](crate::engine::Engine::update).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum SceneAudioBackend {
    /// Runity's built-in scene mixer with buses, bus effects, spatial mixing and one-shots.
    #[default]
    Builtin,
    /// The standalone `audio` core crate, driven by [`SceneAudioEngine`].
    ///
    /// In this mode [`Engine::update`](crate::engine::Engine::update) mixes active scene
    /// [`AudioSource`] components into [`SceneAudioEngine`]'s buffer. Spatial fields and the
    /// active [`AudioListener`](crate::audio::AudioListener), mixer buses, bus effects and
    /// one-shot voices are applied through the core mixer and bus processing.
    Core,
}

/// Scene playback engine backed by the deterministic `audio` core crate.
///
/// Each active scene object with an [`AudioSource`] component (the first one on the object)
/// becomes a core [`CoreAudioSource`] voice while it plays. Scene components keep volume,
/// pitch, looping, clip, play state and cursor, and the bridge writes advanced cursors and
/// finished state back after every mix. Clips convert once and cache per entity, and every
/// voice references its clip through a shared [`ClipHandle`]. The cache checks a cheap clip
/// identity (sample-buffer pointer, effective sample count, sample rate, channel count, channel
/// mask and the first, middle and last samples), so most replacements refresh automatically.
/// Call [`Self::refresh_clip`] or [`Self::refresh_clips`] after editing samples in place or
/// when a replacement is not detected.
///
/// [`Self::play`], [`Self::pause`], [`Self::stop`], [`Self::set_volume`] and [`Self::set_pitch`]
/// apply commands through the configured core [`CoreAudioEngine`] backend (a
/// [`NullAudioEngine`] by default). [`Self::mix`] advances the backend clock and renders
/// `dt` seconds through the core [`CoreAudioMixer`]. The backend type parameter defaults to
/// [`NullAudioEngine`]; use [`Self::with_backend`] to install another engine, then inspect it
/// with [`Self::backend`] or [`Self::backend_mut`].
///
/// The core mixer handles volume, pitch resampling, looping, mono/stereo/wide conversion,
/// channel-mask-aware multichannel downmixing, the wide LFE bus, spatial attenuation and
/// lane-aware panning. Each
/// mix reads the first active [`AudioListener`](crate::audio::AudioListener) for listener
/// position and right direction, and each active source's world position, `spatial_blend`,
/// `min_distance` and `max_distance` for attenuation and panning. Scene sources with no clip
/// and a `stream` [`CoreWavStream`](crate::audio::CoreWavStream) handle play on demand: only
/// the frames the mixer requests decode, while transport commands, cursor write-back, looping,
/// pitch and spatial fields work the same as for clips. Sources route to their `mixer_bus`
/// (empty names use `Master`; unknown buses are created on demand), one-shots route by bus,
/// and each bus's effects, dB volume and mute run before the Master bus and `master_volume`,
/// matching the built-in engine. Core voices are tagged with the entity id and the bridge
/// passes silent placeholders for inactive, paused, muted and stopped sources, so per-voice
/// low-frequency filter and delay state survives pausing, finishing or reordering another
/// source.
pub struct SceneAudioEngine<B: CoreAudioEngine = NullAudioEngine> {
    core_mixer: CoreAudioMixer,
    /// Mixer buses and effects applied during rendering. `Master` always exists; unknown buses
    /// referenced by scene sources or one-shots are created on demand. `0 dB` is unity.
    pub mixer: AudioMixer,
    /// Final linear gain applied after the Master bus, clamped to `0.0..=4.0` at render time
    /// (`1.0` is unity, non-finite values become `0.0`).
    pub master_volume: f32,
    /// Active one-shot voices; finished voices are removed as they are mixed.
    pub one_shots: Vec<OneShot>,
    backend: B,
    buffer: Vec<f32>,
    buffer_format: (u32, u16),
    clips: ClipCache,
    bus_mixers: BTreeMap<String, CoreAudioMixer>,
    filter_state: MixerRuntime,
    one_shot_caches: Vec<Option<CachedClip>>,
    one_shot_keys: Vec<u64>,
    next_one_shot_key: u64,
    downmix_presets: ::audio::DownmixPresetLibrary,
}

impl Default for SceneAudioEngine {
    fn default() -> Self {
        Self::new(44_100, 2)
    }
}

impl SceneAudioEngine<NullAudioEngine> {
    /// Creates an engine with output `sample_rate` and `channels`, and a [`NullAudioEngine`]
    /// backend.
    ///
    /// A zero sample rate becomes `1` and channels clamp to `1..=32`, matching the core mixer.
    /// Six-channel output defaults to 5.1 (`0x3F`) and eight-channel output defaults to 7.1
    /// (`0x63F`) for wide LFE processing; use [`Self::with_channel_mask`] to choose another
    /// valid layout.
    pub fn new(sample_rate: u32, channels: u16) -> Self {
        let core_mixer = CoreAudioMixer::new(sample_rate, channels);
        Self {
            buffer_format: (core_mixer.sample_rate, core_mixer.channels),
            core_mixer,
            mixer: AudioMixer::new(),
            master_volume: 1.0,
            one_shots: Vec::new(),
            backend: NullAudioEngine::new(),
            buffer: Vec::new(),
            clips: ClipCache::default(),
            bus_mixers: BTreeMap::new(),
            filter_state: MixerRuntime::default(),
            one_shot_caches: Vec::new(),
            one_shot_keys: Vec::new(),
            next_one_shot_key: 0,
            downmix_presets: ::audio::DownmixPresetLibrary::with_builtins(),
        }
    }
}

impl<B: CoreAudioEngine> SceneAudioEngine<B> {
    /// Replaces the core backend that receives transport and parameter commands.
    ///
    /// Mixing always uses the engine's core mixer, so the backend does not have to render
    /// samples or open an audio device. Already buffered samples are kept.
    pub fn with_backend<E: CoreAudioEngine>(self, backend: E) -> SceneAudioEngine<E> {
        SceneAudioEngine {
            core_mixer: self.core_mixer,
            mixer: self.mixer,
            master_volume: self.master_volume,
            one_shots: self.one_shots,
            backend,
            buffer: self.buffer,
            buffer_format: self.buffer_format,
            clips: self.clips,
            bus_mixers: self.bus_mixers,
            filter_state: self.filter_state,
            one_shot_caches: self.one_shot_caches,
            one_shot_keys: self.one_shot_keys,
            next_one_shot_key: self.next_one_shot_key,
            downmix_presets: self.downmix_presets,
        }
    }

    /// Replaces the bus/effects mixer and ensures that a `Master` bus exists.
    pub fn with_mixer(mut self, mixer: AudioMixer) -> Self {
        self.mixer = mixer;
        self.mixer.ensure_bus("Master");
        self
    }

    /// Sets the final linear gain applied after the Master bus and returns the engine.
    pub fn with_master_volume(mut self, master_volume: f32) -> Self {
        self.master_volume = master_volume;
        self
    }

    /// Borrows the core backend that receives transport, parameter and clock updates.
    pub fn backend(&self) -> &B {
        &self.backend
    }

    /// Mutably borrows the core backend that receives transport, parameter and clock updates.
    pub fn backend_mut(&mut self) -> &mut B {
        &mut self.backend
    }

    /// Borrows the core mixer that determines the output sample rate and channel count.
    pub fn mixer(&self) -> &CoreAudioMixer {
        &self.core_mixer
    }

    /// Mutably borrows the core mixer. The engine applies the effective output sample rate and
    /// channel count from the mixer on the next mix. If the format changes while frames are
    /// buffered, the next mix clears the old-format buffer before it appends samples.
    pub fn mixer_mut(&mut self) -> &mut CoreAudioMixer {
        &mut self.core_mixer
    }

    /// Effective output sample rate in frames per second (Hz).
    pub fn sample_rate(&self) -> u32 {
        self.core_mixer.sample_rate.max(1)
    }

    /// Effective output channel count (`1` = mono, `2` = stereo, `3..=32` = wide).
    pub fn channels(&self) -> u16 {
        self.core_mixer.channels.clamp(1, 32)
    }

    /// Returns the active WAVE speaker mask for output layouts wider than stereo.
    ///
    /// This is the explicit mask when valid for the channel count, or the default 5.1
    /// (`0x3F`) / 7.1 (`0x63F`) mask for 6 / 8 output channels.
    pub fn channel_mask(&self) -> Option<u32> {
        self.core_mixer.channel_mask()
    }

    /// Replaces the target WAVE speaker mask for output layouts wider than stereo.
    pub fn set_channel_mask(&mut self, mask: u32) {
        self.core_mixer.set_channel_mask(mask);
    }

    /// Sets the target WAVE speaker mask and returns the engine.
    pub fn with_channel_mask(mut self, mask: u32) -> Self {
        self.set_channel_mask(mask);
        self
    }

    /// Returns the downmix options used for masked folds and wide targets with an LFE lane or
    /// channel matrix.
    pub fn downmix_options(&self) -> ::audio::DownmixOptions {
        self.core_mixer.downmix_options()
    }

    /// Replaces the downmix options used by later mixes and offline renders.
    pub fn set_downmix_options(&mut self, options: ::audio::DownmixOptions) {
        self.core_mixer.set_downmix_options(options);
    }

    /// Sets the downmix options and returns the engine.
    pub fn with_downmix_options(mut self, options: ::audio::DownmixOptions) -> Self {
        self.set_downmix_options(options);
        self
    }

    /// Returns the named downmix presets known to this engine.
    pub fn downmix_presets(&self) -> &::audio::DownmixPresetLibrary {
        &self.downmix_presets
    }

    /// Mutably borrows the named downmix presets.
    pub fn downmix_presets_mut(&mut self) -> &mut ::audio::DownmixPresetLibrary {
        &mut self.downmix_presets
    }

    /// Replaces the named downmix preset library.
    pub fn set_downmix_presets(&mut self, presets: ::audio::DownmixPresetLibrary) {
        self.downmix_presets = presets;
    }

    /// Adds or replaces a named downmix preset and returns the previous options, if any.
    pub fn define_downmix_preset(
        &mut self,
        name: impl Into<String>,
        options: ::audio::DownmixOptions,
    ) -> Option<::audio::DownmixOptions> {
        self.downmix_presets.insert(name, options)
    }

    /// Applies a named downmix preset to this engine, returning `true` when it exists.
    pub fn use_downmix_preset(&mut self, name: &str) -> bool {
        let Some(options) = self.downmix_presets.get(name) else {
            return false;
        };
        self.set_downmix_options(options);
        true
    }

    /// Saves the named downmix presets to `path` as versioned JSON.
    pub fn save_downmix_presets(&self, path: impl AsRef<Path>) -> Result<(), String> {
        self.downmix_presets.save(path)
    }

    /// Loads named downmix presets from `path` and replaces the engine library.
    pub fn load_downmix_presets(&mut self, path: impl AsRef<Path>) -> Result<(), String> {
        self.downmix_presets = ::audio::DownmixPresetLibrary::load(path)?;
        Ok(())
    }

    /// Queues a non-spatial one-shot on the Master bus.
    ///
    /// Empty clips are ignored. The voice mixes from time zero on the next mix and is removed
    /// when it finishes; it uses this engine's downmix options, buses, effects and spatial
    /// listener like the built-in [`crate::audio::AudioEngine`].
    pub fn play_one_shot(&mut self, clip: AudioClip, volume: f32, pitch: f32) {
        self.play_one_shot_with(clip, volume, pitch, "Master", None, 0.0, 1.0, 500.0);
    }

    /// Queues a one-shot routed to a named bus. Unknown buses are created automatically.
    pub fn play_one_shot_on(&mut self, clip: AudioClip, volume: f32, pitch: f32, bus: &str) {
        self.play_one_shot_with(clip, volume, pitch, bus, None, 0.0, 1.0, 500.0);
    }

    /// Queues a spatial one-shot at a world position on the Master bus.
    pub fn play_one_shot_at(
        &mut self,
        clip: AudioClip,
        volume: f32,
        pitch: f32,
        position: Vec3,
        min_distance: f32,
        max_distance: f32,
    ) {
        self.play_one_shot_with(
            clip,
            volume,
            pitch,
            "Master",
            Some(position),
            1.0,
            min_distance,
            max_distance,
        );
    }

    /// General one-shot entry point with a bus name and optional spatial position.
    #[allow(clippy::too_many_arguments)]
    pub fn play_one_shot_with(
        &mut self,
        clip: AudioClip,
        volume: f32,
        pitch: f32,
        bus: &str,
        position: Option<Vec3>,
        spatial_blend: f32,
        min_distance: f32,
        max_distance: f32,
    ) {
        if clip.is_empty() {
            return;
        }
        let bus = normalize_bus_name(bus);
        if self.mixer.bus(&bus).is_none() {
            self.mixer.ensure_bus(&bus);
        }
        self.sync_one_shot_metadata();
        let key = self.alloc_one_shot_key();
        self.one_shots.push(OneShot {
            clip,
            volume,
            pitch,
            bus,
            time: 0.0,
            position,
            spatial_blend,
            min_distance,
            max_distance,
        });
        self.one_shot_caches.push(None);
        self.one_shot_keys.push(key);
    }

    /// Stops and removes every queued or active one-shot voice. Scene [`AudioSource`]
    /// playback is not affected.
    pub fn stop_all_one_shots(&mut self) {
        self.one_shots.clear();
        self.one_shot_caches.clear();
        self.one_shot_keys.clear();
    }

    /// Drains and returns the interleaved samples rendered since the last drain.
    pub fn take_buffer(&mut self) -> Vec<f32> {
        std::mem::take(&mut self.buffer)
    }

    /// Discards rendered samples waiting in the output buffer without stopping playback.
    pub fn clear_buffer(&mut self) {
        self.buffer.clear();
    }

    /// Number of frames currently waiting in the output buffer, using the channel count of the
    /// buffered format.
    pub fn buffered_frames(&self) -> usize {
        if self.buffer.is_empty() {
            0
        } else {
            self.buffer.len() / self.buffer_format.1.max(1) as usize
        }
    }

    /// Drops every cached core clip so the next mix or transport command converts scene clips
    /// again. Call this after editing clip samples in place through the scene component's
    /// public fields, or when a replacement reuses the old clip identity.
    pub fn refresh_clips(&mut self) {
        self.clips.refresh_all();
    }

    /// Drops the cached core clip for `entity` so the next mix or transport command converts
    /// its scene clip again. Returns `true` when a cached clip existed.
    ///
    /// Call this after editing the clip's samples in place or when a replacement reuses the
    /// old clip identity, or call [`Self::refresh_clips`] for every entity.
    pub fn refresh_clip(&mut self, entity: Entity) -> bool {
        self.clips.refresh(entity)
    }

    /// Starts or resumes the scene source on `entity` through the core [`CoreAudioEngine`]
    /// backend.
    ///
    /// A stopped source starts at frame zero; a paused source (not playing with a positive
    /// cursor) resumes from its cursor. The resulting play state and cursor are written back
    /// to the scene component. Returns `false` when `entity` or its [`AudioSource`] is missing.
    pub fn play(&mut self, scene: &mut Scene, entity: Entity) -> bool {
        let was_stopped = scene
            .get(entity)
            .and_then(|obj| obj.get::<AudioSource>())
            .map(|src| !src.playing && src.time <= 0.0)
            .unwrap_or(false);
        let Some(voice) = self.with_voice(scene, entity, |engine, voice| engine.play(voice)) else {
            return false;
        };
        if was_stopped {
            self.clear_voice_state_everywhere(entity);
        }
        write_back(scene, entity, &voice)
    }

    /// Pauses the scene source on `entity` through the core [`CoreAudioEngine`] backend,
    /// keeping its playback cursor. Returns `false` when the entity or source is missing.
    pub fn pause(&mut self, scene: &mut Scene, entity: Entity) -> bool {
        let Some(voice) = self.with_voice(scene, entity, |engine, voice| engine.pause(voice))
        else {
            return false;
        };
        write_back(scene, entity, &voice)
    }

    /// Stops the scene source on `entity` through the core [`CoreAudioEngine`] backend and
    /// resets its cursor to frame zero. Returns `false` when the entity or source is missing.
    pub fn stop(&mut self, scene: &mut Scene, entity: Entity) -> bool {
        let Some(voice) = self.with_voice(scene, entity, |engine, voice| engine.stop(voice)) else {
            return false;
        };
        let written = write_back(scene, entity, &voice);
        if written {
            self.clear_voice_state_everywhere(entity);
        }
        written
    }

    /// Sets the linear volume of the scene source on `entity` through the core
    /// [`CoreAudioEngine`] backend.
    ///
    /// The sanitized core value (`0.0..=8.0`; non-finite values become `0.0`) is written back to
    /// the scene component. Returns `false` when the entity or source is missing.
    pub fn set_volume(&mut self, scene: &mut Scene, entity: Entity, volume: f32) -> bool {
        let Some(voice) = self.with_voice(scene, entity, |engine, voice| {
            engine.set_volume(voice, volume)
        }) else {
            return false;
        };
        let Some(src) = scene_source_mut(scene, entity) else {
            return false;
        };
        src.volume = voice.volume;
        true
    }

    /// Sets the pitch multiplier of the scene source on `entity` through the core
    /// [`CoreAudioEngine`] backend.
    ///
    /// The sanitized core value (`0.01..=16.0`; non-positive or non-finite values become `1.0`)
    /// is written back to the scene component. Returns `false` when the entity or source is
    /// missing.
    pub fn set_pitch(&mut self, scene: &mut Scene, entity: Entity, pitch: f32) -> bool {
        let Some(voice) = self.with_voice(scene, entity, |engine, voice| {
            engine.set_pitch(voice, pitch)
        }) else {
            return false;
        };
        let Some(src) = scene_source_mut(scene, entity) else {
            return false;
        };
        src.pitch = voice.pitch;
        true
    }

    /// Advances scene playback by `dt` seconds and appends mixed interleaved samples to the
    /// output buffer. Returns the number of frames produced.
    ///
    /// Non-positive or non-finite values do nothing and return `0`. One call renders at most
    /// 30 seconds of output. On the first mix, an active source with `play_on_awake` set starts
    /// playing, matching the built-in engine. Active sources that are not playing or are muted
    /// stay silent; an empty clip stops its source and resets its cursor. When `clip` is `None`
    /// and a non-empty `stream` handle is set, the source plays on demand through the core
    /// mixer; an empty stream also stops and resets. A clip always takes precedence over a
    /// stream. The first active
    /// [`AudioListener`](crate::audio::AudioListener) supplies spatial listener position and
    /// right direction; sources with a
    /// position and non-zero `spatial_blend` are attenuated between `min_distance` and
    /// `max_distance` and panned per output lane: left-side speakers use the left gain,
    /// right-side speakers use the right gain, center and low-frequency speakers use the
    /// center gain, and mono output uses the center gain. Sources route to their `mixer_bus`,
    /// queued one-shots render through their own buses, then non-Master buses apply effects,
    /// volume and mute and sum into Master; Master applies its effects, volume and mute,
    /// `master_volume` scales the result and the final mix clamps to `-1.0..=1.0`. The backend
    /// receives one `update(rendered_seconds)` call per mix that produces frames, where
    /// `rendered_seconds` is the produced frame count divided by the output sample rate
    /// (capped at 30 seconds and rounded to whole frames).
    pub fn mix(&mut self, scene: &mut Scene, dt: f32) -> usize {
        if !dt.is_finite() || dt <= 0.0 {
            return 0;
        }
        self.normalize_mixer();
        let sr = self.core_mixer.sample_rate as usize;
        let frames = ((dt as f64 * sr as f64).round() as usize).min(sr.saturating_mul(30));
        if frames == 0 {
            return 0;
        }
        if self.render_scene(scene, frames) {
            self.backend.update((frames as f64 / sr as f64) as f32);
            frames
        } else {
            0
        }
    }

    /// Renders `duration` seconds of `scene` from the start into a core [`CoreAudioClip`] without
    /// changing the scene or this engine.
    ///
    /// The render uses fresh source runtime state and a temporary engine with this engine's
    /// output sample rate and channels, downmix options, channel mask, buses/effects,
    /// `master_volume` and queued one-shots, so `play_on_awake` sources start at frame zero and
    /// buffered one-shots start from their current cursor. Spatial fields and the first active
    /// [`AudioListener`](crate::audio::AudioListener) in the scene apply to the offline render.
    /// Durations that are non-positive or non-finite, or shorter than one output frame, return
    /// an error.
    pub fn render_to_buffer(&self, scene: &Scene, duration: f32) -> Result<CoreAudioClip, String> {
        if !duration.is_finite() || duration <= 0.0 {
            return Err(format!("invalid render duration: {duration}"));
        }
        let sr = self.sample_rate();
        let channels = self.channels();
        let total_frames =
            ((duration as f64 * sr as f64).round() as usize).min((sr as usize).saturating_mul(600));
        if total_frames == 0 {
            return Err("render duration is shorter than one sample".to_string());
        }
        let total_samples = total_frames
            .checked_mul(channels as usize)
            .ok_or_else(|| "offline render buffer is too large".to_string())?;
        let mut out = Vec::new();
        if out.try_reserve_exact(total_samples).is_err() {
            return Err("offline render buffer is too large".to_string());
        }

        let mut scene_clone = scene.clone();
        let mut ids = Vec::new();
        scene_clone.walk(|entity, obj| {
            if obj.has::<AudioSource>() {
                ids.push(entity);
            }
        });
        for id in ids {
            if let Some(src) = scene_source_mut(&mut scene_clone, id) {
                src.playing = false;
                src.started = false;
                src.time = 0.0;
            }
        }

        let mut offline = SceneAudioEngine::new(sr, channels)
            .with_downmix_options(self.downmix_options())
            .with_channel_mask(self.core_mixer.channel_mask)
            .with_mixer(self.mixer.clone())
            .with_master_volume(self.master_volume);
        offline.one_shots = self.one_shots.clone();
        let mut remaining = total_frames;
        while remaining > 0 {
            let chunk = remaining.min(1024);
            let rendered = offline.render_scene(&mut scene_clone, chunk);
            let buf = offline.take_buffer();
            if !rendered || buf.len() != chunk * channels as usize {
                return Err("offline renderer produced an incomplete buffer".to_string());
            }
            out.extend_from_slice(&buf);
            remaining -= chunk;
        }
        let clip = CoreAudioClip::new(out, sr, channels);
        Ok(if let Some(mask) = self.channel_mask() {
            clip.with_channel_mask(mask)
        } else {
            clip
        })
    }

    /// Renders `duration` seconds of `scene` from the start to 16-bit PCM WAV bytes using the
    /// core WAV writer. Scene playback state is not changed.
    pub fn render_to_wav_bytes(&self, scene: &Scene, duration: f32) -> Result<Vec<u8>, String> {
        let clip = self.render_to_buffer(scene, duration)?;
        clip.to_wav_bytes().map_err(|error| error.to_string())
    }

    /// Renders `duration` seconds of `scene` from the start to a 16-bit PCM WAV file at `path`.
    /// Scene playback state is not changed.
    pub fn render_to_wav(
        &self,
        scene: &Scene,
        duration: f32,
        path: impl AsRef<Path>,
    ) -> Result<(), String> {
        let clip = self.render_to_buffer(scene, duration)?;
        clip.write_wav(path.as_ref())
            .map_err(|error| error.to_string())
    }

    fn normalize_mixer(&mut self) {
        self.core_mixer.sample_rate = self.core_mixer.sample_rate.max(1);
        self.core_mixer.channels = self.core_mixer.channels.clamp(1, 32);
    }

    fn render_scene(&mut self, scene: &mut Scene, frames: usize) -> bool {
        if frames == 0 {
            return false;
        }
        self.normalize_mixer();
        self.mixer.ensure_bus("Master");
        let core_sr = self.core_mixer.sample_rate.max(1);
        let channels = self.core_mixer.channels.clamp(1, 32) as usize;
        let core_mask = self.core_mixer.channel_mask;
        let core_downmix = self.core_mixer.downmix.clone();
        let Some(expected_len) = frames.checked_mul(channels) else {
            return false;
        };

        #[derive(Default)]
        struct BusVoices {
            voices: Vec<CoreAudioSource>,
            scene: Vec<(Entity, usize)>,
            shots: Vec<(usize, usize)>,
        }

        let listener = listener_from_scene(scene).map(|listener| {
            SpatialListener::new(
                [listener.pos.x, listener.pos.y, listener.pos.z],
                [listener.right.x, listener.right.y, listener.right.z],
            )
        });
        let mut entity_ids: Vec<Entity> = Vec::new();
        scene.walk(|entity, obj| {
            if obj.has::<AudioSource>() {
                entity_ids.push(entity);
            }
        });
        self.clips.prune(scene);

        let mut buses: BTreeMap<String, BusVoices> = BTreeMap::new();
        let configured: Vec<String> = self
            .mixer
            .buses
            .iter()
            .map(|bus| bus.name.clone())
            .collect();
        for name in configured {
            buses.entry(name).or_default();
        }
        buses.entry("Master".to_string()).or_default();

        enum Slot {
            Real(CoreAudioSource),
            Paused,
            Stopped,
        }
        for entity in entity_ids {
            let position = scene.position(entity);
            let active = scene.is_active(entity);
            let mut slot_bus: Option<String> = None;
            let slot = if !active {
                slot_bus = scene
                    .get(entity)
                    .and_then(|obj| obj.get::<AudioSource>())
                    .map(|src| normalize_bus_name(&src.mixer_bus));
                Slot::Stopped
            } else if let Some(src) = scene_source_mut(scene, entity) {
                let bus = normalize_bus_name(&src.mixer_bus);
                slot_bus = Some(bus);
                let has_media_slot = src.clip.is_some() || src.stream.is_some();
                if !src.started {
                    src.started = true;
                    if src.play_on_awake && has_media_slot {
                        src.playing = true;
                    }
                }
                if !src.playing || src.mute {
                    if src.playing || src.time > 0.0 {
                        Slot::Paused
                    } else {
                        Slot::Stopped
                    }
                } else if src.resolved_media().is_none() {
                    src.playing = false;
                    if has_media_slot {
                        src.time = 0.0;
                    }
                    Slot::Stopped
                } else {
                    Slot::Real(self.voice_from_source(entity, src, position))
                }
            } else {
                Slot::Stopped
            };
            let bus = slot_bus.unwrap_or_else(|| "Master".to_string());
            if self.mixer.bus(&bus).is_none() {
                self.mixer.ensure_bus(&bus);
            }
            let entry = buses.entry(bus).or_default();
            match slot {
                Slot::Real(mut voice) => {
                    voice.set_voice_key(Some(entity));
                    let index = entry.voices.len();
                    entry.voices.push(voice);
                    entry.scene.push((entity, index));
                }
                Slot::Paused => {
                    let mut voice = CoreAudioSource::silent();
                    voice.set_voice_key(Some(entity));
                    voice.play();
                    voice.pause();
                    entry.voices.push(voice);
                }
                Slot::Stopped => {
                    let mut voice = CoreAudioSource::silent();
                    voice.set_voice_key(Some(entity));
                    entry.voices.push(voice);
                }
            }
        }

        self.sync_one_shot_metadata();
        let shots = std::mem::take(&mut self.one_shots);
        let shot_caches = std::mem::take(&mut self.one_shot_caches);
        let shot_keys = std::mem::take(&mut self.one_shot_keys);
        struct ShotEntry {
            shot: OneShot,
            cache: Option<CachedClip>,
            key: u64,
            alive: bool,
        }
        let mut shot_entries: Vec<ShotEntry> = Vec::new();
        for ((shot, cache), key) in shots.into_iter().zip(shot_caches).zip(shot_keys) {
            if shot.clip.is_empty() {
                continue;
            }
            let bus = normalize_bus_name(&shot.bus);
            if self.mixer.bus(&bus).is_none() {
                self.mixer.ensure_bus(&bus);
            }
            let identity = ClipIdentity::new(&shot.clip);
            let cache = match cache {
                Some(cached) if cached.identity == identity => cached,
                _ => CachedClip::from_clip(&shot.clip),
            };
            let mut voice = CoreAudioSource::new(cache.handle.clone());
            voice.set_volume(shot.volume);
            let pitch = if shot.pitch.is_finite() && shot.pitch > 0.001 {
                shot.pitch.clamp(0.01, 16.0)
            } else {
                1.0
            };
            voice.set_pitch(pitch);
            voice.set_looping(false);
            let rate = shot.clip.sample_rate as f64;
            let seconds = if shot.time.is_finite() && shot.time > 0.0 {
                shot.time as f64
            } else {
                0.0
            };
            voice.play();
            // Always seek (even to zero) so the voice epoch matches the built-in engine's
            // one-shot voice on every chunk and downmix filter state survives across mixes.
            voice.seek_frames(seconds * rate);
            if let Some(position) = shot.position {
                voice.set_position([position.x, position.y, position.z]);
            }
            voice.set_spatial(shot.spatial_blend, shot.min_distance, shot.max_distance);
            voice.set_voice_key(Some(key));
            let entry = buses.entry(bus).or_default();
            let voice_index = entry.voices.len();
            entry.voices.push(voice);
            let shot_index = shot_entries.len();
            entry.shots.push((shot_index, voice_index));
            shot_entries.push(ShotEntry {
                shot,
                cache: Some(cache),
                key,
                alive: true,
            });
        }

        let bus_config = self.mixer.clone();
        let active_buses: BTreeSet<String> = bus_config
            .buses
            .iter()
            .map(|bus| bus.name.clone())
            .chain(std::iter::once("Master".to_string()))
            .collect();
        self.bus_mixers
            .retain(|name, _| active_buses.contains(name));

        let mut raw_buses: BTreeMap<String, Vec<f32>> = BTreeMap::new();
        let mut buffers_ok = true;
        for (name, mut bus_voices) in buses {
            let mixed = if name == "Master" {
                self.core_mixer.mix_with_listener_unclipped(
                    &mut bus_voices.voices,
                    frames,
                    listener,
                )
            } else {
                let bus_mixer = self
                    .bus_mixers
                    .entry(name.clone())
                    .or_insert_with(|| CoreAudioMixer::new(core_sr, channels as u16));
                if bus_mixer.sample_rate != core_sr {
                    bus_mixer.sample_rate = core_sr;
                }
                if bus_mixer.channels != channels as u16 {
                    bus_mixer.channels = channels as u16;
                }
                if bus_mixer.channel_mask != core_mask {
                    bus_mixer.channel_mask = core_mask;
                }
                if bus_mixer.downmix != core_downmix {
                    bus_mixer.downmix = core_downmix.clone();
                }
                bus_mixer.mix_with_listener_unclipped(&mut bus_voices.voices, frames, listener)
            };
            if mixed.len() != expected_len {
                buffers_ok = false;
                continue;
            }
            for &(entity, index) in &bus_voices.scene {
                if let Some(voice) = bus_voices.voices.get(index) {
                    if let Some(src) = scene_source_mut(scene, entity) {
                        write_voice_state(src, voice);
                    }
                }
            }
            for &(shot_index, voice_index) in &bus_voices.shots {
                if let Some(entry) = shot_entries.get_mut(shot_index) {
                    if let Some(voice) = bus_voices.voices.get(voice_index) {
                        if voice.is_playing() {
                            entry.shot.time = voice.cursor_seconds() as f32;
                        } else {
                            entry.alive = false;
                        }
                    }
                }
            }
            raw_buses.insert(name, mixed);
        }

        let mut kept_shots = Vec::new();
        let mut kept_caches = Vec::new();
        let mut kept_keys = Vec::new();
        for entry in shot_entries {
            if entry.alive {
                kept_shots.push(entry.shot);
                kept_caches.push(entry.cache);
                kept_keys.push(entry.key);
            }
        }
        self.one_shots = kept_shots;
        self.one_shot_caches = kept_caches;
        self.one_shot_keys = kept_keys;
        if !buffers_ok {
            return false;
        }

        let mut master_buf = raw_buses
            .remove("Master")
            .unwrap_or_else(|| vec![0.0_f32; expected_len]);
        for bus in bus_config.buses.iter().filter(|bus| bus.name != "Master") {
            let Some(mut buf) = raw_buses.remove(&bus.name) else {
                continue;
            };
            let state = self.filter_state.state_mut(&bus.name);
            process_bus(
                &mut buf,
                channels,
                core_sr,
                &bus.effects,
                bus.volume_db,
                bus.muted,
                state,
            );
            for (dst, src) in master_buf.iter_mut().zip(buf.iter()) {
                *dst += *src;
            }
        }
        let master = bus_config
            .buses
            .iter()
            .find(|bus| bus.name == "Master")
            .cloned()
            .unwrap_or_else(|| MixerBus::new("Master"));
        {
            let state = self.filter_state.state_mut("Master");
            process_bus(
                &mut master_buf,
                channels,
                core_sr,
                &master.effects,
                master.volume_db,
                master.muted,
                state,
            );
        }
        let master_volume = if self.master_volume.is_finite() {
            self.master_volume.clamp(0.0, 4.0)
        } else {
            0.0
        };
        for sample in &mut master_buf {
            *sample = if sample.is_finite() {
                (*sample * master_volume).clamp(-1.0, 1.0)
            } else {
                0.0
            };
        }
        let format = (core_sr, channels as u16);
        if self.buffer_format != format {
            self.buffer.clear();
            self.buffer_format = format;
        }
        self.buffer.extend_from_slice(&master_buf);
        true
    }

    fn alloc_one_shot_key(&mut self) -> u64 {
        let id = self.next_one_shot_key;
        self.next_one_shot_key = self.next_one_shot_key.wrapping_add(1);
        ONE_SHOT_KEY_FLAG | (id & (ONE_SHOT_KEY_FLAG - 1))
    }

    fn sync_one_shot_metadata(&mut self) {
        let len = self.one_shots.len();
        self.one_shot_caches.truncate(len);
        while self.one_shot_caches.len() < len {
            self.one_shot_caches.push(None);
        }
        self.one_shot_keys.truncate(len);
        while self.one_shot_keys.len() < len {
            let key = self.alloc_one_shot_key();
            self.one_shot_keys.push(key);
        }
    }

    fn clear_voice_state_everywhere(&mut self, entity: Entity) {
        self.core_mixer.clear_voice_state(entity);
        for mixer in self.bus_mixers.values_mut() {
            mixer.clear_voice_state(entity);
        }
    }

    fn with_voice(
        &mut self,
        scene: &mut Scene,
        entity: Entity,
        command: impl FnOnce(&mut B, &mut CoreAudioSource),
    ) -> Option<CoreAudioSource> {
        let mut voice = self.read_voice(scene, entity)?;
        command(&mut self.backend, &mut voice);
        Some(voice)
    }

    fn read_voice(&mut self, scene: &Scene, entity: Entity) -> Option<CoreAudioSource> {
        let position = scene.position(entity);
        let src = scene.get(entity)?.get::<AudioSource>()?;
        Some(self.voice_from_source(entity, src, position))
    }

    fn voice_from_source(
        &mut self,
        entity: Entity,
        src: &AudioSource,
        position: Vec3,
    ) -> CoreAudioSource {
        let seconds = if src.time.is_finite() && src.time > 0.0 {
            src.time as f64
        } else {
            0.0
        };
        let (mut voice, rate) = match src.resolved_media() {
            Some(SceneMedia::Clip(clip)) => {
                let handle = self.clips.handle(entity, clip);
                let rate = handle.clip().sample_rate as f64;
                (CoreAudioSource::new(handle), rate)
            }
            Some(SceneMedia::Stream(stream)) => (
                CoreAudioSource::from_stream(stream.clone()),
                stream.sample_rate() as f64,
            ),
            None => (CoreAudioSource::silent(), 0.0),
        };
        voice.set_volume(src.volume);
        voice.set_pitch(src.pitch);
        voice.set_looping(src.looped);
        let cursor = seconds * rate;
        if src.playing {
            voice.play();
            voice.seek_frames(cursor);
        } else if seconds > 0.0 && rate > 0.0 {
            // A non-playing source with a positive cursor is paused; keep the cursor so
            // the next play command resumes from it.
            voice.play();
            voice.pause();
            voice.seek_frames(cursor);
        }
        voice.set_position([position.x, position.y, position.z]);
        voice.set_spatial(src.spatial_blend, src.min_distance, src.max_distance);
        voice.set_voice_key(Some(entity));
        voice
    }
}

fn scene_source_mut(scene: &mut Scene, entity: Entity) -> Option<&mut AudioSource> {
    scene.get_mut(entity)?.get_mut::<AudioSource>()
}

fn write_back(scene: &mut Scene, entity: Entity, voice: &CoreAudioSource) -> bool {
    let Some(src) = scene_source_mut(scene, entity) else {
        return false;
    };
    write_voice_state(src, voice);
    true
}

fn write_voice_state(src: &mut AudioSource, voice: &CoreAudioSource) {
    src.started = true;
    src.playing = voice.is_playing();
    src.time = voice.cursor_seconds() as f32;
}
