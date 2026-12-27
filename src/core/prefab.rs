//! Prefabs: serializable GameObject subtrees with entity-reference remapping.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::audio::{DownmixOptions, DownmixPresetLibrary};

use super::{Entity, GameObject, Scene};

/// A reusable snapshot of a GameObject subtree that can be saved, validated and instantiated
/// into scenes.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Prefab {
    /// Display name of the prefab.
    pub name: String,
    /// Root entity id inside the prefab snapshot.
    pub root: Entity,
    /// Objects in depth-first order starting at the root.
    pub objects: Vec<GameObject>,
    /// Optional name of the audio downmix preset selected for this prefab.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_downmix_preset: Option<String>,
    /// Optional path to a linked external downmix preset library JSON file. Relative paths
    /// resolve from the prefab file folder on load when the selected preset is not embedded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_downmix_preset_file: Option<String>,
    /// Named downmix preset definitions saved with this prefab.
    #[serde(default, skip_serializing_if = "DownmixPresetLibrary::is_empty")]
    pub audio_downmix_presets: DownmixPresetLibrary,
    /// Linked downmix preset definitions resolved from `audio_downmix_preset_file` on load.
    /// Runtime-only: linked definitions are not saved back into embedded prefab presets.
    #[serde(skip)]
    pub(crate) audio_downmix_linked_presets: DownmixPresetLibrary,
    /// Path of the prefab file this value was loaded from, used by refresh methods.
    /// Runtime-only.
    #[serde(skip)]
    pub(crate) source_file: Option<PathBuf>,
}

/// Component placed on the root object of an instantiated prefab.
///
/// It records the source prefab name, prefab file path (when the prefab was loaded from a
/// file) and the prefab's linked downmix preset selection and library. Scene refresh calls use
/// the prefab file path to resolve linked meshes and animation clips inside the instance
/// subtree relative to the prefab file. Linked preset definitions stay runtime-only and are
/// resolved when the scene loads or when presets are refreshed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PrefabInstance {
    /// Display name of the source prefab.
    pub prefab_name: String,
    /// Normalized path to the source prefab file, when the prefab came from a file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefab_file: Option<String>,
    /// Selected prefab downmix preset name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_downmix_preset: Option<String>,
    /// Optional linked preset library path, relative to the prefab file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_downmix_preset_file: Option<String>,
    /// Embedded preset definitions copied from the prefab.
    #[serde(default, skip_serializing_if = "DownmixPresetLibrary::is_empty")]
    pub audio_downmix_presets: DownmixPresetLibrary,
    /// Linked preset definitions resolved at runtime.
    #[serde(skip)]
    pub(crate) audio_downmix_linked_presets: DownmixPresetLibrary,
}

impl PrefabInstance {
    /// Creates an instance record for `prefab_name` and optional prefab file path.
    pub fn new(prefab_name: impl Into<String>, prefab_file: Option<String>) -> Self {
        Self {
            prefab_name: prefab_name.into(),
            prefab_file,
            audio_downmix_preset: None,
            audio_downmix_preset_file: None,
            audio_downmix_presets: DownmixPresetLibrary::new(),
            audio_downmix_linked_presets: DownmixPresetLibrary::new(),
        }
    }

    /// Returns the saved prefab file path, if one is recorded.
    pub fn prefab_file(&self) -> Option<&str> {
        self.prefab_file.as_deref()
    }

    pub(crate) fn prefab_file_path(&self) -> Option<PathBuf> {
        let path = self.prefab_file.as_deref()?.trim();
        (!path.is_empty()).then(|| PathBuf::from(path))
    }

    /// Sets the selected prefab instance downmix preset; a blank name clears it.
    pub fn set_audio_downmix_preset(&mut self, name: impl Into<String>) {
        let name = name.into().trim().to_string();
        self.audio_downmix_preset = (!name.is_empty()).then_some(name);
    }

