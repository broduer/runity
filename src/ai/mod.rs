//! Artificial intelligence: layered height-aware grid navmesh pathfinding and scene-geometry
//! baking, navigation agents and obstacles with height/clearance handling, off-mesh links,
//! behavior trees, steering helpers and perception queries.

mod agent;
pub mod behavior;
pub mod navmesh;

pub use agent::{
    step_ai, NavMeshAgent, NavMeshObstacle, NavMeshObstacleShape, NavMeshSurface, OffMeshLink,
};
pub use behavior::{
    arrive, can_see, can_see_from, flee, seek, separate, wander, AiAction, AiCondition, AiValue,
    BehaviorNode, BehaviorStatus, BehaviorTree, Blackboard,
};
pub use navmesh::{NavLayer, NavLink, NavMesh, NavMeshBakeSettings};
