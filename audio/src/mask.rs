//! WAVE speaker-position mask validation, speaker routing and downmix plans.

use serde::ser::SerializeSeq;
use serde::{Deserialize, Serialize};

/// Speaker-position bits defined by WAVE_FORMAT_EXTENSIBLE (bits 0 through 17).
pub(crate) const SPEAKER_MASK_BITS: u32 = 0x0003_FFFF;

/// Largest number of source channels routed by a speaker mask.
const MAX_DOWNMIX_CHANNELS: usize = 32;

/// Returns `true` when `mask` is a usable speaker-position mask for `channels` channels.
///
/// A zero mask means "unspecified" and is always valid. A non-zero mask is valid when it
/// sets no bit above the 18 defined speaker positions and sets exactly one bit per channel.
/// The defined bits are `0` front left, `1` front right, `2` front center, `3` low frequency,
/// `4` back left, `5` back right, `6` front left of center, `7` front right of center,
/// `8` back center, `9` side left, `10` side right, `11` top center, `12` top front left,
/// `13` top front center, `14` top front right, `15` top back left, `16` top back center and
/// `17` top back right.
pub fn is_valid_channel_mask(mask: u32, channels: u16) -> bool {
    mask == 0 || (mask & !SPEAKER_MASK_BITS == 0 && mask.count_ones() == channels as u32)
}

/// Resolves the active WAVE speaker mask for an output layout.
///
/// `channels` clamps to `1..=32`. Mono and stereo output return `0` (no wide mask). For wider
/// output, a valid non-zero `requested_mask` wins; an invalid non-zero mask returns `0` and
/// disables wide processing. Without an explicit mask, six channels default to 5.1 (`0x3F`),
/// eight channels default to 7.1 (`0x63F`), and other wide counts return `0`.
pub fn effective_channel_mask(channels: u16, requested_mask: u32) -> u32 {
    let channels = channels.clamp(1, 32);
    if channels <= 2 {
        return 0;
    }
    if requested_mask != 0 {
        return if is_valid_channel_mask(requested_mask, channels) {
            requested_mask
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

/// Maps each source channel of `source_mask` to the lane of the output speaker with the same
/// bit in `target_mask`.
///
/// Returns a lane list in source channel order (the order of set bits in `source_mask`). A
/// source speaker missing from the target layout maps to `None` and is dropped. Output lane
/// indexes count the set bits of `target_mask` below the speaker bit, so the target mask
/// defines the output layout. Returns `None` when either mask is zero, `source_mask` is not a
/// valid mask for `channels`, or either mask sets a reserved bit above the 18 defined speaker
/// positions.
pub fn speaker_lane_map(
    source_mask: u32,
    target_mask: u32,
    channels: u16,
) -> Option<Vec<Option<usize>>> {
    if source_mask == 0
        || target_mask == 0
        || !is_valid_channel_mask(source_mask, channels)
        || target_mask & !SPEAKER_MASK_BITS != 0
    {
        return None;
    }
    let mut lanes = Vec::with_capacity(channels as usize);
    for bit in 0..18u32 {
        if source_mask & (1 << bit) == 0 {
            continue;
        }
        if target_mask & (1 << bit) != 0 {
            let lower = target_mask & ((1 << bit) - 1);
            lanes.push(Some(lower.count_ones() as usize));
        } else {
            lanes.push(None);
        }
    }
    (lanes.len() == channels as usize).then_some(lanes)
}

/// WAVE speaker bits in the front group: front left, front right, front center, front left of
/// center, front right of center and the top front speakers.
const FRONT_SPEAKER_BITS: [u32; 8] = [0, 1, 2, 6, 7, 12, 13, 14];
/// WAVE speaker bits in the side group: side left and side right.
const SIDE_SPEAKER_BITS: [u32; 2] = [9, 10];
/// WAVE speaker bits in the back group: back left, back right, back center and the top back
/// speakers.
const BACK_SPEAKER_BITS: [u32; 6] = [4, 5, 8, 15, 16, 17];
/// WAVE speaker bits in the center group: front center, back center, top center, top front
/// center and top back center.
const CENTER_SPEAKER_BITS: [u32; 5] = [2, 8, 11, 13, 16];

/// Low-pass filter shape used by the LFE crossover and bass-redirection filters.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CrossoverFilter {
    /// One-pole low-pass filter (6 dB per octave). This is the default.
    #[default]
    OnePole,
    /// Second-order Linkwitz-Riley filter: two cascaded one-pole sections (12 dB per octave,
    /// -6 dB at cutoff).
    #[serde(rename = "linkwitz_riley_2")]
    LinkwitzRiley2,
    /// Fourth-order Linkwitz-Riley filter: two cascaded second-order Butterworth sections
    /// (24 dB per octave, -6 dB at cutoff). Low-pass and high-pass outputs are in phase at
    /// cutoff.
    #[serde(rename = "linkwitz_riley_4")]
    LinkwitzRiley4,
}

/// Largest edge of a per-channel [`ChannelMatrix`]: 32 source channels by 32 output lanes.
pub const CHANNEL_MATRIX_SIZE: usize = 32;

/// One non-zero gain in a [`ChannelMatrix`], stored sparsely.
#[derive(Clone, Copy, Debug, PartialEq)]
struct MatrixGain {
    output: u8,
    source: u8,
    gain: f32,
}

/// Per-channel downmix gain matrix with up to 32 source and 32 output channels.
///
/// Row index is the output lane and column index is the source channel, so
/// `gains[output][source]` scales source channel `source` into output lane `output`. Gains
/// are finite and non-negative after sanitizing, and values above `1.0` are allowed. A matrix
/// overrides automatic speaker routing, category gains, speaker-bit trims and bass
/// management for the voice it is applied to.
///
/// Storage is sparse: only non-zero gains are kept, sorted by output then source. A matrix
/// with no gains holds no buffer, and cloning copies only the stored entries. JSON uses a
/// compact array of `[output, source, gain]` entries; deserialization also accepts the older
/// dense `32 x 32` array form.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChannelMatrix {
    entries: Vec<MatrixGain>,
}

impl ChannelMatrix {
    /// Creates a silent matrix with no stored gains.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a matrix with unity gain from source channel `i` to output lane `i` for
    /// `channels` channels, clamped to `0..=32`.
    pub fn identity(channels: usize) -> Self {
        let mut matrix = Self::new();
        for index in 0..channels.min(CHANNEL_MATRIX_SIZE) {
            matrix.set(index, index, 1.0);
        }
        matrix
    }

    /// Sets one gain and returns the matrix. Out-of-range indices are ignored. Finite gains
    /// clamp to non-negative values and non-finite gains become `0.0`. Setting a gain to
    /// `0.0` removes its stored entry.
    pub fn with_gain(mut self, output: usize, source: usize, gain: f32) -> Self {
        self.set(output, source, gain);
        self
    }

    /// Sets `gains[output][source]`, returning `false` when either index is 32 or higher.
    /// Finite gains clamp to non-negative values and non-finite gains become `0.0`. Setting a
    /// gain to `0.0` removes its stored entry.
    pub fn set(&mut self, output: usize, source: usize, gain: f32) -> bool {
        if output >= CHANNEL_MATRIX_SIZE || source >= CHANNEL_MATRIX_SIZE {
            return false;
        }
        let gain = sanitize_matrix_gain(gain);
        let key = (output as u8, source as u8);
        let index = self
            .entries
            .partition_point(|entry| (entry.output, entry.source) < key);
        let existing = self
            .entries
            .get(index)
            .is_some_and(|entry| (entry.output, entry.source) == key);
        if gain == 0.0 {
            if existing {
                self.entries.remove(index);
            }
        } else if existing {
            self.entries[index].gain = gain;
        } else {
            self.entries.insert(
                index,
                MatrixGain {
                    output: key.0,
                    source: key.1,
                    gain,
                },
            );
        }
        true
    }

    /// Returns `gains[output][source]`, or `0.0` when either index is 32 or higher.
    pub fn get(&self, output: usize, source: usize) -> f32 {
        if output >= CHANNEL_MATRIX_SIZE || source >= CHANNEL_MATRIX_SIZE {
            return 0.0;
        }
        let key = (output as u8, source as u8);
        match self
            .entries
            .binary_search_by_key(&key, |entry| (entry.output, entry.source))
        {
            Ok(index) => self.entries[index].gain,
            Err(_) => 0.0,
        }
    }

    /// Returns a copy with every gain finite and non-negative and zero gains dropped.
    pub fn sanitized(&self) -> Self {
        let mut matrix = Self::new();
        for entry in &self.entries {
            let gain = sanitize_matrix_gain(entry.gain);
            if gain != 0.0 {
                matrix.entries.push(MatrixGain { gain, ..*entry });
            }
        }
        matrix
    }

    /// Returns the number of stored non-zero gains.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns `true` when no gain is stored.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Mixes one source frame into output lane `output` using matrix row `output`.
    ///
    /// Returns `0.0` for an out-of-range output lane or an empty frame. Source channels beyond
    /// 32 or beyond the frame length are ignored.
    pub fn mix_row(&self, frame: &[f32], output: usize) -> f32 {
        if output >= CHANNEL_MATRIX_SIZE {
            return 0.0;
        }
        let output = output as u8;
        let start = self.entries.partition_point(|entry| entry.output < output);
        let mut sum = 0.0f32;
        for entry in self.entries[start..]
            .iter()
            .take_while(|entry| entry.output == output)
        {
            if let Some(&sample) = frame.get(entry.source as usize) {
                sum += sample * entry.gain;
            }
        }
        sum
    }
}

impl Serialize for ChannelMatrix {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        let mut sequence = serializer.serialize_seq(Some(self.entries.len()))?;
        for entry in &self.entries {
            sequence.serialize_element(&(entry.output, entry.source, entry.gain))?;
        }
        sequence.end()
    }
}

