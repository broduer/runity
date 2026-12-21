//! DOTS-style Entity Component System.
//!
//! The ECS is a lightweight, safe companion to the scene graph: entities are generational
//! handles, components live in per-type sparse sets, resources are type-keyed singletons and
//! systems are closures that run against the whole [`EcsWorld`].

use std::any::{Any, TypeId};
use std::collections::HashMap;

use crate::core::Entity;
use crate::engine::Engine;

/// A generational entity handle. Handles whose entity was despawned (or whose slot was
/// reused) compare unequal to the new entity and never access its data.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EcsEntity {
    /// Slot index of the entity in the world's entity table.
    pub index: u32,
    /// Generation counter of the slot; incremented each time the slot is reused.
    pub generation: u32,
}

impl EcsEntity {
    /// Creates a handle value. Handles created this way are only valid if they match a live
    /// slot in the world.
    pub fn new(index: u32, generation: u32) -> Self {
        Self { index, generation }
    }
}

/// System stage label. Systems are stored with a stage name and run in insertion order.
pub type SystemStage = String;
/// Conventional stage names for callers that want Unity-like phases.
pub const STAGE_INIT: &str = "Init";
/// Stage name for per-frame update systems.
pub const STAGE_UPDATE: &str = "Update";
/// Stage name for fixed-timestep systems, such as physics.
pub const STAGE_FIXED_UPDATE: &str = "FixedUpdate";
/// Stage name for late-update systems that run after [`STAGE_UPDATE`].
pub const STAGE_LATE_UPDATE: &str = "LateUpdate";

/// ECS component that links an entity to a scene object for the engine bridge.
///
/// The engine creates links with [`crate::engine::Engine::link_ecs_entity`] or
/// [`crate::engine::Engine::spawn_ecs_object`]. Linked entities use the core
/// [`crate::core::Transform`] component as their local pose; the engine synchronizes it with the scene
/// object's transform so rendering and physics components on the scene object follow ECS
/// changes. Removing this component from an entity unlinks it on the next sync without
/// destroying the scene object; call a sync method before despawning the ECS entity in the
/// same frame so the unlink is seen first.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct SceneLink {
    /// Scene object entity driven by this ECS entity.
    pub entity: Entity,
}

/// Queue of scene-object commands submitted by ECS systems.
///
/// Systems receive `&mut EcsWorld`, so they cannot borrow the engine directly. Spawn an ECS
/// entity, set its [`crate::core::Transform`] and other ECS components, then call
/// [`SceneCommands::spawn`]. [`crate::engine::Engine`] runs queued commands right after the
/// stage that queued them: it creates the scene object, copies the ECS transform, calls the
/// setup closure to add rendering or physics components, and links the entity. Commands for
/// despawned entities are skipped; commands for already-linked entities are ignored.
#[derive(Default)]
pub struct SceneCommands {
    commands: Vec<SceneSpawnCommand>,
}

pub(crate) struct SceneSpawnCommand {
    pub(crate) ecs_entity: EcsEntity,
    pub(crate) name: String,
    pub(crate) setup: Option<Box<dyn FnOnce(&mut Engine, Entity)>>,
}

impl SceneCommands {
    /// Queues a linked scene object named `name` for the ECS entity `ecs_entity`.
    ///
    /// `setup` runs after the scene object exists and receives the new scene entity id. Use it
    /// to add `MeshFilter`/`MeshRenderer`, `Rigidbody`, `Collider` or other scene components.
    /// The ECS entity must be alive when commands run or the command is skipped.
    pub fn spawn(
        &mut self,
        ecs_entity: EcsEntity,
        name: impl Into<String>,
        setup: impl FnOnce(&mut Engine, Entity) + 'static,
    ) {
        self.commands.push(SceneSpawnCommand {
            ecs_entity,
            name: name.into(),
            setup: Some(Box::new(setup)),
        });
    }

    /// Number of queued commands not yet applied by the engine.
    pub fn len(&self) -> usize {
        self.commands.len()
    }

    /// Returns true when no commands are queued.
    pub fn is_empty(&self) -> bool {
        self.commands.is_empty()
    }

    pub(crate) fn drain(&mut self) -> Vec<SceneSpawnCommand> {
        std::mem::take(&mut self.commands)
    }
}