    /// Embeds a named downmix preset in this instance record and selects it.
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
        self.audio_downmix_preset = Some(name);
        previous
    }

    /// Returns the selected downmix preset name, if one is set.
    pub fn audio_downmix_preset(&self) -> Option<&str> {
        self.audio_downmix_preset.as_deref()
    }

    /// Returns the linked preset library path, if one is set.
    pub fn audio_downmix_preset_file(&self) -> Option<&str> {
        self.audio_downmix_preset_file.as_deref()
    }

    /// Sets or clears the linked preset library path; a blank path clears it.
    pub fn set_audio_downmix_preset_file(&mut self, path: impl Into<String>) {
        let path = path.into().trim().to_string();
        self.audio_downmix_preset_file = (!path.is_empty()).then_some(path);
    }

    /// Returns the embedded preset definitions stored on this instance record.
    pub fn audio_downmix_presets(&self) -> &DownmixPresetLibrary {
        &self.audio_downmix_presets
    }

    /// Returns the linked preset definitions resolved for this instance at runtime.
    pub fn audio_downmix_linked_presets(&self) -> &DownmixPresetLibrary {
        &self.audio_downmix_linked_presets
    }

    /// Returns embedded definitions plus linked definitions resolved at runtime; embedded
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

    /// Clears the selected downmix preset name.
    pub fn clear_audio_downmix_preset(&mut self) {
        self.audio_downmix_preset = None;
    }

    /// Replaces the embedded preset definitions stored on this instance record.
    pub fn set_audio_downmix_presets(&mut self, presets: DownmixPresetLibrary) {
        self.audio_downmix_presets = presets;
    }

    /// Adds or replaces a named embedded preset definition on this instance record.
    pub fn define_audio_downmix_preset(
        &mut self,
        name: impl Into<String>,
        options: DownmixOptions,
    ) -> Option<DownmixOptions> {
        self.audio_downmix_presets.insert(name, options)
    }

    /// Removes all embedded preset definitions without changing the selection.
    pub fn clear_audio_downmix_presets(&mut self) {
        self.audio_downmix_presets = DownmixPresetLibrary::new();
    }

    /// Resolves a preset against embedded definitions first, then linked definitions.
    pub fn audio_downmix_preset_options(&self, name: &str) -> Option<DownmixOptions> {
        self.audio_downmix_presets
            .get(name)
            .or_else(|| self.audio_downmix_linked_presets.get(name))
    }

    /// Reloads this instance's linked preset file relative to its saved prefab file path.
    pub fn refresh_linked_audio_downmix_presets(&mut self) -> Result<bool, String> {
        self.refresh_linked_audio_downmix_presets_with_fallback(None)
    }

    /// Reloads this instance's linked preset file relative to `source_file` and remembers that
    /// path as the prefab file path for later refreshes.
    pub fn refresh_linked_audio_downmix_presets_from(
        &mut self,
        source_file: impl AsRef<Path>,
    ) -> Result<bool, String> {
        let source = crate::assets::normalize_source_path(source_file.as_ref());
        let loaded = crate::assets::resolve_prefab_instance_downmix_presets(self, &source)?;
        self.prefab_file = Some(source.to_string_lossy().into_owned());
        Ok(loaded)
    }

    pub(crate) fn refresh_linked_audio_downmix_presets_with_fallback(
        &mut self,
        fallback_source: Option<&Path>,
    ) -> Result<bool, String> {
        let needs_link = crate::assets::linked_downmix_needed(
            self.audio_downmix_preset.as_deref(),
            &self.audio_downmix_presets,
            self.audio_downmix_preset_file.as_deref(),
        );
        let base = self
            .prefab_file_path()
            .or_else(|| fallback_source.map(|path| crate::assets::normalize_source_path(path)));
        let Some(base) = base else {
            if !needs_link {
                self.audio_downmix_linked_presets = DownmixPresetLibrary::new();
                return Ok(false);
            }
            return Err(
                "cannot refresh linked downmix presets: prefab instance has no source file path"
                    .to_string(),
            );
        };
        crate::assets::resolve_prefab_instance_downmix_presets(self, &base)
    }
}

crate::impl_component!(PrefabInstance, "PrefabInstance");

impl Prefab {
    /// Captures an existing object and its descendants as a prefab.
    pub fn from_scene(
        scene: &Scene,
        root: Entity,
        name: impl Into<String>,
    ) -> Result<Prefab, String> {
        if !scene.contains(root) {
            return Err(format!("cannot build prefab: object {root} does not exist"));
        }
        let mut order = Vec::new();
        let mut stack = vec![root];
        let mut seen = HashSet::new();
        while let Some(id) = stack.pop() {
            if !seen.insert(id) {
                return Err(format!("cannot build prefab: hierarchy cycle at {id}"));
            }
            let Some(obj) = scene.get(id) else {
                return Err(format!("cannot build prefab: missing child {id}"));
            };
            order.push(id);
            for child in obj.transform.children.iter().rev() {
                stack.push(*child);
            }
        }
        let mut objects = Vec::with_capacity(order.len());
        for id in order {
            let mut obj = scene
                .get(id)
                .ok_or_else(|| format!("missing object {id}"))?
                .clone_boxed();
            if id == root {
                obj.transform.parent = None;
            }
            objects.push(obj);
        }
        Ok(Prefab {
            name: name.into(),
            root,
            objects,
            audio_downmix_preset: None,
            audio_downmix_preset_file: None,
            audio_downmix_presets: DownmixPresetLibrary::new(),
            audio_downmix_linked_presets: DownmixPresetLibrary::new(),
            source_file: None,
        })
    }

