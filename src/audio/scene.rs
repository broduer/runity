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
//! The bridge does not apply mixer buses, bus effects or one-shot voices; use the built-in
//! [`crate::audio::AudioEngine`] when those features are needed.

use std::collections::BTreeMap;
use std::path::Path;

use crate::audio::clip::clip_probe;
use crate::audio::runtime::{listener_from_scene, SceneMedia};
use crate::audio::{
    AudioClip, AudioSource, ClipHandle, CoreAudioClip, CoreAudioEngine, CoreAudioMixer,
    CoreAudioSource, NullAudioEngine, SpatialListener,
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
    /// active [`AudioListener`](crate::audio::AudioListener) are applied through the core mixer; mixer buses, bus effects
    /// and one-shot voices belong to the built-in backend and are not applied here.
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
/// pitch and spatial fields work the same as for clips. Mixer buses and bus effects are not
/// applied. Core voices are tagged with the entity id and the bridge passes silent placeholders
/// for inactive, paused, muted and stopped sources, so per-voice low-frequency filter and delay
/// state survives pausing, finishing or reordering another source.
pub struct SceneAudioEngine<B: CoreAudioEngine = NullAudioEngine> {
    mixer: CoreAudioMixer,
    backend: B,
    buffer: Vec<f32>,
    buffer_format: (u32, u16),
    clips: ClipCache,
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
        let mixer = CoreAudioMixer::new(sample_rate, channels);
        Self {
            buffer_format: (mixer.sample_rate, mixer.channels),
            mixer,
            backend: NullAudioEngine::new(),
            buffer: Vec::new(),
            clips: ClipCache::default(),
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
            mixer: self.mixer,
            backend,
            buffer: self.buffer,
            buffer_format: self.buffer_format,
            clips: self.clips,
            downmix_presets: self.downmix_presets,
        }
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
        &self.mixer
    }

    /// Mutably borrows the core mixer. The engine applies the effective output sample rate and
    /// channel count from the mixer on the next mix. If the format changes while frames are
    /// buffered, the next mix clears the old-format buffer before it appends samples.
    pub fn mixer_mut(&mut self) -> &mut CoreAudioMixer {
        &mut self.mixer
    }

    /// Effective output sample rate in frames per second (Hz).
    pub fn sample_rate(&self) -> u32 {
        self.mixer.sample_rate.max(1)
    }

    /// Effective output channel count (`1` = mono, `2` = stereo, `3..=32` = wide).
    pub fn channels(&self) -> u16 {
        self.mixer.channels.clamp(1, 32)
    }

    /// Returns the active WAVE speaker mask for output layouts wider than stereo.
    ///
    /// This is the explicit mask when valid for the channel count, or the default 5.1
    /// (`0x3F`) / 7.1 (`0x63F`) mask for 6 / 8 output channels.
    pub fn channel_mask(&self) -> Option<u32> {
        self.mixer.channel_mask()
    }

    /// Replaces the target WAVE speaker mask for output layouts wider than stereo.
    pub fn set_channel_mask(&mut self, mask: u32) {
        self.mixer.set_channel_mask(mask);
    }

    /// Sets the target WAVE speaker mask and returns the engine.
    pub fn with_channel_mask(mut self, mask: u32) -> Self {
        self.set_channel_mask(mask);
        self
    }

    /// Returns the downmix options used for masked folds and wide targets with an LFE lane or
    /// channel matrix.
    pub fn downmix_options(&self) -> ::audio::DownmixOptions {
        self.mixer.downmix_options()
    }

    /// Replaces the downmix options used by later mixes and offline renders.
    pub fn set_downmix_options(&mut self, options: ::audio::DownmixOptions) {
        self.mixer.set_downmix_options(options);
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
            self.mixer.clear_voice_state(entity);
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
            self.mixer.clear_voice_state(entity);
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
    /// center gain, and mono output uses the center gain. The backend receives one
    /// `update(rendered_seconds)` call per mix that produces frames, where
    /// `rendered_seconds` is the produced frame count divided by the output sample rate
    /// (capped at 30 seconds and rounded to whole frames).
    pub fn mix(&mut self, scene: &mut Scene, dt: f32) -> usize {
        if !dt.is_finite() || dt <= 0.0 {
            return 0;
        }
        self.normalize_mixer();
        let sr = self.mixer.sample_rate as usize;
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
    /// output sample rate and channels, so `play_on_awake` sources start at frame zero. Spatial
    /// fields and the first active [`AudioListener`](crate::audio::AudioListener) in the scene
    /// apply to the offline render.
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
            .with_channel_mask(self.mixer.channel_mask);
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
        self.mixer.sample_rate = self.mixer.sample_rate.max(1);
        self.mixer.channels = self.mixer.channels.clamp(1, 32);
    }

    fn render_scene(&mut self, scene: &mut Scene, frames: usize) -> bool {
        if frames == 0 {
            return false;
        }
        let channels = self.mixer.channels.clamp(1, 32) as usize;
        let Some(expected_len) = frames.checked_mul(channels) else {
            return false;
        };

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

        enum Slot {
            Real(CoreAudioSource),
            Paused,
            Stopped,
        }
        let mut voice_entities: Vec<(Entity, usize)> = Vec::new();
        let mut voices: Vec<CoreAudioSource> = Vec::new();
        for entity in entity_ids {
            let position = scene.position(entity);
            let active = scene.is_active(entity);
            let slot = if !active {
                Slot::Stopped
            } else if let Some(src) = scene_source_mut(scene, entity) {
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
            match slot {
                Slot::Real(mut voice) => {
                    voice.set_voice_key(Some(entity));
                    let index = voices.len();
                    voices.push(voice);
                    voice_entities.push((entity, index));
                }
                Slot::Paused => {
                    let mut voice = CoreAudioSource::silent();
                    voice.set_voice_key(Some(entity));
                    voice.play();
                    voice.pause();
                    voices.push(voice);
                }
                Slot::Stopped => {
                    let mut voice = CoreAudioSource::silent();
                    voice.set_voice_key(Some(entity));
                    voices.push(voice);
                }
            }
        }

        let mixed = self.mixer.mix_with_listener(&mut voices, frames, listener);
        for &(entity, index) in &voice_entities {
            if let Some(voice) = voices.get(index) {
                if let Some(src) = scene_source_mut(scene, entity) {
                    write_voice_state(src, voice);
                }
            }
        }
        if mixed.len() == expected_len {
            let format = (self.mixer.sample_rate.max(1), channels as u16);
            if self.buffer_format != format {
                self.buffer.clear();
                self.buffer_format = format;
            }
            self.buffer.extend_from_slice(&mixed);
            true
        } else {
            false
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
