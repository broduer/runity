use super::*;
use crate::core::{GameObject, Scene};
use crate::math::Color;
use crate::render::Texture2D;
use crate::ui::{RawImage, RectTransform};

mod clip;
mod playback;
mod scene;

fn frame(name: &str, color: Color) -> Texture2D {
    Texture2D::new(name, 2, 2, color)
}

fn clip4(fps: f32, looping: bool) -> VideoClip {
    VideoClip::new(
        "clip",
        fps,
        vec![
            frame("f0", Color::RED),
            frame("f1", Color::GREEN),
            frame("f2", Color::BLUE),
            frame("f3", Color::WHITE),
        ],
    )
    .with_looping(looping)
}
