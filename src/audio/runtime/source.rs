//! AudioSource and AudioListener components and one-shot voices.

use serde::{Deserialize, Serialize};

use crate::math::Vec3;

use crate::audio::clip::AudioClip;
use crate::audio::CoreWavStream;

/// An audio source attached to a GameObject. The clip is embedded so scenes remain
/// self-contained and serializable.
///
/// A source can also carry a streaming `CoreWavStream` handle in `stream`. `clip` takes
/// precedence when both are set. Stream sources play on demand through
/// [`SceneAudioEngine`](crate::audio::SceneAudioEngine); the built-in
/// [`AudioEngine`](crate::audio::AudioEngine) backend leaves them silent.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AudioSource {
    /// Clip played by this source; `None` renders nothing (or plays `stream` through the core
    /// scene bridge).
    pub clip: Option<AudioClip>,
    /// Optional streaming WAV source (runtime-only, not serialized). `clip` takes precedence
    /// when both are set. Streams decode frames on demand through the core scene bridge.
    #[serde(skip)]
    pub stream: Option<CoreWavStream>,
    /// Linear volume (`1.0` is unity).
    pub volume: f32,
    /// Playback speed multiplier (also shifts pitch).
    pub pitch: f32,
    /// When `true`, playback wraps to the start when the clip ends.
    pub looped: bool,
    /// When `true`, playback starts automatically on the first mix.
    pub play_on_awake: bool,
    /// 0 = fully 2D, 1 = fully spatial relative to the listener.
    pub spatial_blend: f32,
    /// Distance within which spatial attenuation is at full volume, in world units.
    pub min_distance: f32,
    /// Distance at which spatial attenuation reaches zero, in world units.
    pub max_distance: f32,
    /// When `true`, the source is skipped during mixing while its playback state is kept.
    pub mute: bool,
    /// Name of the mixer bus this source routes to. Unknown buses are created on demand.
    pub mixer_bus: String,
    /// Whether the source is currently producing audio (runtime-only, not serialized).
    #[serde(skip)]
    pub playing: bool,
    /// Whether the source has been initialized for playback (runtime-only, not serialized).
    #[serde(skip)]
    pub started: bool,
    /// Playback cursor in clip-time seconds (advances by `pitch` per output second).
    #[serde(skip)]
    pub time: f32,
}

impl Default for AudioSource {
    fn default() -> Self {
        Self {
            clip: None,
            stream: None,
            volume: 1.0,
            pitch: 1.0,
            looped: false,
            play_on_awake: true,
            spatial_blend: 0.0,
            min_distance: 1.0,
            max_distance: 500.0,
            mute: false,
            mixer_bus: "Master".to_string(),
            playing: false,
            started: false,
            time: 0.0,
        }
    }
}

impl AudioSource {
    /// Creates a source that plays `clip` with default settings.
    pub fn new(clip: AudioClip) -> Self {
        Self {
            clip: Some(clip),
            ..Self::default()
        }
    }

    /// Creates a source that streams `stream` through the core scene bridge with default
    /// settings.
    pub fn from_stream(stream: CoreWavStream) -> Self {
        Self {
            stream: Some(stream),
            ..Self::default()
        }
    }

    /// Replaces the streaming source, clears any in-memory clip, and resets playback state.
    pub fn set_stream(&mut self, stream: Option<CoreWavStream>) {
        self.clip = None;
        self.stream = stream;
        self.playing = false;
        self.started = false;
        self.time = 0.0;
    }

    /// Sets the streaming source, clears any in-memory clip, and returns the source for
    /// chaining.
    pub fn with_stream(mut self, stream: CoreWavStream) -> Self {
        self.set_stream(Some(stream));
        self
    }

    /// Sets the linear volume (`1.0` is unity; rendering clamps it to `0.0..=8.0`).
    pub fn with_volume(mut self, volume: f32) -> Self {
        self.volume = volume;
        self
    }

    /// Sets the playback speed and pitch multiplier. Rendering clamps it to `0.01..=16.0` and
    /// falls back to `1.0` for non-positive or non-finite values.
    pub fn with_pitch(mut self, pitch: f32) -> Self {
        self.pitch = pitch;
        self
    }

    /// Sets whether playback wraps to the start when the clip ends.
    pub fn with_looping(mut self, looped: bool) -> Self {
        self.looped = looped;
        self
    }

