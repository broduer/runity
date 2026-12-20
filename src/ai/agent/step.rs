use crate::ai::navmesh::{scene_geometry_signature, NavLink, NavMesh};
use crate::core::{Entity, Scene};
use crate::math::{Quat, Vec2, Vec3};

use super::components::{
    NavMeshAgent, NavMeshObstacle, NavMeshObstacleShape, NavMeshSurface, OffMeshLink,
};
use super::finite_or;

pub(super) fn horizontal_dist(a: Vec3, b: Vec3) -> f32 {
    Vec2::new(a.x - b.x, a.z - b.z).magnitude()
}

fn move_angle_towards(current: f32, target: f32, max_delta: f32) -> f32 {
    let mut delta = (target - current + 180.0).rem_euclid(360.0) - 180.0;
    if delta.abs() <= max_delta {
        return target;
    }
    if delta.is_nan() {
        delta = 0.0;
    }
    current + delta.signum() * max_delta
}

fn fnv_mix(hash: &mut u64, value: u64) {
    *hash ^= value;
    *hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
}

type ObstacleEntry = (Vec3, Quat, Vec3, NavMeshObstacleShape);

fn obstacle_signature(obstacles: &[ObstacleEntry]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    fnv_mix(&mut hash, obstacles.len() as u64);
    for (pos, rotation, scale, shape) in obstacles {
        for v in [pos.x, pos.y, pos.z] {
            fnv_mix(&mut hash, finite_or(v, 0.0).to_bits() as u64);
        }
        for v in [rotation.x, rotation.y, rotation.z, rotation.w] {
            fnv_mix(&mut hash, finite_or(v, 0.0).to_bits() as u64);
        }
        for v in [scale.x, scale.y, scale.z] {
            fnv_mix(&mut hash, finite_or(v, 0.0).to_bits() as u64);
        }
        match shape {
            NavMeshObstacleShape::Box { size } => {
                fnv_mix(&mut hash, 1);
                for v in [size.x, size.y, size.z] {
                    fnv_mix(&mut hash, finite_or(v, 0.0).to_bits() as u64);
                }
            }
            NavMeshObstacleShape::Capsule { radius, height } => {
                fnv_mix(&mut hash, 2);
                fnv_mix(&mut hash, finite_or(*radius, 0.0).to_bits() as u64);
                fnv_mix(&mut hash, finite_or(*height, 0.0).to_bits() as u64);
            }
        }
    }
    hash
}

fn carve_obstacles(base: &NavMesh, obstacles: &[ObstacleEntry]) -> NavMesh {
    let mut mesh = base.clone();
    if obstacles.is_empty() || mesh.width == 0 || mesh.depth == 0 {
        return mesh;
    }
    mesh.normalize_layers();
    let cs = if mesh.cell_size.is_finite() && mesh.cell_size > 1e-4 {
        mesh.cell_size
    } else {
        1.0
    };
    for (pos, rotation, scale, shape) in obstacles {
        if !pos.is_finite() {
            continue;
        }
        let rot = if rotation.is_finite() {
            rotation.normalized()
        } else {
            Quat::IDENTITY
        };
        let inv_rot = rot.inverse();
        let sx = finite_or(scale.x, 1.0).abs().max(1e-4);
        let sy = finite_or(scale.y, 1.0).abs().max(1e-4);
        let sz = finite_or(scale.z, 1.0).abs().max(1e-4);
        for z in 0..mesh.depth as i32 {
            for x in 0..mesh.width as i32 {
                let cx = mesh.origin.x + (x as f32 + 0.5) * cs;
                let cz = mesh.origin.z + (z as f32 + 0.5) * cs;
                let dx = cx - pos.x;
                let dz = cz - pos.z;
                let blocked = |height: f32| match shape {
                    NavMeshObstacleShape::Box { size } => {
                        let local = inv_rot * Vec3::new(dx, 0.0, dz);
                        let hx = finite_or(size.x, 0.0).abs() * 0.5 * sx;
                        let hz = finite_or(size.z, 0.0).abs() * 0.5 * sz;
                        let hy = finite_or(size.y, 0.0).abs() * 0.5 * sy;
                        local.x.abs() <= hx + 1e-4
                            && local.z.abs() <= hz + 1e-4
                            && height >= pos.y - hy - 1e-4
                            && height <= pos.y + hy + 1e-4
                    }
                    NavMeshObstacleShape::Capsule {
                        radius,
                        height: cap,
                    } => {
                        let r = finite_or(*radius, 0.0).abs() * sx.max(sz);
                        let total = (finite_or(*cap, 0.0).abs() * sy).max(r * 2.0);
                        let half_h = total * 0.5;
                        let dy = height - pos.y;
                        if dy.abs() > half_h + 1e-4 {
                            return false;
                        }
                        let cap_half = (half_h - r).max(0.0);
                        let cap_dy = if dy.abs() <= cap_half {
                            0.0
                        } else {
                            dy.abs() - cap_half
                        };
                        let radius_here = (r * r - cap_dy * cap_dy).max(0.0).sqrt();
                        dx * dx + dz * dz <= radius_here * radius_here + 1e-6
                    }
                };
                mesh.retain_cell_layers(x, z, |layer| !blocked(layer.height));
            }
        }
    }
    mesh
}