/// Frame and fixed-step timing resource inserted by [`crate::engine::Engine`] before each stage.
///
/// `delta_time` is the step length for the stage being run: the scaled frame delta for
/// `Init`, `Update` and `LateUpdate`, or the fixed step length for `FixedUpdate`.
/// `frame_delta_time` is always the scaled frame delta, `time` is the engine's scaled frame
/// time, and `fixed_delta_time` and `fixed_time` mirror [`crate::core::Time`].
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct EcsTime {
    /// Step length in seconds for the current stage.
    pub delta_time: f32,
    /// Scaled delta time of the current frame in seconds.
    pub frame_delta_time: f32,
    /// Scaled engine time at the current frame in seconds.
    pub time: f32,
    /// Configured fixed timestep in seconds.
    pub fixed_delta_time: f32,
    /// Scaled fixed time simulated so far in seconds.
    pub fixed_time: f32,
}

struct Slot {
    generation: u32,
    alive: bool,
}

trait ErasedStorage {
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
    fn remove_index(&mut self, index: u32);
}

/// Sparse-set storage for one component type.
struct SparseSet<T> {
    sparse: HashMap<u32, usize>,
    dense_entities: Vec<u32>,
    dense_data: Vec<T>,
}

impl<T> SparseSet<T> {
    fn new() -> Self {
        Self {
            sparse: HashMap::new(),
            dense_entities: Vec::new(),
            dense_data: Vec::new(),
        }
    }

    fn contains(&self, index: u32) -> bool {
        self.sparse.contains_key(&index)
    }

    fn insert(&mut self, index: u32, value: T) -> Option<T> {
        if let Some(&dense) = self.sparse.get(&index) {
            if let Some(slot) = self.dense_data.get_mut(dense) {
                return Some(std::mem::replace(slot, value));
            }
            // Defensive repair for a damaged sparse entry.
            self.sparse.remove(&index);
        }
        let dense = self.dense_data.len();
        self.sparse.insert(index, dense);
        self.dense_entities.push(index);
        self.dense_data.push(value);
        None
    }

    fn remove(&mut self, index: u32) -> Option<T> {
        let dense = self.sparse.remove(&index)?;
        if dense >= self.dense_data.len() {
            return None;
        }
        let value = self.dense_data.swap_remove(dense);
        self.dense_entities.swap_remove(dense);
        if let Some(&moved) = self.dense_entities.get(dense) {
            if let Some(entry) = self.sparse.get_mut(&moved) {
                *entry = dense;
            }
        }
        Some(value)
    }

    fn get(&self, index: u32) -> Option<&T> {
        let &dense = self.sparse.get(&index)?;
        self.dense_data.get(dense)
    }

    fn get_mut(&mut self, index: u32) -> Option<&mut T> {
        let &dense = self.sparse.get(&index)?;
        self.dense_data.get_mut(dense)
    }
}

impl<T: 'static> ErasedStorage for SparseSet<T> {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }

    fn remove_index(&mut self, index: u32) {
        let _ = self.remove(index);
    }
}

struct SystemEntry {
    name: String,
    stage: SystemStage,
    func: Box<dyn FnMut(&mut EcsWorld)>,
}

/// The ECS world: entities, component storages, resources and systems.
pub struct EcsWorld {
    slots: Vec<Slot>,
    free: Vec<u32>,
    alive: usize,
    storages: HashMap<TypeId, Box<dyn ErasedStorage>>,
    resources: HashMap<TypeId, Box<dyn Any>>,
    systems: Vec<SystemEntry>,
    clear_count: u64,
}

impl Default for EcsWorld {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for EcsWorld {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EcsWorld")
            .field("alive", &self.alive)
            .field("slots", &self.slots.len())
            .field("storages", &self.storages.len())
            .field("resources", &self.resources.len())
            .field("systems", &self.systems.len())
            .finish()
    }
}

impl EcsWorld {
    /// Creates an empty world.
    pub fn new() -> Self {
        Self {
            slots: Vec::new(),
            free: Vec::new(),
            alive: 0,
            storages: HashMap::new(),
            resources: HashMap::new(),
            systems: Vec::new(),
            clear_count: 0,
        }
    }

    fn next_generation(g: u32) -> u32 {
        let n = g.wrapping_add(1);
        if n == 0 {
            1
        } else {
            n
        }
    }

