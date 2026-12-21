//! Deterministic sweep-and-prune broad-phase candidate filtering shared by 3D and 2D physics.
//!
//! The broad phase never decides contacts itself. It returns a conservative, sorted list of
//! collider index pairs whose axis-aligned bounds overlap (or that involve an infinite plane), so
//! the narrow phase produces the same contacts as an all-pairs scan while skipping far-away
//! colliders.

/// Small tolerance added to bounds comparisons so touching bounds are never rejected by
/// floating-point rounding.
const BOUNDS_MARGIN: f32 = 1e-4;

/// Axis-aligned bounding box in `N` dimensions.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Aabb<const N: usize> {
    /// Minimum corner on each axis.
    pub min: [f32; N],
    /// Maximum corner on each axis.
    pub max: [f32; N],
}

impl<const N: usize> Aabb<N> {
    /// Builds bounds from opposite corners, expanding them by `margin` on every axis.
    pub(crate) fn expanded(mut self, margin: f32) -> Self {
        let margin = margin.abs();
        for axis in 0..N {
            self.min[axis] -= margin;
            self.max[axis] += margin;
        }
        self
    }
}

/// Broad-phase bounds of one collider.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum BoundsState<const N: usize> {
    /// Finite axis-aligned bounds.
    Finite(Aabb<N>),
    /// An unbounded shape such as an infinite plane, which can touch every non-empty collider.
    Unbounded,
    /// A shape with no usable geometry, which cannot collide with anything.
    Empty,
}

impl<const N: usize> BoundsState<N> {
    /// Builds finite bounds, returning [`BoundsState::Empty`] when a value is not finite.
    pub(crate) fn finite(min: [f32; N], max: [f32; N], margin: f32) -> Self {
        if min.iter().chain(max.iter()).any(|v| !v.is_finite()) {
            return BoundsState::Empty;
        }
        BoundsState::Finite(Aabb { min, max }.expanded(margin))
    }
}

fn overlaps<const N: usize>(a: &Aabb<N>, b: &Aabb<N>) -> bool {
    (0..N).all(|axis| {
        a.min[axis] <= b.max[axis] + BOUNDS_MARGIN && b.min[axis] <= a.max[axis] + BOUNDS_MARGIN
    })
}

/// Returns every index pair `(i, j)` with `i < j` in the order an all-pairs scan would visit.
pub(crate) fn all_pairs(len: usize) -> Vec<(usize, usize)> {
    let capacity = len
        .saturating_mul(len.saturating_sub(1))
        .saturating_div(2)
        .min(1 << 20);
    let mut pairs = Vec::with_capacity(capacity);
    for i in 0..len {
        for j in (i + 1)..len {
            pairs.push((i, j));
        }
    }
    pairs
}

