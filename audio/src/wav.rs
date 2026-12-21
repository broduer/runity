//! WAV decoding, encoding, and file helpers.

use std::fmt;
use std::fs;
use std::path::Path;

use crate::clip::AudioClip;

/// Error returned when a WAV file is malformed or uses an unsupported format.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WavError {
    message: String,
}

impl WavError {
    fn new(message: impl Into<String>) -> Self {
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

fn read_u16(bytes: &[u8], offset: usize) -> Option<u16> {
    let slice = bytes.get(offset..offset + 2)?;
    Some(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    let slice = bytes.get(offset..offset + 4)?;
    Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

/// Decodes a WAV byte slice into an [`AudioClip`].
///
/// Supported input is RIFF/WAVE with uncompressed PCM (`format = 1`), one or two channels, and
/// 8-bit unsigned or 16-bit signed samples. Extra chunks such as `LIST` or `JUNK` are skipped.
pub fn decode_wav(bytes: &[u8]) -> Result<AudioClip, WavError> {
    if bytes.len() < 12 {
        return Err(WavError::new(
            "WAV data is shorter than the 12-byte RIFF header",
        ));
    }
    if &bytes[0..4] != b"RIFF" {
        return Err(WavError::new("missing RIFF header"));
    }
    let riff_size = read_u32(bytes, 4).ok_or_else(|| WavError::new("missing RIFF size"))? as usize;
    if riff_size < 4 {
        return Err(WavError::new("RIFF size is too small to contain WAVE"));
    }
    let riff_end = 8usize
        .checked_add(riff_size)
        .filter(|end| *end <= bytes.len())
        .ok_or_else(|| WavError::new("RIFF chunk is truncated"))?;
    if &bytes[8..12] != b"WAVE" {
        return Err(WavError::new("missing WAVE signature"));
    }

    let mut format: Option<WavFormat> = None;
    let mut data: Option<&[u8]> = None;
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
            if data.is_some() {
                return Err(WavError::new("fmt chunk appears after data chunk"));
            }
            format = Some(parse_format(body)?);
        } else if id == b"data" {
            if data.is_some() {
                return Err(WavError::new("duplicate data chunk"));
            }
            data = Some(body);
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
    let data = data.ok_or_else(|| WavError::new("missing data chunk"))?;
    let frame_bytes = format.channels as usize * (format.bits as usize / 8);
    if frame_bytes == 0 || data.len() % frame_bytes != 0 {
        return Err(WavError::new("data chunk is not a whole number of frames"));
    }
    let frame_count = data.len() / frame_bytes;
    let mut samples = Vec::with_capacity(frame_count * format.channels as usize);
    if format.bits == 8 {
        for &byte in data {
            samples.push((byte as f32 - 128.0) / 128.0);
        }
    } else {
        for chunk in data.chunks_exact(2) {
            let value = i16::from_le_bytes([chunk[0], chunk[1]]);
            samples.push(value as f32 / 32768.0);
        }
    }
    Ok(AudioClip {
        samples,
        sample_rate: format.sample_rate,
        channels: format.channels,
    })
}

struct WavFormat {
    channels: u16,
    sample_rate: u32,
    bits: u16,
}

fn parse_format(body: &[u8]) -> Result<WavFormat, WavError> {
    if body.len() < 16 {
        return Err(WavError::new("fmt chunk is shorter than 16 bytes"));
    }
    let audio_format = read_u16(body, 0).expect("fmt body length checked");
    let channels = read_u16(body, 2).expect("fmt body length checked");
    let sample_rate = read_u32(body, 4).expect("fmt body length checked");
    let byte_rate = read_u32(body, 8).expect("fmt body length checked");
    let block_align = read_u16(body, 12).expect("fmt body length checked");
    let bits = read_u16(body, 14).expect("fmt body length checked");
    if audio_format != 1 {
        return Err(WavError::new(format!(
            "unsupported WAV format {audio_format}; expected PCM (1)"
        )));
    }
    if channels != 1 && channels != 2 {
        return Err(WavError::new(format!(
            "unsupported channel count {channels}; expected mono or stereo"
        )));
    }
    if sample_rate == 0 {
        return Err(WavError::new("sample rate must be greater than zero"));
    }
    if bits != 8 && bits != 16 {
        return Err(WavError::new(format!(
            "unsupported bits per sample {bits}; expected 8 or 16"
        )));
    }
    let expected_align = channels * (bits / 8);
    if block_align != expected_align {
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
    })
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
