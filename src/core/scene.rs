//! Scene graph: owns GameObjects, hierarchy links and world-space transform queries.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::audio::{DownmixOptions, DownmixPresetLibrary};
use crate::math::{Mat4, Quat, Vec3};

use super::{Component, Entity, GameObject, Prefab, PrefabInstance};

/// Scene graph that owns GameObjects, their hierarchy links and world-space transform queries.
///
/// Objects are addressed by [`Entity`] ids. Prefer the methods on this type over editing
/// `objects`, `roots` or `GameObject::transform` links directly, because the methods keep the
/// parent/child links and root list consistent.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Scene {
    /// Display name of the scene.
    pub name: String,
    /// All objects in the scene keyed by entity id.
    pub objects: BTreeMap<Entity, GameObject>,
    /// Root objects (objects without a parent) in hierarchy order.
    pub roots: Vec<Entity>,
    /// Optional name of the audio downmix preset selected for this scene.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_downmix_preset: Option<String>,
    /// Optional path to a linked external downmix preset library JSON file. Relative paths
    /// resolve from the scene file folder on load when the selected preset is not embedded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_downmix_preset_file: Option<String>,
    /// Named downmix preset definitions saved with this scene. Empty in older scene files,
    /// which stored only `audio_downmix_preset` and resolve that name against the engine
    /// library.
    #[serde(default, skip_serializing_if = "DownmixPresetLibrary::is_empty")]
    pub audio_downmix_presets: DownmixPresetLibrary,
    /// Linked downmix preset definitions resolved from `audio_downmix_preset_file` on load.
    /// Runtime-only: linked definitions are not saved back into embedded scene presets.
    #[serde(skip)]
    pub(crate) audio_downmix_linked_presets: DownmixPresetLibrary,
    /// Path of the scene file this value was loaded from, used by
    /// [`Scene::refresh_linked_audio_downmix_presets`],
    /// [`Scene::refresh_external_meshes`] and
    /// [`Scene::refresh_external_animation_clips`]. Runtime-only.
    #[serde(skip)]
    pub(crate) source_file: Option<PathBuf>,
    next_id: Entity,
}

impl Default for Scene {
    fn default() -> Self {
        Self::new("Untitled")
    }
}