impl<'de> Deserialize<'de> for ChannelMatrix {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum MatrixRepr {
            Sparse(Vec<(u32, u32, f32)>),
            Dense(Vec<Vec<f32>>),
        }
        let repr = MatrixRepr::deserialize(deserializer)?;
        let mut matrix = Self::new();
        match repr {
            MatrixRepr::Sparse(entries) => {
                for (output, source, gain) in entries {
                    if output as usize >= CHANNEL_MATRIX_SIZE
                        || source as usize >= CHANNEL_MATRIX_SIZE
                    {
                        return Err(serde::de::Error::custom(format!(
                            "channel matrix entry ({output}, {source}) is out of range"
                        )));
                    }
                    matrix.set(output as usize, source as usize, gain);
                }
            }
            MatrixRepr::Dense(rows) => {
                if rows.len() != CHANNEL_MATRIX_SIZE {
                    return Err(serde::de::Error::custom(format!(
                        "dense channel matrix must have {CHANNEL_MATRIX_SIZE} rows"
                    )));
                }
                for (output, row) in rows.iter().enumerate() {
                    if row.len() != CHANNEL_MATRIX_SIZE {
                        return Err(serde::de::Error::custom(format!(
                            "dense channel matrix row {output} must have {CHANNEL_MATRIX_SIZE} columns"
                        )));
                    }
                    for (source, &gain) in row.iter().enumerate() {
                        matrix.set(output, source, gain);
                    }
                }
            }
        }
        Ok(matrix)
    }
}

fn sanitize_matrix_gain(gain: f32) -> f32 {
    if gain.is_finite() {
        gain.max(0.0)
    } else {
        0.0
    }
}

/// Per-speaker gains, delays and low-frequency handling used for masked downmixes to stereo
/// or mono and for wide output masks with a low-frequency lane.
///
/// Gains scale speakers before the equal-weight fold, so the divisor stays the number of folded
/// channels. Each speaker bit uses its category gain (`left_gain`, `right_gain`, `center_gain`
/// or `lfe_gain`) multiplied by its per-speaker trim from `speaker_gains`. The defaults match
/// the plain fold: category gains `1.0`, all speaker trims `1.0`, low-frequency channels
/// omitted (`lfe_gain` is `0.0`), filters bypassed, no delays and bass redirection off. Options
/// apply to masked folds and to wide targets whose valid mask includes a low-frequency lane;
/// positional folds for clips without a valid mask ignore them unless a `channel_matrix` is set.
/// A `channel_matrix` overrides routing, gains and bass management with explicit source-to-lane
/// gains for mono, stereo and wide targets. `DownmixPlan::sample` is
/// stateless and applies only gains and the low-frequency level; use [`DownmixProcessor`] for
/// stereo or mono folds and [`WideDownmixProcessor`] for wide targets to run the time-domain
/// controls: per-speaker delays and high-pass overrides, bass redirection (including the
/// default complementary high-pass that removes redirected bass from non-LFE main speakers),
/// LFE low-pass crossover and LFE delay. Options serialize with `serde`, and missing fields
/// load as their defaults.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DownmixOptions {
    /// Gain applied to left-position speakers before the fold. Default `1.0`.
    pub left_gain: f32,
    /// Gain applied to right-position speakers before the fold. Default `1.0`.
    pub right_gain: f32,
    /// Gain applied to center speakers before the fold. Default `1.0`.
    pub center_gain: f32,
    /// Level of the low-frequency average added equally to stereo and mono folds. Default
    /// `0.0`, which omits low-frequency channels.
    pub lfe_gain: f32,
    /// Per-speaker gain trims indexed by WAVE speaker bit (`0..18`, in the bit order listed by
    /// [`is_valid_channel_mask`]). Every entry defaults to `1.0`. The effective gain for a
    /// speaker is its category gain multiplied by this trim; the low-frequency bit multiplies
    /// the low-frequency signal before averaging, and `lfe_gain` remains the mix-in level.
    pub speaker_gains: [f32; 18],
    /// Optional per-channel downmix gain matrix that overrides automatic speaker routing,
    /// category gains, speaker-bit trims and bass management. Row index is the output lane and
    /// column index is the source channel. `None` uses the normal speaker routing. Default
    /// `None`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channel_matrix: Option<ChannelMatrix>,
    /// Low-frequency low-pass crossover frequency in Hz. `0.0` bypasses the filter. A positive
    /// value below half the processor sample rate enables the filter chosen by
    /// `lfe_crossover_filter` on the low-frequency path before mix-in. Default `0.0`.
    pub lfe_crossover_hz: f32,
    /// Delay of the low-frequency mix-in in milliseconds. `0.0` adds no delay. Sanitizing
    /// clamps it to `0.0..=500.0`. Default `0.0`.
    pub lfe_delay_ms: f32,
    /// Low-pass filter shape for `lfe_crossover_hz`. Default [`CrossoverFilter::OnePole`].
    pub lfe_crossover_filter: CrossoverFilter,
    /// Bass-redirection low-pass cutoff in Hz. `0.0` disables redirection. A positive value
    /// below half the processor sample rate low-passes the weighted average of delayed
    /// non-LFE speakers with `bass_redirect_filter`; cutoffs at or above half the processor
    /// sample rate bypass that filter but keep the redirection path active. Default `0.0`.
    pub bass_redirect_hz: f32,
    /// Gain applied to the filtered redirected bass before it joins the low-frequency path.
    /// Default `1.0`.
    pub bass_redirect_gain: f32,
    /// Low-pass filter shape for `bass_redirect_hz`. Default [`CrossoverFilter::OnePole`].
    pub bass_redirect_filter: CrossoverFilter,
    /// When `true` (the default), the same low-passed redirected bass is removed from non-LFE
    /// main speakers with a complementary high-pass before folding or lane routing, so bass
    /// moves to the LFE path instead of doubling in the main outputs. Set `false` for additive
    /// redirection that keeps the main speakers unchanged.
    pub bass_redirect_highpass: bool,
    /// Per-speaker bass-management crossover cutoffs in Hz indexed by WAVE speaker bit
    /// (`0..18`). `None` inherits `bass_redirect_hz`. `Some(cutoff)` overrides the cutoff for
    /// that non-LFE speaker and uses it for both bass-redirection low-pass and complementary
    /// high-pass removal; `Some(0.0)` disables bass management for that speaker even when
    /// `bass_redirect_hz` is positive. Entries for the low-frequency bit are ignored. All
    /// entries default to `None`.
    pub speaker_highpass_hz: [Option<f32>; 18],
    /// Per-speaker crossover filter shapes indexed by WAVE speaker bit (`0..18`). `None`
    /// inherits `bass_redirect_filter`; `Some` overrides it for that speaker when its
    /// effective high-pass cutoff is positive. All entries default to `None`.
    pub speaker_highpass_filter: [Option<CrossoverFilter>; 18],
    /// Per-speaker delays in milliseconds indexed by WAVE speaker bit (`0..18`). Each speaker
    /// channel is delayed by whole frames at the processor sample rate before folding and
    /// before bass redirection. Sanitizing clamps entries to `0.0..=500.0`; all entries
    /// default to `0.0`.
    pub speaker_delays_ms: [f32; 18],
}

