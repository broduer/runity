use serde::{Deserialize, Serialize};

use crate::ai::navmesh::{scene_geometry_signature, NavMesh, NavMeshBakeSettings};
use crate::core::Scene;
use crate::math::Vec3;

use super::finite_or;

/// A navigable area component holding a grid navigation mesh.
///
/// By default the component uses the supplied [`NavMesh`] as-is. Set [`Self::auto_bake`] to
/// rebuild the grid from active scene geometry whenever that geometry changes (see
/// [`NavMesh::bake_from_scene`]); call [`NavMeshSurface::bake_from_scene`] for an immediate
/// manual rebuild.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NavMeshSurface {
    /// Walkable grid copied and carved by [`step_ai`](crate::ai::step_ai) each frame. When
    /// [`Self::auto_bake`] is true this is replaced by the result of scene baking.
    pub navmesh: NavMesh,
    /// When false, this surface is ignored when [`step_ai`](crate::ai::step_ai) chooses the active surface.
    pub enabled: bool,
    /// When true, [`step_ai`](crate::ai::step_ai) bakes [`Self::navmesh`] from active scene
    /// geometry whenever the geometry signature changes (including the first step). Defaults
    /// to `false`, which keeps the supplied navmesh unchanged.
    #[serde(default)]
    pub auto_bake: bool,
    /// Settings used by auto-baking and [`NavMeshSurface::bake_from_scene`].
    #[serde(default)]
    pub bake_settings: NavMeshBakeSettings,
    #[serde(skip)]
    pub(super) baked_signature: Option<u64>,
}

impl Default for NavMeshSurface {
    fn default() -> Self {
        Self {
            navmesh: NavMesh::new(Vec3::ZERO, 1.0, 16, 16),
            enabled: true,
            auto_bake: false,
            bake_settings: NavMeshBakeSettings::default(),
            baked_signature: None,
        }
    }
}

impl NavMeshSurface {
    /// Creates an enabled surface component wrapping `navmesh`, with auto-bake disabled.
    pub fn new(navmesh: NavMesh) -> Self {
        Self {
            navmesh,
            enabled: true,
            auto_bake: false,
            bake_settings: NavMeshBakeSettings::default(),
            baked_signature: None,
        }
    }

    /// Enables or disables automatic baking when [`step_ai`](crate::ai::step_ai) runs and
    /// returns the modified surface. Enabling also clears the cached bake signature so the
    /// next step bakes once even if the scene did not change.
    pub fn with_auto_bake(mut self, auto_bake: bool) -> Self {
        self.auto_bake = auto_bake;
        self.baked_signature = None;
        self
    }

    /// Sets the settings used for automatic and manual scene baking and returns the surface.
    pub fn with_bake_settings(mut self, bake_settings: NavMeshBakeSettings) -> Self {
        self.bake_settings = bake_settings;
        self.baked_signature = None;
        self
    }

    /// Rebuilds [`Self::navmesh`] immediately from active scene geometry using
    /// [`Self::bake_settings`]. Returns `true` when the bake found geometry and produced a
    /// non-empty grid; the cached signature is updated so the next auto-bake step does not
    /// repeat unchanged work.
    pub fn bake_from_scene(&mut self, scene: &Scene) -> bool {
        let cfg = self.bake_settings;
        self.navmesh = NavMesh::bake_from_scene(
            scene,
            cfg.cell_size,
            cfg.agent_radius,
            cfg.max_slope_deg,
            cfg.climb,
        );
        self.baked_signature = Some(scene_geometry_signature(scene));
        self.navmesh.width > 0 && self.navmesh.depth > 0
    }
}

crate::impl_component!(NavMeshSurface, "NavMeshSurface");

/// Shape of a navigation obstacle used when carving the grid at runtime.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum NavMeshObstacleShape {
    /// Box footprint in the XZ plane with a vertical extent. The object's yaw and world scale
    /// are applied to the `x`/`z` footprint, and `size.y` scaled by object Y scale defines the
    /// vertical range centered on the object's position.
    Box {
        /// Full box extents in world units.
        size: Vec3,
    },
    /// Capsule footprint around the object's position. The circular footprint uses `radius`
    /// and the larger of the object's X/Z scale. The total capsule height (scaled by object Y
    /// scale, at least twice the radius) is centered on the object's position: the footprint
    /// uses the full radius along the cylindrical section and narrows through the rounded caps,
    /// so stacked navigation layers are carved only where the capsule actually intersects them.
    Capsule {
        /// Radius of the circular footprint in world units.
        radius: f32,
        /// Total capsule height in world units.
        height: f32,
    },
}

