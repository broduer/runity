//! Progressive WAV streaming clips that decode frames on demand.

use std::fmt;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use crate::wav::{self, WavError, WavHeader};

/// Maximum channel count accepted by the WAV decoder.
const MAX_CHANNELS: usize = 32;
/// Maximum bytes in one decoded WAV frame (32 channels, 64-bit samples).
const MAX_FRAME_BYTES: usize = MAX_CHANNELS * 8;
/// Maximum bytes read-ahead from a file-backed stream for each cache miss.
const FILE_READ_AHEAD_BYTES: usize = 64 * 1024;
/// Largest meaningful WAV `fmt` chunk (18-byte body plus maximum cbSize payload).
const MAX_FMT_READ: usize = 18 + u16::MAX as usize;

/// A shared, cloneable streaming handle to WAV audio.
///
/// The WAV header is parsed once. Audio frames decode only when playback or
/// [`WavStream::read_frames`] asks for them, so long clips do not allocate a full decoded
/// float buffer. [`WavStream::from_wav_file`] keeps the file open, parses only its header, and
/// reads frames through a bounded 64 KiB read-ahead cache. The in-memory constructors
/// ([`WavStream::from_wav_bytes`] and [`WavStream::from_shared_wav_bytes`]) keep their raw WAV
/// bytes in memory. Clones share the storage, one-frame decode cache and decode counter.
pub struct WavStream {
    inner: Arc<WavStreamInner>,
}

struct WavStreamInner {
    header: WavHeader,
    storage: WavStorage,
    frame_cache: Mutex<Option<FrameCache>>,
    decoded_frames: AtomicU64,
}

enum WavStorage {
    Memory(Arc<[u8]>),
    File(FileSource),
}

struct FileSource {
    reader: Mutex<FileReader>,
}

struct FileReader {
    file: File,
    buffer: Vec<u8>,
    buffer_start: u64,
}

struct FrameCache {
    frame: usize,
    samples: [f32; MAX_CHANNELS],
}

impl WavStreamInner {
    fn storage_kind(&self) -> &'static str {
        match self.storage {
            WavStorage::Memory(_) => "memory",
            WavStorage::File(_) => "file",
        }
    }
}

impl WavStorage {
    fn read_at(&self, offset: usize, out: &mut [u8]) -> bool {
        match self {
            Self::Memory(bytes) => {
                let Some(end) = offset.checked_add(out.len()) else {
                    return false;
                };
                let Some(slice) = bytes.get(offset..end) else {
                    return false;
                };
                out.copy_from_slice(slice);
                true
            }
            Self::File(source) => source.read_at(offset as u64, out),
        }
    }

    fn buffered_bytes(&self) -> usize {
        match self {
            Self::Memory(bytes) => bytes.len(),
            Self::File(source) => source.buffered_bytes(),
        }
    }
}

impl FileSource {
    fn new(file: File) -> Self {
        Self {
            reader: Mutex::new(FileReader {
                file,
                buffer: Vec::new(),
                buffer_start: 0,
            }),
        }
    }

    fn read_at(&self, offset: u64, out: &mut [u8]) -> bool {
        let Ok(mut reader) = self.reader.lock() else {
            return false;
        };
        reader.read_at(offset, out).is_ok()
    }

    fn buffered_bytes(&self) -> usize {
        self.reader
            .lock()
            .map(|reader| reader.buffer.len())
            .unwrap_or(0)
    }
}

