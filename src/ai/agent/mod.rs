//! Navigation components and per-frame agent movement.
//!
//! Attach a [`NavMeshSurface`] to one active GameObject to define the walkable grid (either
//! supplied directly or auto-baked from scene geometry), then attach [`NavMeshAgent`] to
//! agents. [`step_ai`] moves every active agent along its path, respects per-agent clearance,
//! [`NavMeshObstacle`] components and uses [`OffMeshLink`] shortcuts.

mod components;
mod step;
#[cfg(test)]
mod tests;

pub use components::{
    NavMeshAgent, NavMeshObstacle, NavMeshObstacleShape, NavMeshSurface, OffMeshLink,
};
pub use step::step_ai;

fn finite_or(v: f32, fallback: f32) -> f32 {
    if v.is_finite() {
        v
    } else {
        fallback
    }
}
