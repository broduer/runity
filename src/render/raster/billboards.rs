//! Billboard submission to the transparent pass.

use crate::math::{Color, Vec2, Vec3};

use super::transparent::{TransItem, TransShade};
use super::triangle::WorldVtx;

/// A camera-facing soft particle billboard submitted to the transparent pass.
///
/// Billboards are depth-tested against opaque geometry and blended back-to-front together
/// with sprites, transparent meshes, lines and trails.
#[derive(Clone, Copy, Debug)]
pub struct Billboard {
    /// World-space center of the billboard.
    pub position: Vec3,
    /// World-space diameter of the soft disc.
    pub size: f32,
    /// Tint and opacity of the disc.
    pub color: Color,
}

pub(super) fn collect_billboards(
    billboards: &[Billboard],
    camera_pos: Vec3,
    camera_right: Vec3,
    camera_up: Vec3,
    items: &mut Vec<TransItem>,
) {
    let right = if camera_right == Vec3::ZERO {
        Vec3::RIGHT
    } else {
        camera_right.normalized()
    };
    let up = if camera_up == Vec3::ZERO {
        Vec3::UP
    } else {
        camera_up.normalized()
    };
    let normal = -right.cross(up);
    let normal = if normal == Vec3::ZERO {
        Vec3::FORWARD
    } else {
        normal
    };
    for b in billboards {
        if !b.position.is_finite()
            || !b.size.is_finite()
            || b.size <= 0.0
            || !b.color.a.is_finite()
            || b.color.a <= 0.0
        {
            continue;
        }
        let half = (b.size * 0.5).max(1e-4);
        let r = right * half;
        let u = up * half;
        let p = b.position;
        let c = b.color;
        let quad = [
            WorldVtx::new(p - r - u, normal, Vec2::new(0.0, 1.0), c),
            WorldVtx::new(p - r + u, normal, Vec2::new(0.0, 0.0), c),
            WorldVtx::new(p + r + u, normal, Vec2::new(1.0, 0.0), c),
            WorldVtx::new(p + r - u, normal, Vec2::new(1.0, 1.0), c),
        ];
        let depth = (p - camera_pos).magnitude();
        items.push(TransItem {
            depth,
            sorting_order: 0,
            tri: [quad[0], quad[1], quad[2]],
            shade: TransShade::SoftDisc,
        });
        items.push(TransItem {
            depth,
            sorting_order: 0,
            tri: [quad[0], quad[2], quad[3]],
            shade: TransShade::SoftDisc,
        });
    }
}
