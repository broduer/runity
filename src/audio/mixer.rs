//! Audio mixer: buses, dB volume, mute and per-bus effects (low-pass, high-pass, distortion).

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

/// Converts decibels to a linear gain. Non-finite values become `0.0`.
pub fn db_to_linear(db: f32) -> f32 {
    if db.is_finite() {
        10f32.powf(db / 20.0)
    } else {
        0.0
    }
}

/// Converts a linear gain to decibels. Zero or negative gain maps to `-80 dB`.
pub fn linear_to_db(gain: f32) -> f32 {
    if !gain.is_finite() || gain <= 0.0 {
        -80.0
    } else {
        20.0 * gain.log10()
    }
}

/// An effect applied to all channels of a mixer bus.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum BusEffect {
    /// Two-pole low-pass filter with a cutoff in Hz.
    LowPass {
        /// Cutoff frequency in Hz; processing clamps it to `10` Hz through 45% of the sample rate.
        cutoff_hz: f32,
    },
    /// Two-pole high-pass filter with a cutoff in Hz.
    HighPass {
        /// Cutoff frequency in Hz; processing clamps it to `10` Hz through 45% of the sample rate.
        cutoff_hz: f32,
    },
    /// Soft saturation; `drive` is in `0..=1` where `0` is nearly clean and `1` is heavy.
    Distortion {
        /// Drive amount; processing clamps it to `0.0..=1.0`.
        drive: f32,
    },
}

/// One mixer bus. Sources are routed to a bus by name; every non-master bus is summed into
/// the `Master` bus after its own effects and gain are applied.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MixerBus {
    /// Bus name; sources are routed to the bus by this name.
    pub name: String,
    /// Bus volume in decibels (`0.0` is unity).
    pub volume_db: f32,
    /// When `true`, the bus outputs silence regardless of its volume and effects.
    pub muted: bool,
    /// Effects applied in order to the bus buffer before volume and mute.
    pub effects: Vec<BusEffect>,
}

impl MixerBus {
    /// Creates a named bus at `0 dB`, unmuted, with no effects.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            volume_db: 0.0,
            muted: false,
            effects: Vec::new(),
        }
    }

    /// Combined linear gain from `muted` and `volume_db`.
    pub fn gain(&self) -> f32 {
        if self.muted {
            0.0
        } else {
            db_to_linear(self.volume_db)
        }
    }
}

/// A set of named buses. `Master` always exists.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AudioMixer {
    /// Buses in this mixer; a default mixer contains only `Master`.
    pub buses: Vec<MixerBus>,
}

impl Default for AudioMixer {
    fn default() -> Self {
        Self {
            buses: vec![MixerBus::new("Master")],
        }
    }
}

impl AudioMixer {
    /// Creates a mixer with a single `Master` bus (same as `AudioMixer::default()`).
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the bus named `name`, or `None` when no such bus exists.
    pub fn bus(&self, name: &str) -> Option<&MixerBus> {
        self.buses.iter().find(|b| b.name == name)
    }

    /// Returns a mutable reference to the bus named `name`, or `None` when no such bus exists.
    pub fn bus_mut(&mut self, name: &str) -> Option<&mut MixerBus> {
        self.buses.iter_mut().find(|b| b.name == name)
    }

    /// Returns the named bus, creating it (with unity gain, unrouted to effects) if absent.
    pub fn ensure_bus(&mut self, name: &str) -> &mut MixerBus {
        if let Some(idx) = self.buses.iter().position(|b| b.name == name) {
            return &mut self.buses[idx];
        }
        self.buses.push(MixerBus::new(name));
        self.buses.last_mut().expect("bus was just pushed")
    }

    /// Returns the bus named `name`, creating it at `0 dB` with no effects if absent.
    pub fn add_bus(&mut self, name: impl Into<String>) -> &mut MixerBus {
        let name = name.into();
        self.ensure_bus(&name)
    }

    /// Removes the bus named `name` and returns `true` when it was present. The `Master` bus is
    /// never removed.
    pub fn remove_bus(&mut self, name: &str) -> bool {
        if name == "Master" {
            return false;
        }
        let before = self.buses.len();
        self.buses.retain(|b| b.name != name);
        self.buses.len() != before
    }

    /// Sets the volume of the named bus in dB, clamped to `-120.0..=24.0` (non-finite values become
    /// `0.0`). Returns `false` when the bus does not exist.
    pub fn set_volume_db(&mut self, bus: &str, volume_db: f32) -> bool {
        if let Some(b) = self.bus_mut(bus) {
            b.volume_db = if volume_db.is_finite() {
                volume_db.clamp(-120.0, 24.0)
            } else {
                0.0
            };
            true
        } else {
            false
        }
    }

