//! Offline/streaming audio engine.

use std::collections::BTreeMap;
use std::path::Path;

use crate::core::{Entity, Scene};
use crate::math::Vec3;

use ::audio::{DownmixOptions, DownmixPresetLibrary};

use crate::audio::clip::AudioClip;
use crate::audio::mixer::{process_bus, AudioMixer, MixerRuntime};

use super::playback::{
    listener_from_scene, render_clip_into, DownmixVoiceState, ListenerInfo, PlaybackParams,
};
use super::source::{AudioSource, OneShot};

fn scene_source_mut(scene: &mut Scene, entity: Entity) -> Option<&mut AudioSource> {
    scene.get_mut(entity)?.get_mut::<AudioSource>()
}

fn normalize_scene_volume(volume: f32) -> f32 {
    if volume.is_finite() {
        volume.clamp(0.0, 8.0)
    } else {
        0.0
    }
}

fn normalize_scene_pitch(pitch: f32) -> f32 {
    if pitch.is_finite() && pitch > 0.0 {
        pitch.clamp(0.01, 16.0)
    } else {
        1.0
    }
}

fn sanitize_scene_cursor(time: f32) -> f32 {
    if time.is_finite() && time > 0.0 {
        time
    } else {
        0.0
    }
}

/// Offline/streaming audio engine. `mix` renders `dt` seconds of audio from the scene's
/// AudioSources plus queued one-shots into an internal interleaved buffer; call
/// [`AudioEngine::take_buffer`] to drain it, or use [`AudioEngine::render_to_wav`] for a
/// complete offline bounce. Scene sources can also be controlled with [`AudioEngine::play`],
/// [`AudioEngine::pause`], [`AudioEngine::stop`], [`AudioEngine::set_volume`] and
/// [`AudioEngine::set_pitch`].
pub struct AudioEngine {
    /// Output sample rate in Hz.
    pub sample_rate: u32,
    /// Output channels (1 = mono, 2 = stereo; wider layouts use `channel_mask`, with 6
    /// channels defaulting to 5.1 and 8 channels defaulting to 7.1).
    pub channels: u16,
    /// Mixer holding the buses and effects used during rendering.
    pub mixer: AudioMixer,
    /// Final linear gain applied after the Master bus.
    pub master_volume: f32,
    /// Per-speaker gains, delays and bass management for masked downmixes and wide LFE
    /// outputs.
    pub downmix: DownmixOptions,
    /// Optional target WAVE speaker mask for output layouts wider than stereo. Zero means
    /// unspecified: 6-channel output uses 5.1 (`0x3F`), 8-channel output uses 7.1 (`0x63F`),
    /// and other wide outputs keep positional channel order. An explicitly set mask applies
    /// only when valid for the output channel count.
    channel_mask: u32,
    buffer: Vec<f32>,
    /// Active one-shot voices; finished voices are removed as they are mixed.
    pub one_shots: Vec<OneShot>,
    filter_state: MixerRuntime,
    downmix_presets: DownmixPresetLibrary,
    downmix_states: BTreeMap<u64, DownmixVoiceState>,
    one_shot_states: Vec<Option<DownmixVoiceState>>,
    /// World-space position of the listener used by the most recent [`AudioEngine::mix`] call,
    /// or `None` when no active listener was found.
    pub last_listener: Option<Vec3>,
}

impl Default for AudioEngine {
    fn default() -> Self {
        Self::new(44_100)
    }
}

impl AudioEngine {
    /// Creates an engine at `sample_rate` Hz (`0` selects `44_100`; values are capped at
    /// `384_000`) with stereo output, a default [`AudioMixer`], and `1.0` master volume.
    pub fn new(sample_rate: u32) -> Self {
        let sample_rate = if sample_rate == 0 {
            44_100
        } else {
            sample_rate.min(384_000)
        };
        Self {
            sample_rate,
            channels: 2,
            mixer: AudioMixer::new(),
            master_volume: 1.0,
            downmix: DownmixOptions::default(),
            channel_mask: 0,
            buffer: Vec::new(),
            one_shots: Vec::new(),
            filter_state: MixerRuntime::default(),
            downmix_presets: DownmixPresetLibrary::with_builtins(),
            downmix_states: BTreeMap::new(),
            one_shot_states: Vec::new(),
            last_listener: None,
        }
    }

    /// Replaces the mixer and ensures that a `Master` bus exists.
    pub fn with_mixer(mut self, mixer: AudioMixer) -> Self {
        self.mixer = mixer;
        if self.mixer.bus("Master").is_none() {
            self.mixer.ensure_bus("Master");
        }
        self
    }

