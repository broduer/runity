//! CPU rendering: meshes, textures, materials, cameras, lights, rasterizer, post-processing, sprites, lines and trails.

mod camera;
mod components;
mod image;
mod light;
mod material;
mod mesh;
mod png;
mod raster;
mod render_texture;
mod texture;
mod trail;

pub use camera::{BackgroundMode, Camera, CameraClearFlags};
pub use components::{
    LineRenderer, MeshFilter, MeshRenderer, RenderSettings, RenderStats, Sprite, SpriteRenderer,
    TonemapMode, TrailPoint, TrailRenderer,
};
pub use image::ImageBuffer;
pub use light::{Light, LightKind};
pub use material::{CullMode, Material, ShaderKind, TextureSettings};
pub use mesh::{Mesh, SubMesh, Vertex};
pub use png::{decode_rgba as decode_png_rgba, encode_rgba as encode_png_rgba};
pub use raster::{
    render_scene, render_scene_frame_with_billboards, render_scene_with_billboards_with_stats,
    render_scene_with_stats, Billboard, RenderFrame,
};
pub use render_texture::RenderTexture;
pub use texture::Texture2D;
pub use trail::{step_trails, MAX_TRAIL_POINTS};
