//! Named, saveable bass-management presets built from [`DownmixOptions`].

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::de::Error as DeError;
use serde::ser::SerializeSeq;
use serde::{Deserialize, Serialize};

use crate::mask::{CrossoverFilter, DownmixOptions};

/// Current version of the JSON downmix preset file format.
pub const DOWNMIX_PRESET_VERSION: u32 = 1;

/// A named [`DownmixOptions`] profile.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DownmixPreset {
    /// Preset name; trimmed and non-empty when stored in a [`DownmixPresetLibrary`].
    pub name: String,
    /// Bass-management options for this preset; sanitized before rendering or saving.
    pub options: DownmixOptions,
}

impl Default for DownmixPreset {
    fn default() -> Self {
        Self {
            name: String::new(),
            options: DownmixOptions::default(),
        }
    }
}

impl DownmixPreset {
    /// Creates a named preset with sanitized options and a trimmed name.
    pub fn new(name: impl Into<String>, options: DownmixOptions) -> Self {
        Self {
            name: name.into().trim().to_string(),
            options: options.sanitized(),
        }
    }

    /// Returns a copy with a trimmed name and sanitized options.
    pub fn sanitized(self) -> Self {
        Self::new(self.name, self.options)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
struct PresetFile {
    version: u32,
    presets: Vec<DownmixPreset>,
}

impl Default for PresetFile {
    fn default() -> Self {
        Self {
            version: DOWNMIX_PRESET_VERSION,
            presets: Vec::new(),
        }
    }
}

/// Collection of named [`DownmixOptions`] profiles with JSON and file save/load helpers.
///
/// Names are trimmed; empty names are ignored by [`DownmixPresetLibrary::insert`] and rejected
/// by [`DownmixPresetLibrary::from_json`]. Presets are stored in sorted name order so saved
/// files are deterministic. Options are always sanitized before storing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DownmixPresetLibrary {
    presets: BTreeMap<String, DownmixOptions>,
}

impl Serialize for DownmixPresetLibrary {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        let mut sequence = serializer.serialize_seq(Some(self.presets.len()))?;
        for (name, options) in &self.presets {
            sequence.serialize_element(&DownmixPreset::new(name.clone(), options.clone()))?;
        }
        sequence.end()
    }
}

impl<'de> Deserialize<'de> for DownmixPresetLibrary {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let presets = Vec::<DownmixPreset>::deserialize(deserializer)?;
        let mut library = Self::new();
        for preset in presets {
            let name = preset.name.trim().to_string();
            if name.is_empty() {
                return Err(D::Error::custom("downmix preset name must not be empty"));
            }
            if library.presets.contains_key(&name) {
                return Err(D::Error::custom(format!(
                    "duplicate downmix preset name '{name}'"
                )));
            }
            library.presets.insert(name, preset.options.sanitized());
        }
        Ok(library)
    }
}

impl DownmixPresetLibrary {
    /// Creates an empty preset library.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a library with the built-in presets `"Stereo"`, `"Bass Managed Stereo"` and
    /// `"Cinema"`.
    ///
    /// `"Stereo"` uses the default fold. `"Bass Managed Stereo"` enables unity LFE mix-in with
    /// 80 Hz second-order Linkwitz-Riley LFE crossover and bass redirection. `"Cinema"` uses
    /// center gain `0.7`, surround gain `0.5`, LFE mix-in `0.5`, 80 Hz Linkwitz-Riley LFE
    /// crossover with redirected bass at gain `0.5`, and no delay.
    pub fn with_builtins() -> Self {
        let mut library = Self::new();
        library.insert("Stereo", DownmixOptions::default());
        library.insert(
            "Bass Managed Stereo",
            DownmixOptions::new()
                .with_lfe_gain(1.0)
                .with_lfe_crossover_hz(80.0)
                .with_lfe_crossover_filter(CrossoverFilter::LinkwitzRiley2)
                .with_bass_redirect(80.0, 1.0)
                .with_bass_redirect_filter(CrossoverFilter::LinkwitzRiley2),
        );
        library.insert(
            "Cinema",
            DownmixOptions::new()
                .with_center_gain(0.7)
                .with_surround_gain(0.5)
                .with_lfe_gain(0.5)
                .with_lfe_crossover_hz(80.0)
                .with_lfe_crossover_filter(CrossoverFilter::LinkwitzRiley2)
                .with_bass_redirect(80.0, 0.5)
                .with_bass_redirect_filter(CrossoverFilter::LinkwitzRiley2),
        );
        library
    }

