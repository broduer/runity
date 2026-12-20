//! In-memory log buffer (a headless stand-in for Unity's Console window).

use serde::{Deserialize, Serialize};

/// Severity of a log message.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LogLevel {
    /// Informational message.
    Info,
    /// Non-fatal warning.
    Warning,
    /// Error message.
    Error,
}

/// One message stored in a [`LogBuffer`].
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LogEntry {
    /// Severity of the message.
    pub level: LogLevel,
    /// Text of the message.
    pub message: String,
    /// Caller-supplied timestamp in seconds (usually game time).
    pub time: f32,
}

/// Bounded, oldest-first in-memory log of messages (a headless Console window).
///
/// The buffer drops the oldest entries when a new message would exceed its capacity.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LogBuffer {
    /// Stored entries in insertion order, oldest first.
    pub entries: Vec<LogEntry>,
    /// Maximum number of entries kept; [`LogBuffer::new`] enforces a minimum of 1.
    pub max_entries: usize,
}

impl Default for LogBuffer {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            max_entries: 1000,
        }
    }
}

impl LogBuffer {
    /// Creates an empty buffer that keeps at most `max_entries` entries (clamped to at least 1).
    pub fn new(max_entries: usize) -> Self {
        Self {
            entries: Vec::new(),
            max_entries: max_entries.max(1),
        }
    }

    /// Appends a message at the given `level`, dropping the oldest entries first when full.
    pub fn log(&mut self, level: LogLevel, message: impl Into<String>, time: f32) {
        if self.entries.len() >= self.max_entries {
            let excess = self.entries.len() + 1 - self.max_entries;
            self.entries.drain(0..excess);
        }
        self.entries.push(LogEntry {
            level,
            message: message.into(),
            time,
        });
    }

    /// Appends an informational message with the given timestamp.
    pub fn info(&mut self, message: impl Into<String>, time: f32) {
        self.log(LogLevel::Info, message, time);
    }

    /// Appends a warning message with the given timestamp.
    pub fn warn(&mut self, message: impl Into<String>, time: f32) {
        self.log(LogLevel::Warning, message, time);
    }

    /// Appends an error message with the given timestamp.
    pub fn error(&mut self, message: impl Into<String>, time: f32) {
        self.log(LogLevel::Error, message, time);
    }

    /// Returns the number of stored entries.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns `true` when no entries are stored.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Removes all stored entries.
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// Returns how many stored entries have the given `level`.
    pub fn count(&self, level: LogLevel) -> usize {
        self.entries.iter().filter(|e| e.level == level).count()
    }

    /// Returns the most recent entry, or `None` when the buffer is empty.
    pub fn last(&self) -> Option<&LogEntry> {
        self.entries.last()
    }

    /// Returns the message texts in insertion order, oldest first.
    pub fn messages(&self) -> Vec<&str> {
        self.entries.iter().map(|e| e.message.as_str()).collect()
    }
}
