//! WAVE speaker-position mask validation, speaker routing and downmix plans.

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

/// Per-speaker gains and low-frequency handling used when a masked clip folds to stereo or
/// mono.
///
/// Gains scale speakers before the equal-weight fold, so the divisor stays the number of folded
/// channels. Each speaker bit uses its category gain (`left_gain`, `right_gain`, `center_gain`
/// or `lfe_gain`) multiplied by its per-speaker trim from `speaker_gains`. The defaults match
/// the plain fold: category gains `1.0`, all speaker trims `1.0`, low-frequency channels
/// omitted (`lfe_gain` is `0.0`), filter bypassed and no delay. Options apply to masked folds
/// only; positional folds for clips without a valid mask ignore them. `DownmixPlan::sample` is
/// stateless and applies only gains and the low-frequency level; use [`DownmixProcessor`] for
/// the low-frequency low-pass filter and delay.
#[derive(Copy, Clone, Debug, PartialEq)]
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
    /// Low-frequency low-pass crossover frequency in Hz. `0.0` bypasses the filter. A positive
    /// value below half the processor sample rate enables a one-pole low-pass filter on the
    /// low-frequency average before mix-in. Default `0.0`.
    pub lfe_crossover_hz: f32,
    /// Delay of the low-frequency mix-in in milliseconds. `0.0` adds no delay. Sanitizing
    /// clamps it to `0.0..=500.0`. Default `0.0`.
    pub lfe_delay_ms: f32,
}