    /// Sets the mute flag of the named bus. Returns `false` when the bus does not exist.
    pub fn set_muted(&mut self, bus: &str, muted: bool) -> bool {
        if let Some(b) = self.bus_mut(bus) {
            b.muted = muted;
            true
        } else {
            false
        }
    }

    /// Appends `effect` to the named bus's effect chain. Returns `false` when the bus does not
    /// exist.
    pub fn add_effect(&mut self, bus: &str, effect: BusEffect) -> bool {
        if let Some(b) = self.bus_mut(bus) {
            b.effects.push(effect);
            true
        } else {
            false
        }
    }

    /// Removes all effects from the named bus. Returns `false` when the bus does not exist.
    pub fn clear_effects(&mut self, bus: &str) -> bool {
        if let Some(b) = self.bus_mut(bus) {
            b.effects.clear();
            true
        } else {
            false
        }
    }
}

/// Direct-form-I biquad filter.
#[derive(Clone, Debug, Default)]
struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    x1: f32,
    x2: f32,
    y1: f32,
    y2: f32,
}

impl Biquad {
    fn low_pass(cutoff_hz: f32, sample_rate: u32) -> Self {
        Self::design(cutoff_hz, sample_rate, true)
    }

    fn high_pass(cutoff_hz: f32, sample_rate: u32) -> Self {
        Self::design(cutoff_hz, sample_rate, false)
    }

    fn design(cutoff_hz: f32, sample_rate: u32, low_pass: bool) -> Self {
        let sr = sample_rate.max(1) as f32;
        let nyquist = sr * 0.45;
        let cutoff = if cutoff_hz.is_finite() {
            cutoff_hz.clamp(10.0, nyquist.max(10.0))
        } else {
            nyquist
        };
        let w0 = std::f32::consts::TAU * cutoff / sr;
        let (sin_w, cos_w) = w0.sin_cos();
        let q = std::f32::consts::FRAC_1_SQRT_2;
        let alpha = sin_w / (2.0 * q);
        let a0 = 1.0 + alpha;
        let (b0, b1, b2) = if low_pass {
            ((1.0 - cos_w) * 0.5, 1.0 - cos_w, (1.0 - cos_w) * 0.5)
        } else {
            ((1.0 + cos_w) * 0.5, -(1.0 + cos_w), (1.0 + cos_w) * 0.5)
        };
        Self {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: -2.0 * cos_w / a0,
            a2: (1.0 - alpha) / a0,
            ..Self::default()
        }
    }

