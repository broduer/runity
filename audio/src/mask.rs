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

/// Output side that a masked speaker feeds during a downmix.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum SpeakerSide {
    /// Feeds the left output and the mono average.
    Left,
    /// Feeds the right output and the mono average.
    Right,
    /// Feeds both stereo outputs and the mono average.
    Center,
    /// Omitted from stereo and mono folds unless it is the only channel type.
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
/// Build the plan once from a WAVE channel mask and source channel count, then call
/// [`DownmixPlan::sample`] for each output channel. With a valid non-zero mask, left-position
/// speakers and center speakers feed the left output, right-position speakers and center
/// speakers feed the right output, low-frequency channels are omitted, mono output averages
/// all non-low-frequency channels, and a side with no speakers falls back to the overall
/// average. With an unspecified or invalid mask, or a channel count above 32, the plan folds
/// positionally: all channels average for mono output, and even channels feed the left output
/// while odd channels feed the right output.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct DownmixPlan {
    sides: [SpeakerSide; MAX_DOWNMIX_CHANNELS],
    channels: usize,
    masked: bool,
}

impl DownmixPlan {
    /// Builds a routing plan for a WAVE `channel_mask` and `channels` interleaved source
    /// channels. The argument order matches [`is_valid_channel_mask`].
    ///
    /// `channel_mask` of `0` means unspecified. A non-zero mask routes speakers only when
    /// [`is_valid_channel_mask`] accepts it for `channels`; other masks and channel counts use
    /// positional routing.
    pub fn new(channel_mask: u32, channels: usize) -> Self {
        let mut plan = Self {
            sides: [SpeakerSide::Center; MAX_DOWNMIX_CHANNELS],
            channels,
            masked: false,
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
                used += 1;
            }
        }
        plan.masked = used == channels;
        plan
    }

    /// Returns `true` when the plan routes channels by speaker mask.
    ///
    /// A `false` result means [`DownmixPlan::sample`] folds by channel position.
    pub fn is_masked(&self) -> bool {
        self.masked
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
        let mut left_sum = 0.0f32;
        let mut left_count = 0usize;
        let mut right_sum = 0.0f32;
        let mut right_count = 0usize;
        let mut center_sum = 0.0f32;
        let mut center_count = 0usize;
        let mut lfe_sum = 0.0f32;
        let mut lfe_count = 0usize;
        for (index, &sample) in frame.iter().enumerate() {
            match self.sides[index] {
                SpeakerSide::Left => {
                    left_sum += sample;
                    left_count += 1;
                }
                SpeakerSide::Right => {
                    right_sum += sample;
                    right_count += 1;
                }
                SpeakerSide::Center => {
                    center_sum += sample;
                    center_count += 1;
                }
                SpeakerSide::LowFrequency => {
                    lfe_sum += sample;
                    lfe_count += 1;
                }
            }
        }
        let non_lfe_sum = left_sum + right_sum + center_sum;
        let non_lfe_count = left_count + right_count + center_count;
        let all_sum = non_lfe_sum + lfe_sum;
        let all_count = lfe_count + non_lfe_count;
        let full_average = if non_lfe_count > 0 {
            non_lfe_sum / non_lfe_count as f32
        } else if all_count > 0 {
            all_sum / all_count as f32
        } else {
            0.0
        };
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
            side_sum / side_count as f32
        } else {
            full_average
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
