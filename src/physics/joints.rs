//! Joint helpers. Springs apply forces before integration; rigid joints correct
//! positions, linear velocities and angular velocities after contacts.

use std::f32::consts::PI;

use crate::core::Entity;
use crate::math::{Quat, Vec3};

use super::components::JointKind;
use super::world::SimBody;

const DEG2RAD: f32 = PI / 180.0;

/// Resolved joint between two simulation bodies.
///
/// Holds body indices, the joint kind, local anchor points and the rest length. Springs
/// apply forces before integration; rigid joints correct positions and velocities after
/// contacts. Broken joints are reported by index so the caller can remove the component.
#[derive(Clone, Debug)]
pub struct JointData {
    pub(crate) a: usize,
    pub(crate) b: usize,
    pub(crate) owner: Entity,
    pub(crate) slot: usize,
    pub(crate) kind: JointKind,
    pub(crate) anchor_a: Vec3,
    pub(crate) anchor_b: Vec3,
    pub(crate) rest_length: f32,
    pub(crate) break_force: f32,
}

fn world_anchor(body: &SimBody, local: Vec3) -> Vec3 {
    body.position + body.rotation * local
}

fn angular_term(bodies: &[SimBody], idx: usize, r: Vec3, axis: Vec3) -> f32 {
    let body = &bodies[idx];
    let response = body.angular_response(r.cross(axis));
    axis.dot(response.cross(r))
}

fn linear_effective_mass(
    bodies: &[SimBody],
    a: usize,
    b: usize,
    pa: Vec3,
    pb: Vec3,
    axis: Vec3,
) -> f32 {
    let ia = bodies[a].effective_inv_mass();
    let ib = bodies[b].effective_inv_mass();
    let ra = pa - bodies[a].position;
    let rb = pb - bodies[b].position;
    ia + ib + angular_term(bodies, a, ra, axis) + angular_term(bodies, b, rb, axis)
}

fn angular_effective_mass(bodies: &[SimBody], a: usize, b: usize, axis: Vec3) -> f32 {
    let ia = axis.dot(bodies[a].angular_response(axis));
    let ib = axis.dot(bodies[b].angular_response(axis));
    ia + ib
}

/// Applies an impulse `impulse` to body B at `pb` and its opposite to body A at `pa`.
fn apply_anchor_impulse(
    bodies: &mut [SimBody],
    a: usize,
    b: usize,
    pa: Vec3,
    pb: Vec3,
    impulse: Vec3,
) {
    bodies[a].apply_impulse_at_point(-impulse, pa);
    bodies[b].apply_impulse_at_point(impulse, pb);
}

fn solve_anchor_axis(
    bodies: &mut [SimBody],
    a: usize,
    b: usize,
    pa: Vec3,
    pb: Vec3,
    axis: Vec3,
) -> f32 {
    let effective = linear_effective_mass(bodies, a, b, pa, pb, axis);
    if !(effective.is_finite() && effective > 1e-9) {
        return 0.0;
    }
    let vrel = bodies[b].velocity_at(pb) - bodies[a].velocity_at(pa);
    let j = -vrel.dot(axis) / effective;
    if !j.is_finite() {
        return 0.0;
    }
    if j != 0.0 {
        apply_anchor_impulse(bodies, a, b, pa, pb, axis * j);
    }
    j.abs()
}

fn solve_angular_axis(bodies: &mut [SimBody], a: usize, b: usize, axis: Vec3) -> f32 {
    let effective = angular_effective_mass(bodies, a, b, axis);
    if !(effective.is_finite() && effective > 1e-9) {
        return 0.0;
    }
    let rel = (bodies[b].angular_velocity - bodies[a].angular_velocity) * DEG2RAD;
    let j = -rel.dot(axis) / effective;
    if !j.is_finite() {
        return 0.0;
    }
    if j != 0.0 {
        bodies[a].apply_angular_impulse(-axis * j);
        bodies[b].apply_angular_impulse(axis * j);
    }
    j.abs()
}