impl Default for DownmixOptions {
    fn default() -> Self {
        Self {
            left_gain: 1.0,
            right_gain: 1.0,
            center_gain: 1.0,
            lfe_gain: 0.0,
            speaker_gains: [1.0; 18],
            channel_matrix: None,
            lfe_crossover_hz: 0.0,
            lfe_delay_ms: 0.0,
            lfe_crossover_filter: CrossoverFilter::OnePole,
            bass_redirect_hz: 0.0,
            bass_redirect_gain: 1.0,
            bass_redirect_filter: CrossoverFilter::OnePole,
            bass_redirect_highpass: true,
            speaker_highpass_hz: [None; 18],
            speaker_highpass_filter: [None; 18],
            speaker_delays_ms: [0.0; 18],
        }
    }
}

impl DownmixOptions {
    /// Creates the default options: unity category gains and speaker trims, no low-frequency
    /// mix-in, filter bypassed and no delay.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the left-position speaker gain.
    pub fn with_left_gain(mut self, gain: f32) -> Self {
        self.left_gain = gain;
        self
    }

    /// Sets the right-position speaker gain.
    pub fn with_right_gain(mut self, gain: f32) -> Self {
        self.right_gain = gain;
        self
    }

    /// Sets the center speaker gain.
    pub fn with_center_gain(mut self, gain: f32) -> Self {
        self.center_gain = gain;
        self
    }

    /// Sets a per-channel downmix gain matrix that overrides automatic routing, category
    /// gains, speaker-bit trims and bass management. The matrix is sanitized.
    pub fn with_channel_matrix(mut self, matrix: ChannelMatrix) -> Self {
        self.channel_matrix = Some(matrix.sanitized());
        self
    }

    /// Removes any per-channel downmix gain matrix and restores automatic speaker routing.
    pub fn clear_channel_matrix(mut self) -> Self {
        self.channel_matrix = None;
        self
    }

    /// Sets the low-frequency mix-in level (`0.0` omits low-frequency channels).
    pub fn with_lfe_gain(mut self, gain: f32) -> Self {
        self.lfe_gain = gain;
        self
    }

    /// Sets one speaker-bit trim (`0..18`, in the bit order listed by
    /// [`is_valid_channel_mask`]). Bits above `17` are ignored.
    pub fn with_speaker_gain(mut self, bit: u32, gain: f32) -> Self {
        if (bit as usize) < self.speaker_gains.len() {
            self.speaker_gains[bit as usize] = gain;
        }
        self
    }

    /// Sets the trim for every front speaker bit: front left, front right, front center, front
    /// left of center, front right of center and the top front speakers.
    pub fn with_front_gain(mut self, gain: f32) -> Self {
        for bit in FRONT_SPEAKER_BITS {
            self.speaker_gains[bit as usize] = gain;
        }
        self
    }

    /// Sets the trim for every surround speaker bit: side left, side right, back left, back
    /// right, back center and the top back speakers.
    pub fn with_surround_gain(mut self, gain: f32) -> Self {
        self = self.with_side_gain(gain).with_back_gain(gain);
        self
    }

    /// Sets the trim for the side speakers: side left and side right.
    pub fn with_side_gain(mut self, gain: f32) -> Self {
        for bit in SIDE_SPEAKER_BITS {
            self.speaker_gains[bit as usize] = gain;
        }
        self
    }

    /// Sets the trim for the back speakers: back left, back right, back center and the top
    /// back speakers.
    pub fn with_back_gain(mut self, gain: f32) -> Self {
        for bit in BACK_SPEAKER_BITS {
            self.speaker_gains[bit as usize] = gain;
        }
        self
    }

    /// Sets the low-frequency low-pass crossover in Hz (`0.0` bypasses the filter).
    pub fn with_lfe_crossover_hz(mut self, cutoff_hz: f32) -> Self {
        self.lfe_crossover_hz = cutoff_hz;
        self
    }

    /// Sets the low-frequency mix-in delay in milliseconds (`0.0` adds no delay; sanitized to
    /// `0.0..=500.0`).
    pub fn with_lfe_delay_ms(mut self, delay_ms: f32) -> Self {
        self.lfe_delay_ms = delay_ms;
        self
    }

    /// Sets the LFE low-pass crossover filter shape.
    pub fn with_lfe_crossover_filter(mut self, filter: CrossoverFilter) -> Self {
        self.lfe_crossover_filter = filter;
        self
    }

    /// Sets the bass-redirection low-pass cutoff in Hz (`0.0` disables redirection).
    pub fn with_bass_redirect_hz(mut self, cutoff_hz: f32) -> Self {
        self.bass_redirect_hz = cutoff_hz;
        self
    }

    /// Sets the gain applied to redirected bass before it joins the low-frequency path.
    pub fn with_bass_redirect_gain(mut self, gain: f32) -> Self {
        self.bass_redirect_gain = gain;
        self
    }

    /// Sets the bass-redirection low-pass filter shape.
    pub fn with_bass_redirect_filter(mut self, filter: CrossoverFilter) -> Self {
        self.bass_redirect_filter = filter;
        self
    }

    /// Enables or disables the complementary high-pass that removes redirected bass from
    /// non-LFE main speakers (`true` by default).
    pub fn with_bass_redirect_highpass(mut self, highpass: bool) -> Self {
        self.bass_redirect_highpass = highpass;
        self
    }

    /// Sets the bass-redirection cutoff and gain together.
    pub fn with_bass_redirect(mut self, cutoff_hz: f32, gain: f32) -> Self {
        self.bass_redirect_hz = cutoff_hz;
        self.bass_redirect_gain = gain;
        self
    }

    /// Sets one speaker's bass-management crossover cutoff in Hz (`None` inherits
    /// `bass_redirect_hz`, `Some(0.0)` disables that speaker's crossover). Bits above `17`
    /// are ignored.
    pub fn with_speaker_highpass_hz(mut self, bit: u32, cutoff_hz: Option<f32>) -> Self {
        if (bit as usize) < self.speaker_highpass_hz.len() {
            self.speaker_highpass_hz[bit as usize] = cutoff_hz;
        }
        self
    }

    /// Sets one speaker's crossover filter shape (`None` inherits `bass_redirect_filter`).
    /// Bits above `17` are ignored.
    pub fn with_speaker_highpass_filter(
        mut self,
        bit: u32,
        filter: Option<CrossoverFilter>,
    ) -> Self {
        if (bit as usize) < self.speaker_highpass_filter.len() {
            self.speaker_highpass_filter[bit as usize] = filter;
        }
        self
    }

    /// Sets one speaker's crossover cutoff and filter shape together.
    pub fn with_speaker_highpass(
        mut self,
        bit: u32,
        cutoff_hz: f32,
        filter: CrossoverFilter,
    ) -> Self {
        if (bit as usize) < self.speaker_highpass_hz.len() {
            self.speaker_highpass_hz[bit as usize] = Some(cutoff_hz);
            self.speaker_highpass_filter[bit as usize] = Some(filter);
        }
        self
    }

    /// Resets one speaker's crossover cutoff and filter override so it inherits the global
    /// `bass_redirect_hz` and `bass_redirect_filter` again. Bits above `17` are ignored.
    pub fn clear_speaker_highpass(mut self, bit: u32) -> Self {
        if (bit as usize) < self.speaker_highpass_hz.len() {
            self.speaker_highpass_hz[bit as usize] = None;
            self.speaker_highpass_filter[bit as usize] = None;
        }
        self
    }

    /// Sets the crossover cutoff and filter for the front speaker group (front left, front
    /// right, front center, front left/right of center and top front speakers). A zero cutoff
    /// disables bass management for the group even when the global redirection cutoff is set.
    pub fn with_front_highpass(mut self, cutoff_hz: f32, filter: CrossoverFilter) -> Self {
        for bit in FRONT_SPEAKER_BITS {
            self = self.with_speaker_highpass(bit, cutoff_hz, filter);
        }
        self
    }

    /// Sets the crossover cutoff and filter for the center speaker group (front center, back
    /// center, top center, top front center and top back center).
    pub fn with_center_highpass(mut self, cutoff_hz: f32, filter: CrossoverFilter) -> Self {
        for bit in CENTER_SPEAKER_BITS {
            self = self.with_speaker_highpass(bit, cutoff_hz, filter);
        }
        self
    }