    fn process(&mut self, x: f32) -> f32 {
        let x = if x.is_finite() { x } else { 0.0 };
        let y = self.b0 * x + self.b1 * self.x1 + self.b2 * self.x2
            - self.a1 * self.y1
            - self.a2 * self.y2;
        let y = if y.is_finite() { y } else { 0.0 };
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

/// Persistent filter state for one bus. Rebuilt automatically when the bus effect list or
/// the output format changes.
#[derive(Clone, Debug, Default)]
pub struct BusState {
    effects: Vec<BusEffect>,
    channels: usize,
    sample_rate: u32,
    /// `filters[effect_index][channel]` for the filter effects (empty entries for stateless
    /// effects).
    filters: Vec<Vec<Biquad>>,
}

impl BusState {
    /// Creates an empty state; filter memory is built on the first processed buffer.
    pub fn new() -> Self {
        Self::default()
    }

    fn sync(&mut self, effects: &[BusEffect], channels: usize, sample_rate: u32) {
        if self.effects != effects || self.channels != channels || self.sample_rate != sample_rate {
            self.effects = effects.to_vec();
            self.channels = channels;
            self.sample_rate = sample_rate;
            self.filters = effects
                .iter()
                .map(|e| match e {
                    BusEffect::LowPass { cutoff_hz } => (0..channels)
                        .map(|_| Biquad::low_pass(*cutoff_hz, sample_rate))
                        .collect(),
                    BusEffect::HighPass { cutoff_hz } => (0..channels)
                        .map(|_| Biquad::high_pass(*cutoff_hz, sample_rate))
                        .collect(),
                    BusEffect::Distortion { .. } => Vec::new(),
                })
                .collect();
        }
    }

    /// Applies the effects in order to an interleaved buffer in place.
    pub fn process(
        &mut self,
        buffer: &mut [f32],
        channels: usize,
        sample_rate: u32,
        effects: &[BusEffect],
    ) {
        let channels = channels.max(1);
        if effects.is_empty() || buffer.is_empty() {
            // Still track the configuration so a later stateful effect starts clean.
            if effects.is_empty() && (self.effects != effects || self.channels != channels) {
                self.sync(effects, channels, sample_rate);
            }
            return;
        }
        self.sync(effects, channels, sample_rate);
        for effect_idx in 0..self.effects.len() {
            match &self.effects[effect_idx] {
                BusEffect::LowPass { .. } | BusEffect::HighPass { .. } => {
                    let filters = &mut self.filters[effect_idx];
                    for (i, sample) in buffer.iter_mut().enumerate() {
                        let ch = i % channels;
                        if let Some(f) = filters.get_mut(ch) {
                            *sample = f.process(*sample);
                        }
                    }
                }
                BusEffect::Distortion { drive } => {
                    let drive = if drive.is_finite() {
                        drive.clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let gain = 1.0 + drive * 20.0;
                    let norm = gain.tanh().max(1e-6);
                    for sample in buffer.iter_mut() {
                        let x = if sample.is_finite() { *sample } else { 0.0 };
                        *sample = (x * gain).tanh() / norm;
                    }
                }
            }
        }
    }
}

/// Mixes one bus buffer in place: effects, then mute/volume. `state` carries filter memory
/// across calls so streaming in small chunks sounds continuous.
pub fn process_bus(
    buffer: &mut [f32],
    channels: usize,
    sample_rate: u32,
    effects: &[BusEffect],
    volume_db: f32,
    muted: bool,
    state: &mut BusState,
) {
    state.process(buffer, channels, sample_rate, effects);
    let gain = if muted { 0.0 } else { db_to_linear(volume_db) };
    if gain == 1.0 {
        return;
    }
    for s in buffer.iter_mut() {
        *s = if s.is_finite() { *s * gain } else { 0.0 };
    }
}

/// Sensible default mixer with persistent effect state per bus.
#[derive(Clone, Debug, Default)]
pub struct MixerRuntime {
    /// Filter state per bus name. States are added on demand by [`Self::state_mut`].
    pub states: HashMap<String, BusState>,
}

/// Finishes a mixer pass shared by the built-in and core scene engines: processes every
/// non-master bus (effects, dB volume, mute), sums it into `Master`, processes `Master`, then
/// applies master volume and clamps to `-1.0..=1.0`.
pub(crate) fn finalize_bus_mix(
    mixer: &AudioMixer,
    raw_buses: &mut BTreeMap<String, Vec<f32>>,
    channels: usize,
    sample_rate: u32,
    filter_state: &mut MixerRuntime,
    master_volume: f32,
    buffer_len: usize,
) -> Vec<f32> {
    let mut master_buf = raw_buses
        .remove("Master")
        .unwrap_or_else(|| vec![0.0_f32; buffer_len]);
    master_buf.resize(buffer_len, 0.0);
    for bus in mixer.buses.iter().filter(|bus| bus.name != "Master") {
        let mut buf = raw_buses
            .remove(&bus.name)
            .unwrap_or_else(|| vec![0.0_f32; buffer_len]);
        buf.resize(buffer_len, 0.0);
        let state = filter_state.state_mut(&bus.name);
        process_bus(
            &mut buf,
            channels,
            sample_rate,
            &bus.effects,
            bus.volume_db,
            bus.muted,
            state,
        );
        for (dst, src) in master_buf.iter_mut().zip(buf.iter()) {
            *dst += *src;
        }
    }
    let master = mixer
        .buses
        .iter()
        .find(|bus| bus.name == "Master")
        .cloned()
        .unwrap_or_else(|| MixerBus::new("Master"));
    let state = filter_state.state_mut("Master");
    process_bus(
        &mut master_buf,
        channels,
        sample_rate,
        &master.effects,
        master.volume_db,
        master.muted,
        state,
    );
    let master_volume = if master_volume.is_finite() {
        master_volume.clamp(0.0, 4.0)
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
    master_buf
}

impl MixerRuntime {
    /// Returns the state for `bus`, inserting a default state when the bus has none yet.
    pub fn state_mut(&mut self, bus: &str) -> &mut BusState {
        self.states.entry(bus.to_string()).or_default()
    }

    /// Removes all per-bus state, discarding filter memory.
    pub fn clear(&mut self) {
        self.states.clear();
    }
}
