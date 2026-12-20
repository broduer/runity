//! Transparent draw items shared by billboard, sprite, line and trail collection.

use std::rc::Rc;

use crate::math::Vec3;
use crate::render::{CullMode, Material, RenderSettings, Texture2D};

use super::triangle::WorldVtx;

pub(super) enum TransShade {
    Lit {
        material: Rc<Material>,
        receive_shadows: bool,
    },
    Unlit {
        texture: Option<Rc<Texture2D>>,
    },
    SoftDisc,
}

pub(super) struct TransItem {
    pub(super) depth: f32,
    /// Higher values draw later, on top of lower values; depth sorts within equal order.
    pub(super) sorting_order: i32,
    pub(super) tri: [WorldVtx; 3],
    pub(super) shade: TransShade,
}

impl TransItem {
    pub(super) fn cull(&self, settings: &RenderSettings) -> CullMode {
        match &self.shade {
            TransShade::Lit { material, .. } => {
                if settings.backface_culling {
                    material.cull_mode
                } else {
                    CullMode::Off
                }
            }
            TransShade::Unlit { .. } | TransShade::SoftDisc => CullMode::Off,
        }
    }
}

pub(super) fn centroid_depth(tri: &[WorldVtx; 3], camera_pos: Vec3) -> f32 {
    let c = (tri[0].pos + tri[1].pos + tri[2].pos) / 3.0;
    (c - camera_pos).magnitude()
}

pub(super) fn push_unlit_tri(
    items: &mut Vec<TransItem>,
    tri: [WorldVtx; 3],
    camera_pos: Vec3,
    texture: Option<Rc<Texture2D>>,
    sorting_order: i32,
) {
    items.push(TransItem {
        depth: centroid_depth(&tri, camera_pos),
        sorting_order,
        tri,
        shade: TransShade::Unlit { texture },
    });
}

pub(super) fn push_unlit_quad(
    items: &mut Vec<TransItem>,
    quad: [WorldVtx; 4],
    camera_pos: Vec3,
    texture: Option<Rc<Texture2D>>,
    sorting_order: i32,
) {
    push_unlit_tri(
        items,
        [quad[0], quad[1], quad[2]],
        camera_pos,
        texture.clone(),
        sorting_order,
    );
    push_unlit_tri(
        items,
        [quad[0], quad[2], quad[3]],
        camera_pos,
        texture,
        sorting_order,
    );
}
