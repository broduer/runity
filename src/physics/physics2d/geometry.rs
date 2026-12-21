//! 2D geometry queries: circle/box contacts and ray intersections.

use crate::core::{Entity, Scene};
use crate::math::Vec2;

use crate::physics::broadphase::BoundsState;

use super::components::Collider2DShape;

#[derive(Clone, Debug)]
pub(super) enum Geom2 {
    Circle {
        center: Vec2,
        radius: f32,
    },
    Box {
        center: Vec2,
        half: Vec2,
        angle: f32,
    }, // angle in radians
}

impl Geom2 {
    /// Broad-phase bounds for this 2D geometry.
    pub(super) fn bounds(&self) -> BoundsState<2> {
        match self {
            Geom2::Circle { center, radius } => {
                let r = *radius;
                BoundsState::finite(
                    [center.x - r, center.y - r],
                    [center.x + r, center.y + r],
                    0.0,
                )
            }
            Geom2::Box {
                center,
                half,
                angle,
            } => {
                let c = angle.cos().abs();
                let s = angle.sin().abs();
                let ex = half.x * c + half.y * s;
                let ey = half.x * s + half.y * c;
                BoundsState::finite(
                    [center.x - ex, center.y - ey],
                    [center.x + ex, center.y + ey],
                    0.0,
                )
            }
        }
    }
}

pub(super) fn rot2(v: Vec2, angle: f32) -> Vec2 {
    let (s, c) = angle.sin_cos();
    Vec2::new(v.x * c - v.y * s, v.x * s + v.y * c)
}

#[derive(Clone, Copy, Debug)]
pub(super) struct GeoContact2 {
    pub(super) normal: Vec2,
    pub(super) penetration: f32,
    pub(super) point: Vec2,
}

impl GeoContact2 {
    fn inverted(self) -> Self {
        Self {
            normal: -self.normal,
            penetration: self.penetration,
            point: self.point,
        }
    }
}

fn circle_circle(ca: Vec2, ra: f32, cb: Vec2, rb: f32) -> Option<GeoContact2> {
    let delta = cb - ca;
    let dist = delta.magnitude();
    let sum = ra + rb;
    if dist >= sum {
        return None;
    }
    let normal = if dist > 1e-8 { delta / dist } else { Vec2::UP };
    Some(GeoContact2 {
        normal,
        penetration: sum - dist,
        point: ca + normal * (ra - (sum - dist) * 0.5),
    })
}

fn box_circle(bc: Vec2, half: Vec2, angle: f32, sc: Vec2, radius: f32) -> Option<GeoContact2> {
    let local = rot2(sc - bc, -angle);
    let clamped = Vec2::new(
        local.x.clamp(-half.x, half.x),
        local.y.clamp(-half.y, half.y),
    );
    let delta = local - clamped;
    let d2 = delta.sqr_magnitude();
    if d2 > 1e-12 {
        let dist = d2.sqrt();
        if dist >= radius {
            return None;
        }
        let normal_local = delta / dist;
        return Some(GeoContact2 {
            normal: rot2(normal_local, angle),
            penetration: radius - dist,
            point: bc + rot2(clamped, angle),
        });
    }
    // Center inside the box: push out through nearest face.
    let dx = half.x - local.x.abs();
    let dy = half.y - local.y.abs();
    let (axis, d, sign) = if dx <= dy {
        (
            Vec2::new(1.0, 0.0),
            dx,
            if local.x >= 0.0 { 1.0 } else { -1.0 },
        )
    } else {
        (
            Vec2::new(0.0, 1.0),
            dy,
            if local.y >= 0.0 { 1.0 } else { -1.0 },
        )
    };
    let normal = rot2(axis * sign, angle);
    Some(GeoContact2 {
        normal,
        penetration: radius + d,
        point: sc - normal * radius,
    })
}

fn box_box(
    ac: Vec2,
    ah: Vec2,
    a_angle: f32,
    bc: Vec2,
    bh: Vec2,
    b_angle: f32,
) -> Option<GeoContact2> {
    let axes_a = [
        Vec2::new(a_angle.cos(), a_angle.sin()),
        Vec2::new(-a_angle.sin(), a_angle.cos()),
    ];
    let axes_b = [
        Vec2::new(b_angle.cos(), b_angle.sin()),
        Vec2::new(-b_angle.sin(), b_angle.cos()),
    ];
    let diff = bc - ac;
    let mut best_overlap = f32::INFINITY;
    let mut best_normal = Vec2::UP;
    let mut best_ra = 0.0;
    for axis in axes_a.iter().chain(axes_b.iter()) {
        let a_proj = ah.x * axes_a[0].dot(*axis).abs() + ah.y * axes_a[1].dot(*axis).abs();
        let b_proj = bh.x * axes_b[0].dot(*axis).abs() + bh.y * axes_b[1].dot(*axis).abs();
        let dist = diff.dot(*axis);
        let overlap = a_proj + b_proj - dist.abs();
        if overlap <= 0.0 {
            return None;
        }
        if overlap < best_overlap {
            best_overlap = overlap;
            best_normal = if dist >= 0.0 { *axis } else { -*axis };
            best_ra = a_proj;
        }
    }
    let point = ac + best_normal * (best_ra - best_overlap * 0.5);
    Some(GeoContact2 {
        normal: best_normal,
        penetration: best_overlap,
        point,
    })
}

