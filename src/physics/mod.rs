//! 3D and 2D physics: rigid bodies, colliders, triggers, impulses, joints, raycasts and character movement.

mod broadphase;
mod character;
mod collision;
mod components;
mod joints;
mod physics2d;
mod raycast;
mod world;

pub use character::{character_move, CharacterController, CharacterMoveResult};
pub use collision::Contact;
pub use components::{
    Collider, ColliderShape, Joint, JointKind, PhysicsSettings, Rigidbody, RigidbodyConstraints,
};
pub use joints::JointData;
pub use physics2d::{
    overlap_circle_2d, raycast_2d, raycast_all_2d, step_physics2d, BodyType2D, Collider2D,
    Collider2DShape, Collision2D, Physics2DEvents, Physics2DRuntime, Physics2DSettings,
    RaycastHit2D, Rigidbody2D, RigidbodyConstraints2D,
};
pub use raycast::{overlap_sphere, raycast, raycast_all, sphere_cast, RaycastHit};
pub use world::{step_physics, ColliderPair, Collision, PhysicsEvents, PhysicsRuntime};