    /// Sets the crossover cutoff and filter for the side speakers.
    pub fn with_side_highpass(mut self, cutoff_hz: f32, filter: CrossoverFilter) -> Self {
        for bit in SIDE_SPEAKER_BITS {
            self = self.with_speaker_highpass(bit, cutoff_hz, filter);
        }
        self
    }

    /// Sets the crossover cutoff and filter for the back speaker group (back left, back right,
    /// back center and top back speakers).
    pub fn with_back_highpass(mut self, cutoff_hz: f32, filter: CrossoverFilter) -> Self {
        for bit in BACK_SPEAKER_BITS {
            self = self.with_speaker_highpass(bit, cutoff_hz, filter);
        }
        self
    }

    /// Sets the crossover cutoff and filter for all surround speakers (side and back groups).
    pub fn with_surround_highpass(self, cutoff_hz: f32, filter: CrossoverFilter) -> Self {
        self.with_side_highpass(cutoff_hz, filter)
            .with_back_highpass(cutoff_hz, filter)
    }

    /// Sets one speaker-bit delay in milliseconds (`0.0` adds no delay; sanitized to
    /// `0.0..=500.0`). Bits above `17` are ignored.
    pub fn with_speaker_delay_ms(mut self, bit: u32, delay_ms: f32) -> Self {
        if (bit as usize) < self.speaker_delays_ms.len() {
            self.speaker_delays_ms[bit as usize] = delay_ms;
        }
        self
    }

    /// Replaces the whole per-speaker delay table in milliseconds, indexed by WAVE speaker
    /// bit.
    pub fn with_speaker_delays_ms(mut self, delays_ms: [f32; 18]) -> Self {
        self.speaker_delays_ms = delays_ms;
        self
    }

    /// Returns a copy with finite non-negative gains and trims, negative or non-finite
    /// cutoffs set to `0.0`, and delays clamped to `0.0..=500.0` ms. Negative or non-finite
    /// gains and trims become `0.0`.
    pub fn sanitized(&self) -> Self {
        fn gain(value: f32) -> f32 {
            if value.is_finite() {
                value.max(0.0)
            } else {
                0.0
            }
        }
        fn delay(value: f32) -> f32 {
            if value.is_finite() {
                value.clamp(0.0, 500.0)
            } else {
                0.0
            }
        }
        fn cutoff(value: f32) -> f32 {
            if value.is_finite() && value > 0.0 {
                value
            } else {
                0.0
            }
        }
        let mut speaker_gains = [1.0f32; 18];
        for (slot, &value) in speaker_gains.iter_mut().zip(self.speaker_gains.iter()) {
            *slot = gain(value);
        }
        let mut speaker_highpass_hz = [None; 18];
        for (slot, &value) in speaker_highpass_hz
            .iter_mut()
            .zip(self.speaker_highpass_hz.iter())
        {
            *slot = value.map(cutoff);
        }
        let mut speaker_delays_ms = [0.0f32; 18];
        for (slot, &value) in speaker_delays_ms
            .iter_mut()
            .zip(self.speaker_delays_ms.iter())
        {
            *slot = delay(value);
        }
        Self {
            left_gain: gain(self.left_gain),
            right_gain: gain(self.right_gain),
            center_gain: gain(self.center_gain),
            lfe_gain: gain(self.lfe_gain),
            speaker_gains,
            channel_matrix: self.channel_matrix.as_ref().map(ChannelMatrix::sanitized),
            lfe_crossover_hz: cutoff(self.lfe_crossover_hz),
            lfe_delay_ms: delay(self.lfe_delay_ms),
            lfe_crossover_filter: self.lfe_crossover_filter,
            bass_redirect_hz: cutoff(self.bass_redirect_hz),
            bass_redirect_gain: gain(self.bass_redirect_gain),
            bass_redirect_filter: self.bass_redirect_filter,
            bass_redirect_highpass: self.bass_redirect_highpass,
            speaker_highpass_hz,
            speaker_highpass_filter: self.speaker_highpass_filter,
            speaker_delays_ms,
        }
    }
}

/// Output side that a masked speaker feeds during a downmix.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum SpeakerSide {
    /// Feeds the left output and the mono average.
    Left,
    /// Feeds the right output and the mono average.
    Right,
    /// Feeds both stereo outputs and the mono average.
    Center,
    /// Feeds the low-frequency mix-in level when it is non-zero.
    LowFrequency,
}

/// Maps a defined WAVE speaker bit index to its downmix side.
///
/// Returns `None` for indices above the 18 defined speaker positions.
pub(crate) fn speaker_side(bit: u32) -> Option<SpeakerSide> {
    match bit {
        0 | 4 | 6 | 9 | 12 | 15 => Some(SpeakerSide::Left),
        1 | 5 | 7 | 10 | 14 | 17 => Some(SpeakerSide::Right),
        2 | 8 | 11 | 13 | 16 => Some(SpeakerSide::Center),
        3 => Some(SpeakerSide::LowFrequency),
        _ => None,
    }
}

/// Precomputed routing plan that folds interleaved source frames into mono or stereo output.
///
/// Build the plan once from a WAVE channel mask, source channel count and
/// [`DownmixOptions`], then call [`DownmixPlan::sample`] for each output channel. With a valid
/// non-zero mask, left-position speakers and center speakers feed the left output,
/// right-position speakers and center speakers feed the right output, and low-frequency
/// channels are omitted unless `lfe_gain` is above zero, in which case their average is added
/// equally to both outputs. Every speaker's category gain is multiplied by its per-speaker bit
/// trim, and low-frequency speakers apply their bit trim to the low-frequency signal before
/// averaging. `sample` is stateless: it ignores the time-domain controls (`speaker_delays_ms`,
/// `bass_redirect_hz`/`bass_redirect_gain`/`bass_redirect_filter`, `lfe_crossover_hz`,
/// `lfe_crossover_filter` and `lfe_delay_ms`); use [`DownmixProcessor`] when they are needed.
/// Mono output averages
/// all non-low-frequency channels plus the low-frequency mix-in, and a side with no speakers
/// falls back to the overall average. A
/// layout with only low-frequency channels keeps its average so it does not fall silent. With
/// an unspecified or invalid mask, or a channel count above 32, the plan folds positionally and
/// ignores the non-matrix options: all channels average for mono output, and even channels feed
/// the left output while odd channels feed the right output. When `channel_matrix` is set,
/// `sample` bypasses mask routing and positional folding and returns the matrix row for the
/// requested output lane (row `0` for mono output, otherwise `output_channel` clamped below
/// `output_channels`), reading the available frame channels up to 32 regardless of frame
/// length.
#[derive(Clone, Debug, PartialEq)]
pub struct DownmixPlan {
    sides: [SpeakerSide; MAX_DOWNMIX_CHANNELS],
    bits: [u8; MAX_DOWNMIX_CHANNELS],
    channels: usize,
    masked: bool,
    options: DownmixOptions,
}

impl DownmixPlan {
    /// Builds a routing plan for a WAVE `channel_mask` and `channels` interleaved source
    /// channels with default [`DownmixOptions`]. The argument order matches
    /// [`is_valid_channel_mask`].
    ///
    /// `channel_mask` of `0` means unspecified. A non-zero mask routes speakers only when
    /// [`is_valid_channel_mask`] accepts it for `channels`; other masks and channel counts use
    /// positional routing.
    pub fn new(channel_mask: u32, channels: usize) -> Self {
        Self::with_options(channel_mask, channels, DownmixOptions::default())
    }

    /// Builds a routing plan with explicit speaker gains and low-frequency handling.
    ///
    /// `options` is sanitized so negative or non-finite gains become `0.0`. Mask validation and
    /// positional fallback match [`DownmixPlan::new`].
    pub fn with_options(channel_mask: u32, channels: usize, options: DownmixOptions) -> Self {
        let options = options.sanitized();
        let mut plan = Self {
            sides: [SpeakerSide::Center; MAX_DOWNMIX_CHANNELS],
            bits: [0; MAX_DOWNMIX_CHANNELS],
            channels,
            masked: false,
            options,
        };
        if channel_mask == 0
            || channels == 0
            || channels > MAX_DOWNMIX_CHANNELS
            || channel_mask & !SPEAKER_MASK_BITS != 0
            || channel_mask.count_ones() as usize != channels
        {
            return plan;
        }
        let mut used = 0usize;
        for bit in 0..18u32 {
            if channel_mask & (1 << bit) != 0 {
                let Some(side) = speaker_side(bit) else {
                    return plan;
                };
                plan.sides[used] = side;
                plan.bits[used] = bit as u8;
                used += 1;
            }
        }
        plan.masked = used == channels;
        plan
    }

