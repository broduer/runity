//! 2D rigid body physics (XY plane) with circles, oriented boxes, triggers and raycasts.

mod components;
mod geometry;
mod query;
mod step;
mod types;

pub use components::{
    BodyType2D, Collider2D, Collider2DShape, Rigidbody2D, RigidbodyConstraints2D,
};
pub use query::{overlap_circle_2d, raycast_2d, raycast_all_2d, RaycastHit2D};
pub use step::step_physics2d;
pub use types::{Collision2D, Physics2DEvents, Physics2DRuntime, Physics2DSettings};
