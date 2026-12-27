//! WAV decoding, encoding, and file helpers.

use std::fmt;
use std::fs;
use std::path::Path;

use crate::clip::AudioClip;

/// Maximum channel count accepted by the WAV decoder.
const MAX_WAV_CHANNELS: u16 = 32;

/// Speaker-position bits defined by WAVE_FORMAT_EXTENSIBLE (bits 0 through 17).
const SPEAKER_MASK_BITS: u32 = 0x0003_FFFF;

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

/// Error returned when a WAV file is malformed or uses an unsupported format.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WavError {
    message: String,
}

impl WavError {
    pub(crate) fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }

    /// Returns the readable error message.
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for WavError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for WavError {}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum WavSampleFormat {
    Pcm8,
    Pcm16,
    Pcm24,
    Pcm32,
    Float32,
    Float64,
}

/// Validated WAV header and the byte range of its `data` chunk.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) struct WavHeader {
    pub(crate) sample_rate: u32,
    pub(crate) channels: u16,
    pub(crate) bits: u16,
    pub(crate) format: WavSampleFormat,
    pub(crate) channel_mask: u32,
    pub(crate) frame_bytes: usize,
    pub(crate) frame_count: usize,
    pub(crate) data_start: usize,
    pub(crate) data_end: usize,
}