    /// Returns `true` when the plan routes channels by speaker mask.
    ///
    /// A `false` result means [`DownmixPlan::sample`] folds by channel position and ignores
    /// the downmix options, except for a configured `channel_matrix`, which always applies.
    pub fn is_masked(&self) -> bool {
        self.masked
    }

    /// Returns the sanitized options stored in this plan.
    pub fn options(&self) -> DownmixOptions {
        self.options.clone()
    }

    pub(crate) fn options_ref(&self) -> &DownmixOptions {
        &self.options
    }

    /// Folds one interleaved source `frame` into `output_channel` of `output_channels`.
    ///
    /// `output_channels` of `1` produces mono output; `2` or more uses the stereo left mix for
    /// channel `0` and the stereo right mix for any other channel index. A frame whose length
    /// differs from the planned channel count falls back to positional folding. When
    /// `channel_matrix` is set, the matrix row for the output lane applies instead: row `0`
    /// for mono, otherwise `output_channel` clamped below `output_channels`, without frame
    /// length checks. Empty frames return `0.0`.
    pub fn sample(&self, frame: &[f32], output_channel: usize, output_channels: usize) -> f32 {
        if let Some(matrix) = self.options.channel_matrix.as_ref() {
            let row = if output_channels <= 1 {
                0
            } else {
                output_channel.min(output_channels - 1)
            };
            return matrix.mix_row(frame, row);
        }
        if frame.is_empty() {
            return 0.0;
        }
        if self.masked && frame.len() == self.channels {
            return self.sample_masked(frame, output_channel, output_channels);
        }
        downmix_positional(frame, output_channel, output_channels)
    }

    fn sample_masked(&self, frame: &[f32], output_channel: usize, output_channels: usize) -> f32 {
        let options = &self.options;
        let sums = MaskedSums::gather(&self.sides, &self.bits, options, frame);
        if sums.non_lfe_count() == 0 {
            return sums.lfe_average();
        }
        let lfe_mix = options.lfe_gain * sums.lfe_average();
        let full_average = sums.full_average(lfe_mix);
        if output_channels <= 1 {
            return full_average;
        }
        let side = output_channel.min(1);
        if sums.side_count(side) > 0 {
            sums.side_average(side, lfe_mix)
        } else {
            full_average
        }
    }
}

/// Stateful mono/stereo downmix processor for one voice.
///
/// Folds frames with the same speaker-mask routing and gains as [`DownmixPlan`], including
/// the per-speaker bit trims, and applies the time-domain controls from [`DownmixOptions`] at
/// the processor sample rate in this order:
///
/// 1. Per-speaker delays from `speaker_delays_ms` delay each source speaker by whole frames
///    before folding, lane routing and bass redirection.
/// 2. Bass redirection low-passes every delayed non-LFE speaker whose effective cutoff is
///    positive. The effective cutoff is the per-speaker `speaker_highpass_hz` override when it
///    is `Some`, otherwise `bass_redirect_hz`; a `Some(0.0)` override disables that speaker.
///    The effective filter shape is the per-speaker `speaker_highpass_filter` override when it
///    is `Some`, otherwise `bass_redirect_filter`. The gain-weighted average of the low-passed
///    active speakers (category gain times bit trim) is scaled by `bass_redirect_gain` and
///    added to the low-frequency path. With `bass_redirect_highpass` enabled (the default),
///    each active non-LFE speaker is replaced by its complementary high-pass output: `x - low`
///    for a one-pole filter, two cascaded one-pole high-pass sections for Linkwitz-Riley 2, or
///    two cascaded second-order Butterworth high-pass sections for Linkwitz-Riley 4. With it
///    disabled, main speakers keep the raw signal and redirection is additive. Redirection
///    works for layouts without an LFE channel as well as layouts with one.
/// 3. The low-frequency path (LFE average plus redirected bass) passes through the LFE low-pass
///    filter (`lfe_crossover_filter` at `lfe_crossover_hz`) and then the whole-frame LFE delay
///    (`lfe_delay_ms`) before the `lfe_gain` mix-in. Delay lines share a per-processor budget
///    of 524,288 frames; when the requested per-speaker and LFE delays exceed it (for example
///    18 speakers at 500 ms near 1.5 MHz), all delays scale down proportionally.
///
/// A filter with cutoff above zero and below half the sample rate uses coefficient
/// `alpha = exp(-2 * pi * cutoff / sample_rate)` for one-pole sections. [`CrossoverFilter::OnePole`]
/// updates `y = (1 - alpha) * x + alpha * y` once; [`CrossoverFilter::LinkwitzRiley2`] passes
/// that section through a second identical section (12 dB per octave, -6 dB at cutoff);
/// [`CrossoverFilter::LinkwitzRiley4`] cascades two second-order Butterworth sections with
/// `Q = 1 / sqrt(2)` (24 dB per octave, -6 dB at cutoff). Cutoffs at or above half the sample
/// rate bypass the filter. Delays round to the nearest frame and start silent; filters and
/// delays start silent too. Call [`DownmixProcessor::reset`] to clear every filter and delay
/// state. Positional folds (unspecified or invalid masks) ignore non-matrix options and do not
/// use the time state; a `channel_matrix` overrides routing and time controls for every target
/// layout. A layout with only low-frequency channels returns the processed low-frequency
/// average (ignoring `lfe_gain`), so a positive delay can produce leading silence but the
/// layout does not mix away.
#[derive(Clone, Debug, PartialEq)]
pub struct DownmixProcessor {
    state: DownmixState,
}

impl DownmixProcessor {
    /// Builds a processor for a WAVE `channel_mask`, `channels` source channels, `sample_rate`
    /// in Hz and [`DownmixOptions`]. A zero sample rate is treated as `1`, and options are
    /// sanitized.
    pub fn new(
        channel_mask: u32,
        channels: usize,
        sample_rate: u32,
        options: DownmixOptions,
    ) -> Self {
        Self {
            state: DownmixState::new(channel_mask, channels, sample_rate, options),
        }
    }

    /// Returns the sanitized options used by this processor.
    pub fn options(&self) -> DownmixOptions {
        self.state.plan.options()
    }

    /// Returns `true` when this processor can continue for the given source layout, sample
    /// rate and options without resetting its filter and delay history. The options are
    /// sanitized before comparison.
    pub fn matches(
        &self,
        channel_mask: u32,
        channels: usize,
        sample_rate: u32,
        options: impl std::borrow::Borrow<DownmixOptions>,
    ) -> bool {
        let options = options.borrow().sanitized();
        self.matches_sanitized(channel_mask, channels, sample_rate, &options)
    }

    /// Returns `true` when this processor can continue for the given source layout, sample
    /// rate and already-sanitized options without resetting its filter and delay history.
    ///
    /// Use this in playback loops that keep sanitized options for a whole mix pass; it
    /// borrows the options and does not clone the matrix or filters.
    pub fn matches_sanitized(
        &self,
        channel_mask: u32,
        channels: usize,
        sample_rate: u32,
        options: &DownmixOptions,
    ) -> bool {
        self.state
            .matches(channel_mask, channels, sample_rate, options)
    }

    /// Clears every low-pass and bass-redirection filter state and fills all delay lines with
    /// silence.
    pub fn reset(&mut self) {
        self.state.reset();
    }

    /// Folds one interleaved source frame into `output`.
    ///
    /// `output_channels` of `1` or less writes mono to every entry; `2` or more writes the
    /// stereo left mix to channel `0` and the stereo right mix to channel `1` and any higher
    /// index. Writes at most `output_channels.min(output.len())` entries. A frame whose length
    /// differs from the planned channel count, or a positional plan, uses positional folding
    /// and ignores non-matrix options and time state. A configured `channel_matrix` writes the
    /// matrix row for each output lane directly and ignores time state and frame length. Call
    /// once per frame to keep filter and delay history.
    pub fn fold_frame(&mut self, frame: &[f32], output_channels: usize, output: &mut [f32]) {
        let count = output_channels.min(output.len());
        if count == 0 {
            return;
        }
        if let Some(matrix) = self.state.plan.options_ref().channel_matrix.as_ref() {
            for (channel, slot) in output.iter_mut().take(count).enumerate() {
                *slot = matrix.mix_row(frame, channel);
            }
            return;
        }
        if !self.state.plan.masked || frame.len() != self.state.plan.channels {
            for (channel, slot) in output.iter_mut().take(count).enumerate() {
                *slot = self.state.plan.sample(frame, channel, output_channels);
            }
            return;
        }
        let processed = self.state.process(frame);
        let options = self.state.plan.options_ref();
        let sums = processed.sums;
        self.state.delayed.clear();
        if sums.non_lfe_count() == 0 {
            for slot in output.iter_mut().take(count) {
                *slot = processed.lfe;
            }
            return;
        }
        let lfe_mix = options.lfe_gain * processed.lfe;
        let full_average = sums.full_average(lfe_mix);
        let (left_value, right_value) = if output_channels <= 1 {
            (full_average, full_average)
        } else {
            let left = if sums.side_count(0) > 0 {
                sums.side_average(0, lfe_mix)
            } else {
                full_average
            };
            let right = if sums.side_count(1) > 0 {
                sums.side_average(1, lfe_mix)
            } else {
                full_average
            };
            (left, right)
        };
        for (channel, slot) in output.iter_mut().take(count).enumerate() {
            *slot = if channel == 0 {
                left_value
            } else {
                right_value
            };
        }
    }