impl FileReader {
    fn read_at(&mut self, offset: u64, out: &mut [u8]) -> io::Result<()> {
        if out.is_empty() {
            return Ok(());
        }
        let end = offset.checked_add(out.len() as u64).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "WAV read offset overflows")
        })?;
        let cache_end = self
            .buffer_start
            .checked_add(self.buffer.len() as u64)
            .unwrap_or(u64::MAX);
        if offset < self.buffer_start || end > cache_end {
            self.buffer.clear();
            self.buffer.resize(FILE_READ_AHEAD_BYTES, 0);
            self.file.seek(SeekFrom::Start(offset))?;
            let mut filled = 0usize;
            while filled < self.buffer.len() {
                let read = self.file.read(&mut self.buffer[filled..])?;
                if read == 0 {
                    break;
                }
                filled += read;
            }
            self.buffer.truncate(filled);
            self.buffer_start = offset;
            if out.len() > filled {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "WAV stream data is truncated",
                ));
            }
        }
        let start = (offset - self.buffer_start) as usize;
        let end_index = start + out.len();
        let Some(cached) = self.buffer.get(start..end_index) else {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "WAV stream data is truncated",
            ));
        };
        out.copy_from_slice(cached);
        Ok(())
    }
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
            .field("storage", &self.inner.storage_kind())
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
        Ok(Self::new(header, WavStorage::Memory(bytes)))
    }

    /// Opens a WAV file and parses only its header, retaining the open file for bounded-memory
    /// progressive playback.
    ///
    /// Frames read from the file on demand through a 64 KiB read-ahead cache. Returns a
    /// [`WavError`] when the file cannot be opened or read, or its header is malformed or
    /// unsupported.
    pub fn from_wav_file(path: impl AsRef<Path>) -> Result<Self, WavError> {
        let path = path.as_ref();
        let display_path = path.display();
        let mut file = File::open(path)
            .map_err(|error| WavError::new(format!("failed to open {display_path}: {error}")))?;
        let header = parse_file_header(&mut file, path)?;
        Ok(Self::new(header, WavStorage::File(FileSource::new(file))))
    }

    fn new(header: WavHeader, storage: WavStorage) -> Self {
        Self {
            inner: Arc::new(WavStreamInner {
                header,
                storage,
                frame_cache: Mutex::new(None),
                decoded_frames: AtomicU64::new(0),
            }),
        }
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

    /// WAVE speaker-position mask, or `None` when the layout is unspecified.
    ///
    /// The bit meanings match [`AudioClip::channel_mask`](crate::AudioClip::channel_mask).
    /// The mixer uses the mask for multichannel downmixing.
    pub fn channel_mask(&self) -> Option<u32> {
        (self.inner.header.channel_mask != 0).then_some(self.inner.header.channel_mask)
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

    /// Number of frames decoded from storage so far.
    ///
    /// Parsing the header and cloning the handle do not decode frames. Repeated reads of the
    /// one-frame cache do not increment the count; a single-sample read decodes its whole frame
    /// and counts once.
    pub fn decoded_frames(&self) -> u64 {
        self.inner.decoded_frames.load(Ordering::Relaxed)
    }

    /// Number of raw WAV bytes currently retained in memory.
    ///
    /// In-memory streams report the full raw byte buffer. File-backed streams start at `0`,
    /// parse the header without caching audio data, and retain at most a 64 KiB read-ahead window
    /// during playback.
    pub fn buffered_bytes(&self) -> usize {
        self.inner.storage.buffered_bytes()
    }

    /// Returns the number of handles that share this stream, including this one.
    pub fn strong_count(&self) -> usize {
        Arc::strong_count(&self.inner)
    }

    /// Stable identity of the shared stream storage, used to keep per-voice filter state.
    pub(crate) fn identity_id(&self) -> usize {
        Arc::as_ptr(&self.inner) as usize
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
        let mut samples = [0.0f32; MAX_CHANNELS];
        if !self.decode_frame_into(frame, &mut samples[..channels]) {
            return 0.0;
        }
        samples[channel]
    }

    /// Decodes one frame into `out`'s first `channels()` entries.
    ///
    /// Returns `false` when `frame` is out of range, `out` is shorter than the channel count, or
    /// file data cannot be read. Repeated requests for the cached frame copy decoded samples.
    pub(crate) fn decode_frame_into(&self, frame: usize, out: &mut [f32]) -> bool {
        let header = self.inner.header;
        let channels = header.channels as usize;
        if frame >= header.frame_count || out.len() < channels {
            return false;
        }
        if header.frame_bytes > MAX_FRAME_BYTES {
            return false;
        }
        let Ok(mut cache) = self.inner.frame_cache.lock() else {
            return false;
        };
        if let Some(cached) = cache.as_ref().filter(|cached| cached.frame == frame) {
            out[..channels].copy_from_slice(&cached.samples[..channels]);
            return true;
        }
        let mut raw = [0u8; MAX_FRAME_BYTES];
        let frame_bytes = &mut raw[..header.frame_bytes];
        let frame_start = header.data_start + frame * header.frame_bytes;
        if !self.inner.storage.read_at(frame_start, frame_bytes) {
            return false;
        }
        let sample_bytes = header.bits as usize / 8;
        let mut samples = [0.0f32; MAX_CHANNELS];
        for (channel, sample) in samples.iter_mut().take(channels).enumerate() {
            let start = channel * sample_bytes;
            *sample = wav::decode_sample(&frame_bytes[start..start + sample_bytes], header.format);
        }
        out[..channels].copy_from_slice(&samples[..channels]);
        *cache = Some(FrameCache { frame, samples });
        self.inner.decoded_frames.fetch_add(1, Ordering::Relaxed);
        true
    }
}

fn parse_file_header(file: &mut File, path: &Path) -> Result<WavHeader, WavError> {
    let display = path.display();
    let metadata = file
        .metadata()
        .map_err(|error| WavError::new(format!("failed to inspect {display}: {error}")))?;
    let file_len = usize::try_from(metadata.len())
        .map_err(|_| WavError::new(format!("{display} is too large to stream")))?;
    let mut prefix = [0u8; 12];
    file.read_exact(&mut prefix)
        .map_err(|error| WavError::new(format!("failed to read {display}: {error}")))?;
    let riff_end = wav::parse_riff_header(&prefix, file_len)?;
    let mut format: Option<wav::WavFormat> = None;
    let mut data_range: Option<(usize, usize)> = None;
    let mut offset = 12usize;
    let mut fmt_buffer = Vec::new();
    while offset + 8 <= riff_end {
        file.seek(SeekFrom::Start(offset as u64))
            .map_err(|error| WavError::new(format!("failed to seek {display}: {error}")))?;
        let mut chunk_header = [0u8; 8];
        file.read_exact(&mut chunk_header)
            .map_err(|error| WavError::new(format!("failed to read {display}: {error}")))?;
        let id = &chunk_header[0..4];
        let size = u32::from_le_bytes([
            chunk_header[4],
            chunk_header[5],
            chunk_header[6],
            chunk_header[7],
        ]) as usize;
        let body_start = offset + 8;
        let body_end = body_start
            .checked_add(size)
            .filter(|end| *end <= riff_end)
            .ok_or_else(|| WavError::new("chunk body extends past the RIFF data"))?;
        if id == b"fmt " {
            if format.is_some() {
                return Err(WavError::new("duplicate fmt chunk"));
            }
            if data_range.is_some() {
                return Err(WavError::new("fmt chunk appears after data chunk"));
            }
            let read_len = size.min(MAX_FMT_READ);
            fmt_buffer.clear();
            fmt_buffer.resize(read_len, 0);
            file.read_exact(&mut fmt_buffer)
                .map_err(|error| WavError::new(format!("failed to read {display}: {error}")))?;
            format = Some(wav::parse_format(&fmt_buffer)?);
        } else if id == b"data" {
            if data_range.is_some() {
                return Err(WavError::new("duplicate data chunk"));
            }
            data_range = Some((body_start, body_end));
        }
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
