//! Shared helpers and test modules for UI layout.

use super::*;
use crate::core::{Entity, Scene};
use crate::math::{Rect, Vec2};
use crate::ui::components::*;
use crate::ui::font;

mod anchors;
mod controls;
mod fitters;
mod groups;
mod scroll;

fn scene_with_canvas() -> (Scene, Entity) {
    let mut scene = Scene::new("ui");
    let canvas = scene.create_game_object("Canvas");
    scene.get_mut(canvas).unwrap().add(Canvas::new());
    (scene, canvas)
}

fn add_ui(scene: &mut Scene, canvas: Entity, name: &str, rt: RectTransform) -> Entity {
    let e = scene.create_child(canvas, name).unwrap();
    scene.get_mut(e).unwrap().add(rt);
    e
}