    /// Returns `true` when the plan routes channels by speaker mask.
    pub fn is_masked(&self) -> bool {
        self.state.plan.is_masked()
    }
}

/// Stateful wide-target downmix processor with a dedicated low-frequency output lane.
///
/// Widens or remaps a masked source clip into a wider target layout that has a low-frequency
/// lane (WAVE speaker bit `3`, for example 5.1 mask `0x3F` or 7.1 mask `0x63F`). It runs the
/// same per-speaker delays, bass-redirection filters, high-pass removal, LFE crossover and LFE
/// delay as [`DownmixProcessor`], then writes each source speaker to the target lane with the
/// same WAVE speaker bit. Source speakers missing from the target are dropped (their redirected
/// bass still joins the low-frequency path); target lanes with no source stay silent.
///
/// Main target lanes receive the delayed (and, when `bass_redirect_highpass` is enabled,
/// high-passed) source speaker multiplied by its category gain and per-speaker bit trim. The
/// target low-frequency lane receives the processed low-frequency path (source LFE average plus
/// redirected bass, after the LFE crossover and LFE delay) and does not apply `lfe_gain`;
/// `lfe_gain` is the mono/stereo mix-in level. Without a `channel_matrix`, target layouts
/// without a low-frequency lane, invalid masks, unmasked sources and positional layouts are not
/// handled by this processor; with a matrix, its rows route every source channel to output
/// lanes directly for any valid layout.
#[derive(Clone, Debug, PartialEq)]
pub struct WideDownmixProcessor {
    state: DownmixState,
    target_mask: u32,
    target_channels: usize,
    lanes: Vec<Option<usize>>,
    lfe_lane: usize,
}

impl WideDownmixProcessor {
    /// Builds a wide-target processor, or returns `None` when the source or target mask is
    /// invalid, the source is unmasked or positional, the target has two or fewer channels, or
    /// the target mask has no low-frequency lane (bit `3`). Options are sanitized. When
    /// `options` sets a `channel_matrix`, the matrix routes every source channel to output
    /// lanes directly, so zero or unmasked layouts and target masks without a low-frequency
    /// lane are also accepted (non-zero masks must still be valid for their channel counts).
    pub fn new(
        source_mask: u32,
        source_channels: usize,
        target_mask: u32,
        target_channels: usize,
        sample_rate: u32,
        options: DownmixOptions,
    ) -> Option<Self> {
        if source_channels == 0
            || source_channels > MAX_DOWNMIX_CHANNELS
            || target_channels <= 2
            || target_channels > MAX_DOWNMIX_CHANNELS
        {
            return None;
        }
        let source_channels_u16 = source_channels as u16;
        let target_channels_u16 = target_channels as u16;
        if (source_mask != 0 && !is_valid_channel_mask(source_mask, source_channels_u16))
            || (target_mask != 0 && !is_valid_channel_mask(target_mask, target_channels_u16))
        {
            return None;
        }
        let options = options.sanitized();
        if options.channel_matrix.is_some() {
            let state = DownmixState::new(source_mask, source_channels, sample_rate, options);
            return Some(Self {
                state,
                target_mask,
                target_channels,
                lanes: Vec::new(),
                lfe_lane: 0,
            });
        }
        if source_mask == 0 || target_mask == 0 || target_mask & (1 << 3) == 0 {
            return None;
        }
        let lanes = speaker_lane_map(source_mask, target_mask, source_channels_u16)?;
        let state = DownmixState::new(source_mask, source_channels, sample_rate, options);
        if !state.plan.is_masked() {
            return None;
        }
        let lfe_lane = (target_mask & ((1u32 << 3) - 1)).count_ones() as usize;
        Some(Self {
            state,
            target_mask,
            target_channels,
            lanes,
            lfe_lane,
        })
    }

    /// Returns the sanitized options used by this processor.
    pub fn options(&self) -> DownmixOptions {
        self.state.plan.options()
    }

    /// Target WAVE speaker-position mask.
    pub fn target_mask(&self) -> u32 {
        self.target_mask
    }

    /// Target channel count.
    pub fn target_channels(&self) -> usize {
        self.target_channels
    }

    /// Returns `true` when this processor can continue for the given source and target layouts,
    /// sample rate and options without resetting its filter and delay history. The options are
    /// sanitized before comparison.
    pub fn matches(
        &self,
        source_mask: u32,
        source_channels: usize,
        target_mask: u32,
        target_channels: usize,
        sample_rate: u32,
        options: impl std::borrow::Borrow<DownmixOptions>,
    ) -> bool {
        let options = options.borrow().sanitized();
        self.matches_sanitized(
            source_mask,
            source_channels,
            target_mask,
            target_channels,
            sample_rate,
            &options,
        )
    }

    /// Returns `true` when this processor can continue for the given source and target layouts,
    /// sample rate and already-sanitized options without resetting its filter and delay history.
    ///
    /// Use this in playback loops that keep sanitized options for a whole mix pass; it
    /// borrows the options and does not clone the matrix or filters.
    pub fn matches_sanitized(
        &self,
        source_mask: u32,
        source_channels: usize,
        target_mask: u32,
        target_channels: usize,
        sample_rate: u32,
        options: &DownmixOptions,
    ) -> bool {
        self.target_mask == target_mask
            && self.target_channels == target_channels
            && self
                .state
                .matches(source_mask, source_channels, sample_rate, options)
    }

    /// Clears every filter state and fills all delay lines with silence.
    pub fn reset(&mut self) {
        self.state.reset();
    }

    /// Processes one interleaved source frame and writes target lanes into `output`.
    ///
    /// The first `target_channels.min(output.len())` lanes are zeroed and then written; lanes
    /// missing from the target layout or `output` are skipped. A `channel_matrix` writes matrix
    /// rows for those lanes directly. Otherwise, a frame whose length differs from the source
    /// channel count writes silence without changing the time state.
    pub fn fold_frame(&mut self, frame: &[f32], output: &mut [f32]) {
        let count = self.target_channels.min(output.len());
        if count == 0 {
            return;
        }
        for slot in output.iter_mut().take(count) {
            *slot = 0.0;
        }
        if let Some(matrix) = self.state.plan.options_ref().channel_matrix.as_ref() {
            for (channel, slot) in output.iter_mut().take(count).enumerate() {
                *slot = matrix.mix_row(frame, channel);
            }
            return;
        }
        if !self.state.plan.masked || frame.len() != self.state.plan.channels {
            return;
        }
        let processed = self.state.process(frame);
        if self.lfe_lane < count {
            output[self.lfe_lane] = processed.lfe;
        }
        let plan = &self.state.plan;
        let options = plan.options_ref();
        for (index, lane) in self.lanes.iter().enumerate() {
            let side = plan.sides[index];
            if side == SpeakerSide::LowFrequency {
                continue;
            }
            let Some(lane) = *lane else {
                continue;
            };
            if lane >= count {
                continue;
            }
            let bit = plan.bits[index] as usize;
            let gain = speaker_category_gain(side, options) * options.speaker_gains[bit];
            output[lane] += self.state.delayed[index] * gain;
        }
        self.state.delayed.clear();
    }

    /// Returns `true` when the source plan routes channels by speaker mask.
    pub fn is_masked(&self) -> bool {
        self.state.plan.is_masked()
    }
}