    /// Sets the output channel count, clamped to `1..=8`.
    pub fn with_channels(mut self, channels: u16) -> Self {
        self.channels = channels.clamp(1, 8);
        self
    }

    /// Sets the target WAVE speaker mask used for output layouts wider than stereo and
    /// returns the engine.
    ///
    /// With a valid mask that includes the low-frequency lane (bit `3`), wide output runs the
    /// shared wide LFE processor: matching source speakers map to their target lanes and the
    /// processed low-frequency path goes to the target low-frequency lane. Six-channel output
    /// with no mask defaults to 5.1 (`0x3F`) and eight-channel output defaults to 7.1 (`0x63F`).
    /// A non-zero mask that is invalid for the output channel count disables wide LFE
    /// processing.
    pub fn with_channel_mask(mut self, mask: u32) -> Self {
        self.channel_mask = mask;
        self
    }

    /// Replaces the target WAVE speaker mask for output layouts wider than stereo.
    pub fn set_channel_mask(&mut self, mask: u32) {
        self.channel_mask = mask;
    }

    /// Returns the active WAVE speaker mask for output layouts wider than stereo.
    ///
    /// This is the explicit mask when valid for the output channel count, or the default 5.1
    /// (`0x3F`) / 7.1 (`0x63F`) mask for 6 / 8 output channels. Returns `None` for mono/stereo
    /// output, other channel counts without an explicit mask, or an invalid non-zero mask.
    pub fn channel_mask(&self) -> Option<u32> {
        let out_channels = self.channels.clamp(1, 8) as usize;
        let mask = self.effective_output_mask(out_channels);
        (mask != 0).then_some(mask)
    }

    fn effective_output_mask(&self, channels: usize) -> u32 {
        if channels <= 2 {
            return 0;
        }
        if self.channel_mask != 0 {
            return if ::audio::is_valid_channel_mask(self.channel_mask, channels as u16) {
                self.channel_mask
            } else {
                0
            };
        }
        match channels {
            6 => 0x3F,
            8 => 0x63F,
            _ => 0,
        }
    }

    /// Sets the downmix options used for masked multichannel folds and returns the engine.
    ///
    /// The options are sanitized so negative or non-finite gains become `0.0`.
    pub fn with_downmix_options(mut self, options: DownmixOptions) -> Self {
        self.downmix = options.sanitized();
        self
    }

    /// Replaces the downmix options used by later mixes.
    pub fn set_downmix_options(&mut self, options: DownmixOptions) {
        self.downmix = options.sanitized();
    }

    /// Returns the downmix options used for masked folds.
    pub fn downmix_options(&self) -> DownmixOptions {
        self.downmix
    }

    /// Returns the named downmix presets known to this engine.
    pub fn downmix_presets(&self) -> &DownmixPresetLibrary {
        &self.downmix_presets
    }

    /// Mutably borrows the named downmix presets.
    pub fn downmix_presets_mut(&mut self) -> &mut DownmixPresetLibrary {
        &mut self.downmix_presets
    }

    /// Replaces the named downmix preset library.
    pub fn set_downmix_presets(&mut self, presets: DownmixPresetLibrary) {
        self.downmix_presets = presets;
    }

    /// Adds or replaces a named downmix preset and returns the previous options, if any.
    pub fn define_downmix_preset(
        &mut self,
        name: impl Into<String>,
        options: DownmixOptions,
    ) -> Option<DownmixOptions> {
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
        self.downmix_presets = DownmixPresetLibrary::load(path)?;
        Ok(())
    }

    /// Queues a non-spatial one-shot on the Master bus.
    pub fn play_one_shot(&mut self, clip: AudioClip, volume: f32, pitch: f32) {
        self.play_one_shot_with(clip, volume, pitch, "Master", None, 0.0, 1.0, 500.0);
    }

    /// Queues a one-shot routed to a named bus. Unknown buses are created automatically.
    pub fn play_one_shot_on(&mut self, clip: AudioClip, volume: f32, pitch: f32, bus: &str) {
        self.play_one_shot_with(clip, volume, pitch, bus, None, 0.0, 1.0, 500.0);
    }

    /// Queues a spatial one-shot at a world position.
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