/// Returns deterministic candidate collider index pairs `(i, j)` with `i < j`.
///
/// `has_body` marks colliders attached to a rigid body; pairs where both colliders are static
/// are skipped because the solver ignores them. Finite bounds use sweep-and-prune along the
/// widest axis, then test full bounds overlap. Unbounded colliders pair with every non-empty
/// collider that has a body on at least one side. Empty colliders never pair.
pub(crate) fn candidate_pairs<const N: usize>(
    bounds: &[BoundsState<N>],
    has_body: &[bool],
) -> Vec<(usize, usize)> {
    let len = bounds.len();
    debug_assert_eq!(len, has_body.len());
    let mut pairs: Vec<(usize, usize)> = Vec::new();
    let mut finite: Vec<usize> = Vec::new();
    let mut unbounded: Vec<usize> = Vec::new();

    for (index, state) in bounds.iter().enumerate() {
        match state {
            BoundsState::Finite(_) => finite.push(index),
            BoundsState::Unbounded => unbounded.push(index),
            BoundsState::Empty => {}
        }
    }

    // Infinite planes pair with every non-empty collider that can collide.
    for &u in &unbounded {
        for j in 0..len {
            if j == u || matches!(bounds[j], BoundsState::Empty) {
                continue;
            }
            let u_has_body = has_body.get(u).copied().unwrap_or(false);
            let j_has_body = has_body.get(j).copied().unwrap_or(false);
            if !u_has_body && !j_has_body {
                continue;
            }
            if matches!(bounds[j], BoundsState::Unbounded) && j < u {
                continue;
            }
            let (a, b) = if u < j { (u, j) } else { (j, u) };
            pairs.push((a, b));
        }
    }

    if finite.len() > 1 {
        // Sweep along the axis with the widest overall spread, so sparse levels spread on any
        // axis still prune effectively.
        let mut sweep_axis = 0usize;
        let mut widest = f32::NEG_INFINITY;
        for axis in 0..N {
            let mut lo = f32::INFINITY;
            let mut hi = f32::NEG_INFINITY;
            for &index in &finite {
                if let BoundsState::Finite(bounds) = &bounds[index] {
                    lo = lo.min(bounds.min[axis]);
                    hi = hi.max(bounds.max[axis]);
                }
            }
            let span = hi - lo;
            if span > widest {
                widest = span;
                sweep_axis = axis;
            }
        }

        finite.sort_by(|&a, &b| {
            let (BoundsState::Finite(ba), BoundsState::Finite(bb)) = (&bounds[a], &bounds[b])
            else {
                return a.cmp(&b);
            };
            ba.min[sweep_axis]
                .total_cmp(&bb.min[sweep_axis])
                .then_with(|| a.cmp(&b))
        });

        let mut active: Vec<usize> = Vec::new();
        for &index in &finite {
            let BoundsState::Finite(current) = &bounds[index] else {
                continue;
            };
            let current_min = current.min[sweep_axis];
            active.retain(|&other| match &bounds[other] {
                BoundsState::Finite(bounds) => {
                    bounds.max[sweep_axis] >= current_min - BOUNDS_MARGIN
                }
                _ => false,
            });
            for &other in &active {
                let BoundsState::Finite(other_bounds) = &bounds[other] else {
                    continue;
                };
                let other_has_body = has_body.get(other).copied().unwrap_or(false);
                let current_has_body = has_body.get(index).copied().unwrap_or(false);
                if !other_has_body && !current_has_body {
                    continue;
                }
                if overlaps(other_bounds, current) {
                    let (a, b) = if other < index {
                        (other, index)
                    } else {
                        (index, other)
                    };
                    pairs.push((a, b));
                }
            }
            active.push(index);
        }
    }

    pairs.sort_unstable();
    pairs.dedup();
    pairs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn finite(min: [f32; 3], max: [f32; 3]) -> BoundsState<3> {
        BoundsState::finite(min, max, 0.0)
    }

    fn brute(bounds: &[BoundsState<3>], has_body: &[bool]) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        for i in 0..bounds.len() {
            for j in (i + 1)..bounds.len() {
                if !has_body[i] && !has_body[j] {
                    continue;
                }
                let hit = match (&bounds[i], &bounds[j]) {
                    (BoundsState::Empty, _) | (_, BoundsState::Empty) => false,
                    (BoundsState::Unbounded, _) | (_, BoundsState::Unbounded) => true,
                    (BoundsState::Finite(a), BoundsState::Finite(b)) => overlaps(a, b),
                };
                if hit {
                    out.push((i, j));
                }
            }
        }
        out
    }

    #[test]
    fn sweep_matches_brute_force_with_planes_empty_and_static_pairs() {
        let bounds = vec![
            finite([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]),
            finite([5.0, 0.0, 0.0], [6.0, 1.0, 1.0]),
            BoundsState::Unbounded,
            BoundsState::Empty,
            finite([0.5, 0.5, 0.5], [2.0, 2.0, 2.0]),
            finite([100.0, 100.0, 100.0], [101.0, 101.0, 101.0]),
        ];
        let has_body = [true, false, false, true, true, false];
        let mut got = candidate_pairs(&bounds, &has_body);
        let mut expected = brute(&bounds, &has_body);
        got.sort_unstable();
        expected.sort_unstable();
        assert_eq!(got, expected);
    }

    #[test]
    fn sweep_finds_pairs_across_all_axes_and_keeps_sorted_order() {
        let bounds = vec![
            finite([0.0, 0.0, 0.0], [2.0, 2.0, 2.0]),
            finite([1.0, 5.0, 1.0], [3.0, 6.0, 3.0]),
            finite([1.5, 5.5, 1.5], [2.5, 6.5, 2.5]),
            finite([50.0, 50.0, 50.0], [51.0, 51.0, 51.0]),
        ];
        let has_body = [true; 4];
        let pairs = candidate_pairs(&bounds, &has_body);
        assert_eq!(pairs, vec![(1, 2)]);
    }
}