fn apply_orientation_delta(body: &mut SimBody, delta_rad: Vec3) {
    if !delta_rad.is_finite() {
        return;
    }
    let mut delta = delta_rad;
    if body.constraints.freeze_rotation_x {
        delta.x = 0.0;
    }
    if body.constraints.freeze_rotation_y {
        delta.y = 0.0;
    }
    if body.constraints.freeze_rotation_z {
        delta.z = 0.0;
    }
    let angle = delta.magnitude();
    if angle > 1e-7 {
        let axis = delta / angle;
        let delta_q = Quat::from_axis_angle(axis, angle / DEG2RAD);
        body.rotation = (delta_q * body.rotation).normalized();
    }
}

/// World-space rotation vector (axis * radians) that rotates `a` onto `b` along the shortest arc.
fn rotation_error_vector(a: Quat, b: Quat) -> Vec3 {
    let mut err = b.normalized() * a.normalized().conjugate();
    if err.w < 0.0 {
        err = Quat::new(-err.x, -err.y, -err.z, -err.w);
    }
    let sin_half = Vec3::new(err.x, err.y, err.z).magnitude();
    if sin_half < 1e-7 {
        return Vec3::ZERO;
    }
    let angle = 2.0 * sin_half.atan2(err.w);
    let axis = Vec3::new(err.x, err.y, err.z) / sin_half;
    axis * angle
}

/// Projects the relative orientation toward the constraint target and returns the equivalent
/// torque-impulse magnitude for break-force checks. `hinge_axis` is a world-space axis; when it
/// is `Some`, only rotation error perpendicular to the axis is corrected.
fn solve_orientation_error(
    bodies: &mut [SimBody],
    a: usize,
    b: usize,
    hinge_axis: Option<Vec3>,
    correction: f32,
) -> f32 {
    let mut error = rotation_error_vector(bodies[a].rotation, bodies[b].rotation);
    if let Some(axis) = hinge_axis {
        let axis = if axis.is_finite() {
            axis.normalized()
        } else {
            Vec3::ZERO
        };
        if axis != Vec3::ZERO {
            error -= axis * error.dot(axis);
        }
    }
    let angle = error.magnitude();
    if !(angle.is_finite() && angle > 1e-6) {
        return 0.0;
    }
    let axis = error / angle;
    let ia = axis.dot(bodies[a].angular_response(axis));
    let ib = axis.dot(bodies[b].angular_response(axis));
    let sum = ia + ib;
    if !(sum.is_finite() && sum > 1e-9) {
        return 0.0;
    }
    let step = angle * correction;
    apply_orientation_delta(&mut bodies[a], axis * (step * ia / sum));
    apply_orientation_delta(&mut bodies[b], -axis * (step * ib / sum));
    step / sum
}

fn perpendicular_basis(axis: Vec3) -> [Vec3; 2] {
    let axis = if axis.is_finite() {
        axis.normalized()
    } else {
        Vec3::ZERO
    };
    let axis = if axis == Vec3::ZERO { Vec3::UP } else { axis };
    let helper = if axis.x.abs() < 0.9 {
        Vec3::RIGHT
    } else {
        Vec3::UP
    };
    let u = axis.cross(helper).normalized();
    let v = axis.cross(u).normalized();
    [u, v]
}

/// Applies spring forces before integration and returns the indices of joints whose force
/// exceeded their `break_force`.
pub(crate) fn apply_spring_forces(
    bodies: &mut [SimBody],
    joints: &[JointData],
    dt: f32,
) -> Vec<usize> {
    let mut broken = Vec::new();
    if dt <= 0.0 {
        return broken;
    }
    for (index, j) in joints.iter().enumerate() {
        let JointKind::Spring {
            spring,
            damper,
            min_distance,
            max_distance,
        } = j.kind
        else {
            continue;
        };
        if j.a >= bodies.len() || j.b >= bodies.len() || j.a == j.b {
            continue;
        }
        let pa = world_anchor(&bodies[j.a], j.anchor_a);
        let pb = world_anchor(&bodies[j.b], j.anchor_b);
        let delta = pb - pa;
        let dist = delta.magnitude();
        if dist < 1e-6 {
            continue;
        }
        let dir = delta / dist;
        // Clamp the natural length to min/max while still letting the spring pull toward it.
        let mut rest = j.rest_length;
        if rest < min_distance {
            rest = min_distance;
        }
        if rest > max_distance {
            rest = max_distance;
        }
        let va = bodies[j.a].velocity_at(pa);
        let vb = bodies[j.b].velocity_at(pb);
        let vrel = (vb - va).dot(dir);
        let force = -spring * (dist - rest) - damper * vrel;
        if !force.is_finite() {
            continue;
        }
        if j.break_force > 0.0 && force.abs() > j.break_force {
            broken.push(index);
            continue;
        }
        // `force` is the axial force acting on B (negative pulls B toward A).
        let impulse = dir * (force * dt);
        apply_anchor_impulse(bodies, j.a, j.b, pa, pb, impulse);
    }
    broken
}