    /// General one-shot entry point.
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
        let bus = if bus.is_empty() { "Master" } else { bus };
        if self.mixer.bus(bus).is_none() {
            self.mixer.ensure_bus(bus);
        }
        self.one_shots.push(OneShot {
            clip,
            volume,
            pitch,
            bus: bus.to_string(),
            time: 0.0,
            position,
            spatial_blend,
            min_distance,
            max_distance,
        });
    }

    /// Stops and removes every queued or active one-shot voice. Scene [`AudioSource`]
    /// playback is not affected.
    pub fn stop_all_one_shots(&mut self) {
        self.one_shots.clear();
        self.one_shot_states.clear();
    }

    /// Drains and returns the interleaved samples rendered since the last drain.
    pub fn take_buffer(&mut self) -> Vec<f32> {
        std::mem::take(&mut self.buffer)
    }

    /// Discards all rendered samples waiting in the output buffer without stopping playback.
    pub fn clear_buffer(&mut self) {
        self.buffer.clear();
    }

    /// Number of frames currently waiting in the output buffer.
    pub fn buffered_frames(&self) -> usize {
        let ch = self.channels.max(1) as usize;
        self.buffer.len() / ch
    }

    /// Starts or resumes the scene [`AudioSource`] on `entity`.
    ///
    /// Sets `started` and `playing` without rewinding, so a paused source resumes from its
    /// cursor and a stopped source starts at zero. Negative or non-finite cursors become zero.
    /// Returns `false` when the entity or its source is missing.
    pub fn play(&mut self, scene: &mut Scene, entity: Entity) -> bool {
        let Some(src) = scene_source_mut(scene, entity) else {
            return false;
        };
        let reset_state = !src.playing && src.time <= 0.0;
        src.started = true;
        src.playing = true;
        src.time = sanitize_scene_cursor(src.time);
        if reset_state {
            self.downmix_states.remove(&entity);
        }
        true
    }

    /// Pauses the scene [`AudioSource`] on `entity`, keeping its cursor.
    ///
    /// Negative or non-finite cursors become zero. Returns `false` when the entity or its
    /// source is missing.
    pub fn pause(&mut self, scene: &mut Scene, entity: Entity) -> bool {
        let Some(src) = scene_source_mut(scene, entity) else {
            return false;
        };
        src.started = true;
        src.playing = false;
        src.time = sanitize_scene_cursor(src.time);
        true
    }

    /// Stops the scene [`AudioSource`] on `entity` and resets its cursor to zero.
    ///
    /// Returns `false` when the entity or its source is missing.
    pub fn stop(&mut self, scene: &mut Scene, entity: Entity) -> bool {
        let Some(src) = scene_source_mut(scene, entity) else {
            return false;
        };
        src.started = true;
        src.playing = false;
        src.time = 0.0;
        self.downmix_states.remove(&entity);
        true
    }

    /// Sets the linear volume of the scene [`AudioSource`] on `entity`.
    ///
    /// Finite volume clamps to `0.0..=8.0` and non-finite volume becomes `0.0`, matching
    /// rendering. Returns `false` when the entity or its source is missing.
    pub fn set_volume(&mut self, scene: &mut Scene, entity: Entity, volume: f32) -> bool {
        let Some(src) = scene_source_mut(scene, entity) else {
            return false;
        };
        src.volume = normalize_scene_volume(volume);
        true
    }

    /// Sets the pitch multiplier of the scene [`AudioSource`] on `entity`.
    ///
    /// Finite positive pitch clamps to `0.01..=16.0`; non-positive or non-finite pitch becomes
    /// `1.0`, matching rendering. Returns `false` when the entity or its source is missing.
    pub fn set_pitch(&mut self, scene: &mut Scene, entity: Entity, pitch: f32) -> bool {
        let Some(src) = scene_source_mut(scene, entity) else {
            return false;
        };
        src.pitch = normalize_scene_pitch(pitch);
        true
    }

    /// Advances audio by `dt` seconds and renders it into the internal buffer. Returns the
    /// number of frames produced. Non-finite or non-positive `dt` renders nothing.
    pub fn mix(&mut self, scene: &mut Scene, dt: f32) -> usize {
        if !dt.is_finite() || dt <= 0.0 {
            return 0;
        }
        let sr = self.sample_rate.max(1);
        let out_channels = self.channels.clamp(1, 8) as usize;
        let out_mask = self.effective_output_mask(out_channels);
        let frames = ((dt as f64 * sr as f64).round() as usize).min(sr as usize * 30);
        if frames == 0 {
            return 0;
        }

        let listener: Option<ListenerInfo> = listener_from_scene(scene);
        let mut source_entities: Vec<u64> = Vec::new();
        scene.walk(|entity, obj| {
            if !scene.is_active(entity) {
                return;
            }
            if obj.has::<AudioSource>() {
                source_entities.push(entity);
            }
        });
        self.last_listener = listener.map(|l| l.pos);

        // Make sure every referenced bus exists so routing is stable for this call.
        let mut referenced_buses: Vec<String> =
            self.mixer.buses.iter().map(|b| b.name.clone()).collect();
        for &entity in &source_entities {
            if let Some(src) = scene.get(entity).and_then(|o| o.get::<AudioSource>()) {
                referenced_buses.push(src.mixer_bus.clone());
            }
        }
        for shot in &self.one_shots {
            referenced_buses.push(shot.bus.clone());
        }
        for name in referenced_buses {
            let name = if name.is_empty() {
                "Master"
            } else {
                name.as_str()
            };
            if self.mixer.bus(name).is_none() {
                self.mixer.ensure_bus(name);
            }
        }

        let mut bus_buffers: BTreeMap<String, Vec<f32>> = BTreeMap::new();
        let buffer_len = frames * out_channels;
        for bus in &self.mixer.buses {
            bus_buffers.insert(bus.name.clone(), vec![0.0_f32; buffer_len]);
        }
        bus_buffers
            .entry("Master".to_string())
            .or_insert_with(|| vec![0.0_f32; buffer_len]);

        // Scene AudioSources.
        for &entity in &source_entities {
            let entity_pos = scene.position(entity);
            let Some(obj) = scene.get_mut(entity) else {
                self.downmix_states.remove(&entity);
                continue;
            };
            let Some(src) = obj.get_mut::<AudioSource>() else {
                self.downmix_states.remove(&entity);
                continue;
            };
            if src.is_stream_only() {
                // Stream-only sources belong to the core scene bridge; leave their state alone.
                self.downmix_states.remove(&entity);
                continue;
            }
            if !src.started {
                src.started = true;
                if src.play_on_awake && src.clip.is_some() {
                    src.playing = true;
                }
            }
            if !src.playing || src.mute {
                if !src.playing && src.time <= 0.0 {
                    self.downmix_states.remove(&entity);
                }
                continue;
            }
            let Some(clip) = src.clip.clone() else {
                src.playing = false;
                self.downmix_states.remove(&entity);
                continue;
            };
            if clip.is_empty() {
                src.playing = false;
                src.time = 0.0;
                self.downmix_states.remove(&entity);
                continue;
            }
            let bus_name = if src.mixer_bus.is_empty() {
                "Master".to_string()
            } else {
                src.mixer_bus.clone()
            };
            let params = PlaybackParams {
                volume: src.volume,
                pitch: src.pitch,
                looping: src.looped,
                position: Some(entity_pos),
                spatial_blend: src.spatial_blend,
                min_distance: src.min_distance,
                max_distance: src.max_distance,
                downmix: self.downmix,
            };
            let buf = bus_buffers
                .entry(bus_name)
                .or_insert_with(|| vec![0.0_f32; buffer_len]);
            let mut voice_state = self.downmix_states.remove(&entity);
            let (new_time, finished) = render_clip_into(
                &clip,
                src.time,
                &params,
                frames,
                sr,
                out_channels,
                out_mask,
                listener,
                buf,
                &mut voice_state,
            );
            if finished {
                src.playing = false;
                src.time = 0.0;
            } else {
                src.time = new_time;
                if let Some(state) = voice_state {
                    self.downmix_states.insert(entity, state);
                }
            }
        }
        self.downmix_states
            .retain(|entity, _| source_entities.contains(entity));

        // One-shots.
        let shots = std::mem::take(&mut self.one_shots);
        let old_states = std::mem::take(&mut self.one_shot_states);
        let mut old_states = old_states.into_iter();
        let mut kept = Vec::with_capacity(shots.len());
        let mut kept_states = Vec::with_capacity(shots.len());
        for mut shot in shots {
            let mut voice_state = old_states.next().flatten();
            if shot.clip.is_empty() {
                continue;
            }
            let bus_name = if shot.bus.is_empty() {
                "Master".to_string()
            } else {
                shot.bus.clone()
            };
            let params = PlaybackParams {
                volume: shot.volume,
                pitch: shot.pitch,
                looping: false,
                position: shot.position,
                spatial_blend: shot.spatial_blend,
                min_distance: shot.min_distance,
                max_distance: shot.max_distance,
                downmix: self.downmix,
            };
            let buf = bus_buffers
                .entry(bus_name)
                .or_insert_with(|| vec![0.0_f32; buffer_len]);
            let (new_time, finished) = render_clip_into(
                &shot.clip,
                shot.time,
                &params,
                frames,
                sr,
                out_channels,
                out_mask,
                listener,
                buf,
                &mut voice_state,
            );
            if !finished {
                shot.time = new_time;
                kept.push(shot);
                kept_states.push(voice_state);
            }
        }
        self.one_shots = kept;
        self.one_shot_states = kept_states;

        // Bus processing: non-master buses first, then Master, then master volume.
        let buses = self.mixer.buses.clone();
        let mut master_buf = bus_buffers
            .remove("Master")
            .unwrap_or_else(|| vec![0.0_f32; buffer_len]);
        for bus in buses.iter().filter(|b| b.name != "Master") {
            let Some(mut buf) = bus_buffers.remove(&bus.name) else {
                continue;
            };
            let state = self.filter_state.state_mut(&bus.name);
            process_bus(
                &mut buf,
                out_channels,
                sr,
                &bus.effects,
                bus.volume_db,
                bus.muted,
                state,
            );
            for (dst, src) in master_buf.iter_mut().zip(buf.iter()) {
                *dst += *src;
            }
        }
        let master = buses
            .iter()
            .find(|b| b.name == "Master")
            .cloned()
            .unwrap_or_else(|| crate::audio::mixer::MixerBus::new("Master"));
        {
            let state = self.filter_state.state_mut("Master");
            process_bus(
                &mut master_buf,
                out_channels,
                sr,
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
        for s in &mut master_buf {
            *s = if s.is_finite() {
                (*s * master_volume).clamp(-1.0, 1.0)
            } else {
                0.0
            };
        }
        self.buffer.extend_from_slice(&master_buf);
        frames
    }

    fn fresh_offline_engine(&self) -> AudioEngine {
        AudioEngine {
            sample_rate: self.sample_rate,
            channels: self.channels,
            mixer: self.mixer.clone(),
            master_volume: self.master_volume,
            downmix: self.downmix,
            channel_mask: self.channel_mask,
            buffer: Vec::new(),
            one_shots: self.one_shots.clone(),
            filter_state: MixerRuntime::default(),
            downmix_presets: self.downmix_presets.clone(),
            downmix_states: BTreeMap::new(),
            one_shot_states: Vec::new(),
            last_listener: None,
        }
    }

    /// Renders `duration` seconds of the scene from the start into a clip without
    /// disturbing this engine or the scene's playback state.
    pub fn render_to_buffer(&self, scene: &Scene, duration: f32) -> Result<AudioClip, String> {
        if !duration.is_finite() || duration <= 0.0 {
            return Err(format!("invalid render duration: {duration}"));
        }
        let sr = self.sample_rate.max(1);
        let total_frames = ((duration as f64 * sr as f64).round() as usize).min(sr as usize * 600);
        if total_frames == 0 {
            return Err("render duration is shorter than one sample".to_string());
        }
        let mut scene_clone = scene.clone();
        let mut ids = Vec::new();
        scene_clone.walk(|entity, obj| {
            if obj.has::<AudioSource>() {
                ids.push(entity);
            }
        });
        for id in ids {
            if let Some(src) = scene_clone
                .get_mut(id)
                .and_then(|o| o.get_mut::<AudioSource>())
            {
                src.playing = false;
                src.started = false;
                src.time = 0.0;
            }
        }
        let mut offline = self.fresh_offline_engine();
        let mut out: Vec<f32> = Vec::with_capacity(total_frames * offline.channels.max(1) as usize);
        let mut remaining = total_frames;
        while remaining > 0 {
            let chunk = remaining.min(1024);
            let dt = chunk as f32 / sr as f32;
            let produced = offline.mix(&mut scene_clone, dt);
            if produced == 0 {
                return Err("offline renderer produced no frames".to_string());
            }
            let buf = offline.take_buffer();
            out.extend_from_slice(&buf);
            remaining = remaining.saturating_sub(chunk);
        }
        let rendered = AudioClip::new("OfflineRender", sr, offline.channels, out);
        let mask = offline.effective_output_mask(offline.channels.clamp(1, 8) as usize);
        Ok(if mask != 0 {
            rendered.with_channel_mask(mask)
        } else {
            rendered
        })
    }

    /// Renders `duration` seconds of the scene to a 16-bit WAV file.
    pub fn render_to_wav(
        &self,
        scene: &Scene,
        duration: f32,
        path: impl AsRef<Path>,
    ) -> Result<(), String> {
        let clip = self.render_to_buffer(scene, duration)?;
        clip.save_wav(path)
    }

    /// Renders `duration` seconds of the scene to WAV bytes.
    pub fn render_to_wav_bytes(&self, scene: &Scene, duration: f32) -> Result<Vec<u8>, String> {
        let clip = self.render_to_buffer(scene, duration)?;
        clip.to_wav_bytes()
    }
}