    /// Spawns one entity, reusing a freed slot with a new generation when possible.
    pub fn spawn(&mut self) -> EcsEntity {
        if let Some(index) = self.free.pop() {
            if let Some(slot) = self.slots.get_mut(index as usize) {
                if !slot.alive {
                    slot.alive = true;
                    self.alive += 1;
                    return EcsEntity {
                        index,
                        generation: slot.generation,
                    };
                }
            }
        }
        let index = self.slots.len() as u32;
        self.slots.push(Slot {
            generation: 1,
            alive: true,
        });
        self.alive += 1;
        EcsEntity {
            index,
            generation: 1,
        }
    }

    /// Spawns `count` entities.
    pub fn spawn_batch(&mut self, count: usize) -> Vec<EcsEntity> {
        let mut out = Vec::with_capacity(count);
        for _ in 0..count {
            out.push(self.spawn());
        }
        out
    }

    /// Returns true if `entity` refers to a live slot with the matching generation.
    pub fn exists(&self, entity: EcsEntity) -> bool {
        self.slots
            .get(entity.index as usize)
            .map(|s| s.alive && s.generation == entity.generation)
            .unwrap_or(false)
    }

    /// Number of live entities.
    pub fn alive_count(&self) -> usize {
        self.alive
    }

    /// Destroys an entity and removes all of its components. Returns false for stale handles
    /// or already despawned entities (double despawn is a safe no-op).
    pub fn despawn(&mut self, entity: EcsEntity) -> bool {
        if !self.exists(entity) {
            return false;
        }
        if let Some(slot) = self.slots.get_mut(entity.index as usize) {
            slot.alive = false;
            slot.generation = Self::next_generation(slot.generation);
        }
        self.alive = self.alive.saturating_sub(1);
        self.free.push(entity.index);
        for storage in self.storages.values_mut() {
            storage.remove_index(entity.index);
        }
        true
    }

