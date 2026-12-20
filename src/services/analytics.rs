//! Analytics recorder and event types.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// A single analytics event.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AnalyticsEvent {
    /// Monotonic event number assigned by the [`Analytics`] instance (starts at 1).
    pub sequence: u64,
    /// Event name supplied when the event was logged.
    pub name: String,
    /// String key/value parameters attached to the event.
    pub parameters: BTreeMap<String, String>,
    /// Logical time in seconds accumulated with [`Analytics::advance`].
    pub time: f64,
}

/// Records analytics events and flushes them as JSON.
///
/// The log is deterministic: there are no wall-clock timestamps or random identifiers.
/// Call [`Analytics::advance`] with frame time to give events a meaningful logical time.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Analytics {
    /// When `false`, logging calls record nothing and return `false`.
    pub enabled: bool,
    /// Logical clock in seconds, advanced by [`Analytics::advance`].
    pub clock: f64,
    events: Vec<AnalyticsEvent>,
    next_sequence: u64,
    total_logged: u64,
}

impl Default for Analytics {
    fn default() -> Self {
        Self {
            enabled: true,
            clock: 0.0,
            events: Vec::new(),
            next_sequence: 1,
            total_logged: 0,
        }
    }
}

impl Analytics {
    /// Creates an enabled recorder with an empty event queue and the clock at `0.0`.
    pub fn new() -> Self {
        Self::default()
    }

    /// Advances the logical clock by `dt` seconds. Non-finite or non-positive values are ignored.
    pub fn advance(&mut self, dt: f32) {
        if dt.is_finite() && dt > 0.0 {
            self.clock += dt as f64;
        }
    }

    /// Logs an event with no parameters.
    pub fn log_event(&mut self, name: impl Into<String>) -> bool {
        self.log_event_with(name, BTreeMap::new())
    }

    /// Logs an event with parameters. Returns `false` (and records nothing) when analytics is
    /// disabled or the trimmed name is empty.
    pub fn log_event_with(
        &mut self,
        name: impl Into<String>,
        parameters: BTreeMap<String, String>,
    ) -> bool {
        if !self.enabled {
            return false;
        }
        let name = name.into();
        if name.trim().is_empty() {
            return false;
        }
        let sequence = self.next_sequence;
        self.next_sequence = self.next_sequence.saturating_add(1);
        let time = if self.clock.is_finite() {
            self.clock
        } else {
            0.0
        };
        self.events.push(AnalyticsEvent {
            sequence,
            name,
            parameters,
            time,
        });
        self.total_logged = self.total_logged.saturating_add(1);
        true
    }

    /// Pending (not yet flushed) events in logging order.
    pub fn events(&self) -> &[AnalyticsEvent] {
        &self.events
    }

    /// Number of events waiting to be flushed.
    pub fn pending_count(&self) -> usize {
        self.events.len()
    }

    /// Total number of events accepted since this instance was created.
    pub fn total_logged(&self) -> u64 {
        self.total_logged
    }

    /// Drops all pending events. The sequence counter and total counter are kept.
    pub fn clear(&mut self) {
        self.events.clear();
    }

    /// Serializes all pending events as a pretty JSON array and clears the pending queue.
    ///
    /// If serialization fails, the pending events are kept and an error is returned.
    pub fn flush_json(&mut self) -> Result<String, String> {
        let json = serde_json::to_string_pretty(&self.events)
            .map_err(|e| format!("failed to serialize analytics events: {e}"))?;
        self.events.clear();
        Ok(json)
    }

    /// Writes all pending events as JSON to `path` (creating parent directories) and clears
    /// the pending queue on success. Returns the number of flushed events.
    pub fn flush_to_file(&mut self, path: impl AsRef<Path>) -> Result<usize, String> {
        let path = path.as_ref();
        let json = serde_json::to_string_pretty(&self.events)
            .map_err(|e| format!("failed to serialize analytics events: {e}"))?;
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).map_err(|e| {
                    format!(
                        "failed to create analytics directory {}: {e}",
                        parent.display()
                    )
                })?;
            }
        }
        fs::write(path, json)
            .map_err(|e| format!("failed to write analytics file {}: {e}", path.display()))?;
        let count = self.events.len();
        self.events.clear();
        Ok(count)
    }
}