impl Default for NavMeshObstacleShape {
    fn default() -> Self {
        NavMeshObstacleShape::Box { size: Vec3::ONE }
    }
}

/// Carves blocked cells out of the active navigation surface while moving or rotating.
///
/// [`step_ai`](crate::ai::step_ai) honors the object's world position, rotation and scale:
/// box footprints are tested as oriented rectangles in XZ (using the horizontal projection of
/// the rotated local extents) and capsule footprints scale their radius by the larger of X/Z
/// scale. Carving is height-aware: only navigation layers inside the box's or capsule's vertical
/// extent are removed, so an obstacle on the ground leaves an overhead deck walkable and an
/// overhead obstacle leaves the ground walkable.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NavMeshObstacle {
    /// Footprint used to mark navigation cells as blocked.
    pub shape: NavMeshObstacleShape,
    /// When true, the obstacle carves blocked cells out of the surface; when false it has
    /// no effect.
    pub carving: bool,
    /// When false, the obstacle does not carve the navigation mesh.
    pub enabled: bool,
}

impl Default for NavMeshObstacle {
    fn default() -> Self {
        Self {
            shape: NavMeshObstacleShape::default(),
            carving: true,
            enabled: true,
        }
    }
}

impl NavMeshObstacle {
    /// Creates a carving box obstacle with the given full extents.
    pub fn box_obstacle(size: Vec3) -> Self {
        Self {
            shape: NavMeshObstacleShape::Box { size },
            ..Self::default()
        }
    }

    /// Creates a carving capsule obstacle from `radius` and `height`; absolute values are
    /// stored.
    pub fn capsule(radius: f32, height: f32) -> Self {
        Self {
            shape: NavMeshObstacleShape::Capsule {
                radius: radius.abs(),
                height: height.abs(),
            },
            ..Self::default()
        }
    }

    /// Builder method that enables or disables carving.
    pub fn with_carving(mut self, carving: bool) -> Self {
        self.carving = carving;
        self
    }
}

crate::impl_component!(NavMeshObstacle, "NavMeshObstacle");

/// A shortcut edge connecting two world positions across non-walkable space.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OffMeshLink {
    /// World position where the shortcut starts.
    pub start: Vec3,
    /// World position where the shortcut ends.
    pub end: Vec3,
    /// When true, the shortcut can also be traversed from `end` to `start`.
    pub bidirectional: bool,
    /// Extra traversal cost; non-positive or non-finite values use straight-line distance.
    pub cost: f32,
    /// When false, the link is ignored by [`step_ai`](crate::ai::step_ai).
    pub enabled: bool,
    /// Activation flag; the link is usable only while both `enabled` and `activated` are
    /// true.
    pub activated: bool,
}

impl OffMeshLink {
    /// Creates an enabled, activated, bidirectional link with default cost (straight-line
    /// distance).
    pub fn new(start: Vec3, end: Vec3) -> Self {
        Self {
            start,
            end,
            bidirectional: true,
            cost: 0.0,
            enabled: true,
            activated: true,
        }
    }

    /// Builder method that sets whether the link can be traversed in both directions.
    pub fn with_bidirectional(mut self, bidirectional: bool) -> Self {
        self.bidirectional = bidirectional;
        self
    }

    /// Builder method that sets the traversal cost; non-positive values use straight-line
    /// distance.
    pub fn with_cost(mut self, cost: f32) -> Self {
        self.cost = cost;
        self
    }

    /// Builder method that sets the activation flag.
    pub fn with_activated(mut self, activated: bool) -> Self {
        self.activated = activated;
        self
    }
}

crate::impl_component!(OffMeshLink, "OffMeshLink");