#[derive(Clone, Debug, PartialEq)]
struct DownmixState {
    plan: DownmixPlan,
    source_mask: u32,
    source_channels: usize,
    sample_rate: u32,
    lfe_filter: CrossoverState,
    bass_filters: Vec<Option<CrossoverState>>,
    redirect_enabled: bool,
    redirected_count: usize,
    lfe_delay: DelayLine,
    speaker_delays: Vec<DelayLine>,
    delayed: Vec<f32>,
}

struct ProcessedFrame {
    sums: MaskedSums,
    lfe: f32,
}

fn speaker_category_gain(side: SpeakerSide, options: &DownmixOptions) -> f32 {
    match side {
        SpeakerSide::Left => options.left_gain,
        SpeakerSide::Right => options.right_gain,
        SpeakerSide::Center => options.center_gain,
        SpeakerSide::LowFrequency => 1.0,
    }
}

impl DownmixState {
    fn new(channel_mask: u32, channels: usize, sample_rate: u32, options: DownmixOptions) -> Self {
        let sample_rate = sample_rate.max(1);
        let plan = DownmixPlan::with_options(channel_mask, channels, options);
        let options = plan.options_ref().clone();
        if options.channel_matrix.is_some() {
            return Self {
                plan,
                source_mask: channel_mask,
                source_channels: channels,
                sample_rate,
                lfe_filter: CrossoverState::new(CrossoverFilter::OnePole, 0.0, 1.0),
                bass_filters: Vec::new(),
                redirect_enabled: false,
                redirected_count: 0,
                lfe_delay: DelayLine::new(0),
                speaker_delays: Vec::new(),
                delayed: Vec::new(),
            };
        }
        let masked = plan.is_masked();
        let rate = sample_rate as f64;
        let has_non_lfe =
            masked && (0..channels).any(|index| plan.sides[index] != SpeakerSide::LowFrequency);
        let has_lfe =
            masked && (0..channels).any(|index| plan.sides[index] == SpeakerSide::LowFrequency);
        let lfe_filter = CrossoverState::new(
            options.lfe_crossover_filter,
            if masked {
                options.lfe_crossover_hz
            } else {
                0.0
            },
            rate,
        );
        let mut bass_filters = Vec::new();
        let mut redirected_count = 0usize;
        if masked {
            bass_filters.reserve(channels);
            for index in 0..channels {
                let side = plan.sides[index];
                let mut filter = None;
                if side != SpeakerSide::LowFrequency && options.bass_redirect_gain > 0.0 {
                    let bit = plan.bits[index] as usize;
                    let cutoff_hz =
                        options.speaker_highpass_hz[bit].unwrap_or(options.bass_redirect_hz);
                    if cutoff_hz > 0.0 {
                        let kind = options.speaker_highpass_filter[bit]
                            .unwrap_or(options.bass_redirect_filter);
                        redirected_count += 1;
                        filter = Some(CrossoverState::new(kind, cutoff_hz, rate));
                    }
                }
                bass_filters.push(filter);
            }
        }
        let redirect_enabled = masked && has_non_lfe && redirected_count > 0;
        let raw_lfe_delay = if masked && (has_lfe || redirect_enabled) {
            delay_frames(options.lfe_delay_ms, rate)
        } else {
            0
        };
        let raw_speaker_delays: Vec<usize> = if masked {
            (0..channels)
                .map(|index| {
                    let bit = plan.bits[index] as usize;
                    delay_frames(options.speaker_delays_ms[bit], rate)
                })
                .collect()
        } else {
            vec![0; channels]
        };
        let mut requests = Vec::with_capacity(channels + 1);
        requests.push(raw_lfe_delay);
        requests.extend_from_slice(&raw_speaker_delays);
        let budgeted = budgeted_delays(&requests);
        let lfe_delay = DelayLine::new(budgeted[0]);
        let speaker_delays = budgeted[1..]
            .iter()
            .map(|&frames| DelayLine::new(frames))
            .collect();
        Self {
            plan,
            source_mask: channel_mask,
            source_channels: channels,
            sample_rate,
            lfe_filter,
            bass_filters,
            redirect_enabled,
            redirected_count,
            lfe_delay,
            speaker_delays,
            delayed: Vec::new(),
        }
    }

    fn matches(
        &self,
        channel_mask: u32,
        channels: usize,
        sample_rate: u32,
        options: &DownmixOptions,
    ) -> bool {
        self.source_mask == channel_mask
            && self.source_channels == channels
            && self.sample_rate == sample_rate.max(1)
            && self.plan.options_ref() == options
    }

    fn reset(&mut self) {
        self.lfe_filter.reset();
        for filter in self.bass_filters.iter_mut().flatten() {
            filter.reset();
        }
        self.lfe_delay.reset();
        for delay in &mut self.speaker_delays {
            delay.reset();
        }
        self.delayed.clear();
    }

    fn process(&mut self, frame: &[f32]) -> ProcessedFrame {
        let options = self.plan.options_ref();
        self.delayed.clear();
        for &sample in frame {
            self.delayed
                .push(if sample.is_finite() { sample } else { 0.0 });
        }
        for (sample, delay) in self.delayed.iter_mut().zip(self.speaker_delays.iter_mut()) {
            *sample = delay.process(*sample);
        }
        let mut redirect_sum = 0.0f32;
        if self.redirect_enabled {
            for index in 0..self.delayed.len() {
                let sample = self.delayed[index];
                let Some(filter) = self.bass_filters[index].as_mut() else {
                    continue;
                };
                let (low, high) = filter.process_crossover(sample);
                if options.bass_redirect_highpass {
                    self.delayed[index] = high;
                }
                let side = self.plan.sides[index];
                let bit = self.plan.bits[index] as usize;
                let gain = speaker_category_gain(side, options) * options.speaker_gains[bit];
                redirect_sum += low * gain;
            }
        }
        let sums = MaskedSums::gather(&self.plan.sides, &self.plan.bits, options, &self.delayed);
        let mut lfe_input = if sums.lfe_count > 0 {
            sums.lfe_average()
        } else {
            0.0
        };
        if self.redirect_enabled && self.redirected_count > 0 {
            lfe_input += options.bass_redirect_gain * (redirect_sum / self.redirected_count as f32);
        }
        let lfe = if sums.lfe_count > 0 || self.redirect_enabled {
            self.process_lfe(lfe_input)
        } else {
            0.0
        };
        ProcessedFrame { sums, lfe }
    }

    fn process_lfe(&mut self, sample: f32) -> f32 {
        let filtered = self.lfe_filter.process_lowpass(sample);
        self.lfe_delay.process(filtered)
    }
}

const MAX_DELAY_FRAMES: usize = 524_288;

fn delay_frames(delay_ms: f32, rate: f64) -> usize {
    if delay_ms > 0.0 {
        (delay_ms as f64 * rate / 1000.0).round() as usize
    } else {
        0
    }
}

