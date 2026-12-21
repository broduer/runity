//! Prefabs: serializable GameObject subtrees with entity-reference remapping.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use serde::{Deserialize, Serialize};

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
}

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
        })
    }

    /// Creates a background-free prefab from an already prepared root object.
    pub fn from_game_object(name: impl Into<String>, root: GameObject) -> Prefab {
        let root_id = root.id;
        Prefab {
            name: name.into(),
            root: root_id,
            objects: vec![root],
        }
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
        crate::assets::resolve_prefab_assets(&mut prefab, path)?;
        crate::animation::resolve_prefab_animation_clips(&mut prefab, path)?;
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
        for obj in cloned {
            scene.objects.insert(obj.id, obj);
        }
        scene.roots.push(new_root);
        Ok(new_root)
    }
}
