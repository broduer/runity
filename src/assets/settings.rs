use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::record::AssetResult;
use super::{DEFAULT_SCENE_PATH, PROJECT_SETTINGS_VERSION, PROJECT_TEMPLATES};

/// Project-level settings saved as a JSON file next to the asset catalog.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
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
    pub fn set_audio_downmix_preset(&mut self, name: impl Into<String>) {
        self.audio_downmix_preset = name.into().trim().to_string();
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
        Self::from_json(&text)
    }
}
