//! Renderable components and scene-wide render settings.

use serde::{Deserialize, Serialize};

use crate::math::{Color, Vec3};

use super::{Material, Mesh, Texture2D};

/// Holds the mesh geometry rendered by a [`MeshRenderer`] on the same GameObject.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct MeshFilter {
    /// Mesh to draw, or `None` when the object has no geometry.
    pub mesh: Option<Mesh>,
}

impl MeshFilter {
    /// Creates a filter that holds `mesh`.
    pub fn new(mesh: Mesh) -> Self {
        Self { mesh: Some(mesh) }
    }
}

crate::impl_component!(MeshFilter, "MeshFilter");

/// Draws the [`Mesh`] supplied by a [`MeshFilter`] on the same GameObject.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MeshRenderer {
    /// Materials applied to the mesh. Submesh index `i` uses entry `i`, falling back to the
    /// first material when fewer materials are provided. A mesh without explicit submeshes
    /// renders with the first material.
    pub materials: Vec<Material>,
    /// When false, the mesh is neither drawn nor used as a shadow caster.
    pub enabled: bool,
    /// When true, the opaque mesh is drawn into the shadow map of the shadow-casting
    /// directional light.
    pub cast_shadows: bool,
    /// When true, shadow-mapped light on this mesh is darkened where another object blocks
    /// the light.
    pub receive_shadows: bool,
}

impl Default for MeshRenderer {
    fn default() -> Self {
        Self {
            materials: vec![Material::default()],
            enabled: true,
            cast_shadows: true,
            receive_shadows: true,
        }
    }
}

impl MeshRenderer {
    /// Creates a renderer whose primary material is `material`, with drawing and shadows
    /// enabled.
    pub fn new(material: Material) -> Self {
        Self {
            materials: vec![material],
            ..Self::default()
        }
    }

    /// Returns the first material, or [`Material::default`] when the material list is empty.
    pub fn primary(&self) -> Material {
        self.materials.first().cloned().unwrap_or_default()
    }

    /// Creates a [`MeshFilter`] and a [`MeshRenderer`] for `mesh` and `material` in one
    /// step.
    pub fn from_mesh(mesh: Mesh, material: Material) -> (MeshFilter, MeshRenderer) {
        (MeshFilter { mesh: Some(mesh) }, MeshRenderer::new(material))
    }
}

crate::impl_component!(MeshRenderer, "MeshRenderer");

/// A 2D sprite source. The image is stored directly (no external asset needed).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Sprite {
    /// Sprite name; defaults to the texture name.
    pub name: String,
    /// Texture that stores the sprite pixels.
    pub texture: Texture2D,
    /// Texture pixels per world unit.
    pub pixels_per_unit: f32,
    /// Normalized pivot inside the sprite (0,0 top-left, 1,1 bottom-right).
    pub pivot: (f32, f32),
}

impl Sprite {
    /// Creates a sprite from `texture` with 100 pixels per unit and a centered pivot.
    pub fn new(texture: Texture2D) -> Self {
        Self {
            name: texture.name.clone(),
            texture,
            pixels_per_unit: 100.0,
            pivot: (0.5, 0.5),
        }
    }

    /// Creates a solid-color sprite of `width` × `height` pixels using `color`.
    pub fn solid(name: impl Into<String>, width: usize, height: usize, color: Color) -> Self {
        Self::new(Texture2D::new(name, width, height, color))
    }
}

/// Draws a [`Sprite`] either as a camera-facing billboard or in the object's local plane.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SpriteRenderer {
    /// Sprite to draw, or `None` when the renderer draws nothing.
    pub sprite: Option<Sprite>,
    /// Tint multiplied with the sprite texture (white keeps the texture unchanged).
    pub color: Color,
    /// Mirrors the sprite horizontally.
    pub flip_x: bool,
    /// Mirrors the sprite vertically.
    pub flip_y: bool,
    /// Transparent draw priority modeled after Unity. Higher values draw on top of lower
    /// values; within the same order, transparent geometry sorts back-to-front by depth.
    pub sorting_order: i32,
    /// When false, the sprite is not drawn.
    pub enabled: bool,
    /// When true the sprite rotates to face the active camera.
    pub billboard: bool,
}

