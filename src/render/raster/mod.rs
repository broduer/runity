//! Deterministic CPU rasterizer with shadows, several shading models and post-processing.

mod background;
mod billboards;
mod color;
mod lighting;
mod pipeline;
mod primitives;
mod shading;
mod transparent;
mod triangle;

pub use billboards::Billboard;
pub use pipeline::{
    render_scene, render_scene_frame_with_billboards, render_scene_with_billboards_with_stats,
    render_scene_with_stats, RenderFrame,
};