fn budgeted_delays(requests: &[usize]) -> Vec<usize> {
    let total: usize = requests.iter().sum();
    if total <= MAX_DELAY_FRAMES {
        return requests.to_vec();
    }
    let scale = MAX_DELAY_FRAMES as f64 / total as f64;
    let mut scaled: Vec<usize> = requests
        .iter()
        .map(|&frames| (frames as f64 * scale).floor() as usize)
        .collect();
    let mut total_scaled: usize = scaled.iter().sum();
    for slot in scaled.iter_mut().rev() {
        if total_scaled <= MAX_DELAY_FRAMES {
            break;
        }
        let cut = (total_scaled - MAX_DELAY_FRAMES).min(*slot);
        *slot -= cut;
        total_scaled -= cut;
    }
    scaled
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct BiquadCoeffs {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct BiquadState {
    z1: f32,
    z2: f32,
}

impl BiquadState {
    fn process(&mut self, coeffs: BiquadCoeffs, input: f32) -> f32 {
        let output = coeffs.b0 * input + self.z1;
        self.z1 = coeffs.b1 * input - coeffs.a1 * output + self.z2;
        self.z2 = coeffs.b2 * input - coeffs.a2 * output;
        output
    }

    fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }
}

fn butterworth_biquad(highpass: bool, cutoff_hz: f64, rate: f64) -> Option<BiquadCoeffs> {
    if cutoff_hz <= 0.0 || cutoff_hz >= rate * 0.5 {
        return None;
    }
    let omega = std::f64::consts::TAU * cutoff_hz / rate;
    let cos = omega.cos();
    let sin = omega.sin();
    let q = std::f64::consts::FRAC_1_SQRT_2;
    let alpha = sin / (2.0 * q);
    let a0 = 1.0 + alpha;
    let (b0, b1, b2) = if highpass {
        let value = 1.0 + cos;
        (value * 0.5, -value, value * 0.5)
    } else {
        let value = 1.0 - cos;
        (value * 0.5, value, value * 0.5)
    };
    Some(BiquadCoeffs {
        b0: (b0 / a0) as f32,
        b1: (b1 / a0) as f32,
        b2: (b2 / a0) as f32,
        a1: (-2.0 * cos / a0) as f32,
        a2: ((1.0 - alpha) / a0) as f32,
    })
}

/// One-pole, second-order or fourth-order Linkwitz-Riley filter with persistent state.
#[derive(Clone, Debug, PartialEq)]
struct CrossoverState {
    kind: CrossoverFilter,
    alpha: f32,
    low_coeffs: Option<BiquadCoeffs>,
    high_coeffs: Option<BiquadCoeffs>,
    one_low: [f32; 2],
    one_high: [f32; 2],
    bi_low: [BiquadState; 2],
    bi_high: [BiquadState; 2],
}

impl CrossoverState {
    fn new(kind: CrossoverFilter, cutoff_hz: f32, rate: f64) -> Self {
        let cutoff = cutoff_hz as f64;
        let active = cutoff > 0.0 && cutoff < rate * 0.5;
        let alpha = if active {
            (-std::f64::consts::TAU * cutoff / rate).exp() as f32
        } else {
            0.0
        };
        let (low_coeffs, high_coeffs) = if active && kind == CrossoverFilter::LinkwitzRiley4 {
            (
                butterworth_biquad(false, cutoff, rate),
                butterworth_biquad(true, cutoff, rate),
            )
        } else {
            (None, None)
        };
        Self {
            kind,
            alpha,
            low_coeffs,
            high_coeffs,
            one_low: [0.0; 2],
            one_high: [0.0; 2],
            bi_low: [BiquadState::default(); 2],
            bi_high: [BiquadState::default(); 2],
        }
    }

    fn process_lowpass(&mut self, sample: f32) -> f32 {
        let input = if sample.is_finite() { sample } else { 0.0 };
        if self.alpha <= 0.0 {
            return input;
        }
        match self.kind {
            CrossoverFilter::OnePole => {
                self.one_low[0] = (1.0 - self.alpha) * input + self.alpha * self.one_low[0];
                self.one_low[0]
            }
            CrossoverFilter::LinkwitzRiley2 => {
                self.one_low[0] = (1.0 - self.alpha) * input + self.alpha * self.one_low[0];
                self.one_low[1] =
                    (1.0 - self.alpha) * self.one_low[0] + self.alpha * self.one_low[1];
                self.one_low[1]
            }
            CrossoverFilter::LinkwitzRiley4 => {
                let Some(coeffs) = self.low_coeffs else {
                    return input;
                };
                let first = self.bi_low[0].process(coeffs, input);
                self.bi_low[1].process(coeffs, first)
            }
        }
    }

    fn process_crossover(&mut self, sample: f32) -> (f32, f32) {
        let input = if sample.is_finite() { sample } else { 0.0 };
        if self.alpha <= 0.0 {
            return (input, 0.0);
        }
        match self.kind {
            CrossoverFilter::OnePole => {
                self.one_low[0] = (1.0 - self.alpha) * input + self.alpha * self.one_low[0];
                let low = self.one_low[0];
                (low, input - low)
            }
            CrossoverFilter::LinkwitzRiley2 => {
                self.one_low[0] = (1.0 - self.alpha) * input + self.alpha * self.one_low[0];
                self.one_low[1] =
                    (1.0 - self.alpha) * self.one_low[0] + self.alpha * self.one_low[1];
                let low = self.one_low[1];
                self.one_high[0] = (1.0 - self.alpha) * input + self.alpha * self.one_high[0];
                let high_one = input - self.one_high[0];
                self.one_high[1] = (1.0 - self.alpha) * high_one + self.alpha * self.one_high[1];
                (low, high_one - self.one_high[1])
            }
            CrossoverFilter::LinkwitzRiley4 => {
                let (Some(low_coeffs), Some(high_coeffs)) = (self.low_coeffs, self.high_coeffs)
                else {
                    return (input, 0.0);
                };
                let low_one = self.bi_low[0].process(low_coeffs, input);
                let low = self.bi_low[1].process(low_coeffs, low_one);
                let high_one = self.bi_high[0].process(high_coeffs, input);
                let high = self.bi_high[1].process(high_coeffs, high_one);
                (low, high)
            }
        }
    }

    fn reset(&mut self) {
        self.one_low = [0.0; 2];
        self.one_high = [0.0; 2];
        for section in &mut self.bi_low {
            section.reset();
        }
        for section in &mut self.bi_high {
            section.reset();
        }
    }
}

/// Whole-frame circular delay line that starts filled with silence.
#[derive(Clone, Debug, PartialEq)]
struct DelayLine {
    buffer: Vec<f32>,
    index: usize,
}

impl DelayLine {
    fn new(frames: usize) -> Self {
        Self {
            buffer: vec![0.0; frames],
            index: 0,
        }
    }

    fn reset(&mut self) {
        self.buffer.fill(0.0);
        self.index = 0;
    }

    fn process(&mut self, input: f32) -> f32 {
        if self.buffer.is_empty() {
            return input;
        }
        let output = self.buffer[self.index];
        self.buffer[self.index] = input;
        self.index += 1;
        if self.index == self.buffer.len() {
            self.index = 0;
        }
        output
    }
}

/// Speaker-weighted sums and counts for one masked frame, shared by the stateless plan fold
/// and the stateful processor fold.
struct MaskedSums {
    left_sum: f32,
    right_sum: f32,
    center_sum: f32,
    left_count: usize,
    right_count: usize,
    center_count: usize,
    lfe_sum: f32,
    lfe_count: usize,
}

impl MaskedSums {
    fn gather(sides: &[SpeakerSide], bits: &[u8], options: &DownmixOptions, frame: &[f32]) -> Self {
        let mut sums = Self {
            left_sum: 0.0,
            right_sum: 0.0,
            center_sum: 0.0,
            left_count: 0,
            right_count: 0,
            center_count: 0,
            lfe_sum: 0.0,
            lfe_count: 0,
        };
        for (index, &sample) in frame.iter().enumerate() {
            let trim = options.speaker_gains[bits[index] as usize];
            match sides[index] {
                SpeakerSide::Left => {
                    sums.left_sum += sample * options.left_gain * trim;
                    sums.left_count += 1;
                }
                SpeakerSide::Right => {
                    sums.right_sum += sample * options.right_gain * trim;
                    sums.right_count += 1;
                }
                SpeakerSide::Center => {
                    sums.center_sum += sample * options.center_gain * trim;
                    sums.center_count += 1;
                }
                SpeakerSide::LowFrequency => {
                    sums.lfe_sum += sample * trim;
                    sums.lfe_count += 1;
                }
            }
        }
        sums
    }

    fn non_lfe_count(&self) -> usize {
        self.left_count + self.right_count + self.center_count
    }

    fn lfe_average(&self) -> f32 {
        if self.lfe_count > 0 {
            self.lfe_sum / self.lfe_count as f32
        } else {
            0.0
        }
    }

    fn full_average(&self, lfe_mix: f32) -> f32 {
        (self.left_sum + self.right_sum + self.center_sum) / self.non_lfe_count() as f32 + lfe_mix
    }

    fn side_count(&self, side: usize) -> usize {
        if side == 0 {
            self.left_count + self.center_count
        } else {
            self.right_count + self.center_count
        }
    }

    fn side_average(&self, side: usize, lfe_mix: f32) -> f32 {
        if side == 0 {
            (self.left_sum + self.center_sum) / self.side_count(0) as f32 + lfe_mix
        } else {
            (self.right_sum + self.center_sum) / self.side_count(1) as f32 + lfe_mix
        }
    }
}

fn downmix_positional(frame: &[f32], output_channel: usize, output_channels: usize) -> f32 {
    if output_channels <= 1 {
        return frame.iter().sum::<f32>() / frame.len() as f32;
    }
    match frame.len() {
        1 => frame[0],
        2 => frame[output_channel.min(1)],
        _ => {
            let side = output_channel.min(1);
            let mut sum = 0.0;
            let mut count = 0usize;
            for (index, &sample) in frame.iter().enumerate() {
                if index % 2 == side {
                    sum += sample;
                    count += 1;
                }
            }
            if count == 0 {
                frame.iter().sum::<f32>() / frame.len() as f32
            } else {
                sum / count as f32
            }
        }
    }
}
