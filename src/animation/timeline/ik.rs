use crate::math::Vec3;

/// Solves a two-bone IK chain in world space.
///
/// `root_pos` is fixed; `mid_pos` and `end_pos` are the current joint positions. The solver
/// places the end effector as close to `target` as the bone lengths allow, bending the
/// middle joint toward `pole`. Returns the new `(mid_pos, end_pos)` positions. `weight`
/// blends between the original and solved poses. Degenerate inputs return the original
/// positions unchanged.
pub fn solve_two_bone_ik(
    root_pos: Vec3,
    mid_pos: Vec3,
    end_pos: Vec3,
    target: Vec3,
    pole: Vec3,
    weight: f32,
) -> (Vec3, Vec3) {
    if !root_pos.is_finite() || !mid_pos.is_finite() || !end_pos.is_finite() || !target.is_finite()
    {
        return (mid_pos, end_pos);
    }
    let weight = if weight.is_finite() {
        weight.clamp(0.0, 1.0)
    } else {
        0.0
    };
    if weight <= 0.0 {
        return (mid_pos, end_pos);
    }
    let l1 = (mid_pos - root_pos).magnitude();
    let l2 = (end_pos - mid_pos).magnitude();
    if !(l1 > 1e-5 && l2 > 1e-5) {
        return (mid_pos, end_pos);
    }
    let to_target = target - root_pos;
    let dist = to_target.magnitude();
    if !(dist > 1e-5) {
        return (mid_pos, end_pos);
    }
    let dir = to_target / dist;
    let min_reach = (l1 - l2).abs();
    let max_reach = l1 + l2;
    let clamped_d = dist.clamp(min_reach, max_reach);
    // Law of cosines for the distance from the root to the mid joint along `dir`.
    let a = (l1 * l1 + clamped_d * clamped_d - l2 * l2) / (2.0 * clamped_d.max(1e-6));
    let a = a.clamp(-l1, l1);
    let h = (l1 * l1 - a * a).max(0.0).sqrt();
    // Bend direction: component of the pole vector perpendicular to root->target.
    let pole_vec = if pole.is_finite() {
        pole - root_pos
    } else {
        Vec3::ZERO
    };
    let mut bend = pole_vec - dir * pole_vec.dot(dir);
    if bend.magnitude() < 1e-6 {
        // Degenerate pole: choose any stable perpendicular axis.
        let helper = if dir.dot(Vec3::UP).abs() < 0.99 {
            Vec3::UP
        } else {
            Vec3::RIGHT
        };
        bend = dir.cross(helper);
        if bend.magnitude() < 1e-6 {
            bend = dir.cross(Vec3::RIGHT);
        }
    }
    let bend_dir = if bend.magnitude() > 1e-8 {
        bend.normalized()
    } else {
        Vec3::ZERO
    };
    let mid_solved = root_pos + dir * a + bend_dir * h;
    let end_solved = root_pos + dir * clamped_d;
    if !mid_solved.is_finite() || !end_solved.is_finite() {
        return (mid_pos, end_pos);
    }
    (
        Vec3::lerp(mid_pos, mid_solved, weight),
        Vec3::lerp(end_pos, end_solved, weight),
    )
}
