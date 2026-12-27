use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::audio::{DownmixOptions, DownmixPresetLibrary};

use super::record::AssetResult;
use super::{DEFAULT_SCENE_PATH, PROJECT_SETTINGS_VERSION, PROJECT_TEMPLATES};

/// Project-level settings saved as a JSON file next to the asset catalog.
///
/// Equality compares the saved settings fields only; runtime-only linked preset data and
/// the source path saved on load do not affect equality.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ProjectSettings {
    /// Format version; must equal [`PROJECT_SETTINGS_VERSION`].
    pub version: u32,
    /// Human-readable project name; must not be empty when validated.
    pub project_name: String,
    /// Default scene path relative to the project folder.
    pub default_scene: String,
    /// Template used to scaffold the project: `"3d"`, `"2d"` or `"empty"`.
    pub template: String,
    /// Runity version string that wrote the file.
    pub engine_version: String,
    /// Name of the downmix preset selected for this project, or empty for none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub audio_downmix_preset: String,
    /// Optional path to a linked external downmix preset library JSON file. Relative paths
    /// resolve from the project settings folder on load when the selected preset is not
    /// embedded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_downmix_preset_file: Option<String>,
    /// Named downmix preset definitions saved with this project. Empty in older project files,
    /// which stored only `audio_downmix_preset` and resolve that name against the engine
    /// library.
    #[serde(default, skip_serializing_if = "DownmixPresetLibrary::is_empty")]
    pub audio_downmix_presets: DownmixPresetLibrary,
    /// Linked downmix preset definitions resolved from `audio_downmix_preset_file` on load.
    /// Runtime-only: linked definitions are not saved back into embedded project presets.
    #[serde(skip)]
    pub(crate) audio_downmix_linked_presets: DownmixPresetLibrary,
    /// Path of the project settings file this value was loaded from, used by
    /// [`ProjectSettings::refresh_linked_audio_downmix_presets`]. Runtime-only.
    #[serde(skip)]
    pub(crate) source_file: Option<PathBuf>,
}

impl PartialEq for ProjectSettings {
    fn eq(&self, other: &Self) -> bool {
        self.version == other.version
            && self.project_name == other.project_name
            && self.default_scene == other.default_scene
            && self.template == other.template
            && self.engine_version == other.engine_version
            && self.audio_downmix_preset == other.audio_downmix_preset
            && self.audio_downmix_preset_file == other.audio_downmix_preset_file
            && self.audio_downmix_presets == other.audio_downmix_presets
    }
}

impl Default for ProjectSettings {
    fn default() -> Self {
        Self {
            version: PROJECT_SETTINGS_VERSION,
            project_name: "Runity Project".to_string(),
            default_scene: DEFAULT_SCENE_PATH.to_string(),
            template: "3d".to_string(),
            engine_version: env!("CARGO_PKG_VERSION").to_string(),
            audio_downmix_preset: String::new(),
            audio_downmix_preset_file: None,
            audio_downmix_presets: DownmixPresetLibrary::new(),
            audio_downmix_linked_presets: DownmixPresetLibrary::new(),
            source_file: None,
        }
    }
}

impl ProjectSettings {
    /// Creates validated settings for a project name and template.
    pub fn new(project_name: impl Into<String>, template: &str) -> AssetResult<Self> {
        let settings = Self {
            project_name: project_name.into().trim().to_string(),
            template: template.trim().to_ascii_lowercase(),
            ..Self::default()
        };
        settings.validate()?;
        Ok(settings)
    }

    /// Sets the selected project downmix preset name; blank names clear the selection.
    ///
    /// This records only the preset name. To embed a definition with the project and select it
    /// in one call, use [`ProjectSettings::set_audio_downmix_preset_with_options`].
    pub fn set_audio_downmix_preset(&mut self, name: impl Into<String>) {
        self.audio_downmix_preset = name.into().trim().to_string();
    }