    /// Adds or replaces preset `name` with sanitized `options` and returns the previous
    /// options, if any.
    ///
    /// Names are trimmed; a blank name is ignored and returns `None`.
    pub fn insert(
        &mut self,
        name: impl Into<String>,
        options: DownmixOptions,
    ) -> Option<DownmixOptions> {
        let name = name.into().trim().to_string();
        if name.is_empty() {
            return None;
        }
        self.presets.insert(name, options.sanitized())
    }

    /// Returns the sanitized options stored under `name`.
    pub fn get(&self, name: &str) -> Option<DownmixOptions> {
        self.presets.get(name.trim()).cloned()
    }

    /// Removes preset `name` and returns its options, if it existed.
    pub fn remove(&mut self, name: &str) -> Option<DownmixOptions> {
        self.presets.remove(name.trim())
    }

    /// Returns `true` when a non-empty preset with `name` exists.
    pub fn contains(&self, name: &str) -> bool {
        self.presets.contains_key(name.trim())
    }

    /// Number of stored presets.
    pub fn len(&self) -> usize {
        self.presets.len()
    }

    /// Returns `true` when no presets are stored.
    pub fn is_empty(&self) -> bool {
        self.presets.is_empty()
    }

    /// Returns the preset names in sorted order.
    pub fn names(&self) -> Vec<&str> {
        self.presets.keys().map(String::as_str).collect()
    }

    /// Iterates over `(name, options)` pairs in sorted name order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, DownmixOptions)> + '_ {
        self.presets
            .iter()
            .map(|(name, options)| (name.as_str(), options.clone()))
    }

    /// Serializes the library to versioned pretty JSON with sorted preset entries.
    pub fn to_json(&self) -> Result<String, String> {
        let file = PresetFile {
            version: DOWNMIX_PRESET_VERSION,
            presets: self
                .presets
                .iter()
                .map(|(name, options)| DownmixPreset::new(name.clone(), options.clone()))
                .collect(),
        };
        serde_json::to_string_pretty(&file)
            .map_err(|error| format!("failed to serialize downmix presets: {error}"))
    }

    /// Parses a library from versioned JSON, sanitizing options and rejecting empty or
    /// duplicate names and unsupported versions.
    pub fn from_json(json: &str) -> Result<Self, String> {
        let file: PresetFile = serde_json::from_str(json)
            .map_err(|error| format!("invalid downmix preset JSON: {error}"))?;
        if file.version != DOWNMIX_PRESET_VERSION {
            return Err(format!(
                "unsupported downmix preset version {} (expected {})",
                file.version, DOWNMIX_PRESET_VERSION
            ));
        }
        let mut library = Self::new();
        for preset in file.presets {
            let name = preset.name.trim().to_string();
            if name.is_empty() {
                return Err("downmix preset name must not be empty".to_string());
            }
            if library.presets.contains_key(&name) {
                return Err(format!("duplicate downmix preset name '{name}'"));
            }
            library.presets.insert(name, preset.options.sanitized());
        }
        Ok(library)
    }

    /// Writes the library as JSON to `path`, creating parent folders.
    pub fn save(&self, path: impl AsRef<Path>) -> Result<(), String> {
        let path = path.as_ref();
        if path.as_os_str().is_empty() {
            return Err("cannot save downmix presets: path is empty".to_string());
        }
        let json = self.to_json()?;
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).map_err(|error| {
                    format!("failed to create directory '{}': {error}", parent.display())
                })?;
            }
        }
        fs::write(path, json.as_bytes()).map_err(|error| {
            format!(
                "failed to write downmix presets '{}': {error}",
                path.display()
            )
        })
    }

    /// Reads a library from the JSON file at `path`.
    pub fn load(path: impl AsRef<Path>) -> Result<Self, String> {
        let path = path.as_ref();
        if path.as_os_str().is_empty() {
            return Err("cannot load downmix presets: path is empty".to_string());
        }
        let text = fs::read_to_string(path).map_err(|error| {
            format!(
                "failed to read downmix presets '{}': {error}",
                path.display()
            )
        })?;
        Self::from_json(&text)
    }
}
