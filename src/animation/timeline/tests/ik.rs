use super::*;

#[test]
fn two_bone_ik_reaches_target_and_preserves_lengths() {
    let root = Vec3::new(0.0, 0.0, 0.0);
    let mid = Vec3::new(1.0, 0.0, 0.0);
    let end = Vec3::new(2.0, 0.0, 0.0);
    let target = Vec3::new(0.0, 1.5, 0.0);
    let (m, e) = solve_two_bone_ik(root, mid, end, target, Vec3::new(0.0, 0.0, 5.0), 1.0);
    assert!(
        (e - target).magnitude() < 1e-4,
        "end should reach target, got {e:?}"
    );
    assert!(
        ((m - root).magnitude() - 1.0).abs() < 1e-4,
        "upper bone length {}",
        (m - root).magnitude()
    );
    assert!(
        ((e - m).magnitude() - 1.0).abs() < 1e-4,
        "lower bone length {}",
        (e - m).magnitude()
    );
    assert!(
        m.z > 0.1,
        "elbow should bend toward the pole (+Z), got {m:?}"
    );
    assert!(m.is_finite() && e.is_finite());
}

#[test]
fn two_bone_ik_clamps_unreachable_and_blends_weight() {
    let root = Vec3::ZERO;
    let mid = Vec3::new(1.0, 0.0, 0.0);
    let end = Vec3::new(2.0, 0.0, 0.0);

    // Far target: chain straightens to full reach (length 2) along the target direction.
    let (m, e) = solve_two_bone_ik(
        root,
        mid,
        end,
        Vec3::new(10.0, 0.0, 0.0),
        Vec3::new(0.0, 1.0, 0.0),
        1.0,
    );
    assert!(
        (e - Vec3::new(2.0, 0.0, 0.0)).magnitude() < 1e-4,
        "unreachable target clamps to max reach, got {e:?}"
    );
    assert!(((m - root).magnitude() - 1.0).abs() < 1e-4);
    assert!(((e - m).magnitude() - 1.0).abs() < 1e-4);
    assert!(m.is_finite() && e.is_finite());

    // Very close target: reachable by folding the elbow; bone lengths stay intact.
    let (m2, e2) = solve_two_bone_ik(
        root,
        mid,
        end,
        Vec3::new(0.05, 0.0, 0.0),
        Vec3::new(0.0, 1.0, 0.0),
        1.0,
    );
    assert!(
        (e2 - Vec3::new(0.05, 0.0, 0.0)).magnitude() < 1e-3,
        "close target should be reached, got {e2:?}"
    );
    assert!(
        ((m2 - root).magnitude() - 1.0).abs() < 1e-4,
        "folded upper bone length {}",
        (m2 - root).magnitude()
    );
    assert!(
        ((e2 - m2).magnitude() - 1.0).abs() < 1e-4,
        "folded lower bone length {}",
        (e2 - m2).magnitude()
    );
    assert!(m2.is_finite() && e2.is_finite());

    // Minimum reach for unequal bones: target closer than |l1 - l2| clamps to min reach.
    let short_mid = Vec3::new(1.0, 0.0, 0.0);
    let short_end = Vec3::new(1.5, 0.0, 0.0); // l1 = 1.0, l2 = 0.5, min reach 0.5
    let (m3, e3) = solve_two_bone_ik(
        root,
        short_mid,
        short_end,
        Vec3::new(0.1, 0.0, 0.0),
        Vec3::UP,
        1.0,
    );
    assert!(
        (e3.magnitude() - 0.5).abs() < 1e-4,
        "clamped to minimum reach, got {e3:?}"
    );
    assert!(
        ((m3 - root).magnitude() - 1.0).abs() < 1e-4 && ((e3 - m3).magnitude() - 0.5).abs() < 1e-4
    );
    assert!(m3.is_finite() && e3.is_finite());

    // Weight zero leaves the pose untouched.
    let (m0, e0) = solve_two_bone_ik(root, mid, end, Vec3::new(0.0, 1.5, 0.0), Vec3::UP, 0.0);
    assert_eq!((m0, e0), (mid, end));

    // Half weight blends end between original and solved positions.
    let (_, e_half) = solve_two_bone_ik(
        root,
        mid,
        end,
        Vec3::new(0.0, 1.5, 0.0),
        Vec3::new(0.0, 0.0, 1.0),
        0.5,
    );
    assert!(
        (e_half - Vec3::new(1.0, 0.75, 0.0)).magnitude() < 1e-4,
        "half weight end {e_half:?}"
    );

    // Degenerate inputs are returned unchanged and finite.
    let (md, ed) = solve_two_bone_ik(root, root, root, target_unused(), Vec3::UP, 1.0);
    assert_eq!((md, ed), (root, root));
    let (mn, en) = solve_two_bone_ik(
        Vec3::splat(f32::NAN),
        mid,
        end,
        target_unused(),
        Vec3::UP,
        1.0,
    );
    assert_eq!((mn, en), (mid, end));
}

fn target_unused() -> Vec3 {
    Vec3::new(1.0, 1.0, 0.0)
}
