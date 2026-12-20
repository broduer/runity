//! The `Component` trait and the macro that wires built-in components into serde.

use std::any::Any;
use std::collections::HashMap;

use super::Entity;

/// A component attached to a `GameObject`.
///
/// Built-in components use [`impl_component!`](crate::impl_component), which implements
/// typetag registration, downcasting and cloning. Components that store entity references
/// implement this trait manually so they can override `remap_entities` for prefab
/// instantiation.
#[typetag::serde(tag = "type")]
pub trait Component: Any + Send {
    /// Returns this component as `&dyn Any` for downcasting to its concrete type.
    fn as_any(&self) -> &dyn Any;
    /// Returns this component as `&mut dyn Any` for mutable downcasting.
    fn as_any_mut(&mut self) -> &mut dyn Any;
    /// Consumes the boxed component and returns it as a boxed `dyn Any`.
    fn into_any(self: Box<Self>) -> Box<dyn Any>;
    /// Returns a boxed clone of this component.
    fn clone_box(&self) -> Box<dyn Component>;
    /// Serialized component type name (for example `"Camera"`).
    fn type_name(&self) -> &'static str;
    /// Rewrites entity references when a prefab is instantiated. The default does nothing.
    fn remap_entities(&mut self, _map: &HashMap<Entity, Entity>) {}
}

/// Implements [`Component`] for a serializable, cloneable type.
///
/// ```ignore
/// #[derive(Clone, Debug, Serialize, Deserialize)]
/// struct Spinner { pub speed: f32 }
/// runity::impl_component!(Spinner, "Spinner");
/// ```
#[macro_export]
macro_rules! impl_component {
    ($ty:ty, $name:literal) => {
        #[::typetag::serde(name = $name)]
        impl $crate::core::Component for $ty {
            fn as_any(&self) -> &dyn ::std::any::Any {
                self
            }
            fn as_any_mut(&mut self) -> &mut dyn ::std::any::Any {
                self
            }
            fn into_any(self: ::std::boxed::Box<Self>) -> ::std::boxed::Box<dyn ::std::any::Any> {
                self
            }
            fn clone_box(&self) -> ::std::boxed::Box<dyn $crate::core::Component> {
                ::std::boxed::Box::new(::std::clone::Clone::clone(self))
            }
            fn type_name(&self) -> &'static str {
                $name
            }
        }
    };
}
