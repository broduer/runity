//! Progressive WAV streaming clips that decode frames on demand.

use std::fmt;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use crate::wav::{self, WavError, WavHeader};

/// A shared, cloneable streaming handle to WAV bytes.
///
/// The WAV header is parsed once. Audio frames decode from the raw WAV bytes only when playback
/// or [`WavStream::read_frames`] asks for them, so long clips do not allocate a full decoded
/// float buffer. Clones share the same bytes and decode counter. Raw WAV bytes stay in memory;
/// this is progressive frame decoding, not unbuffered disk streaming.
pub struct WavStream {
    inner: Arc<WavStreamInner>,
}

struct WavStreamInner {
    bytes: Arc<[u8]>,
    header: WavHeader,
    decoded_frames: AtomicU64,
}

impl Clone for WavStream {
    fn clone(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
        }
    }
}

impl PartialEq for WavStream {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.inner, &other.inner)
    }
}

impl Eq for WavStream {}

impl fmt::Debug for WavStream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WavStream")
            .field("sample_rate", &self.sample_rate())
            .field("channels", &self.channels())
            .field("frames", &self.frames())
            .field("bits_per_sample", &self.bits_per_sample())
            .field("is_float", &self.is_float())
            .field("decoded_frames", &self.decoded_frames())
            .finish()
    }
}

impl WavStream {
    /// Parses the WAV header in `bytes` and retains a copy of the bytes without decoding audio
    /// frames. Malformed or unsupported WAV data returns a [`WavError`].
    pub fn from_wav_bytes(bytes: &[u8]) -> Result<Self, WavError> {
        let shared: Arc<[u8]> = Arc::from(bytes);
        Self::from_shared_wav_bytes(shared)
    }

    /// Creates a streaming clip from a shared WAV byte buffer without copying the bytes.
    pub fn from_shared_wav_bytes(bytes: Arc<[u8]>) -> Result<Self, WavError> {
        let header = wav::parse_wav_header(&bytes)?;
        Ok(Self {
            inner: Arc::new(WavStreamInner {
                bytes,
                header,
                decoded_frames: AtomicU64::new(0),
            }),
        })
    }

    /// Reads a WAV file into shared bytes and creates a streaming clip.
    ///
    /// Returns a [`WavError`] when the file cannot be read or its header is malformed or
    /// unsupported.
    pub fn from_wav_file(path: impl AsRef<Path>) -> Result<Self, WavError> {
        let path = path.as_ref();
        let bytes = fs::read(path).map_err(|error| {
            WavError::new(format!("failed to read {}: {error}", path.display()))
        })?;
        Self::from_shared_wav_bytes(Arc::from(bytes))
    }

    /// Sample rate in frames per second (Hz).
    pub fn sample_rate(&self) -> u32 {
        self.inner.header.sample_rate
    }

    /// Number of interleaved channels.
    pub fn channels(&self) -> u16 {
        self.inner.header.channels
    }

    /// Number of audio frames in the stream.
    pub fn frames(&self) -> usize {
        self.inner.header.frame_count
    }

    /// Duration in seconds. Returns `0.0` for an empty stream.
    pub fn duration(&self) -> f32 {
        if self.sample_rate() == 0 {
            0.0
        } else {
            self.frames() as f32 / self.sample_rate() as f32
        }
    }

    /// Returns `true` when the stream has no frames.
    pub fn is_empty(&self) -> bool {
        self.frames() == 0
    }

    /// Container bits per sample (8, 16, 24, 32 or 64).
    pub fn bits_per_sample(&self) -> u16 {
        self.inner.header.bits
    }

    /// Returns `true` when samples are IEEE float (32-bit or 64-bit).
    pub fn is_float(&self) -> bool {
        matches!(
            self.inner.header.format,
            wav::WavSampleFormat::Float32 | wav::WavSampleFormat::Float64
        )
    }

    /// Number of frame decodes requested from the stream so far.
    ///
    /// Parsing the header and cloning the handle do not decode frames. Single-sample reads count
    /// as one decode.
    pub fn decoded_frames(&self) -> u64 {
        self.inner.decoded_frames.load(Ordering::Relaxed)
    }

    /// Returns the number of handles that share this stream, including this one.
    pub fn strong_count(&self) -> usize {
        Arc::strong_count(&self.inner)
    }

    /// Decodes up to `frames` frames starting at `start_frame` into interleaved samples.
    ///
    /// The result is clamped to the end of the stream. Out-of-range starts and zero-length
    /// requests return an empty buffer with no decoding work.
    pub fn read_frames(&self, start_frame: usize, frames: usize) -> Vec<f32> {
        if start_frame >= self.frames() || frames == 0 {
            return Vec::new();
        }
        let available = (self.frames() - start_frame).min(frames);
        let channels = self.channels() as usize;
        let Some(sample_count) = available.checked_mul(channels) else {
            return Vec::new();
        };
        let mut output = Vec::new();
        if output.try_reserve_exact(sample_count).is_err() {
            return Vec::new();
        }
        output.resize(sample_count, 0.0);
        for frame in 0..available {
            let begin = frame * channels;
            self.decode_frame_into(start_frame + frame, &mut output[begin..begin + channels]);
        }
        output
    }

    /// Returns the sample at `(frame, channel)`, or `0.0` when the index is out of range.
    pub fn sample(&self, frame: usize, channel: usize) -> f32 {
        let channels = self.channels() as usize;
        if frame >= self.frames() || channel >= channels {
            return 0.0;
        }
        let header = self.inner.header;
        let sample_bytes = header.bits as usize / 8;
        let offset = header.data_start + frame * header.frame_bytes + channel * sample_bytes;
        let value = wav::decode_sample(
            &self.inner.bytes[offset..offset + sample_bytes],
            header.format,
        );
        self.inner.decoded_frames.fetch_add(1, Ordering::Relaxed);
        value
    }

    /// Decodes one frame into `out`'s first `channels()` entries.
    ///
    /// Returns `false` when `frame` is out of range or `out` is shorter than the channel count.
    pub(crate) fn decode_frame_into(&self, frame: usize, out: &mut [f32]) -> bool {
        let header = self.inner.header;
        let channels = header.channels as usize;
        if frame >= header.frame_count || out.len() < channels {
            return false;
        }
        let sample_bytes = header.bits as usize / 8;
        let start = header.data_start + frame * header.frame_bytes;
        let frame_bytes = &self.inner.bytes[start..start + header.frame_bytes];
        for (channel, slot) in out.iter_mut().take(channels).enumerate() {
            let offset = channel * sample_bytes;
            *slot = wav::decode_sample(&frame_bytes[offset..offset + sample_bytes], header.format);
        }
        self.inner.decoded_frames.fetch_add(1, Ordering::Relaxed);
        true
    }
}