/// Corrects rigid joint positions and velocities after contacts and returns the indices of
/// joints whose constraint force exceeded their `break_force`.
pub(crate) fn apply_rigid_joints(
    bodies: &mut [SimBody],
    joints: &[JointData],
    correction: f32,
    dt: f32,
) -> Vec<usize> {
    let mut broken = Vec::new();
    let correction = correction.clamp(0.0, 1.0);
    for (index, j) in joints.iter().enumerate() {
        let (target, is_fixed, is_hinge, hinge_axis) = match j.kind {
            JointKind::Spring { .. } => continue,
            JointKind::Distance => (j.rest_length.max(0.0), false, false, Vec3::ZERO),
            JointKind::Fixed => (0.0, true, false, Vec3::ZERO),
            JointKind::Hinge { axis } => (0.0, false, true, axis),
        };
        if j.a >= bodies.len() || j.b >= bodies.len() || j.a == j.b {
            continue;
        }
        let (ia, ib) = (
            bodies[j.a].effective_inv_mass(),
            bodies[j.b].effective_inv_mass(),
        );
        let sum = ia + ib;
        if sum <= 1e-9 {
            continue;
        }
        let mut force = 0.0_f32;

        if is_fixed || is_hinge {
            // Orientation target first, then coincident anchors for the corrected pose.
            let hinge_world = if is_hinge {
                Some(bodies[j.a].rotation * hinge_axis)
            } else {
                None
            };
            force += solve_orientation_error(bodies, j.a, j.b, hinge_world, correction);
            let pa = world_anchor(&bodies[j.a], j.anchor_a);
            let pb = world_anchor(&bodies[j.b], j.anchor_b);
            let delta = pb - pa;
            let corr = delta * (correction / sum);
            bodies[j.a].position += corr * ia;
            bodies[j.b].position -= corr * ib;
            for _ in 0..2 {
                force += solve_anchor_axis(bodies, j.a, j.b, pa, pb, Vec3::RIGHT);
                force += solve_anchor_axis(bodies, j.a, j.b, pa, pb, Vec3::UP);
                force += solve_anchor_axis(bodies, j.a, j.b, pa, pb, Vec3::FORWARD);
            }
            if is_fixed {
                for _ in 0..2 {
                    force += solve_angular_axis(bodies, j.a, j.b, Vec3::RIGHT);
                    force += solve_angular_axis(bodies, j.a, j.b, Vec3::UP);
                    force += solve_angular_axis(bodies, j.a, j.b, Vec3::FORWARD);
                }
            } else {
                let axis = hinge_world.unwrap_or(Vec3::UP);
                let [u, v] = perpendicular_basis(axis);
                for _ in 0..2 {
                    force += solve_angular_axis(bodies, j.a, j.b, u);
                    force += solve_angular_axis(bodies, j.a, j.b, v);
                }
            }
        } else {
            let pa = world_anchor(&bodies[j.a], j.anchor_a);
            let pb = world_anchor(&bodies[j.b], j.anchor_b);
            let delta = pb - pa;
            let dist = delta.magnitude();
            if dist < 1e-7 {
                continue;
            }
            let dir = delta / dist;
            let error = dist - target;
            let corr = dir * (error * correction / sum);
            bodies[j.a].position += corr * ia;
            bodies[j.b].position -= corr * ib;
            force += solve_anchor_axis(bodies, j.a, j.b, pa, pb, dir);
        }

        let force = if dt.is_finite() && dt > 0.0 {
            force / dt
        } else {
            0.0
        };
        if j.break_force > 0.0 && force > j.break_force {
            broken.push(index);
        }
    }
    broken
}