fn read_u16(bytes: &[u8], offset: usize) -> Option<u16> {
    let slice = bytes.get(offset..offset + 2)?;
    Some(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    let slice = bytes.get(offset..offset + 4)?;
    Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn fmt_read<T>(value: Option<T>) -> Result<T, WavError> {
    value.ok_or_else(|| WavError::new("fmt chunk is truncated"))
}

/// Standard KSDATAFORMAT subformat GUID tail shared by PCM and IEEE float.
const EXTENSIBLE_GUID_TAIL: [u8; 12] = [
    0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71,
];

/// Decodes a WAV byte slice into an [`AudioClip`].
///
/// Supported input is RIFF/WAVE with uncompressed PCM (8, 16, 24 or 32-bit signed/unsigned
/// samples), 32-bit or 64-bit IEEE float, or WAVE_FORMAT_EXTENSIBLE PCM/float, with 1 to 32
/// channels. Extra chunks such as `LIST` or `JUNK` are skipped. Malformed headers and
/// unsupported formats return a [`WavError`].
pub fn decode_wav(bytes: &[u8]) -> Result<AudioClip, WavError> {
    let header = parse_wav_header(bytes)?;
    let channels = header.channels as usize;
    let sample_bytes = header.bits as usize / 8;
    let data = bytes
        .get(header.data_start..header.data_end)
        .ok_or_else(|| WavError::new("WAV data chunk is truncated"))?;
    let sample_count = header
        .frame_count
        .checked_mul(channels)
        .ok_or_else(|| WavError::new("WAV sample count overflows"))?;
    let mut samples = Vec::new();
    if samples.try_reserve_exact(sample_count).is_err() {
        return Err(WavError::new("WAV sample buffer is too large"));
    }
    for frame in data.chunks_exact(header.frame_bytes) {
        for channel in 0..channels {
            let offset = channel * sample_bytes;
            samples.push(decode_sample(
                &frame[offset..offset + sample_bytes],
                header.format,
            ));
        }
    }
    Ok(AudioClip::new(samples, header.sample_rate, header.channels)
        .with_channel_mask(header.channel_mask))
}

pub(crate) fn parse_riff_header(prefix: &[u8], total_len: usize) -> Result<usize, WavError> {
    if total_len < 12 || prefix.len() < 12 {
        return Err(WavError::new(
            "WAV data is shorter than the 12-byte RIFF header",
        ));
    }
    if &prefix[0..4] != b"RIFF" {
        return Err(WavError::new("missing RIFF header"));
    }
    let riff_size = read_u32(prefix, 4).ok_or_else(|| WavError::new("missing RIFF size"))? as usize;
    if riff_size < 4 {
        return Err(WavError::new("RIFF size is too small to contain WAVE"));
    }
    let riff_end = 8usize
        .checked_add(riff_size)
        .filter(|end| *end <= total_len)
        .ok_or_else(|| WavError::new("RIFF chunk is truncated"))?;
    if &prefix[8..12] != b"WAVE" {
        return Err(WavError::new("missing WAVE signature"));
    }
    Ok(riff_end)
}

pub(crate) fn parse_wav_header(bytes: &[u8]) -> Result<WavHeader, WavError> {
    let riff_end = parse_riff_header(bytes, bytes.len())?;

    let mut format: Option<WavFormat> = None;
    let mut data_range: Option<(usize, usize)> = None;
    let mut offset = 12usize;
    while offset + 8 <= riff_end {
        let id = &bytes[offset..offset + 4];
        let size = read_u32(bytes, offset + 4)
            .ok_or_else(|| WavError::new("truncated chunk header"))? as usize;
        let body_start = offset + 8;
        let body_end = body_start
            .checked_add(size)
            .filter(|end| *end <= riff_end)
            .ok_or_else(|| WavError::new("chunk body extends past the RIFF data"))?;
        let body = &bytes[body_start..body_end];
        if id == b"fmt " {
            if format.is_some() {
                return Err(WavError::new("duplicate fmt chunk"));
            }
            if data_range.is_some() {
                return Err(WavError::new("fmt chunk appears after data chunk"));
            }
            format = Some(parse_format(body)?);
        } else if id == b"data" {
            if data_range.is_some() {
                return Err(WavError::new("duplicate data chunk"));
            }
            data_range = Some((body_start, body_end));
        }
        // Chunks are word-aligned; an odd-sized chunk has one padding byte.
        let next = body_end + (size & 1);
        if next <= offset {
            return Err(WavError::new("chunk parser failed to advance"));
        }
        offset = next;
    }
    if offset < riff_end {
        return Err(WavError::new("truncated chunk header at end of RIFF data"));
    }

    let format = format.ok_or_else(|| WavError::new("missing fmt chunk"))?;
    let (data_start, data_end) = data_range.ok_or_else(|| WavError::new("missing data chunk"))?;
    format.into_header(data_start, data_end)
}

pub(crate) struct WavFormat {
    pub(crate) channels: u16,
    pub(crate) sample_rate: u32,
    pub(crate) bits: u16,
    pub(crate) format: WavSampleFormat,
    pub(crate) channel_mask: u32,
}

impl WavFormat {
    pub(crate) fn into_header(
        self,
        data_start: usize,
        data_end: usize,
    ) -> Result<WavHeader, WavError> {
        let sample_bytes = self.bits as usize / 8;
        let frame_bytes = self.channels as usize * sample_bytes;
        let data_len = data_end
            .checked_sub(data_start)
            .ok_or_else(|| WavError::new("data chunk range is invalid"))?;
        if frame_bytes == 0 || data_len % frame_bytes != 0 {
            return Err(WavError::new("data chunk is not a whole number of frames"));
        }
        let frame_count = data_len / frame_bytes;
        Ok(WavHeader {
            sample_rate: self.sample_rate,
            channels: self.channels,
            bits: self.bits,
            format: self.format,
            channel_mask: self.channel_mask,
            frame_bytes,
            frame_count,
            data_start,
            data_end,
        })
    }
}

pub(crate) fn parse_format(body: &[u8]) -> Result<WavFormat, WavError> {
    if body.len() < 16 {
        return Err(WavError::new("fmt chunk is shorter than 16 bytes"));
    }
    let mut audio_format = fmt_read(read_u16(body, 0))?;
    let channels = fmt_read(read_u16(body, 2))?;
    let sample_rate = fmt_read(read_u32(body, 4))?;
    let byte_rate = fmt_read(read_u32(body, 8))?;
    let block_align = fmt_read(read_u16(body, 12))?;
    let bits = fmt_read(read_u16(body, 14))?;
    let mut channel_mask = 0u32;
    if audio_format == 0xFFFE {
        if body.len() < 40 {
            return Err(WavError::new(
                "fmt chunk is shorter than 40 bytes for WAVE_FORMAT_EXTENSIBLE",
            ));
        }
        let cb_size = fmt_read(read_u16(body, 16))?;
        if cb_size < 22 {
            return Err(WavError::new(
                "invalid WAVE_FORMAT_EXTENSIBLE cbSize; expected at least 22",
            ));
        }
        let required = 18usize + cb_size as usize;
        if body.len() < required {
            return Err(WavError::new(
                "fmt chunk is shorter than its WAVE_FORMAT_EXTENSIBLE cbSize",
            ));
        }
        let valid_bits = fmt_read(read_u16(body, 18))?;
        if valid_bits > bits {
            return Err(WavError::new(format!(
                "invalid valid bits {valid_bits} for a {bits}-bit container"
            )));
        }
        let mask = fmt_read(read_u32(body, 20))?;
        if !is_valid_channel_mask(mask, channels) {
            return Err(WavError::new(format!(
                "invalid channel mask 0x{mask:08X} for {channels} channels"
            )));
        }
        channel_mask = mask;
        let subformat = fmt_read(read_u32(body, 24))?;
        if body.get(28..40) != Some(EXTENSIBLE_GUID_TAIL.as_slice()) {
            return Err(WavError::new(
                "invalid WAVE_FORMAT_EXTENSIBLE subformat GUID",
            ));
        }
        audio_format = match subformat {
            1 => 1,
            3 => 3,
            other => {
                return Err(WavError::new(format!(
                    "unsupported WAVE_FORMAT_EXTENSIBLE subformat {other}; expected PCM (1) or IEEE float (3)"
                )))
            }
        };
    }
    if channels == 0 || channels > MAX_WAV_CHANNELS {
        return Err(WavError::new(format!(
            "unsupported channel count {channels}; expected 1..={MAX_WAV_CHANNELS}"
        )));
    }
    if sample_rate == 0 {
        return Err(WavError::new("sample rate must be greater than zero"));
    }
    let format = match audio_format {
        1 => match bits {
            8 => WavSampleFormat::Pcm8,
            16 => WavSampleFormat::Pcm16,
            24 => WavSampleFormat::Pcm24,
            32 => WavSampleFormat::Pcm32,
            _ => {
                return Err(WavError::new(format!(
                    "unsupported bits per sample {bits}; expected 8, 16, 24 or 32 for PCM"
                )))
            }
        },
        3 => match bits {
            32 => WavSampleFormat::Float32,
            64 => WavSampleFormat::Float64,
            _ => {
                return Err(WavError::new(format!(
                    "unsupported bits per sample {bits}; expected 32 or 64 for IEEE float"
                )))
            }
        },
        _ => {
            return Err(WavError::new(format!(
                "unsupported WAV format {audio_format}; expected PCM (1), IEEE float (3) or WAVE_FORMAT_EXTENSIBLE (65534)"
            )))
        }
    };
    let expected_align = channels as usize * (bits as usize / 8);
    if block_align as usize != expected_align {
        return Err(WavError::new(format!(
            "invalid block align {block_align}; expected {expected_align}"
        )));
    }
    let expected_rate = sample_rate
        .checked_mul(block_align as u32)
        .ok_or_else(|| WavError::new("byte rate overflows"))?;
    if byte_rate != expected_rate {
        return Err(WavError::new(format!(
            "invalid byte rate {byte_rate}; expected {expected_rate}"
        )));
    }
    Ok(WavFormat {
        channels,
        sample_rate,
        bits,
        format,
        channel_mask,
    })
}

pub(crate) fn decode_sample(bytes: &[u8], format: WavSampleFormat) -> f32 {
    match format {
        WavSampleFormat::Pcm8 => (bytes[0] as f32 - 128.0) / 128.0,
        WavSampleFormat::Pcm16 => i16::from_le_bytes([bytes[0], bytes[1]]) as f32 / 32768.0,
        WavSampleFormat::Pcm24 => {
            let value = (bytes[0] as i32) | ((bytes[1] as i32) << 8) | ((bytes[2] as i32) << 16);
            let value = if value & 0x80_0000 != 0 {
                value - 0x100_0000
            } else {
                value
            };
            value as f32 / 8_388_608.0
        }
        WavSampleFormat::Pcm32 => {
            i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as f32 / 2_147_483_648.0
        }
        WavSampleFormat::Float32 => {
            let value = f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
            if value.is_finite() {
                value.clamp(-1.0, 1.0)
            } else {
                0.0
            }
        }
        WavSampleFormat::Float64 => {
            let value = f64::from_le_bytes([
                bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
            ]);
            if value.is_finite() {
                value.clamp(-1.0, 1.0) as f32
            } else {
                0.0
            }
        }
    }
}

/// Encodes an [`AudioClip`] as a 16-bit PCM WAV byte buffer.
///
/// Mono and stereo clips are supported. Samples are clamped to `-1.0..=1.0` before conversion.
pub fn encode_wav(clip: &AudioClip) -> Result<Vec<u8>, WavError> {
    if clip.channels != 1 && clip.channels != 2 {
        return Err(WavError::new(format!(
            "cannot encode {} channels; expected mono or stereo",
            clip.channels
        )));
    }
    if clip.sample_rate == 0 {
        return Err(WavError::new("cannot encode a clip with sample rate zero"));
    }
    if clip.samples.len() % clip.channels as usize != 0 {
        return Err(WavError::new(
            "clip sample data is not a whole number of frames",
        ));
    }
    let data_len = clip
        .samples
        .len()
        .checked_mul(2)
        .filter(|len| *len <= u32::MAX as usize - 36)
        .ok_or_else(|| WavError::new("clip is too large for a WAV file"))?;
    let block_align = clip.channels * 2;
    let byte_rate = clip
        .sample_rate
        .checked_mul(block_align as u32)
        .ok_or_else(|| WavError::new("clip byte rate overflows"))?;

    let mut bytes = Vec::with_capacity(44 + data_len);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&((36 + data_len) as u32).to_le_bytes());
    bytes.extend_from_slice(b"WAVE");
    bytes.extend_from_slice(b"fmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&clip.channels.to_le_bytes());
    bytes.extend_from_slice(&clip.sample_rate.to_le_bytes());
    bytes.extend_from_slice(&byte_rate.to_le_bytes());
    bytes.extend_from_slice(&block_align.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&(data_len as u32).to_le_bytes());
    for &sample in &clip.samples {
        let sample = if sample.is_finite() {
            sample.clamp(-1.0, 1.0)
        } else {
            0.0
        };
        let value = (sample * 32768.0).round().clamp(-32768.0, 32767.0) as i16;
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    Ok(bytes)
}

/// Loads and decodes a WAV file from `path`.
pub fn load_wav(path: impl AsRef<Path>) -> Result<AudioClip, WavError> {
    let path = path.as_ref();
    let bytes = fs::read(path)
        .map_err(|error| WavError::new(format!("failed to read {}: {error}", path.display())))?;
    decode_wav(&bytes)
}

/// Encodes `clip` and writes it to `path` as a 16-bit PCM WAV file.
pub fn write_wav(clip: &AudioClip, path: impl AsRef<Path>) -> Result<(), WavError> {
    let path = path.as_ref();
    let bytes = encode_wav(clip)?;
    fs::write(path, bytes)
        .map_err(|error| WavError::new(format!("failed to write {}: {error}", path.display())))
}