pub(super) fn contact_geoms2(a: &Geom2, b: &Geom2) -> Option<GeoContact2> {
    match (a, b) {
        (
            Geom2::Circle {
                center: ca,
                radius: ra,
            },
            Geom2::Circle {
                center: cb,
                radius: rb,
            },
        ) => circle_circle(*ca, *ra, *cb, *rb),
        (
            Geom2::Circle {
                center: cc,
                radius: cr,
            },
            Geom2::Box {
                center: bc,
                half,
                angle,
            },
        ) => box_circle(*bc, *half, *angle, *cc, *cr).map(|c| c.inverted()),
        (
            Geom2::Box {
                center: bc,
                half,
                angle,
            },
            Geom2::Circle {
                center: cc,
                radius: cr,
            },
        ) => box_circle(*bc, *half, *angle, *cc, *cr),
        (
            Geom2::Box {
                center: ac,
                half: ah,
                angle: aa,
            },
            Geom2::Box {
                center: bc,
                half: bh,
                angle: ba,
            },
        ) => box_box(*ac, *ah, *aa, *bc, *bh, *ba),
    }
}

pub(super) fn ray_circle2(origin: Vec2, dir: Vec2, center: Vec2, radius: f32) -> Option<f32> {
    let m = origin - center;
    let b = m.dot(dir);
    let c = m.dot(m) - radius * radius;
    if c > 0.0 && b > 0.0 {
        return None;
    }
    let disc = b * b - c;
    if disc < 0.0 {
        return None;
    }
    let t = -b - disc.sqrt();
    if t >= 0.0 {
        Some(t)
    } else if c <= 0.0 {
        Some(0.0)
    } else {
        None
    }
}

pub(super) fn ray_box2(
    origin: Vec2,
    dir: Vec2,
    center: Vec2,
    half: Vec2,
    angle: f32,
) -> Option<(f32, Vec2)> {
    let o = rot2(origin - center, -angle);
    let d = rot2(dir, -angle);
    let mut tmin = f32::NEG_INFINITY;
    let mut tmax = f32::INFINITY;
    let mut normal = Vec2::ZERO;
    for axis in 0..2 {
        let oo = if axis == 0 { o.x } else { o.y };
        let dd = if axis == 0 { d.x } else { d.y };
        let h = if axis == 0 { half.x } else { half.y };
        if dd.abs() < 1e-9 {
            if oo < -h || oo > h {
                return None;
            }
            continue;
        }
        let inv = 1.0 / dd;
        let mut t1 = (-h - oo) * inv;
        let mut t2 = (h - oo) * inv;
        let mut sign = -1.0;
        if t1 > t2 {
            std::mem::swap(&mut t1, &mut t2);
            sign = 1.0;
        }
        if t1 > tmin {
            tmin = t1;
            normal = if axis == 0 {
                Vec2::new(-sign, 0.0)
            } else {
                Vec2::new(0.0, -sign)
            };
        }
        tmax = tmax.min(t2);
        if tmin > tmax {
            return None;
        }
    }
    if tmin < 0.0 || tmax < 0.0 {
        return None;
    }
    Some((tmin, rot2(normal, angle)))
}

pub(super) fn layer_matches(layer: i32, mask: u32) -> bool {
    if (0..32).contains(&layer) {
        (mask & (1u32 << layer)) != 0
    } else {
        true
    }
}

pub(super) fn geom_at(
    scene: &Scene,
    entity: Entity,
    shape: &Collider2DShape,
    offset: Vec2,
) -> Geom2 {
    let pos = scene.position(entity);
    let angle_deg = scene.euler_angles(entity).z;
    let angle = angle_deg.to_radians();
    let scale = scene.lossy_scale(entity);
    let sx = scale.x.abs().max(1e-5);
    let sy = scale.y.abs().max(1e-5);
    let off = rot2(Vec2::new(offset.x * sx, offset.y * sy), angle);
    let center = Vec2::new(pos.x, pos.y) + off;
    match shape {
        Collider2DShape::Circle { radius } => Geom2::Circle {
            center,
            radius: (radius.abs() * sx.max(sy)).max(1e-4),
        },
        Collider2DShape::Box { size } => Geom2::Box {
            center,
            half: Vec2::new(
                (size.x.abs() * sx * 0.5).max(1e-4),
                (size.y.abs() * sy * 0.5).max(1e-4),
            ),
            angle,
        },
    }
}