    /// Embeds a named downmix preset definition in these settings and selects it, returning
    /// the previous definition under that name, if any.
    ///
    /// Options are sanitized before storing. A blank name is ignored and leaves the current
    /// selection and definitions unchanged.
    pub fn set_audio_downmix_preset_with_options(
        &mut self,
        name: impl Into<String>,
        options: DownmixOptions,
    ) -> Option<DownmixOptions> {
        let name = name.into().trim().to_string();
        if name.is_empty() {
            return None;
        }
        let previous = self.audio_downmix_presets.insert(name.clone(), options);
        self.audio_downmix_preset = name;
        previous
    }

    /// Returns the selected project downmix preset name, if one is set.
    pub fn audio_downmix_preset(&self) -> Option<&str> {
        let name = self.audio_downmix_preset.trim();
        if name.is_empty() {
            None
        } else {
            Some(name)
        }
    }

    /// Returns the optional linked external downmix preset library file path.
    pub fn audio_downmix_preset_file(&self) -> Option<&str> {
        self.audio_downmix_preset_file.as_deref()
    }

    /// Sets or clears the linked external downmix preset library file path; a blank path
    /// clears it. Relative paths resolve from the project settings folder on load when the
    /// selected preset is not embedded.
    pub fn set_audio_downmix_preset_file(&mut self, path: impl Into<String>) {
        let path = path.into().trim().to_string();
        self.audio_downmix_preset_file = (!path.is_empty()).then_some(path);
    }

    /// Returns the downmix preset definitions stored with this project.
    pub fn audio_downmix_presets(&self) -> &DownmixPresetLibrary {
        &self.audio_downmix_presets
    }

    /// Returns downmix preset definitions resolved from the linked preset file on load or on
    /// [`ProjectSettings::refresh_linked_audio_downmix_presets`].
    ///
    /// Linked definitions are runtime-only and are not serialized back into the settings,
    /// so a later save keeps the link and the next load refreshes from the shared file.
    pub fn audio_downmix_linked_presets(&self) -> &DownmixPresetLibrary {
        &self.audio_downmix_linked_presets
    }

    /// Reloads the linked downmix preset file from the settings file path saved on load,
    /// replacing the runtime linked cache without reopening the project.
    ///
    /// Returns `true` when a linked library file was loaded. Returns `false` when no linked
    /// library was needed (no selected preset, embedded selection or no link), clearing any
    /// stale linked cache even when these settings have no saved source path. Returns an error
    /// when a linked library is needed but these settings have no saved source path or the
    /// linked file cannot be read; on error the previous linked cache stays unchanged.
    pub fn refresh_linked_audio_downmix_presets(&mut self) -> AssetResult<bool> {
        let needs_link = super::linked_downmix_needed(
            Some(self.audio_downmix_preset.as_str()),
            &self.audio_downmix_presets,
            self.audio_downmix_preset_file.as_deref(),
        );
        let Some(source_file) = self.source_file.clone() else {
            if !needs_link {
                self.audio_downmix_linked_presets = DownmixPresetLibrary::new();
                return Ok(false);
            }
            return Err(
                "cannot refresh linked downmix presets: project settings have no source file path"
                    .to_string(),
            );
        };
        self.refresh_linked_audio_downmix_presets_from(source_file)
    }

    /// Reloads the linked downmix preset file relative to `source_file` and remembers that
    /// path for later refreshes. Returns `true` when a linked library file was loaded; on
    /// error the previous linked cache stays unchanged.
    pub fn refresh_linked_audio_downmix_presets_from(
        &mut self,
        source_file: impl AsRef<Path>,
    ) -> AssetResult<bool> {
        let source_file = super::files::normalize_source_path(source_file.as_ref());
        let loaded = super::files::resolve_project_downmix_presets(self, &source_file)?;
        self.source_file = Some(source_file);
        Ok(loaded)
    }

