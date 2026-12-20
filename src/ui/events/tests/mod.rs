//! Focused UI event interaction tests: buttons, widgets, text input and clipping.

mod buttons;
mod clipping;
mod text_input;
mod widgets;

use crate::core::Scene;
use crate::math::{Color, Vec2};
use crate::ui::components::{Button, Canvas, Image, RectTransform};
use crate::ui::layout::{self, UiLayout};

pub(super) fn setup() -> (Scene, UiLayout) {
    let mut scene = Scene::new("ui-events");
    let canvas = scene.create_game_object("Canvas");
    scene.get_mut(canvas).unwrap().add(Canvas::new());
    let layout = layout::compute(&scene, Vec2::new(400.0, 300.0));
    (scene, layout)
}

pub(super) fn refresh(scene: &Scene) -> UiLayout {
    layout::compute(scene, Vec2::new(400.0, 300.0))
}

pub(super) fn add_button(scene: &mut Scene, canvas: u64, name: &str, rect: RectTransform) -> u64 {
    let e = scene.create_child(canvas, name).unwrap();
    let obj = scene.get_mut(e).unwrap();
    obj.add(rect);
    obj.add(Image::colored(Color::from_rgb8(80, 90, 110)));
    obj.add(Button::new());
    e
}
