//! GameObjects hold an inline Transform and a list of type-erased components.

use serde::{Deserialize, Serialize};

use super::{Component, Entity, Transform};

/// An entity's identity, transform and type-erased component list.
///
/// The transform is stored inline; use the owning scene for world-space transforms and
/// parent/child hierarchy.
#[derive(Clone, Serialize, Deserialize)]
pub struct GameObject {
    /// Unique entity identifier that owns this object.
    pub id: Entity,
    /// Display name of the object.
    pub name: String,
    /// Tag string used for grouping and lookup; defaults to `"Untagged"`.
    pub tag: String,
    /// Layer index used for grouping and filtering; defaults to `0`.
    pub layer: i32,
    /// Whether the object itself is active; an inactive parent also deactivates it in the scene.
    pub active_self: bool,
    /// Local transform of the object (position, rotation and scale).
    pub transform: Transform,
    /// Type-erased components attached to the object, in insertion order.
    pub components: Vec<Box<dyn Component>>,
}

impl std::fmt::Debug for GameObject {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let names: Vec<&'static str> = self.components.iter().map(|c| c.type_name()).collect();
        f.debug_struct("GameObject")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("tag", &self.tag)
            .field("layer", &self.layer)
            .field("active_self", &self.active_self)
            .field("transform", &self.transform)
            .field("components", &names)
            .finish()
    }
}

impl GameObject {
    /// Creates an object with the given id and name, default tag `"Untagged"`, layer `0`,
    /// active state, identity transform and no components.
    pub fn new(id: Entity, name: impl Into<String>) -> Self {
        Self {
            id,
            name: name.into(),
            tag: "Untagged".to_string(),
            layer: 0,
            active_self: true,
            transform: Transform::default(),
            components: Vec::new(),
        }
    }

    /// Adds a component and returns a mutable reference to it.
    pub fn add<T: Component>(&mut self, component: T) -> &mut T {
        self.components.push(Box::new(component));
        let last = self
            .components
            .last_mut()
            .expect("component was just pushed");
        last.as_any_mut()
            .downcast_mut::<T>()
            .expect("newly added component has the requested type")
    }

    /// Returns the first component of type `T`, if present.
    pub fn get<T: Component>(&self) -> Option<&T> {
        self.components
            .iter()
            .find_map(|c| c.as_any().downcast_ref::<T>())
    }

    /// Returns a mutable reference to the first component of type `T`, if present.
    pub fn get_mut<T: Component>(&mut self) -> Option<&mut T> {
        self.components
            .iter_mut()
            .find_map(|c| c.as_any_mut().downcast_mut::<T>())
    }

    /// True when at least one component of type `T` is attached.
    pub fn has<T: Component>(&self) -> bool {
        self.components.iter().any(|c| c.as_any().is::<T>())
    }

    /// Number of attached components of type `T`.
    pub fn count<T: Component>(&self) -> usize {
        self.components
            .iter()
            .filter(|c| c.as_any().is::<T>())
            .count()
    }

    /// Iterates over all components of type `T` (a GameObject can have several).
    pub fn all<T: Component>(&self) -> impl Iterator<Item = &T> + '_ {
        self.components
            .iter()
            .filter_map(|c| c.as_any().downcast_ref::<T>())
    }

    /// Iterates mutably over all components of type `T` (a GameObject can have several).
    pub fn all_mut<T: Component>(&mut self) -> impl Iterator<Item = &mut T> + '_ {
        self.components
            .iter_mut()
            .filter_map(|c| c.as_any_mut().downcast_mut::<T>())
    }

    /// Removes the first component of type `T`.
    pub fn remove<T: Component>(&mut self) -> Option<T> {
        let index = self.components.iter().position(|c| c.as_any().is::<T>())?;
        let boxed = self.components.remove(index);
        boxed.into_any().downcast::<T>().ok().map(|b| *b)
    }

    /// Removes every component of type `T`.
    pub fn remove_all<T: Component>(&mut self) -> Vec<T> {
        let mut kept: Vec<Box<dyn Component>> = Vec::with_capacity(self.components.len());
        let mut removed = Vec::new();
        for c in self.components.drain(..) {
            if c.as_any().is::<T>() {
                if let Ok(t) = c.into_any().downcast::<T>() {
                    removed.push(*t);
                }
            } else {
                kept.push(c);
            }
        }
        self.components = kept;
        removed
    }

    /// Replaces the first component of type `T`, or adds it when absent.
    pub fn set<T: Component>(&mut self, component: T) -> Option<T> {
        if let Some(slot) = self.components.iter_mut().find(|c| c.as_any().is::<T>()) {
            let old = std::mem::replace(slot, Box::new(component));
            old.into_any().downcast::<T>().ok().map(|b| *b)
        } else {
            self.components.push(Box::new(component));
            None
        }
    }

    /// Type names of all attached components, in insertion order.
    pub fn component_names(&self) -> Vec<&'static str> {
        self.components.iter().map(|c| c.type_name()).collect()
    }

    /// Deep-clones the object, including every component via [`Component::clone_box`].
    pub fn clone_boxed(&self) -> Self {
        let mut copy = self.clone();
        copy.components = self.components.iter().map(|c| c.clone_box()).collect();
        copy
    }
}

impl Clone for Box<dyn Component> {
    fn clone(&self) -> Self {
        self.clone_box()
    }
}

/// Free-function component accessors, useful when only a `&GameObject` is at hand.
pub fn component_ref<T: Component>(go: &GameObject) -> Option<&T> {
    go.get::<T>()
}

/// Returns a mutable reference to the first `T` component of `go`, if present.
pub fn component_ref_mut<T: Component>(go: &mut GameObject) -> Option<&mut T> {
    go.get_mut::<T>()
}