impl Default for DownmixOptions {
    fn default() -> Self {
        Self {
            left_gain: 1.0,
            right_gain: 1.0,
            center_gain: 1.0,
            lfe_gain: 0.0,
            speaker_gains: [1.0; 18],
            lfe_crossover_hz: 0.0,
            lfe_delay_ms: 0.0,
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

    /// Returns a copy with finite non-negative gains and trims, negative or non-finite
    /// crossover set to `0.0`, and delay clamped to `0.0..=500.0` ms. Negative or non-finite
    /// gains and trims become `0.0`.
    pub fn sanitized(self) -> Self {
        fn gain(value: f32) -> f32 {
            if value.is_finite() {
                value.max(0.0)
            } else {
                0.0
            }
        }
        let mut speaker_gains = [1.0f32; 18];
        for (slot, &value) in speaker_gains.iter_mut().zip(self.speaker_gains.iter()) {
            *slot = gain(value);
        }
        let lfe_crossover_hz = if self.lfe_crossover_hz.is_finite() && self.lfe_crossover_hz > 0.0 {
            self.lfe_crossover_hz
        } else {
            0.0
        };
        let lfe_delay_ms = if self.lfe_delay_ms.is_finite() {
            self.lfe_delay_ms.clamp(0.0, 500.0)
        } else {
            0.0
        };
        Self {
            left_gain: gain(self.left_gain),
            right_gain: gain(self.right_gain),
            center_gain: gain(self.center_gain),
            lfe_gain: gain(self.lfe_gain),
            speaker_gains,
            lfe_crossover_hz,
            lfe_delay_ms,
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
/// averaging. `sample` is stateless: it does not apply `lfe_crossover_hz` or `lfe_delay_ms`;
/// use [`DownmixProcessor`] when those time-domain controls are needed. Mono output averages
/// all non-low-frequency channels plus the low-frequency mix-in, and a side with no speakers
/// falls back to the overall average. A
/// layout with only low-frequency channels keeps its average so it does not fall silent. With
/// an unspecified or invalid mask, or a channel count above 32, the plan folds positionally and
/// ignores the options: all channels average for mono output, and even channels feed the left
/// output while odd channels feed the right output.
#[derive(Copy, Clone, Debug, PartialEq)]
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
    /// the downmix options.
    pub fn is_masked(&self) -> bool {
        self.masked
    }

    /// Returns the sanitized options stored in this plan.
    pub fn options(&self) -> DownmixOptions {
        self.options
    }

    /// Folds one interleaved source `frame` into `output_channel` of `output_channels`.
    ///
    /// `output_channels` of `1` produces mono output; `2` or more uses the stereo left mix for
    /// channel `0` and the stereo right mix for any other channel index. A frame whose length
    /// differs from the planned channel count falls back to positional folding. Empty frames
    /// return `0.0`.
    pub fn sample(&self, frame: &[f32], output_channel: usize, output_channels: usize) -> f32 {
        if frame.is_empty() {
            return 0.0;
        }
        if self.masked && frame.len() == self.channels {
            return self.sample_masked(frame, output_channel, output_channels);
        }
        downmix_positional(frame, output_channel, output_channels)
    }

    fn sample_masked(&self, frame: &[f32], output_channel: usize, output_channels: usize) -> f32 {
        let options = self.options;
        let mut left_sum = 0.0f32;
        let mut left_count = 0usize;
        let mut right_sum = 0.0f32;
        let mut right_count = 0usize;
        let mut center_sum = 0.0f32;
        let mut center_count = 0usize;
        let mut lfe_sum = 0.0f32;
        let mut lfe_count = 0usize;
        for (index, &sample) in frame.iter().enumerate() {
            let trim = options.speaker_gains[self.bits[index] as usize];
            match self.sides[index] {
                SpeakerSide::Left => {
                    left_sum += sample * options.left_gain * trim;
                    left_count += 1;
                }
                SpeakerSide::Right => {
                    right_sum += sample * options.right_gain * trim;
                    right_count += 1;
                }
                SpeakerSide::Center => {
                    center_sum += sample * options.center_gain * trim;
                    center_count += 1;
                }
                SpeakerSide::LowFrequency => {
                    lfe_sum += sample * trim;
                    lfe_count += 1;
                }
            }
        }
        let non_lfe_sum = left_sum + right_sum + center_sum;
        let non_lfe_count = left_count + right_count + center_count;
        let lfe_average = if lfe_count > 0 {
            lfe_sum / lfe_count as f32
        } else {
            0.0
        };
        if non_lfe_count == 0 {
            return lfe_average;
        }
        let lfe_mix = options.lfe_gain * lfe_average;
        let full_average = non_lfe_sum / non_lfe_count as f32 + lfe_mix;
        if output_channels <= 1 {
            return full_average;
        }
        let side = output_channel.min(1);
        let (side_sum, side_count) = if side == 0 {
            (left_sum + center_sum, left_count + center_count)
        } else {
            (right_sum + center_sum, right_count + center_count)
        };
        if side_count > 0 {
            side_sum / side_count as f32 + lfe_mix
        } else {
            full_average
        }
    }
}

/// Stateful mono/stereo downmix processor for one voice.
///
/// Folds frames with the same speaker-mask routing and gains as [`DownmixPlan`], including the
/// per-speaker bit trims, and adds the time-domain low-frequency controls from
/// [`DownmixOptions`]: the low-frequency average passes through a one-pole low-pass filter
/// (`lfe_crossover_hz`) and then a whole-frame delay (`lfe_delay_ms`) before the `lfe_gain`
/// mix-in. Both use the processor sample rate. The filter coefficient is
/// `alpha = exp(-2 * pi * cutoff / sample_rate)` with update `y = (1 - alpha) * x + alpha * y`;
/// cutoffs at or above half the sample rate bypass the filter. Delay is rounded to the nearest
/// frame. Filter and delay start silent; call [`DownmixProcessor::reset`] to clear them.
/// Positional folds (unspecified or invalid masks) ignore options and do not use the time
/// state. A layout with only low-frequency channels returns the processed low-frequency
/// average so it does not fall silent.
#[derive(Clone, Debug, PartialEq)]
pub struct DownmixProcessor {
    plan: DownmixPlan,
    source_mask: u32,
    source_channels: usize,
    sample_rate: u32,
    alpha: f32,
    lowpass: f32,
    delay_line: Vec<f32>,
    delay_index: usize,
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
        let options = options.sanitized();
        let sample_rate = sample_rate.max(1);
        let plan = DownmixPlan::with_options(channel_mask, channels, options);
        let rate = sample_rate as f64;
        let cutoff = options.lfe_crossover_hz as f64;
        let alpha = if plan.is_masked() && cutoff > 0.0 && cutoff < rate * 0.5 {
            (-std::f64::consts::TAU * cutoff / rate).exp() as f32
        } else {
            0.0
        };
        let delay_samples = if plan.is_masked() && options.lfe_delay_ms > 0.0 {
            (options.lfe_delay_ms as f64 * rate / 1000.0).round() as usize
        } else {
            0
        };
        Self {
            plan,
            source_mask: channel_mask,
            source_channels: channels,
            sample_rate,
            alpha,
            lowpass: 0.0,
            delay_line: vec![0.0; delay_samples],
            delay_index: 0,
        }
    }

    /// Returns the sanitized options used by this processor.
    pub fn options(&self) -> DownmixOptions {
        self.plan.options()
    }

    /// Returns `true` when this processor can continue for the given source layout, sample
    /// rate and options without resetting its filter and delay history.
    pub fn matches(
        &self,
        channel_mask: u32,
        channels: usize,
        sample_rate: u32,
        options: DownmixOptions,
    ) -> bool {
        self.source_mask == channel_mask
            && self.source_channels == channels
            && self.sample_rate == sample_rate.max(1)
            && self.plan.options() == options.sanitized()
    }

    /// Clears the low-pass filter state and fills the delay line with silence.
    pub fn reset(&mut self) {
        self.lowpass = 0.0;
        self.delay_line.fill(0.0);
        self.delay_index = 0;
    }

    /// Folds one interleaved source frame into `output`.
    ///
    /// `output_channels` of `1` or less writes mono to every entry; `2` or more writes the
    /// stereo left mix to channel `0` and the stereo right mix to channel `1` and any higher
    /// index. Writes at most `output_channels.min(output.len())` entries. A frame whose length
    /// differs from the planned channel count, or a positional plan, uses positional folding
    /// and ignores options and time state. Call once per frame to keep filter and delay
    /// history.
    pub fn fold_frame(&mut self, frame: &[f32], output_channels: usize, output: &mut [f32]) {
        let count = output_channels.min(output.len());
        if count == 0 {
            return;
        }
        if !self.plan.masked || frame.len() != self.plan.channels {
            for (channel, slot) in output.iter_mut().take(count).enumerate() {
                *slot = self.plan.sample(frame, channel, output_channels);
            }
            return;
        }
        let options = self.plan.options();
        let mut left_sum = 0.0f32;
        let mut left_count = 0usize;
        let mut right_sum = 0.0f32;
        let mut right_count = 0usize;
        let mut center_sum = 0.0f32;
        let mut center_count = 0usize;
        let mut lfe_sum = 0.0f32;
        let mut lfe_count = 0usize;
        for (index, &sample) in frame.iter().enumerate() {
            let trim = options.speaker_gains[self.plan.bits[index] as usize];
            match self.plan.sides[index] {
                SpeakerSide::Left => {
                    left_sum += sample * options.left_gain * trim;
                    left_count += 1;
                }
                SpeakerSide::Right => {
                    right_sum += sample * options.right_gain * trim;
                    right_count += 1;
                }
                SpeakerSide::Center => {
                    center_sum += sample * options.center_gain * trim;
                    center_count += 1;
                }
                SpeakerSide::LowFrequency => {
                    lfe_sum += sample * trim;
                    lfe_count += 1;
                }
            }
        }
        let non_lfe_sum = left_sum + right_sum + center_sum;
        let non_lfe_count = left_count + right_count + center_count;
        let lfe_average = if lfe_count > 0 {
            lfe_sum / lfe_count as f32
        } else {
            0.0
        };
        let processed_lfe = if lfe_count > 0 {
            self.process_lfe(lfe_average)
        } else {
            0.0
        };
        if non_lfe_count == 0 {
            for slot in output.iter_mut().take(count) {
                *slot = processed_lfe;
            }
            return;
        }
        let lfe_mix = options.lfe_gain * processed_lfe;
        let full_average = non_lfe_sum / non_lfe_count as f32 + lfe_mix;
        let (left_value, right_value) = if output_channels <= 1 {
            (full_average, full_average)
        } else {
            let left = if left_count + center_count > 0 {
                (left_sum + center_sum) / (left_count + center_count) as f32 + lfe_mix
            } else {
                full_average
            };
            let right = if right_count + center_count > 0 {
                (right_sum + center_sum) / (right_count + center_count) as f32 + lfe_mix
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

    fn process_lfe(&mut self, sample: f32) -> f32 {
        let input = if sample.is_finite() { sample } else { 0.0 };
        let filtered = if self.alpha > 0.0 {
            self.lowpass = (1.0 - self.alpha) * input + self.alpha * self.lowpass;
            self.lowpass
        } else {
            input
        };
        if self.delay_line.is_empty() {
            return filtered;
        }
        let delayed = self.delay_line[self.delay_index];
        self.delay_line[self.delay_index] = filtered;
        self.delay_index += 1;
        if self.delay_index == self.delay_line.len() {
            self.delay_index = 0;
        }
        delayed
    }

    /// Returns `true` when the plan routes channels by speaker mask.
    pub fn is_masked(&self) -> bool {
        self.plan.is_masked()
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