impl Scene {
    /// Creates an empty scene with the given name and an id counter starting at 1.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            objects: BTreeMap::new(),
            roots: Vec::new(),
            audio_downmix_preset: None,
            audio_downmix_preset_file: None,
            audio_downmix_presets: DownmixPresetLibrary::new(),
            audio_downmix_linked_presets: DownmixPresetLibrary::new(),
            source_file: None,
            next_id: 1,
        }
    }

    /// Allocates a fresh entity id. Primarily used by prefab instantiation.
    pub fn alloc_id(&mut self) -> Entity {
        let id = self.next_id;
        // Skip ids that are somehow already present (for example hand-edited scenes).
        let mut candidate = id;
        while self.objects.contains_key(&candidate) {
            candidate += 1;
        }
        self.next_id = candidate + 1;
        candidate
    }

    /// Returns `true` when `id` exists in the scene.
    pub fn contains(&self, id: Entity) -> bool {
        self.objects.contains_key(&id)
    }

    /// Borrows the object with `id`, or `None` when it does not exist.
    pub fn get(&self, id: Entity) -> Option<&GameObject> {
        self.objects.get(&id)
    }

    /// Mutably borrows the object with `id`, or `None` when it does not exist.
    pub fn get_mut(&mut self, id: Entity) -> Option<&mut GameObject> {
        self.objects.get_mut(&id)
    }

    /// Number of objects in the scene.
    pub fn object_count(&self) -> usize {
        self.objects.len()
    }

    /// Number of root objects.
    pub fn root_count(&self) -> usize {
        self.roots.len()
    }

    /// Creates a root object with the next free id and returns its entity id.
    pub fn create_game_object(&mut self, name: impl Into<String>) -> Entity {
        let id = self.alloc_id();
        let object = GameObject::new(id, name);
        self.objects.insert(id, object);
        self.roots.push(id);
        id
    }

    /// Creates an empty object with a parent.
    pub fn create_child(&mut self, parent: Entity, name: impl Into<String>) -> Option<Entity> {
        if !self.contains(parent) {
            return None;
        }
        let id = self.create_game_object(name);
        self.set_parent(id, Some(parent), false);
        Some(id)
    }

    /// Destroys an object and all of its descendants. Returns true when `id` existed.
    pub fn destroy(&mut self, id: Entity) -> bool {
        if !self.objects.contains_key(&id) {
            return false;
        }
        let mut to_remove = Vec::new();
        let mut stack = vec![id];
        while let Some(cur) = stack.pop() {
            if let Some(obj) = self.objects.get(&cur) {
                to_remove.push(cur);
                stack.extend(obj.transform.children.iter().copied());
            }
        }
        // Detach from parent/roots before removing.
        if let Some(parent) = self.objects.get(&id).and_then(|o| o.transform.parent) {
            if let Some(p) = self.objects.get_mut(&parent) {
                p.transform.children.retain(|c| *c != id);
            }
        }
        self.roots.retain(|r| *r != id);
        for e in &to_remove {
            self.objects.remove(e);
        }
        true
    }

    /// Creates a deep copy of an object subtree and returns the new root id.
    pub fn duplicate(&mut self, id: Entity) -> Option<Entity> {
        let prefab = Prefab::from_scene(self, id, "Duplicate").ok()?;
        prefab.instantiate(self).ok()
    }

    /// True when `node` is `ancestor` or is inside its subtree.
    pub fn is_child_of(&self, node: Entity, ancestor: Entity) -> bool {
        let mut cur = Some(node);
        let mut guard = 0usize;
        while let Some(id) = cur {
            if id == ancestor {
                return true;
            }
            guard += 1;
            if guard > self.objects.len() + 1 {
                break;
            }
            cur = self.objects.get(&id).and_then(|o| o.transform.parent);
        }
        false
    }

    /// Changes a parent. When `world_position_stays` is true the object keeps its world
    /// position and rotation. Returns false for missing objects or hierarchy cycles.
    pub fn set_parent(
        &mut self,
        child: Entity,
        parent: Option<Entity>,
        world_position_stays: bool,
    ) -> bool {
        if !self.contains(child) {
            return false;
        }
        let old_parent = self.objects.get(&child).and_then(|o| o.transform.parent);
        if let Some(p) = parent {
            if !self.contains(p) || self.is_child_of(p, child) {
                return false;
            }
        }
        if parent == old_parent {
            return true;
        }

        let (old_world_pos, old_world_rot) = if world_position_stays {
            (self.position(child), self.rotation(child))
        } else {
            (Vec3::ZERO, Quat::IDENTITY)
        };

        // Detach from the old parent or root list.
        if let Some(old_p) = old_parent {
            if let Some(p) = self.objects.get_mut(&old_p) {
                p.transform.children.retain(|c| *c != child);
            }
        }
        self.roots.retain(|r| *r != child);

        match parent {
            Some(p) => {
                if world_position_stays {
                    let parent_mat = self.world_matrix(p);
                    let inv = parent_mat.inverse().unwrap_or(Mat4::IDENTITY);
                    let local_pos = inv.transform_point(old_world_pos);
                    let parent_rot = self.rotation(p);
                    let local_rot = (parent_rot.inverse() * old_world_rot).normalized();
                    if let Some(c) = self.objects.get_mut(&child) {
                        c.transform.local_position = local_pos;
                        c.transform.local_rotation = local_rot;
                        c.transform.parent = Some(p);
                    }
                } else if let Some(c) = self.objects.get_mut(&child) {
                    c.transform.parent = Some(p);
                }
                if let Some(pobj) = self.objects.get_mut(&p) {
                    if !pobj.transform.children.contains(&child) {
                        pobj.transform.children.push(child);
                    }
                }
            }
            None => {
                if world_position_stays {
                    if let Some(c) = self.objects.get_mut(&child) {
                        c.transform.local_position = old_world_pos;
                        c.transform.local_rotation = old_world_rot;
                        c.transform.parent = None;
                    }
                } else if let Some(c) = self.objects.get_mut(&child) {
                    c.transform.parent = None;
                }
                self.roots.push(child);
            }
        }
        true
    }

    /// Parent id of `id`, or `None` for roots and missing objects.
    pub fn parent(&self, id: Entity) -> Option<Entity> {
        self.objects.get(&id).and_then(|o| o.transform.parent)
    }

    /// Direct children of `id`. Returns an empty slice for missing objects.
    pub fn children(&self, id: Entity) -> &[Entity] {
        self.objects
            .get(&id)
            .map(|o| o.transform.children.as_slice())
            .unwrap_or(&[])
    }

    /// Direct child at `index`, or `None` when `id` or the index is missing.
    pub fn child(&self, id: Entity, index: usize) -> Option<Entity> {
        self.children(id).get(index).copied()
    }

    /// Number of direct children of `id` (zero for missing objects).
    pub fn child_count(&self, id: Entity) -> usize {
        self.children(id).len()
    }

    /// Finds a child by name (direct children first, then recursively).
    pub fn find_child(&self, parent: Entity, name: &str) -> Option<Entity> {
        let mut stack: Vec<Entity> = self.children(parent).iter().rev().copied().collect();
        while let Some(id) = stack.pop() {
            let Some(obj) = self.objects.get(&id) else {
                continue;
            };
            if obj.name == name {
                return Some(id);
            }
            stack.extend(obj.transform.children.iter().rev().copied());
        }
        None
    }

    /// World matrix of an object (parent chain multiplied with its local matrix).
    pub fn world_matrix(&self, id: Entity) -> Mat4 {
        let Some(obj) = self.objects.get(&id) else {
            return Mat4::IDENTITY;
        };
        let local = obj.transform.local_matrix();
        match obj
            .transform
            .parent
            .and_then(|p| self.objects.get(&p).map(|_| p))
        {
            Some(parent) => self.world_matrix(parent) * local,
            None => local,
        }
    }

    /// Local transformation matrix of `id`, or `None` when it does not exist.
    pub fn local_matrix(&self, id: Entity) -> Option<Mat4> {
        self.objects.get(&id).map(|o| o.transform.local_matrix())
    }

    /// World-space position of `id` (zero for missing objects).
    pub fn position(&self, id: Entity) -> Vec3 {
        self.world_matrix(id).translation_part()
    }

    /// Position relative to the parent (zero for missing objects).
    pub fn local_position(&self, id: Entity) -> Vec3 {
        self.objects
            .get(&id)
            .map(|o| o.transform.local_position)
            .unwrap_or(Vec3::ZERO)
    }

    /// Sets the world-space position by converting it into the parent's local space. Returns
    /// `false` when `id` does not exist.
    pub fn set_position(&mut self, id: Entity, position: Vec3) -> bool {
        if !self.contains(id) {
            return false;
        }
        let parent = self.parent(id);
        let local = match parent {
            Some(p) => {
                let inv = self.world_matrix(p).inverse().unwrap_or(Mat4::IDENTITY);
                inv.transform_point(position)
            }
            None => position,
        };
        if let Some(o) = self.objects.get_mut(&id) {
            o.transform.local_position = local;
            true
        } else {
            false
        }
    }

    /// Sets the position relative to the parent. Returns `false` when `id` does not exist.
    pub fn set_local_position(&mut self, id: Entity, position: Vec3) -> bool {
        if let Some(o) = self.objects.get_mut(&id) {
            o.transform.local_position = position;
            true
        } else {
            false
        }
    }

    /// World rotation (composition of local rotations up the hierarchy).
    pub fn rotation(&self, id: Entity) -> Quat {
        let Some(obj) = self.objects.get(&id) else {
            return Quat::IDENTITY;
        };
        let local = if obj.transform.local_rotation.is_finite() {
            obj.transform.local_rotation.normalized()
        } else {
            Quat::IDENTITY
        };
        match obj.transform.parent {
            Some(p) if self.contains(p) => (self.rotation(p) * local).normalized(),
            _ => local,
        }
    }

    /// Local rotation relative to the parent, normalized (identity for missing objects).
    pub fn local_rotation(&self, id: Entity) -> Quat {
        self.objects
            .get(&id)
            .map(|o| o.transform.local_rotation.normalized())
            .unwrap_or(Quat::IDENTITY)
    }

    /// Sets the world-space rotation by converting it into the parent's local space. The
    /// quaternion is normalized. Returns `false` when `id` does not exist.
    pub fn set_rotation(&mut self, id: Entity, rotation: Quat) -> bool {
        if !self.contains(id) {
            return false;
        }
        let rotation = rotation.normalized();
        let parent = self.parent(id);
        let local = match parent {
            Some(p) => (self.rotation(p).inverse() * rotation).normalized(),
            None => rotation,
        };
        if let Some(o) = self.objects.get_mut(&id) {
            o.transform.local_rotation = local;
            true
        } else {
            false
        }
    }

    /// Sets the local rotation and normalizes it. Returns `false` when `id` does not exist.
    pub fn set_local_rotation(&mut self, id: Entity, rotation: Quat) -> bool {
        if let Some(o) = self.objects.get_mut(&id) {
            o.transform.local_rotation = rotation.normalized();
            true
        } else {
            false
        }
    }

    /// World-space Euler angles (degrees) of `id`.
    pub fn euler_angles(&self, id: Entity) -> Vec3 {
        self.rotation(id).euler_angles()
    }

    /// Local Euler angles (degrees) of `id`.
    pub fn local_euler_angles(&self, id: Entity) -> Vec3 {
        self.local_rotation(id).euler_angles()
    }

    /// Sets the world-space rotation from Euler angles in degrees. Returns `false` when `id`
    /// does not exist.
    pub fn set_euler_angles(&mut self, id: Entity, euler: Vec3) -> bool {
        self.set_rotation(id, Quat::from_euler(euler))
    }

    /// Sets the local rotation from Euler angles in degrees. Returns `false` when `id` does not
    /// exist.
    pub fn set_local_euler_angles(&mut self, id: Entity, euler: Vec3) -> bool {
        self.set_local_rotation(id, Quat::from_euler(euler))
    }

    /// Local scale (matching Unity's `Transform.scale` / `localScale`).
    pub fn scale(&self, id: Entity) -> Vec3 {
        self.local_scale(id)
    }

    /// Local scale of `id` (one for missing objects).
    pub fn local_scale(&self, id: Entity) -> Vec3 {
        self.objects
            .get(&id)
            .map(|o| o.transform.local_scale)
            .unwrap_or(Vec3::ONE)
    }

    /// Sets the local scale; this is an alias for [`Self::set_local_scale`]. Returns `false` when
    /// `id` does not exist.
    pub fn set_scale(&mut self, id: Entity, scale: Vec3) -> bool {
        self.set_local_scale(id, scale)
    }

    /// Sets the local scale. Non-finite values are replaced with `Vec3::ONE`. Returns `false`
    /// when `id` does not exist.
    pub fn set_local_scale(&mut self, id: Entity, scale: Vec3) -> bool {
        if let Some(o) = self.objects.get_mut(&id) {
            o.transform.local_scale = if scale.is_finite() { scale } else { Vec3::ONE };
            true
        } else {
            false
        }
    }

    /// World-space scale approximated from the world matrix basis lengths.
    pub fn lossy_scale(&self, id: Entity) -> Vec3 {
        self.world_matrix(id).lossy_scale()
    }

    /// Transforms a point from local space into world space using the object's world matrix.
    /// Missing objects use the identity matrix.
    pub fn local_to_world(&self, id: Entity, point: Vec3) -> Vec3 {
        self.world_matrix(id).transform_point(point)
    }

    /// Transforms a point from world space into local space. Uses the identity matrix when the
    /// world matrix cannot be inverted or the object is missing.
    pub fn world_to_local(&self, id: Entity, point: Vec3) -> Vec3 {
        let inv = self.world_matrix(id).inverse().unwrap_or(Mat4::IDENTITY);
        inv.transform_point(point)
    }

    /// Direction in world space from a local direction.
    pub fn transform_direction(&self, id: Entity, direction: Vec3) -> Vec3 {
        self.rotation(id) * direction
    }

    /// Rotates a world-space direction into local space by the inverse world rotation.
    /// Translation and scale are ignored.
    pub fn world_to_local_direction(&self, id: Entity, direction: Vec3) -> Vec3 {
        self.rotation(id).inverse() * direction
    }

    /// World-space forward direction of `id` (`rotation * Vec3::FORWARD`).
    pub fn forward(&self, id: Entity) -> Vec3 {
        self.rotation(id) * Vec3::FORWARD
    }

    /// World-space right direction of `id` (`rotation * Vec3::RIGHT`).
    pub fn right(&self, id: Entity) -> Vec3 {
        self.rotation(id) * Vec3::RIGHT
    }

    /// World-space up direction of `id` (`rotation * Vec3::UP`).
    pub fn up(&self, id: Entity) -> Vec3 {
        self.rotation(id) * Vec3::UP
    }

    /// Rotates the object so its forward axis points at `target`, using `up` to resolve roll.
    /// Returns `false` when `id` is missing or `target` equals the current position.
    pub fn look_at(&mut self, id: Entity, target: Vec3, up: Vec3) -> bool {
        if !self.contains(id) {
            return false;
        }
        let dir = target - self.position(id);
        if dir.sqr_magnitude() < 1e-12 {
            return false;
        }
        self.set_rotation(id, Quat::look_rotation(dir, up))
    }

    /// Rotates around a world-space pivot.
    pub fn rotate_around(
        &mut self,
        id: Entity,
        pivot: Vec3,
        axis: Vec3,
        angle_degrees: f32,
    ) -> bool {
        if !self.contains(id) {
            return false;
        }
        let rot = Quat::from_axis_angle(axis, angle_degrees);
        let pos = self.position(id);
        self.set_position(id, pivot + rot * (pos - pivot));
        self.set_rotation(id, rot * self.rotation(id))
    }

    /// World-space translation.
    pub fn translate(&mut self, id: Entity, delta: Vec3) -> bool {
        let pos = self.position(id);
        self.set_position(id, pos + delta)
    }

    /// Returns `true` when the object and all of its ancestors are active. Missing objects are
    /// inactive.
    pub fn is_active(&self, id: Entity) -> bool {
        let Some(obj) = self.objects.get(&id) else {
            return false;
        };
        if !obj.active_self {
            return false;
        }
        let mut cur = obj.transform.parent;
        let mut guard = 0usize;
        let max = self.objects.len().max(1) + 1;
        while let Some(p) = cur {
            guard += 1;
            if guard > max {
                break;
            }
            let Some(pobj) = self.objects.get(&p) else {
                break;
            };
            if !pobj.active_self {
                return false;
            }
            cur = pobj.transform.parent;
        }
        true
    }

    /// Sets the object's own active flag. Descendants become inactive through [`Self::is_active`]
    /// without changing their own flags. Returns `false` when `id` does not exist.
    pub fn set_active(&mut self, id: Entity, active: bool) -> bool {
        if let Some(o) = self.objects.get_mut(&id) {
            o.active_self = active;
            true
        } else {
            false
        }
    }

    /// Finds the first object with `name` in depth-first hierarchy order.
    pub fn find_game_object(&self, name: &str) -> Option<Entity> {
        // Depth-first in hierarchy order for predictable results.
        let mut stack: Vec<Entity> = self.roots.iter().rev().copied().collect();
        while let Some(id) = stack.pop() {
            let Some(obj) = self.objects.get(&id) else {
                continue;
            };
            if obj.name == name {
                return Some(id);
            }
            stack.extend(obj.transform.children.iter().rev().copied());
        }
        None
    }

    /// Returns all objects whose `tag` matches, in hierarchy order.
    pub fn find_game_objects_with_tag(&self, tag: &str) -> Vec<Entity> {
        let mut out = Vec::new();
        self.walk(|id, obj| {
            if obj.tag == tag {
                out.push(id);
            }
        });
        out
    }

    /// Returns all objects on `layer`, in hierarchy order.
    pub fn find_game_objects_with_layer(&self, layer: i32) -> Vec<Entity> {
        let mut out = Vec::new();
        self.walk(|id, obj| {
            if obj.layer == layer {
                out.push(id);
            }
        });
        out
    }

    /// Returns all objects that contain a component of type `T`, in hierarchy order.
    pub fn find_with_component<T: Component>(&self) -> Vec<Entity> {
        let mut out = Vec::new();
        self.walk(|id, obj| {
            if obj.has::<T>() {
                out.push(id);
            }
        });
        out
    }

    /// Visits all objects in hierarchy order (roots first, depth-first).
    pub fn walk(&self, mut f: impl FnMut(Entity, &GameObject)) {
        let mut stack: Vec<Entity> = self.roots.iter().rev().copied().collect();
        let mut visited = 0usize;
        let max = self.objects.len() + 1;
        while let Some(id) = stack.pop() {
            visited += 1;
            if visited > max {
                break;
            }
            let Some(obj) = self.objects.get(&id) else {
                continue;
            };
            f(id, obj);
            stack.extend(obj.transform.children.iter().rev().copied());
        }
    }

    /// Returns a copy of the direct children ids of `id`.
    pub fn children_of(&self, id: Entity) -> Vec<Entity> {
        self.children(id).to_vec()
    }

    /// Checks structural consistency of the hierarchy.
    pub fn validate(&self) -> Result<(), String> {
        for (id, obj) in &self.objects {
            if obj.id != *id {
                return Err(format!(
                    "object key {id} does not match GameObject.id {}",
                    obj.id
                ));
            }
            if let Some(parent) = obj.transform.parent {
                let Some(p) = self.objects.get(&parent) else {
                    return Err(format!("object {id} references missing parent {parent}"));
                };
                if !p.transform.children.contains(id) {
                    return Err(format!("parent {parent} does not list child {id}"));
                }
            } else if !self.roots.contains(id) {
                return Err(format!("root object {id} is missing from roots"));
            }
            for child in &obj.transform.children {
                let Some(c) = self.objects.get(child) else {
                    return Err(format!("object {id} references missing child {child}"));
                };
                if c.transform.parent != Some(*id) {
                    return Err(format!("child {child} does not point back to parent {id}"));
                }
            }
            // Cycle check by walking up.
            let mut cur = obj.transform.parent;
            let mut steps = 0usize;
            while let Some(p) = cur {
                steps += 1;
                if p == *id || steps > self.objects.len() {
                    return Err(format!("hierarchy cycle detected at object {id}"));
                }
                cur = self.objects.get(&p).and_then(|o| o.transform.parent);
            }
        }
        for r in &self.roots {
            let Some(o) = self.objects.get(r) else {
                return Err(format!("roots references missing object {r}"));
            };
            if o.transform.parent.is_some() {
                return Err(format!("root object {r} has a parent"));
            }
        }
        if let Some((max_id, _)) = self.objects.iter().next_back() {
            if self.next_id <= *max_id {
                return Err(format!(
                    "next_id {} is not greater than max id {max_id}",
                    self.next_id
                ));
            }
        }
        Ok(())
    }

    /// Recomputes roots/children links from parent pointers after loading hand-edited data.
    fn repair_hierarchy(&mut self) {
        let ids: Vec<Entity> = self.objects.keys().copied().collect();
        for id in &ids {
            // Drop links to missing objects or self.
            let parent = self.objects.get(id).and_then(|o| o.transform.parent);
            if let Some(p) = parent {
                if p == *id || !self.objects.contains_key(&p) {
                    if let Some(o) = self.objects.get_mut(id) {
                        o.transform.parent = None;
                    }
                }
            }
            let children_clean: Vec<Entity> = self
                .objects
                .get(id)
                .map(|o| o.transform.children.clone())
                .unwrap_or_default();
            let valid_children: Vec<Entity> = children_clean
                .into_iter()
                .filter(|c| *c != *id && self.objects.contains_key(c))
                .collect();
            if let Some(o) = self.objects.get_mut(id) {
                o.transform.children = valid_children;
            }
        }
        // Ensure every child appears in its parent's child list and in no other list.
        let mut parent_of: BTreeMap<Entity, Option<Entity>> = BTreeMap::new();
        for id in &ids {
            parent_of.insert(*id, self.objects.get(id).and_then(|o| o.transform.parent));
        }
        for id in &ids {
            if let Some(p) = self.objects.get(id).and_then(|o| o.transform.parent) {
                if self.objects.contains_key(&p) {
                    if let Some(pobj) = self.objects.get_mut(&p) {
                        if !pobj.transform.children.contains(id) {
                            pobj.transform.children.push(*id);
                        }
                    }
                }
            }
        }
        for id in &ids {
            let Some(p) = self.objects.get(id).and_then(|o| o.transform.parent) else {
                continue;
            };
            for other in &ids {
                if *other != p {
                    if let Some(o) = self.objects.get_mut(other) {
                        o.transform.children.retain(|c| c != id);
                    }
                }
            }
        }
        // Break cycles by detaching any object whose ancestor walk loops.
        for id in &ids {
            let mut seen = vec![*id];
            let mut cur = self.objects.get(id).and_then(|o| o.transform.parent);
            while let Some(p) = cur {
                if seen.contains(&p) {
                    if let Some(o) = self.objects.get_mut(id) {
                        let old_p = o.transform.parent.take();
                        if let Some(op) = old_p {
                            if let Some(po) = self.objects.get_mut(&op) {
                                po.transform.children.retain(|c| c != id);
                            }
                        }
                    }
                    break;
                }
                seen.push(p);
                cur = self.objects.get(&p).and_then(|o| o.transform.parent);
            }
        }
        let roots: Vec<Entity> = ids
            .iter()
            .copied()
            .filter(|id| {
                self.objects
                    .get(id)
                    .map(|o| o.transform.parent.is_none())
                    .unwrap_or(false)
            })
            .collect();
        self.roots = roots;
        let max_id = ids.iter().copied().max().unwrap_or(0);
        if self.next_id <= max_id {
            self.next_id = max_id + 1;
        }
    }

    /// Sets the scene's named audio downmix preset; a blank name clears it.
    ///
    /// This records only the preset name. To embed a definition with the scene and select it
    /// in one call, use [`Scene::set_audio_downmix_preset_with_options`].
    pub fn set_audio_downmix_preset(&mut self, name: impl Into<String>) {
        let name = name.into().trim().to_string();
        self.audio_downmix_preset = (!name.is_empty()).then_some(name);
    }

    /// Embeds a named downmix preset definition in this scene and selects it, returning the
    /// previous definition under that name, if any.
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
        self.audio_downmix_preset = Some(name);
        previous
    }

    /// Clears the scene's named audio downmix preset.
    pub fn clear_audio_downmix_preset(&mut self) {
        self.audio_downmix_preset = None;
    }

    /// Returns the scene's named audio downmix preset, if one is set.
    pub fn audio_downmix_preset(&self) -> Option<&str> {
        self.audio_downmix_preset.as_deref()
    }

    /// Returns the optional linked external downmix preset library file path.
    pub fn audio_downmix_preset_file(&self) -> Option<&str> {
        self.audio_downmix_preset_file.as_deref()
    }

    /// Sets or clears the linked external downmix preset library file path; a blank path
    /// clears it. Relative paths resolve from the scene file folder on load when the selected
    /// preset is not embedded.
    pub fn set_audio_downmix_preset_file(&mut self, path: impl Into<String>) {
        let path = path.into().trim().to_string();
        self.audio_downmix_preset_file = (!path.is_empty()).then_some(path);
    }

    /// Returns the downmix preset definitions stored with this scene.
    pub fn audio_downmix_presets(&self) -> &DownmixPresetLibrary {
        &self.audio_downmix_presets
    }

    /// Returns downmix preset definitions resolved from the linked preset file on load or on
    /// [`Scene::refresh_linked_audio_downmix_presets`].
    ///
    /// Linked definitions are runtime-only and are not serialized back into the scene, so a
    /// later save keeps the link and the next load refreshes from the shared file.
    pub fn audio_downmix_linked_presets(&self) -> &DownmixPresetLibrary {
        &self.audio_downmix_linked_presets
    }

    /// Reloads the linked downmix preset file from the scene file path saved on load,
    /// replacing the runtime linked cache without reopening the scene.
    ///
    /// Returns `true` when a linked library file was loaded. Returns `false` when no linked
    /// library was needed (no selected preset, embedded selection or no link), clearing any
    /// stale linked cache even when this scene has no saved source path. Returns an error when
    /// a linked library is needed but this scene has no saved source path or the linked file
    /// cannot be read; on error the previous linked cache stays unchanged.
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
                "cannot refresh linked downmix presets: scene has no source file path".to_string(),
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
    ) -> Result<bool, String> {
        let source_file = crate::assets::normalize_source_path(source_file.as_ref());
        let loaded = crate::assets::resolve_scene_downmix_presets(self, &source_file)?;
        self.source_file = Some(source_file);
        Ok(loaded)
    }

    pub(crate) fn prefab_source_for_object(&self, entity: Entity) -> Option<PathBuf> {
        let mut current = Some(entity);
        while let Some(id) = current {
            let object = self.objects.get(&id)?;
            if let Some(instance) = object.get::<PrefabInstance>() {
                if let Some(path) = instance.prefab_file_path() {
                    return Some(path);
                }
            }
            current = object.transform.parent;
        }
        None
    }

    /// Reloads every [`ExternalMesh`](crate::assets::ExternalMesh) from the scene file path
    /// saved on load (or from each prefab instance's prefab file for objects inside an
    /// instance) and updates the existing [`MeshFilter`](crate::render::MeshFilter) and
    /// [`MeshRenderer`](crate::render::MeshRenderer) components without reopening the scene.
    ///
    /// Returns the number of mesh references whose mesh or materials changed. Returns `Ok(0)`
    /// when the scene has no external mesh references or nothing changed. Returns an error when
    /// a reference needs a source path that is missing or when any referenced model fails to
    /// load; on error every existing mesh and renderer stays unchanged.
    pub fn refresh_external_meshes(&mut self) -> Result<usize, String> {
        let has_references = self
            .objects
            .values()
            .any(|object| object.has::<crate::assets::ExternalMesh>());
        if !has_references {
            return Ok(0);
        }
        let needs_scene_source = self.objects.iter().any(|(&entity, object)| {
            object.has::<crate::assets::ExternalMesh>()
                && self.prefab_source_for_object(entity).is_none()
        });
        if needs_scene_source && self.source_file.is_none() {
            return Err(
                "cannot refresh external meshes: scene has no source file path".to_string(),
            );
        }
        let source_file = self.source_file.clone();
        crate::assets::refresh_scene_assets(self, source_file.as_deref())
    }

    /// Reloads every [`ExternalMesh`](crate::assets::ExternalMesh) relative to `source_file`
    /// (for objects outside prefab instance subtrees) and remembers that path for later
    /// refreshes. Returns the number of mesh references whose mesh or materials changed; on
    /// error every existing mesh and renderer stays unchanged and the remembered path is not
    /// changed.
    pub fn refresh_external_meshes_from(
        &mut self,
        source_file: impl AsRef<Path>,
    ) -> Result<usize, String> {
        let source_file = crate::assets::normalize_source_path(source_file.as_ref());
        let count = crate::assets::refresh_scene_assets(self, Some(&source_file))?;
        self.source_file = Some(source_file);
        Ok(count)
    }

    /// Reloads every
    /// [`ExternalAnimationClip`](crate::animation::ExternalAnimationClip) from the scene file
    /// path saved on load (or from each prefab instance's prefab file for objects inside an
    /// instance) and updates each object's [`Animator`](crate::animation::Animator) without
    /// reopening the scene.
    ///
    /// Returns the number of changed linked clip references, including stale linked clips
    /// whose reference component was removed. Returns `Ok(0)` when nothing changed. Returns an
    /// error when a reference needs a source path that is missing or when any referenced clip
    /// fails to load; on error every existing clip, playback cursor, crossfade, layer and
    /// active clip name stays unchanged. Existing linked clips keep their playback state and
    /// cursor.
    pub fn refresh_external_animation_clips(&mut self) -> Result<usize, String> {
        let source_file = self.source_file.clone();
        crate::animation::refresh_scene_animation_clips(self, source_file.as_deref())
    }

    /// Reloads every
    /// [`ExternalAnimationClip`](crate::animation::ExternalAnimationClip) relative to
    /// `source_file` (for objects outside prefab instance subtrees) and remembers that path
    /// for later refreshes. Returns the number of changed linked clip references; on error
    /// every existing clip and playback state stays unchanged and the remembered path is not
    /// changed.
    pub fn refresh_external_animation_clips_from(
        &mut self,
        source_file: impl AsRef<Path>,
    ) -> Result<usize, String> {
        let source_file = crate::assets::normalize_source_path(source_file.as_ref());
        let count = crate::animation::refresh_scene_animation_clips(self, Some(&source_file))?;
        self.source_file = Some(source_file);
        Ok(count)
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

    /// Replaces the downmix preset definitions stored with this scene.
    pub fn set_audio_downmix_presets(&mut self, presets: DownmixPresetLibrary) {
        self.audio_downmix_presets = presets;
    }

    /// Adds or replaces a named downmix preset definition in this scene and returns the
    /// previous options, if any. Options are sanitized before storing.
    pub fn define_audio_downmix_preset(
        &mut self,
        name: impl Into<String>,
        options: DownmixOptions,
    ) -> Option<DownmixOptions> {
        self.audio_downmix_presets.insert(name, options)
    }

    /// Removes all downmix preset definitions from this scene without changing the selected
    /// preset name.
    pub fn clear_audio_downmix_presets(&mut self) {
        self.audio_downmix_presets = DownmixPresetLibrary::new();
    }

    /// Serializes the scene to pretty-printed JSON. Errors are returned as strings.
    pub fn to_json(&self) -> Result<String, String> {
        serde_json::to_string_pretty(self).map_err(|e| format!("failed to serialize scene: {e}"))
    }

    /// Parses a scene from JSON, repairs missing or inconsistent hierarchy links, then validates
    /// it. Returns an error string when parsing or validation fails.
    pub fn from_json(json: &str) -> Result<Scene, String> {
        let mut scene: Scene =
            serde_json::from_str(json).map_err(|e| format!("failed to parse scene: {e}"))?;
        scene.repair_hierarchy();
        scene.validate()?;
        Ok(scene)
    }

    /// Writes pretty-printed JSON to `path`, creating parent directories when needed. Errors
    /// are returned as strings and include the failing path.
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

    /// Reads and parses the scene file at `path`, repairing and validating it with
    /// [`Self::from_json`]. Errors include the failing path.
    pub fn load(path: impl AsRef<Path>) -> Result<Scene, String> {
        let path = path.as_ref();
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        let mut scene = Scene::from_json(&text)?;
        crate::assets::resolve_scene_downmix_presets(&mut scene, path)?;
        crate::assets::resolve_scene_instance_downmix_presets(&mut scene, path)?;
        crate::assets::resolve_scene_assets(&mut scene, path)?;
        crate::animation::resolve_scene_animation_clips(&mut scene, path)?;
        scene.source_file = Some(crate::assets::normalize_source_path(path));
        Ok(scene)
    }

    /// Builds a prefab snapshot of `root` and its descendants.
    pub fn to_prefab(&self, root: Entity, name: impl Into<String>) -> Result<Prefab, String> {
        Prefab::from_scene(self, root, name)
    }
}