    /// Routes the source to the named mixer bus. Unknown buses are created on demand.
    pub fn with_bus(mut self, bus: impl Into<String>) -> Self {
        self.mixer_bus = bus.into();
        self
    }

    /// Configures spatial mixing: `blend` (`0.0` = 2D, `1.0` = fully spatial), full-volume
    /// `min_distance`, and silent-beyond `max_distance`. `blend` is clamped to `0.0..=1.0`,
    /// `min_distance` to non-negative, and `max_distance` to at least `min_distance`.
    pub fn with_spatial(mut self, blend: f32, min_distance: f32, max_distance: f32) -> Self {
        self.spatial_blend = blend.clamp(0.0, 1.0);
        self.min_distance = min_distance.max(0.0);
        self.max_distance = max_distance.max(self.min_distance);
        self
    }

    /// Sets whether the source starts playing on the first mix.
    pub fn with_play_on_awake(mut self, play_on_awake: bool) -> Self {
        self.play_on_awake = play_on_awake;
        self
    }

    /// Starts playback from the beginning.
    pub fn play(&mut self) {
        self.playing = true;
        self.started = true;
        self.time = 0.0;
    }

    /// Pauses playback, keeping the cursor for [`AudioSource::resume`].
    pub fn pause(&mut self) {
        self.playing = false;
        self.started = true;
    }

    /// Resumes playback from the paused position.
    pub fn resume(&mut self) {
        if self.clip.is_some() || self.stream.is_some() {
            self.playing = true;
        }
        self.started = true;
    }

    /// Stops playback and rewinds to the start. Does not restart on the next mix.
    pub fn stop(&mut self) {
        self.playing = false;
        self.started = true;
        self.time = 0.0;
    }

    /// Returns `true` while the source is flagged as playing.
    pub fn is_playing(&self) -> bool {
        self.playing
    }

    /// Returns the media that plays for this source.
    ///
    /// A clip takes precedence over a stream even when the clip is empty. Empty selected media
    /// returns `None`.
    pub(crate) fn resolved_media(&self) -> Option<SceneMedia<'_>> {
        if let Some(clip) = self.clip.as_ref() {
            return (!clip.is_empty()).then_some(SceneMedia::Clip(clip));
        }
        self.stream
            .as_ref()
            .filter(|stream| !stream.is_empty())
            .map(SceneMedia::Stream)
    }

    /// Returns `true` when only a stream is configured and no clip is set.
    pub(crate) fn is_stream_only(&self) -> bool {
        self.clip.is_none() && self.stream.is_some()
    }
}

/// Media resolved for one scene source.
pub(crate) enum SceneMedia<'a> {
    /// In-memory clip, which takes precedence over any stream.
    Clip(&'a AudioClip),
    /// Streaming WAV handle, used only when no clip is set.
    Stream(&'a CoreWavStream),
}

crate::impl_component!(AudioSource, "AudioSource");

/// Marks the GameObject as the audio listener (the first active listener is used for spatial
/// mix). Its position and right direction drive spatial attenuation and stereo panning.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AudioListener {
    /// Overall listener volume multiplier. Both the built-in engine and the core scene bridge
    /// currently mix at full listener gain and do not apply this field.
    pub volume: f32,
}

impl Default for AudioListener {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioListener {
    /// Creates a listener at full volume (`1.0`).
    pub fn new() -> Self {
        Self { volume: 1.0 }
    }
}

crate::impl_component!(AudioListener, "AudioListener");

/// A single non-positional or positional sound started through
/// [`AudioEngine::play_one_shot`](crate::audio::AudioEngine::play_one_shot).
#[derive(Clone, Debug)]
pub struct OneShot {
    /// Clip rendered by this voice.
    pub clip: AudioClip,
    /// Linear volume applied to the voice.
    pub volume: f32,
    /// Playback speed and pitch multiplier.
    pub pitch: f32,
    /// Name of the mixer bus the voice is routed to.
    pub bus: String,
    /// Playback cursor in clip-time seconds.
    pub time: f32,
    /// World-space position for spatial playback, or `None` for a non-spatial voice.
    pub position: Option<Vec3>,
    /// Spatial mix amount (`0.0` = 2D, `1.0` = fully spatial).
    pub spatial_blend: f32,
    /// Distance within which spatial attenuation is at full volume, in world units.
    pub min_distance: f32,
    /// Distance at which spatial attenuation reaches zero, in world units.
    pub max_distance: f32,
    pub(crate) downmix_state: Option<super::playback::DownmixVoiceState>,
}