    /// Creates a background-free prefab from an already prepared root object.
    pub fn from_game_object(name: impl Into<String>, root: GameObject) -> Prefab {
        let root_id = root.id;
        Prefab {
            name: name.into(),
            root: root_id,
            objects: vec![root],
            audio_downmix_preset: None,
            audio_downmix_preset_file: None,
            audio_downmix_presets: DownmixPresetLibrary::new(),
            audio_downmix_linked_presets: DownmixPresetLibrary::new(),
            source_file: None,
        }
    }

    /// Sets the selected prefab downmix preset; a blank name clears it.
    pub fn set_audio_downmix_preset(&mut self, name: impl Into<String>) {
        let name = name.into().trim().to_string();
        self.audio_downmix_preset = (!name.is_empty()).then_some(name);
    }

    /// Embeds a named downmix preset in this prefab and selects it.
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
        self.audio_downmix_preset = Some(name);
        previous
    }

    /// Clears the prefab's selected downmix preset.
    pub fn clear_audio_downmix_preset(&mut self) {
        self.audio_downmix_preset = None;
    }

    /// Returns the selected prefab downmix preset name, if one is set.
    pub fn audio_downmix_preset(&self) -> Option<&str> {
        self.audio_downmix_preset.as_deref()
    }

    /// Returns the linked preset library path, if one is set.
    pub fn audio_downmix_preset_file(&self) -> Option<&str> {
        self.audio_downmix_preset_file.as_deref()
    }

    /// Sets or clears the linked preset library path; a blank path clears it.
    pub fn set_audio_downmix_preset_file(&mut self, path: impl Into<String>) {
        let path = path.into().trim().to_string();
        self.audio_downmix_preset_file = (!path.is_empty()).then_some(path);
    }

    /// Returns the preset definitions stored with this prefab.
    pub fn audio_downmix_presets(&self) -> &DownmixPresetLibrary {
        &self.audio_downmix_presets
    }

    /// Returns the linked preset definitions resolved from the linked file at runtime.
    pub fn audio_downmix_linked_presets(&self) -> &DownmixPresetLibrary {
        &self.audio_downmix_linked_presets
    }

    /// Returns embedded definitions plus linked definitions resolved at runtime; embedded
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

    /// Replaces the embedded downmix preset definitions stored with this prefab.
    pub fn set_audio_downmix_presets(&mut self, presets: DownmixPresetLibrary) {
        self.audio_downmix_presets = presets;
    }

    /// Adds or replaces a named embedded preset definition in this prefab.
    pub fn define_audio_downmix_preset(
        &mut self,
        name: impl Into<String>,
        options: DownmixOptions,
    ) -> Option<DownmixOptions> {
        self.audio_downmix_presets.insert(name, options)
    }

    /// Removes all embedded downmix preset definitions without changing the selection.
    pub fn clear_audio_downmix_presets(&mut self) {
        self.audio_downmix_presets = DownmixPresetLibrary::new();
    }

    pub(crate) fn prefab_source_for_object(&self, entity: Entity) -> Option<PathBuf> {
        let mut current = Some(entity);
        while let Some(id) = current {
            let object = self.objects.iter().find(|object| object.id == id)?;
            if let Some(instance) = object.get::<PrefabInstance>() {
                if let Some(path) = instance.prefab_file_path() {
                    return Some(path);
                }
            }
            current = object.transform.parent;
        }
        None
    }

    /// Reloads the linked downmix preset file from the prefab's saved source path without
    /// reopening the prefab.
    ///
    /// Returns `true` when a linked library file was loaded, `false` when no linked library
    /// was needed, and an error when a link is needed but no source path is known or the file
    /// cannot be read. On error the previous linked cache stays unchanged.
    pub fn refresh_linked_audio_downmix_presets(&mut self) -> Result<bool, String> {
        let needs_link = crate::assets::linked_downmix_needed(
            self.audio_downmix_preset.as_deref(),
            &self.audio_downmix_presets,
            self.audio_downmix_preset_file.as_deref(),
        );
        let Some(source_file) = self.source_file.clone() else {
            if !needs_link {
                self.audio_downmix_linked_presets = DownmixPresetLibrary::new();
                return Ok(false);
            }
            return Err(
                "cannot refresh linked downmix presets: prefab has no source file path".to_string(),
            );
        };
        self.refresh_linked_audio_downmix_presets_from(source_file)
    }

    /// Reloads the linked downmix preset file relative to `source_file` and remembers that
    /// path for later refreshes.
    pub fn refresh_linked_audio_downmix_presets_from(
        &mut self,
        source_file: impl AsRef<Path>,
    ) -> Result<bool, String> {
        let source_file = crate::assets::normalize_source_path(source_file.as_ref());
        let loaded = crate::assets::resolve_prefab_downmix_presets(self, &source_file)?;
        self.source_file = Some(source_file);
        Ok(loaded)
    }

    /// Reloads every external mesh in this prefab from its saved source path and returns the
    /// number of mesh references whose loaded mesh or materials changed.
    pub fn refresh_external_meshes(&mut self) -> Result<usize, String> {
        let needs_source = self.objects.iter().any(|object| {
            object.has::<crate::assets::ExternalMesh>()
                && self.prefab_source_for_object(object.id).is_none()
        });
        if needs_source && self.source_file.is_none() {
            return Err(
                "cannot refresh external meshes: prefab has no source file path".to_string(),
            );
        }
        let source_file = self.source_file.clone();
        crate::assets::refresh_prefab_assets(self, source_file.as_deref())
    }

    /// Reloads every external mesh relative to `source_file` and remembers that path.
    pub fn refresh_external_meshes_from(
        &mut self,
        source_file: impl AsRef<Path>,
    ) -> Result<usize, String> {
        let source_file = crate::assets::normalize_source_path(source_file.as_ref());
        let changed = crate::assets::refresh_prefab_assets(self, Some(&source_file))?;
        self.source_file = Some(source_file);
        Ok(changed)
    }

    /// Reloads every external animation clip in this prefab from its saved source path and
    /// returns the number of changed or removed linked clip references.
    pub fn refresh_external_animation_clips(&mut self) -> Result<usize, String> {
        let needs_source = self.objects.iter().any(|object| {
            object.has::<crate::animation::ExternalAnimationClip>()
                && self.prefab_source_for_object(object.id).is_none()
        });
        if needs_source && self.source_file.is_none() {
            return Err(
                "cannot refresh external animation clips: prefab has no source file path"
                    .to_string(),
            );
        }
        let source_file = self.source_file.clone();
        crate::animation::refresh_prefab_animation_clips(self, source_file.as_deref())
    }

    /// Reloads every external animation clip relative to `source_file` and remembers that path.
    pub fn refresh_external_animation_clips_from(
        &mut self,
        source_file: impl AsRef<Path>,
    ) -> Result<usize, String> {
        let source_file = crate::assets::normalize_source_path(source_file.as_ref());
        let changed = crate::animation::refresh_prefab_animation_clips(self, Some(&source_file))?;
        self.source_file = Some(source_file);
        Ok(changed)
    }

    /// Serializes the prefab to pretty-printed JSON.
    pub fn to_json(&self) -> Result<String, String> {
        serde_json::to_string_pretty(self).map_err(|e| format!("failed to serialize prefab: {e}"))
    }

    /// Parses a prefab from JSON and validates its hierarchy before returning it.
    pub fn from_json(json: &str) -> Result<Prefab, String> {
        let prefab: Prefab =
            serde_json::from_str(json).map_err(|e| format!("failed to parse prefab: {e}"))?;
        prefab.validate()?;
        Ok(prefab)
    }

    /// Writes the prefab as pretty-printed JSON to `path`, creating parent directories when
    /// needed.
    pub fn save(&self, path: impl AsRef<Path>) -> Result<(), String> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
            }
        }
        std::fs::write(path, self.to_json()?)
            .map_err(|e| format!("cannot write {}: {e}", path.display()))
    }

    /// Reads and validates a prefab from the JSON file at `path`.
    pub fn load(path: impl AsRef<Path>) -> Result<Prefab, String> {
        let path = path.as_ref();
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        let mut prefab = Prefab::from_json(&text)?;
        crate::assets::resolve_prefab_downmix_presets(&mut prefab, path)?;
        crate::assets::resolve_prefab_assets(&mut prefab, path)?;
        crate::animation::resolve_prefab_animation_clips(&mut prefab, path)?;
        prefab.source_file = Some(crate::assets::normalize_source_path(path));
        Ok(prefab)
    }

    /// Checks that object ids are unique, the root has no parent, parent and child links agree,
    /// and every object is reachable from the root. Returns a description of the first problem
    /// found.
    pub fn validate(&self) -> Result<(), String> {
        let mut by_id: HashMap<Entity, &GameObject> = HashMap::new();
        for obj in &self.objects {
            if by_id.insert(obj.id, obj).is_some() {
                return Err(format!("duplicate object id {} in prefab", obj.id));
            }
        }
        if !by_id.contains_key(&self.root) {
            return Err(format!("prefab root {} is missing", self.root));
        }
        for obj in &self.objects {
            if obj.id == self.root {
                if obj.transform.parent.is_some() {
                    return Err("prefab root must not have a parent".to_string());
                }
            } else {
                match obj.transform.parent {
                    Some(p) if by_id.contains_key(&p) => {}
                    Some(p) => return Err(format!("object {} has missing parent {p}", obj.id)),
                    None => {
                        return Err(format!(
                            "object {} is disconnected from the prefab root",
                            obj.id
                        ))
                    }
                }
            }
            for child in &obj.transform.children {
                match by_id.get(child) {
                    Some(c) if c.transform.parent == Some(obj.id) => {}
                    Some(_) => {
                        return Err(format!("child {child} does not point back to {}", obj.id))
                    }
                    None => {
                        return Err(format!(
                            "object {} references missing child {child}",
                            obj.id
                        ))
                    }
                }
            }
        }
        // Every object must be reachable from the root (also catches cycles/islands).
        let mut seen = HashSet::new();
        let mut stack = vec![self.root];
        while let Some(id) = stack.pop() {
            if !seen.insert(id) {
                return Err(format!("cycle in prefab at object {id}"));
            }
            if let Some(obj) = by_id.get(&id) {
                stack.extend(obj.transform.children.iter().copied());
            }
        }
        if seen.len() != self.objects.len() {
            return Err("prefab contains unreachable objects".to_string());
        }
        Ok(())
    }

    /// Instantiates the prefab into a scene. Assigns fresh ids, rebuilds the hierarchy and
    /// remaps entity references inside components. On error the scene is left unchanged.
    pub fn instantiate(&self, scene: &mut Scene) -> Result<Entity, String> {
        self.validate()?;
        let mut map: HashMap<Entity, Entity> = HashMap::new();
        for obj in &self.objects {
            map.insert(obj.id, scene.alloc_id());
        }
        let new_root = *map
            .get(&self.root)
            .ok_or_else(|| "prefab root missing".to_string())?;
        let mut cloned: Vec<GameObject> = Vec::with_capacity(self.objects.len());
        for obj in &self.objects {
            let mut copy = obj.clone_boxed();
            let new_id = map[&obj.id];
            copy.id = new_id;
            copy.transform.parent = match obj.transform.parent {
                Some(p) => match map.get(&p) {
                    Some(np) => Some(*np),
                    None => {
                        return Err(format!("object {} has a parent outside the prefab", obj.id))
                    }
                },
                None => None,
            };
            copy.transform.children = obj
                .transform
                .children
                .iter()
                .filter_map(|c| map.get(c).copied())
                .collect();
            for comp in &mut copy.components {
                comp.remap_entities(&map);
            }
            cloned.push(copy);
        }
        let instance = PrefabInstance {
            prefab_name: self.name.clone(),
            prefab_file: self
                .source_file
                .as_ref()
                .map(|path| path.to_string_lossy().into_owned()),
            audio_downmix_preset: self.audio_downmix_preset.clone(),
            audio_downmix_preset_file: self.audio_downmix_preset_file.clone(),
            audio_downmix_presets: self.audio_downmix_presets.clone(),
            audio_downmix_linked_presets: self.audio_downmix_linked_presets.clone(),
        };
        if let Some(root_copy) = cloned.iter_mut().find(|object| object.id == new_root) {
            root_copy.remove::<PrefabInstance>();
            root_copy.add(instance);
        }
        for obj in cloned {
            scene.objects.insert(obj.id, obj);
        }
        scene.roots.push(new_root);
        Ok(new_root)
    }
}