impl Default for SpriteRenderer {
    fn default() -> Self {
        Self {
            sprite: None,
            color: Color::WHITE,
            flip_x: false,
            flip_y: false,
            sorting_order: 0,
            enabled: true,
            billboard: true,
        }
    }
}

impl SpriteRenderer {
    /// Creates a renderer for `sprite` with default tint, no flipping and billboarding
    /// enabled.
    pub fn new(sprite: Sprite) -> Self {
        Self {
            sprite: Some(sprite),
            ..Self::default()
        }
    }
}

crate::impl_component!(SpriteRenderer, "SpriteRenderer");

/// Draws connected line segments through a list of points.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LineRenderer {
    /// Vertices of the polyline, in world space when [`LineRenderer::use_world_space`] is
    /// true or in local space otherwise.
    pub points: Vec<Vec3>,
    /// Line thickness in world units.
    pub width: f32,
    /// Color at the first point; interpolated toward `end_color` along the line.
    pub start_color: Color,
    /// Color at the last point.
    pub end_color: Color,
    /// When true, connects the last point back to the first.
    pub looped: bool,
    /// When false, the line is not drawn.
    pub enabled: bool,
    /// True: points are world-space. False: points are in the object's local space.
    pub use_world_space: bool,
}

impl Default for LineRenderer {
    fn default() -> Self {
        Self {
            points: Vec::new(),
            width: 0.1,
            start_color: Color::WHITE,
            end_color: Color::WHITE,
            looped: false,
            enabled: true,
            use_world_space: true,
        }
    }
}

impl LineRenderer {
    /// Creates a line through `points` with the given width (clamped at zero) and a single
    /// color for both ends.
    pub fn new(points: Vec<Vec3>, width: f32, color: Color) -> Self {
        Self {
            points,
            width: width.max(0.0),
            start_color: color,
            end_color: color,
            ..Self::default()
        }
    }
}

crate::impl_component!(LineRenderer, "LineRenderer");

/// One recorded position in a [`TrailRenderer`] ribbon.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct TrailPoint {
    /// World-space position of the sample.
    pub position: Vec3,
    /// Seconds elapsed since the sample was recorded, used to fade it out.
    pub age: f32,
}

/// Draws a fading ribbon through [`TrailPoint`] samples.
///
/// Call [`crate::render::step_trails`] each frame to sample the object's world position when
/// `emitting`, age existing samples and drop samples older than `time`. `Engine::update`
/// calls it automatically. Samples can also be added directly to `points`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TrailRenderer {
    /// Lifetime of trail points in seconds. Samples older than this are dropped by
    /// [`crate::render::step_trails`] and fade toward transparent as they age.
    pub time: f32,
    /// Minimum world-space distance between automatic samples added by
    /// [`crate::render::step_trails`]. Non-finite values are treated as zero.
    pub min_vertex_distance: f32,
    /// Ribbon width in world units (default 0.15).
    pub width: f32,
    /// Ribbon color; each sample fades toward transparent as its age approaches `time`.
    pub color: Color,
    /// When true, [`crate::render::step_trails`] appends the object's world position at most
    /// once per call, subject to `min_vertex_distance`; when false, existing samples only age.
    pub emitting: bool,
    /// When false, the trail is not drawn.
    pub enabled: bool,
    /// Samples drawn as a ribbon in list order; skipped during serialization.
    #[serde(skip)]
    pub points: Vec<TrailPoint>,
}

impl Default for TrailRenderer {
    fn default() -> Self {
        Self {
            time: 1.0,
            min_vertex_distance: 0.1,
            width: 0.15,
            color: Color::from_rgb8(120, 200, 255),
            emitting: true,
            enabled: true,
            points: Vec::new(),
        }
    }
}

crate::impl_component!(TrailRenderer, "TrailRenderer");

/// Tone-mapping curve applied after exposure and before display encoding.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TonemapMode {
    /// Passes color values through without tone mapping.
    None,
    /// Applies the Reinhard curve `c / (1 + c)` per channel.
    Reinhard,
    /// Applies the ACES filmic approximation (Narkowicz fit), clamped to `0..=1`.
    Aces,
}