/// Steps all active navigation agents by `dt` seconds.
///
/// The first active, enabled [`NavMeshSurface`] defines the navigation grid. Surfaces with
/// `auto_bake` rebuild their layered grid from active scene geometry when the geometry signature
/// changes (including the first step). Active enabled [`NavMeshObstacle`] components with
/// carving enabled block only the surface layers that intersect their vertical extent (using
/// their world position, rotation and scale), and active [`OffMeshLink`] components add
/// shortcut edges. Each agent's pathfinding clearance is the larger of its
/// [`NavMeshAgent::radius`] and the surface's `agent_radius`, and it only uses layers whose
/// vertical headroom fits [`NavMeshAgent::height`]. Invalid or negative `dt` performs no
/// movement (new destinations are still resolved to paths).
pub fn step_ai(scene: &mut Scene, dt: f32) {
    let dt = if dt.is_finite() && dt > 0.0 { dt } else { 0.0 };

    // Locate the navigation surface (first active, enabled surface in hierarchy order).
    let mut surface: Option<(Entity, NavMeshSurface)> = None;
    scene.walk(|entity, obj| {
        if surface.is_some() || !scene.is_active(entity) {
            return;
        }
        if let Some(s) = obj.get::<NavMeshSurface>() {
            if s.enabled {
                surface = Some((entity, s.clone()));
            }
        }
    });
    let Some((surface_entity, mut surface)) = surface else {
        return;
    };
    let mut surface_geometry_sig = 0u64;
    if surface.auto_bake {
        let signature = scene_geometry_signature(scene);
        surface_geometry_sig = signature;
        if surface.baked_signature != Some(signature) {
            let cfg = surface.bake_settings;
            surface.navmesh = NavMesh::bake_from_scene(
                scene,
                cfg.cell_size,
                cfg.agent_radius,
                cfg.max_slope_deg,
                cfg.climb,
            );
            surface.baked_signature = Some(signature);
            if let Some(obj) = scene.get_mut(surface_entity) {
                if let Some(slot) = obj.get_mut::<NavMeshSurface>() {
                    slot.navmesh = surface.navmesh.clone();
                    slot.baked_signature = Some(signature);
                }
            }
        }
    }
    let base_mesh = surface.navmesh;

    // Gather obstacles and links.
    let mut obstacles: Vec<ObstacleEntry> = Vec::new();
    let mut links: Vec<NavLink> = Vec::new();
    let mut agents: Vec<Entity> = Vec::new();
    scene.walk(|entity, obj| {
        if !scene.is_active(entity) {
            return;
        }
        let pos = scene.position(entity);
        if let Some(obstacle) = obj.get::<NavMeshObstacle>() {
            if obstacle.enabled && obstacle.carving {
                obstacles.push((
                    pos,
                    scene.rotation(entity),
                    scene.lossy_scale(entity),
                    obstacle.shape.clone(),
                ));
            }
        }
        if let Some(link) = obj.get::<OffMeshLink>() {
            if link.enabled && link.activated && link.start.is_finite() && link.end.is_finite() {
                let cost = if link.cost.is_finite() && link.cost > 0.0 {
                    Some(link.cost)
                } else {
                    None
                };
                links.push(NavLink {
                    from: link.start,
                    to: link.end,
                    cost,
                    bidirectional: link.bidirectional,
                });
            }
        }
        if obj.get::<NavMeshAgent>().is_some() {
            agents.push(entity);
        }
    });

    if agents.is_empty() {
        return;
    }

    let carved = carve_obstacles(&base_mesh, &obstacles);
    let obstacle_sig = obstacle_signature(&obstacles);
    let mut updates: Vec<(Entity, NavMeshAgent, Vec3, Option<Quat>)> = Vec::new();

    for entity in agents {
        let Some(mut agent) = scene
            .get(entity)
            .and_then(|o| o.get::<NavMeshAgent>())
            .cloned()
        else {
            continue;
        };
        let mut pos = scene.position(entity);
        let mut new_rotation: Option<Quat> = None;

        if !agent.enabled {
            agent.velocity = Vec3::ZERO;
            updates.push((entity, agent, pos, None));
            continue;
        }

        let stop = finite_or(agent.stopping_distance, 0.0).max(0.0);
        let speed = finite_or(agent.speed, 0.0).max(0.0);
        let angular_speed = finite_or(agent.angular_speed, 0.0).abs();

        // Resolve destination changes.
        let mut dirty = false;
        if let Some(p) = agent.pending_destination.take() {
            agent.destination = Some(p);
            dirty = true;
        }
        let agent_height = finite_or(agent.height, 0.0).max(0.0);
        // Recompute an in-progress path when the obstacle layout, agent height, or auto-baked
        // surface geometry changed.
        let mut signature = obstacle_sig;
        fnv_mix(&mut signature, agent_height.to_bits() as u64);
        fnv_mix(&mut signature, surface_geometry_sig);
        if !dirty
            && agent.avoid_obstacles
            && agent.destination.is_some()
            && signature != agent.last_obstacle_signature
        {
            dirty = true;
        }
        if dirty {
            agent.path.clear();
            agent.path_index = 0;
            agent.arrived = false;
            agent.remaining = 0.0;
        }

        if let Some(dest) = agent.destination {
            if dirty || (agent.path.is_empty() && !agent.arrived) {
                agent.last_obstacle_signature = signature;
                let mesh_radius = if base_mesh.agent_radius.is_finite() {
                    base_mesh.agent_radius.max(0.0)
                } else {
                    0.0
                };
                let effective_radius = finite_or(agent.radius, mesh_radius)
                    .max(0.0)
                    .max(mesh_radius);
                let mut tailored: Option<NavMesh> = None;
                if (effective_radius - carved.agent_radius).abs() > 1e-4 {
                    let mut adjusted = carved.clone();
                    adjusted.agent_radius = effective_radius;
                    tailored = Some(adjusted);
                }
                let path_mesh = tailored.as_ref().unwrap_or(&carved);
                match path_mesh.find_path_with_links_and_height(pos, dest, &links, agent_height) {
                    Some(path) if !path.is_empty() => {
                        agent.path = path;
                        agent.path_index = 0;
                        agent.arrived = false;
                    }
                    _ => {
                        agent.path.clear();
                        agent.path_index = 0;
                        agent.arrived = true;
                        agent.velocity = Vec3::ZERO;
                        agent.remaining = 0.0;
                    }
                }
            }
        } else {
            agent.velocity = Vec3::ZERO;
            agent.remaining = 0.0;
        }

        if dt > 0.0 && !agent.arrived && !agent.path.is_empty() {
            // Skip intermediate waypoints that are already within this frame's travel.
            let max_step = speed * dt;
            let mut guard = 0usize;
            while agent.path_index + 1 < agent.path.len() {
                let w = agent.path[agent.path_index];
                if horizontal_dist(pos, w) <= max_step.max(0.05) {
                    agent.path_index += 1;
                    guard += 1;
                    if guard > agent.path.len() + 1 {
                        break;
                    }
                } else {
                    break;
                }
            }
            if agent.path_index >= agent.path.len() {
                agent.arrived = true;
                agent.velocity = Vec3::ZERO;
                agent.remaining = 0.0;
            } else {
                let target = agent.path[agent.path_index];
                let is_last = agent.path_index + 1 == agent.path.len();
                let delta = target - pos;
                let dist = Vec2::new(delta.x, delta.z).magnitude();
                let dir = if dist > 1e-6 && dist.is_finite() {
                    Vec3::new(delta.x / dist, 0.0, delta.z / dist)
                } else {
                    Vec3::ZERO
                };
                let desired_vel = dir * speed;
                let accel = if agent.acceleration.is_finite() && agent.acceleration > 0.0 {
                    agent.acceleration
                } else {
                    f32::INFINITY
                };
                let diff = desired_vel - agent.velocity;
                let diff_len = diff.magnitude();
                let max_change = accel * dt;
                agent.velocity = if diff_len.is_finite() && diff_len <= max_change + 1e-6 {
                    desired_vel
                } else if diff_len > 1e-9 && diff_len.is_finite() {
                    agent.velocity + diff * (max_change / diff_len)
                } else {
                    desired_vel
                };
                let current_speed = agent.velocity.magnitude();
                let mut travel = current_speed * dt;
                let mut arrived = false;
                if is_last {
                    let to_stop = (dist - stop).max(0.0);
                    if travel >= to_stop || dist <= stop + 0.02 {
                        travel = to_stop.min(dist);
                        arrived = true;
                    }
                } else if travel >= dist {
                    travel = dist;
                }
                if travel > 0.0 {
                    pos += dir * travel;
                }
                if arrived {
                    agent.arrived = true;
                    agent.velocity = Vec3::ZERO;
                    agent.path_index = agent.path.len();
                    agent.remaining = 0.0;
                    if is_last && stop <= 1e-6 && dist <= 0.02 {
                        pos = Vec3::new(target.x, target.y, target.z);
                    }
                    pos.y = target.y;
                } else {
                    // Keep the agent on the navigation surface height.
                    let height_blend = (dt * 12.0).clamp(0.0, 1.0);
                    pos.y += (target.y - pos.y) * height_blend;
                    if !is_last && travel >= dist - 1e-5 {
                        agent.path_index += 1;
                    }
                    // Remaining path length along waypoints.
                    let mut rem = 0.0_f32;
                    if let Some(w) = agent.path.get(agent.path_index) {
                        rem += horizontal_dist(pos, *w);
                        let mut prev = *w;
                        for next in agent.path.iter().skip(agent.path_index + 1) {
                            rem += horizontal_dist(prev, *next);
                            prev = *next;
                        }
                    }
                    agent.remaining = if rem.is_finite() { rem.max(0.0) } else { 0.0 };
                }
                if dir != Vec3::ZERO && angular_speed > 0.0 {
                    let desired_yaw = dir.x.atan2(dir.z).to_degrees();
                    let max_turn = angular_speed * dt;
                    agent.rotation = move_angle_towards(agent.rotation, desired_yaw, max_turn);
                    new_rotation = Some(Quat::from_euler(Vec3::new(0.0, agent.rotation, 0.0)));
                }
            }
        }

        updates.push((entity, agent, pos, new_rotation));
    }

    for (entity, agent, pos, rot) in updates {
        if pos.is_finite() {
            scene.set_position(entity, pos);
        }
        if let Some(rot) = rot {
            scene.set_rotation(entity, rot);
        }
        if let Some(obj) = scene.get_mut(entity) {
            if let Some(slot) = obj.get_mut::<NavMeshAgent>() {
                *slot = agent;
            }
        }
    }
}