    /// Returns embedded definitions plus linked definitions resolved on load; embedded
    /// definitions win for names present in both.
    pub fn resolved_audio_downmix_presets(&self) -> DownmixPresetLibrary {
        let mut resolved = self.audio_downmix_presets.clone();
        for (name, options) in self.audio_downmix_linked_presets.iter() {
            if !resolved.contains(name) {
                let _ = resolved.insert(name, options);
            }
        }
        resolved
    }

    /// Resolves a preset name against embedded definitions first, then linked definitions.
    pub fn audio_downmix_preset_options(&self, name: &str) -> Option<DownmixOptions> {
        self.audio_downmix_presets
            .get(name)
            .or_else(|| self.audio_downmix_linked_presets.get(name))
    }

    /// Replaces the downmix preset definitions stored with this project.
    pub fn set_audio_downmix_presets(&mut self, presets: DownmixPresetLibrary) {
        self.audio_downmix_presets = presets;
    }

    /// Adds or replaces a named downmix preset definition in this project and returns the
    /// previous options, if any. Options are sanitized before storing.
    pub fn define_audio_downmix_preset(
        &mut self,
        name: impl Into<String>,
        options: DownmixOptions,
    ) -> Option<DownmixOptions> {
        self.audio_downmix_presets.insert(name, options)
    }

    /// Removes all downmix preset definitions from this project without changing the selected
    /// preset name.
    pub fn clear_audio_downmix_presets(&mut self) {
        self.audio_downmix_presets = DownmixPresetLibrary::new();
    }

    /// Checks version, non-empty project name and template membership.
    pub fn validate(&self) -> AssetResult<()> {
        if self.version != PROJECT_SETTINGS_VERSION {
            return Err(format!(
                "unsupported project settings version {} (expected {PROJECT_SETTINGS_VERSION})",
                self.version
            ));
        }
        if self.project_name.trim().is_empty() {
            return Err("project name must not be empty".to_string());
        }
        if !PROJECT_TEMPLATES.contains(&self.template.as_str()) {
            return Err(format!(
                "unknown project template '{}': expected one of 3d, 2d, empty",
                self.template
            ));
        }
        Ok(())
    }

    /// Serializes the validated settings to pretty JSON.
    pub fn to_json(&self) -> AssetResult<String> {
        self.validate()?;
        serde_json::to_string_pretty(self)
            .map_err(|e| format!("failed to serialize project settings: {e}"))
    }

    /// Parses and validates settings from JSON. Malformed JSON and invalid values return
    /// readable errors.
    pub fn from_json(json: &str) -> AssetResult<Self> {
        let settings: ProjectSettings = serde_json::from_str(json)
            .map_err(|e| format!("invalid project settings JSON: {e}"))?;
        settings.validate()?;
        Ok(settings)
    }

    /// Writes the settings to `path`, creating parent folders.
    pub fn save(&self, path: impl AsRef<Path>) -> AssetResult<()> {
        let path = path.as_ref();
        if path.as_os_str().is_empty() {
            return Err("cannot save project settings: path is empty".to_string());
        }
        let json = self.to_json()?;
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).map_err(|e| {
                    format!("failed to create directory '{}': {e}", parent.display())
                })?;
            }
        }
        fs::write(path, json.as_bytes())
            .map_err(|e| format!("failed to write project settings '{}': {e}", path.display()))
    }

    /// Reads and validates settings from `path`.
    pub fn load(path: impl AsRef<Path>) -> AssetResult<Self> {
        let path = path.as_ref();
        if path.as_os_str().is_empty() {
            return Err("cannot load project settings: path is empty".to_string());
        }
        let text = fs::read_to_string(path)
            .map_err(|e| format!("failed to read project settings '{}': {e}", path.display()))?;
        let mut settings = Self::from_json(&text)?;
        super::files::resolve_project_downmix_presets(&mut settings, path)?;
        settings.source_file = Some(super::files::normalize_source_path(path));
        Ok(settings)
    }
}