    fn storage<T: 'static>(&self) -> Option<&SparseSet<T>> {
        self.storages
            .get(&TypeId::of::<T>())
            .and_then(|s| s.as_any().downcast_ref::<SparseSet<T>>())
    }

    fn storage_mut<T: 'static>(&mut self) -> &mut SparseSet<T> {
        let id = TypeId::of::<T>();
        let entry = self
            .storages
            .entry(id)
            .or_insert_with(|| Box::new(SparseSet::<T>::new()));
        entry
            .as_any_mut()
            .downcast_mut::<SparseSet<T>>()
            .expect("component storage type mismatch")
    }

    fn take_storage<T: 'static>(&mut self) -> Box<dyn ErasedStorage> {
        self.storages
            .remove(&TypeId::of::<T>())
            .unwrap_or_else(|| Box::new(SparseSet::<T>::new()))
    }

    fn put_storage<T: 'static>(&mut self, storage: Box<dyn ErasedStorage>) {
        self.storages.insert(TypeId::of::<T>(), storage);
    }

    /// Adds a component to a live entity. Returns false (and drops the value) for stale
    /// handles. Replaces an existing component of the same type.
    pub fn insert<T: 'static>(&mut self, entity: EcsEntity, component: T) -> bool {
        if !self.exists(entity) {
            return false;
        }
        self.storage_mut::<T>().insert(entity.index, component);
        true
    }

    /// Removes a component, returning it when present.
    pub fn remove<T: 'static>(&mut self, entity: EcsEntity) -> Option<T> {
        if !self.exists(entity) {
            return None;
        }
        self.storages
            .get_mut(&TypeId::of::<T>())
            .and_then(|s| s.as_any_mut().downcast_mut::<SparseSet<T>>())
            .and_then(|set| set.remove(entity.index))
    }

    /// Borrows a component.
    pub fn get<T: 'static>(&self, entity: EcsEntity) -> Option<&T> {
        if !self.exists(entity) {
            return None;
        }
        self.storage::<T>().and_then(|set| set.get(entity.index))
    }

    /// Mutably borrows a component.
    pub fn get_mut<T: 'static>(&mut self, entity: EcsEntity) -> Option<&mut T> {
        if !self.exists(entity) {
            return None;
        }
        self.storages
            .get_mut(&TypeId::of::<T>())
            .and_then(|s| s.as_any_mut().downcast_mut::<SparseSet<T>>())
            .and_then(|set| set.get_mut(entity.index))
    }

    /// Returns true when a live entity has a component of type `T`.
    pub fn has<T: 'static>(&self, entity: EcsEntity) -> bool {
        self.exists(entity)
            && self
                .storage::<T>()
                .map(|s| s.contains(entity.index))
                .unwrap_or(false)
    }

    fn handle_at(&self, index: u32) -> Option<EcsEntity> {
        let slot = self.slots.get(index as usize)?;
        if slot.alive {
            Some(EcsEntity {
                index,
                generation: slot.generation,
            })
        } else {
            None
        }
    }

    /// Visits every live entity that has a `T`, in storage order.
    pub fn for_each<T: 'static>(&self, mut f: impl FnMut(EcsEntity, &T)) {
        let Some(set) = self.storage::<T>() else {
            return;
        };
        for (dense, &index) in set.dense_entities.iter().enumerate() {
            let Some(handle) = self.handle_at(index) else {
                continue;
            };
            if let Some(value) = set.dense_data.get(dense) {
                f(handle, value);
            }
        }
    }

    /// Visits every live entity that has a `T`, allowing mutation.
    pub fn for_each_mut<T: 'static>(&mut self, mut f: impl FnMut(EcsEntity, &mut T)) {
        let slots = &self.slots;
        let Some(entry) = self.storages.get_mut(&TypeId::of::<T>()) else {
            return;
        };
        let Some(set) = entry.as_any_mut().downcast_mut::<SparseSet<T>>() else {
            return;
        };
        for (dense, &index) in set.dense_entities.iter().enumerate() {
            let Some(slot) = slots.get(index as usize) else {
                continue;
            };
            if !slot.alive {
                continue;
            }
            let handle = EcsEntity {
                index,
                generation: slot.generation,
            };
            if let Some(value) = set.dense_data.get_mut(dense) {
                f(handle, value);
            }
        }
    }

    /// Visits every live entity that has both `A` and `B` (immutable).
    pub fn for_each2<A: 'static, B: 'static>(&self, mut f: impl FnMut(EcsEntity, &A, &B)) {
        let Some(a) = self.storage::<A>() else { return };
        let Some(b) = self.storage::<B>() else { return };
        for (dense, &index) in a.dense_entities.iter().enumerate() {
            let Some(handle) = self.handle_at(index) else {
                continue;
            };
            let Some(av) = a.dense_data.get(dense) else {
                continue;
            };
            if let Some(bv) = b.get(index) {
                f(handle, av, bv);
            }
        }
    }

    /// Visits every live entity that has all three components `A`, `B`, `C` (immutable).
    pub fn for_each3<A: 'static, B: 'static, C: 'static>(
        &self,
        mut f: impl FnMut(EcsEntity, &A, &B, &C),
    ) {
        let Some(a) = self.storage::<A>() else { return };
        let Some(b) = self.storage::<B>() else { return };
        let Some(c) = self.storage::<C>() else { return };
        for (dense, &index) in a.dense_entities.iter().enumerate() {
            let Some(handle) = self.handle_at(index) else {
                continue;
            };
            let Some(av) = a.dense_data.get(dense) else {
                continue;
            };
            if let (Some(bv), Some(cv)) = (b.get(index), c.get(index)) {
                f(handle, av, bv, cv);
            }
        }
    }

    /// Visits every live entity that has both `A` and `B`, allowing mutation of both.
    ///
    /// `A` and `B` must be different component types. If they are the same type, the call is
    /// a safe no-op (aliasing two `&mut` to one component would be unsound).
    pub fn for_each2_mut<A: 'static, B: 'static>(
        &mut self,
        mut f: impl FnMut(EcsEntity, &mut A, &mut B),
    ) {
        if TypeId::of::<A>() == TypeId::of::<B>() {
            return;
        }
        // Remove both storages from the map so they can be borrowed mutably at the same
        // time. `A` and `B` are different types, so the two storages never alias.
        let mut box_a = self.take_storage::<A>();
        let mut box_b = self.take_storage::<B>();
        {
            let (Some(a), Some(b)) = (
                box_a.as_any_mut().downcast_mut::<SparseSet<A>>(),
                box_b.as_any_mut().downcast_mut::<SparseSet<B>>(),
            ) else {
                self.put_storage::<A>(box_a);
                self.put_storage::<B>(box_b);
                return;
            };
            let common: Vec<u32> = a
                .dense_entities
                .iter()
                .copied()
                .filter(|&i| b.contains(i))
                .collect();
            for index in common {
                let Some(handle) = self.handle_at(index) else {
                    continue;
                };
                if let (Some(av), Some(bv)) = (a.get_mut(index), b.get_mut(index)) {
                    f(handle, av, bv);
                }
            }
        }
        self.put_storage::<A>(box_a);
        self.put_storage::<B>(box_b);
    }

    /// Visits every live entity that has `A`, `B` and `C`, allowing mutation of all three.
    ///
    /// The three component types must be distinct; otherwise the call is a safe no-op.
    pub fn for_each3_mut<A: 'static, B: 'static, C: 'static>(
        &mut self,
        mut f: impl FnMut(EcsEntity, &mut A, &mut B, &mut C),
    ) {
        let ia = TypeId::of::<A>();
        let ib = TypeId::of::<B>();
        let ic = TypeId::of::<C>();
        if ia == ib || ia == ic || ib == ic {
            return;
        }
        let mut box_a = self.take_storage::<A>();
        let mut box_b = self.take_storage::<B>();
        let mut box_c = self.take_storage::<C>();
        {
            let Some(a) = box_a.as_any_mut().downcast_mut::<SparseSet<A>>() else {
                self.put_storage::<A>(box_a);
                self.put_storage::<B>(box_b);
                self.put_storage::<C>(box_c);
                return;
            };
            let Some(b) = box_b.as_any_mut().downcast_mut::<SparseSet<B>>() else {
                self.put_storage::<A>(box_a);
                self.put_storage::<B>(box_b);
                self.put_storage::<C>(box_c);
                return;
            };
            let Some(c) = box_c.as_any_mut().downcast_mut::<SparseSet<C>>() else {
                self.put_storage::<A>(box_a);
                self.put_storage::<B>(box_b);
                self.put_storage::<C>(box_c);
                return;
            };
            let common: Vec<u32> = a
                .dense_entities
                .iter()
                .copied()
                .filter(|&i| b.contains(i) && c.contains(i))
                .collect();
            for index in common {
                let Some(handle) = self.handle_at(index) else {
                    continue;
                };
                let (Some(av), Some(bv), Some(cv)) =
                    (a.get_mut(index), b.get_mut(index), c.get_mut(index))
                else {
                    continue;
                };
                f(handle, av, bv, cv);
            }
        }
        self.put_storage::<A>(box_a);
        self.put_storage::<B>(box_b);
        self.put_storage::<C>(box_c);
    }

    /// Inserts or replaces a singleton resource, returning the previous value if any.
    pub fn insert_resource<T: 'static>(&mut self, resource: T) -> Option<T> {
        let old = self.resources.insert(TypeId::of::<T>(), Box::new(resource));
        old.and_then(|b| b.downcast::<T>().ok().map(|b| *b))
    }

    /// Borrows a singleton resource.
    pub fn resource<T: 'static>(&self) -> Option<&T> {
        self.resources
            .get(&TypeId::of::<T>())
            .and_then(|b| b.downcast_ref::<T>())
    }

    /// Mutably borrows a singleton resource.
    pub fn resource_mut<T: 'static>(&mut self) -> Option<&mut T> {
        self.resources
            .get_mut(&TypeId::of::<T>())
            .and_then(|b| b.downcast_mut::<T>())
    }

    /// Adds an unnamed system to a stage. Systems run in insertion order.
    pub fn add_system<F>(&mut self, stage: impl Into<SystemStage>, system: F)
    where
        F: FnMut(&mut EcsWorld) + 'static,
    {
        self.add_named_system(stage, format!("system_{}", self.systems.len()), system);
    }

    /// Adds a named system to a stage. Systems run in insertion order.
    pub fn add_named_system<F>(
        &mut self,
        stage: impl Into<SystemStage>,
        name: impl Into<String>,
        system: F,
    ) where
        F: FnMut(&mut EcsWorld) + 'static,
    {
        self.systems.push(SystemEntry {
            name: name.into(),
            stage: stage.into(),
            func: Box::new(system),
        });
    }

    /// Number of registered systems.
    pub fn system_count(&self) -> usize {
        self.systems.len()
    }

    /// Runs all systems once in insertion order.
    pub fn run_systems(&mut self) {
        let mut systems = std::mem::take(&mut self.systems);
        for system in systems.iter_mut() {
            (system.func)(self);
        }
        self.systems = systems;
    }

    /// Runs only the systems registered in `stage`, in insertion order.
    pub fn run_stage(&mut self, stage: &str) {
        let mut systems = std::mem::take(&mut self.systems);
        for system in systems.iter_mut() {
            if system.stage == stage {
                (system.func)(self);
            }
        }
        self.systems = systems;
    }

    /// Names and stages of registered systems, in execution order.
    pub fn system_names(&self) -> Vec<(&str, &str)> {
        self.systems
            .iter()
            .map(|s| (s.name.as_str(), s.stage.as_str()))
            .collect()
    }

    /// Number of times [`EcsWorld::clear`] has been called on this world.
    ///
    /// The engine uses this to reset scene links and run the Init stage again after a clear.
    pub fn clear_count(&self) -> u64 {
        self.clear_count
    }

    /// Removes every entity, component, resource and system.
    pub fn clear(&mut self) {
        self.slots.clear();
        self.free.clear();
        self.alive = 0;
        self.storages.clear();
        self.resources.clear();
        self.systems.clear();
        self.clear_count = self.clear_count.wrapping_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, PartialEq)]
    struct Pos(f32, f32);
    #[derive(Debug, PartialEq)]
    struct Vel(f32, f32);
    #[derive(Debug, PartialEq)]
    struct Health(i32);
    #[derive(Debug, PartialEq)]
    struct Tag;

    #[test]
    fn spawn_despawn_and_generations() {
        let mut world = EcsWorld::new();
        let a = world.spawn();
        let b = world.spawn();
        assert_ne!(a, b);
        assert_eq!(world.alive_count(), 2);
        assert!(world.exists(a) && world.exists(b));
        assert!(world.despawn(a));
        assert!(!world.exists(a));
        assert_eq!(world.alive_count(), 1);
        // Double despawn is a safe no-op.
        assert!(!world.despawn(a));
        assert_eq!(world.alive_count(), 1);
        // Reusing the slot gives a new generation.
        let c = world.spawn();
        assert_eq!(c.index, a.index);
        assert_ne!(c.generation, a.generation);
        assert!(world.exists(c));
        assert!(!world.exists(a));
        assert_eq!(world.alive_count(), 2);
        assert_eq!(world.spawn_batch(0).len(), 0);
        let batch = world.spawn_batch(5);
        assert_eq!(batch.len(), 5);
        assert!(batch.iter().all(|e| world.exists(*e)));
        assert_eq!(world.alive_count(), 7);
    }

    #[test]
    fn stale_handles_never_access_reused_slots() {
        let mut world = EcsWorld::new();
        let old = world.spawn();
        assert!(world.insert(old, Pos(1.0, 2.0)));
        assert!(world.insert(old, Health(10)));
        assert!(world.despawn(old));
        let new = world.spawn();
        assert_eq!(new.index, old.index);
        assert!(
            !world.insert(old, Pos(9.0, 9.0)),
            "stale handle must not insert"
        );
        assert!(world.get::<Pos>(old).is_none());
        assert!(world.get_mut::<Pos>(old).is_none());
        assert!(!world.has::<Pos>(old));
        assert!(world.remove::<Pos>(old).is_none());
        assert!(
            world.get::<Pos>(new).is_none(),
            "despawn must clear old components"
        );
        assert!(world.get::<Health>(new).is_none());
        assert!(world.insert(new, Pos(3.0, 4.0)));
        assert_eq!(world.get::<Pos>(new), Some(&Pos(3.0, 4.0)));
        assert!(world.get::<Pos>(old).is_none());
        let mut visited = 0;
        world.for_each::<Pos>(|e, _| {
            assert_eq!(e, new);
            visited += 1;
        });
        assert_eq!(visited, 1);
    }

    #[test]
    fn components_insert_get_mut_remove() {
        let mut world = EcsWorld::new();
        let e = world.spawn();
        assert!(world.insert(e, Pos(1.0, 2.0)));
        assert!(world.has::<Pos>(e));
        assert!(!world.has::<Vel>(e));
        assert_eq!(world.get::<Pos>(e), Some(&Pos(1.0, 2.0)));
        // Replace.
        assert!(world.insert(e, Pos(5.0, 6.0)));
        assert_eq!(world.get::<Pos>(e), Some(&Pos(5.0, 6.0)));
        world.get_mut::<Pos>(e).unwrap().0 += 1.0;
        assert_eq!(world.get::<Pos>(e), Some(&Pos(6.0, 6.0)));
        // Remove last component and return it.
        assert_eq!(world.remove::<Pos>(e), Some(Pos(6.0, 6.0)));
        assert!(!world.has::<Pos>(e));
        assert!(world.get::<Pos>(e).is_none());
        assert_eq!(world.remove::<Pos>(e), None);
        assert!(world.exists(e));
        // Removing from a dead handle is safe.
        world.despawn(e);
        assert_eq!(world.remove::<Pos>(e), None);
        assert!(!world.insert(e, Pos(0.0, 0.0)));
    }

    #[test]
    fn resources_insert_read_write() {
        let mut world = EcsWorld::new();
        assert!(world.resource::<u32>().is_none());
        assert!(world.resource_mut::<u32>().is_none());
        assert_eq!(world.insert_resource(10u32), None);
        assert_eq!(world.resource::<u32>(), Some(&10));
        *world.resource_mut::<u32>().unwrap() += 5;
        assert_eq!(world.resource::<u32>(), Some(&15));
        assert_eq!(world.insert_resource(20u32), Some(15));
        assert_eq!(world.resource::<u32>(), Some(&20));
        // Different resource types are independent.
        world.insert_resource(String::from("hi"));
        assert_eq!(world.resource::<String>().map(String::as_str), Some("hi"));
    }

    #[test]
    fn queries_visit_exact_matches_for_one_two_three_components() {
        let mut world = EcsWorld::new();
        let a = world.spawn();
        let b = world.spawn();
        let c = world.spawn();
        let d = world.spawn();
        world.insert(a, Pos(0.0, 0.0));
        world.insert(a, Vel(1.0, 0.0));
        world.insert(a, Health(100));
        world.insert(b, Pos(1.0, 1.0));
        world.insert(b, Vel(0.0, 1.0));
        world.insert(c, Pos(2.0, 2.0));
        world.insert(c, Health(50));
        world.insert(d, Tag);

        let mut pos_entities = Vec::new();
        world.for_each::<Pos>(|e, p| {
            pos_entities.push(e);
            let _ = p;
        });
        assert_eq!(pos_entities, vec![a, b, c]);

        let mut pair = Vec::new();
        world.for_each2::<Pos, Vel>(|e, p, v| {
            pair.push((e, p.0 + v.0));
        });
        pair.sort_by_key(|(e, _)| *e);
        assert_eq!(pair.len(), 2);
        assert!(pair.iter().any(|(e, _)| *e == a));
        assert!(pair.iter().any(|(e, _)| *e == b));

        let mut triple = Vec::new();
        world.for_each3::<Pos, Vel, Health>(|e, _, _, h| {
            triple.push((e, h.0));
        });
        assert_eq!(triple, vec![(a, 100)]);

        let mut tag_count = 0;
        world.for_each::<Tag>(|e, _| {
            assert_eq!(e, d);
            tag_count += 1;
        });
        assert_eq!(tag_count, 1);

        let mut none = 0;
        world.for_each::<bool>(|_, _| none += 1);
        assert_eq!(none, 0, "missing component type visits nothing");
    }

    #[test]
    fn queries_mutate_each_matching_entity_once() {
        let mut world = EcsWorld::new();
        let a = world.spawn();
        let b = world.spawn();
        let c = world.spawn();
        world.insert(a, Pos(0.0, 0.0));
        world.insert(a, Vel(1.0, 2.0));
        world.insert(b, Pos(10.0, 10.0));
        world.insert(b, Vel(-1.0, 0.5));
        world.insert(c, Vel(5.0, 5.0));
        world.insert(a, Health(10));
        world.insert(b, Health(20));

        let mut count = 0;
        world.for_each_mut::<Pos>(|_, p| {
            p.0 += 1.0;
            count += 1;
        });
        assert_eq!(count, 2);
        assert_eq!(world.get::<Pos>(a), Some(&Pos(1.0, 0.0)));
        assert_eq!(world.get::<Pos>(b), Some(&Pos(11.0, 10.0)));

        let mut moved = Vec::new();
        world.for_each2_mut::<Pos, Vel>(|e, p, v| {
            p.0 += v.0;
            p.1 += v.1;
            moved.push(e);
        });
        moved.sort();
        assert_eq!(moved.len(), 2);
        assert!(!moved.contains(&c));
        assert_eq!(world.get::<Pos>(a), Some(&Pos(2.0, 2.0)));
        assert_eq!(world.get::<Pos>(b), Some(&Pos(10.0, 10.5)));
        // Component types absent from the world are not created as a side effect of a query.
        assert!(world.get::<Vel>(c).is_some());

        // Three-component mutable query.
        let mut total = 0;
        world.for_each3_mut::<Pos, Vel, Health>(|_, p, v, h| {
            p.0 += h.0 as f32;
            v.0 *= 2.0;
            h.0 -= 1;
            total += 1;
        });
        assert_eq!(total, 2);
        assert_eq!(world.get::<Pos>(a), Some(&Pos(12.0, 2.0)));
        assert_eq!(world.get::<Vel>(a), Some(&Vel(2.0, 2.0)));
        assert_eq!(world.get::<Health>(a), Some(&Health(9)));
        assert_eq!(world.get::<Pos>(b), Some(&Pos(30.0, 10.5)));
        assert_eq!(world.get::<Vel>(b), Some(&Vel(-2.0, 0.5)));
        assert_eq!(world.get::<Health>(b), Some(&Health(19)));

        // Aliasing the same type for two mutable queries is a safe no-op.
        let mut same = 0;
        world.for_each2_mut::<Pos, Pos>(|_, _, _| same += 1);
        assert_eq!(same, 0);
        world.for_each3_mut::<Pos, Pos, Pos>(|_, _, _, _| same += 1);
        assert_eq!(same, 0);
        assert_eq!(world.get::<Pos>(a), Some(&Pos(12.0, 2.0)));
    }

    #[test]
    fn systems_run_in_order_and_share_resources() {
        let mut world = EcsWorld::new();
        let e = world.spawn();
        world.insert(e, Pos(0.0, 0.0));
        world.insert(e, Vel(2.0, 3.0));
        world.insert_resource(0u32);

        world.add_system(STAGE_UPDATE, |w| {
            let mut order = w
                .resource::<Vec<&'static str>>()
                .map(|v| v.clone())
                .unwrap_or_default();
            order.push("first");
            w.insert_resource(order);
            w.for_each2_mut::<Pos, Vel>(|_, p, v| {
                p.0 += v.0;
                p.1 += v.1;
            });
        });
        world.add_named_system(STAGE_UPDATE, "counter", |w| {
            let n = *w.resource::<u32>().unwrap_or(&0);
            w.insert_resource(n + 1);
            let mut order = w
                .resource::<Vec<&'static str>>()
                .cloned()
                .unwrap_or_default();
            order.push("second");
            w.insert_resource(order);
        });
        world.add_system(STAGE_LATE_UPDATE, |w| {
            let mut order = w
                .resource::<Vec<&'static str>>()
                .cloned()
                .unwrap_or_default();
            order.push("late");
            w.insert_resource(order);
            let spawned = w.spawn();
            w.insert(spawned, Tag);
        });
        assert_eq!(world.system_count(), 3);

        world.run_systems();
        assert_eq!(
            world.resource::<Vec<&'static str>>().cloned(),
            Some(vec!["first", "second", "late"])
        );
        assert_eq!(world.resource::<u32>().copied(), Some(1));
        assert_eq!(world.get::<Pos>(e), Some(&Pos(2.0, 3.0)));
        let tags = {
            let mut v = 0;
            world.for_each::<Tag>(|_, _| v += 1);
            v
        };
        assert_eq!(tags, 1);

        // Stage filtering runs only matching systems.
        world.run_stage(STAGE_UPDATE);
        assert_eq!(world.resource::<u32>().copied(), Some(2));
        assert_eq!(world.get::<Pos>(e), Some(&Pos(4.0, 6.0)));
        assert_eq!(
            world.resource::<Vec<&'static str>>().cloned(),
            Some(vec!["first", "second", "late", "first", "second"])
        );

        let names = world.system_names();
        assert_eq!(names.len(), 3);
        assert_eq!(names[1], ("counter", STAGE_UPDATE));
    }

    #[test]
    fn despawn_during_iteration_style_systems_and_clear() {
        let mut world = EcsWorld::new();
        let entities: Vec<_> = world.spawn_batch(4);
        for &e in &entities {
            world.insert(e, Health(1));
        }
        // A system can spawn and despawn through &mut EcsWorld.
        world.add_system(STAGE_UPDATE, |w| {
            let dead: Vec<EcsEntity> = {
                let mut v = Vec::new();
                w.for_each::<Health>(|e, _| v.push(e));
                v
            };
            for e in dead {
                w.despawn(e);
            }
        });
        world.run_systems();
        assert_eq!(world.alive_count(), 0);
        let mut remaining = 0;
        world.for_each::<Health>(|_, _| remaining += 1);
        assert_eq!(remaining, 0);

        let e = world.spawn();
        world.insert(e, Pos(1.0, 1.0));
        world.clear();
        assert_eq!(world.alive_count(), 0);
        assert_eq!(world.system_count(), 0);
        assert!(world.get::<Pos>(e).is_none());
        let fresh = world.spawn();
        assert!(!world.has::<Pos>(fresh));
    }
}
