//! WAVE speaker-position mask validation and speaker routing.

/// Speaker-position bits defined by WAVE_FORMAT_EXTENSIBLE (bits 0 through 17).
pub(crate) const SPEAKER_MASK_BITS: u32 = 0x0003_FFFF;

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