/// Scene-wide lighting, sky, fog, shadow and post-processing settings for the CPU renderer.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RenderSettings {
    /// Color of the ambient light added to every lit surface.
    pub ambient_color: Color,
    /// Multiplier applied to `ambient_color`; negative values are clamped to zero (default
    /// 0.28).
    pub ambient_intensity: f32,
    /// Procedural sky color straight up (+Y).
    pub sky_zenith: Color,
    /// Procedural sky color at the horizon.
    pub sky_horizon: Color,
    /// Procedural sky color straight down (-Y).
    pub sky_ground: Color,
    /// When true, blends distant fragments toward `fog_color` between `fog_start` and
    /// `fog_end`.
    pub fog_enabled: bool,
    /// Color that distant fragments blend toward when fog is enabled.
    pub fog_color: Color,
    /// Camera distance in world units where fog begins (default 30.0).
    pub fog_start: f32,
    /// Camera distance where fog reaches full strength; fog is skipped unless this is
    /// greater than `fog_start` (default 150.0).
    pub fog_end: f32,
    /// Enables shadow mapping; only the first directional light with shadow casting uses a
    /// shadow map (on by default).
    pub shadows_enabled: bool,
    /// Shadow map edge length in pixels, clamped to `128..=4096` (default 1024).
    pub shadow_map_size: usize,
    /// Maximum distance in world units from the active camera for shadow casters and shadowed
    /// receivers (default 50.0). Casters completely beyond this distance are left out of the
    /// shadow map, and fragments beyond it ignore the shadow map. The shadow map is fitted to
    /// the remaining casters. Non-finite values mean no distance limit; zero excludes casters
    /// away from the camera.
    pub shadow_distance: f32,
    /// Multiplier applied to linear color before tone mapping; negative values are treated
    /// as zero (default 1.0).
    pub exposure: f32,
    /// Tone-mapping curve applied after exposure (default [`TonemapMode::Aces`]).
    pub tonemap: TonemapMode,
    /// When true, linear output is converted to sRGB gamma; when false, output is clamped
    /// to `0..=1` without gamma encoding.
    pub gamma_correction: bool,
    /// Edge-darkening strength in screen space; `0.0` disables it and negative values are
    /// treated as zero (default 0.22).
    pub vignette: f32,
    /// Strength of the additive sun glow in the procedural sky background.
    pub sun_glow: f32,
    /// When true, triangles facing away from the camera are culled.
    pub backface_culling: bool,
}

impl Default for RenderSettings {
    fn default() -> Self {
        Self {
            ambient_color: Color::from_rgb8(140, 168, 210),
            ambient_intensity: 0.28,
            sky_zenith: Color::from_rgb8(38, 84, 168),
            sky_horizon: Color::from_rgb8(186, 213, 236),
            sky_ground: Color::from_rgb8(40, 50, 64),
            fog_enabled: false,
            fog_color: Color::from_rgb8(170, 190, 210),
            fog_start: 30.0,
            fog_end: 150.0,
            shadows_enabled: true,
            shadow_map_size: 1024,
            shadow_distance: 50.0,
            exposure: 1.0,
            tonemap: TonemapMode::Aces,
            gamma_correction: true,
            vignette: 0.22,
            sun_glow: 0.35,
            backface_culling: true,
        }
    }
}

/// Counters collected while rendering one frame.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RenderStats {
    /// Renderable objects collected for drawing (meshes, sprites, lines, trails and tilemaps).
    /// The tilemap pass counts at least one when it runs.
    pub visible_objects: usize,
    /// Draw submissions recorded for the frame.
    pub draw_calls: usize,
    /// Triangles submitted for rasterization by the 3D mesh, tilemap and UI passes.
    pub triangles_submitted: usize,
    /// Triangles that passed culling and overlapped the viewport in the 3D and tilemap
    /// passes.
    pub triangles_rasterized: usize,
    /// Fragments shaded across the 3D, tilemap and UI passes.
    pub fragments_shaded: usize,
    /// Active lights collected for shading.
    pub lights: usize,
    /// Opaque mesh renderers drawn into the directional light's shadow map.
    pub shadow_casters: usize,
    /// Transparent items (sprites, lines, trails, transparent mesh triangles and particle
    /// billboards) sorted and drawn back-to-front.
    pub transparent_items: usize,
    /// UI elements drawn in the screen-space overlay pass.
    pub ui_elements: usize,
    /// Render target width in pixels.
    pub width: usize,
    /// Render target height in pixels.
    pub height: usize,
}
