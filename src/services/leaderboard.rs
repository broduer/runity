//! Local leaderboard with optional JSON file persistence.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// One player's best score on a [`Leaderboard`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeaderboardEntry {
    /// Player identifier.
    pub player_id: String,
    /// Best score recorded for the player.
    pub score: i64,
}

/// Local leaderboard keeping each player's best score.
///
/// Ranking is deterministic: higher scores come first; ties are ordered by `player_id`
/// (ascending). Created with [`Leaderboard::new`] it is memory-only; [`Leaderboard::open`]
/// binds it to a JSON file and persists after every change.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Leaderboard {
    entries: BTreeMap<String, i64>,
    #[serde(skip)]
    path: Option<PathBuf>,
}

impl Leaderboard {
    /// Creates an in-memory leaderboard.
    pub fn new() -> Self {
        Self::default()
    }

    /// Opens a file-backed leaderboard. A missing file starts empty; an existing file is
    /// parsed and malformed content returns an error.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, String> {
        let path = path.as_ref().to_path_buf();
        let mut board = Self {
            entries: BTreeMap::new(),
            path: Some(path.clone()),
        };
        if !path.exists() {
            return Ok(board);
        }
        let text = fs::read_to_string(&path)
            .map_err(|e| format!("failed to read leaderboard {}: {e}", path.display()))?;
        let entries: Vec<LeaderboardEntry> = serde_json::from_str(&text)
            .map_err(|e| format!("invalid leaderboard {}: {e}", path.display()))?;
        for entry in entries {
            if entry.player_id.trim().is_empty() {
                return Err(format!(
                    "invalid leaderboard {}: empty player id",
                    path.display()
                ));
            }
            let slot = board.entries.entry(entry.player_id).or_insert(entry.score);
            if entry.score > *slot {
                *slot = entry.score;
            }
        }
        Ok(board)
    }

    /// Parses a JSON leaderboard without binding it to a file.
    pub fn from_json(json: &str) -> Result<Self, String> {
        let entries: Vec<LeaderboardEntry> =
            serde_json::from_str(json).map_err(|e| format!("invalid leaderboard JSON: {e}"))?;
        let mut board = Self::new();
        for entry in entries {
            if entry.player_id.trim().is_empty() {
                return Err("invalid leaderboard: empty player id".to_string());
            }
            let slot = board.entries.entry(entry.player_id).or_insert(entry.score);
            if entry.score > *slot {
                *slot = entry.score;
            }
        }
        Ok(board)
    }

    /// Serializes the ranked entries as a pretty JSON array.
    pub fn to_json(&self) -> Result<String, String> {
        serde_json::to_string_pretty(&self.all())
            .map_err(|e| format!("failed to serialize leaderboard: {e}"))
    }

    fn persist(&self) -> Result<(), String> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        let json = self.to_json()?;
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).map_err(|e| {
                    format!(
                        "failed to create leaderboard directory {}: {e}",
                        parent.display()
                    )
                })?;
            }
        }
        fs::write(path, json)
            .map_err(|e| format!("failed to write leaderboard {}: {e}", path.display()))
    }

    /// Submits a score. Only a new personal best replaces the stored score. Returns `true`
    /// when the score was a new personal best. Empty or whitespace-only player ids return an
    /// error; file/JSON errors are returned and the previous score is kept.
    pub fn submit(&mut self, player_id: impl Into<String>, score: i64) -> Result<bool, String> {
        let player_id = player_id.into();
        if player_id.trim().is_empty() {
            return Err("leaderboard player id must not be empty".to_string());
        }
        let previous = self.entries.get(&player_id).copied();
        if let Some(old) = previous {
            if score <= old {
                return Ok(false);
            }
        }
        self.entries.insert(player_id.clone(), score);
        if let Err(err) = self.persist() {
            match previous {
                Some(old) => {
                    self.entries.insert(player_id, old);
                }
                None => {
                    self.entries.remove(&player_id);
                }
            }
            return Err(err);
        }
        Ok(true)
    }

    /// Best score for a player.
    pub fn best(&self, player_id: &str) -> Option<i64> {
        self.entries.get(player_id).copied()
    }

    /// Sorted entries, highest score first, ties by player id ascending.
    pub fn all(&self) -> Vec<LeaderboardEntry> {
        let mut out: Vec<LeaderboardEntry> = self
            .entries
            .iter()
            .map(|(player_id, score)| LeaderboardEntry {
                player_id: player_id.clone(),
                score: *score,
            })
            .collect();
        out.sort_by(|a, b| {
            b.score
                .cmp(&a.score)
                .then_with(|| a.player_id.cmp(&b.player_id))
        });
        out
    }

    /// Top `count` entries. `count == 0` returns an empty list; large counts return all.
    pub fn top(&self, count: usize) -> Vec<LeaderboardEntry> {
        self.all().into_iter().take(count).collect()
    }

    /// 1-based rank of a player in the sorted board.
    pub fn rank(&self, player_id: &str) -> Option<usize> {
        self.all()
            .iter()
            .position(|e| e.player_id == player_id)
            .map(|i| i + 1)
    }

    /// Number of players on the board.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// True when the leaderboard has no entries.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Removes every entry and persists the empty board.
    pub fn clear(&mut self) -> Result<(), String> {
        let backup = std::mem::take(&mut self.entries);
        if let Err(err) = self.persist() {
            self.entries = backup;
            return Err(err);
        }
        Ok(())
    }

    /// Rewrites the backing file (if any).
    pub fn save(&self) -> Result<(), String> {
        self.persist()
    }
}