/// A navigation agent that follows paths over the active [`NavMeshSurface`].
///
/// Set a destination with [`NavMeshAgent::set_destination`] and call [`step_ai`](crate::ai::step_ai) each frame.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NavMeshAgent {
    /// Maximum movement speed in world units per second.
    pub speed: f32,
    /// Acceleration toward the desired velocity (units/s^2). Zero or negative means instant.
    pub acceleration: f32,
    /// Rotation speed in degrees per second. Zero keeps the current rotation.
    pub angular_speed: f32,
    /// Distance from the destination at which the agent stops.
    pub stopping_distance: f32,
    /// Agent clearance radius in world units. During [`step_ai`](crate::ai::step_ai) the
    /// effective pathfinding clearance is the larger of this value and the navigation mesh's
    /// `agent_radius`, so agents can request wider clearance than the surface default.
    pub radius: f32,
    /// Agent height in world units. Pathfinding only uses navigation layers whose overhead
    /// headroom is at least this height, so tall agents avoid low overhangs and short agents can
    /// pass beneath them. Non-finite or non-positive values disable the headroom filter.
    pub height: f32,
    /// Recompute the path when obstacles change or appear.
    pub avoid_obstacles: bool,
    /// When false, the agent stops moving and its velocity is cleared each step.
    pub enabled: bool,
    /// Current destination, if any.
    pub destination: Option<Vec3>,
    /// Current world-space velocity (zero when stopped).
    pub velocity: Vec3,
    /// Current yaw in degrees around +Y.
    pub rotation: f32,
    #[serde(skip)]
    pub(super) path: Vec<Vec3>,
    #[serde(skip)]
    pub(super) path_index: usize,
    #[serde(skip)]
    pub(super) pending_destination: Option<Vec3>,
    #[serde(skip)]
    pub(super) arrived: bool,
    #[serde(skip)]
    pub(super) remaining: f32,
    #[serde(skip)]
    pub(super) last_obstacle_signature: u64,
}

impl Default for NavMeshAgent {
    fn default() -> Self {
        Self {
            speed: 3.5,
            acceleration: 30.0,
            angular_speed: 360.0,
            stopping_distance: 0.1,
            radius: 0.5,
            height: 2.0,
            avoid_obstacles: true,
            enabled: true,
            destination: None,
            velocity: Vec3::ZERO,
            rotation: 0.0,
            path: Vec::new(),
            path_index: 0,
            pending_destination: None,
            arrived: false,
            remaining: 0.0,
            last_obstacle_signature: 0,
        }
    }
}

impl NavMeshAgent {
    /// Creates an enabled agent with the given maximum speed; negative or non-finite values
    /// become zero.
    pub fn new(speed: f32) -> Self {
        Self {
            speed: finite_or(speed, 0.0).max(0.0),
            ..Self::default()
        }
    }

    /// Builder method that sets the stop distance; negative or non-finite values become
    /// zero.
    pub fn with_stopping_distance(mut self, stopping_distance: f32) -> Self {
        self.stopping_distance = finite_or(stopping_distance, 0.0).max(0.0);
        self
    }

    /// Builder method that sets acceleration in units/s². Negative or non-finite values
    /// become zero, which makes the agent change velocity instantly.
    pub fn with_acceleration(mut self, acceleration: f32) -> Self {
        self.acceleration = finite_or(acceleration, 0.0).max(0.0);
        self
    }

    /// Requests a new destination. The path is computed by the next [`step_ai`](crate::ai::step_ai) call.
    pub fn set_destination(&mut self, destination: Vec3) {
        if !destination.is_finite() {
            return;
        }
        self.destination = Some(destination);
        self.pending_destination = Some(destination);
        self.path.clear();
        self.path_index = 0;
        self.arrived = false;
        self.remaining = 0.0;
        self.velocity = Vec3::ZERO;
    }

    /// Stops and clears the current path and destination.
    pub fn reset_path(&mut self) {
        self.destination = None;
        self.pending_destination = None;
        self.path.clear();
        self.path_index = 0;
        self.arrived = false;
        self.remaining = 0.0;
        self.velocity = Vec3::ZERO;
    }

    /// True when the agent has no destination or has reached it.
    pub fn is_path_complete(&self) -> bool {
        self.destination.is_none() || self.arrived
    }

    /// Remaining path length in world units, updated by [`step_ai`](crate::ai::step_ai).
    pub fn remaining_distance(&self) -> f32 {
        self.remaining
    }

    /// Current velocity (same as the public `velocity` field).
    pub fn velocity(&self) -> Vec3 {
        self.velocity
    }

    /// Current yaw in degrees (same as the public `rotation` field).
    pub fn rotation(&self) -> f32 {
        self.rotation
    }

    /// Read-only access to the current computed path.
    pub fn path(&self) -> &[Vec3] {
        &self.path
    }
}

crate::impl_component!(NavMeshAgent, "NavMeshAgent");
