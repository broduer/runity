//! Canvas and raycasting components.

use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------
// Canvas & raycasting
// ---------------------------------------------------------------------------

/// Smallest and largest usable canvas scale factor; other values fall back to `1.0`.
const MIN_SCALE: f32 = 1e-4;
const MAX_SCALE: f32 = 1e3;

fn default_plane_distance() -> f32 {
    100.0
}

/// Coordinate space and rendering mode of a [`Canvas`].
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CanvasRenderMode {
    /// Draws directly to the screen in pixel coordinates. This is the default mode. Overlay
    /// canvases draw and hit-test above `ScreenSpaceCamera` and `WorldSpace` canvases regardless
    /// of sorting order, and are drawn once after all cameras.
    ScreenSpaceOverlay,
    /// Draws in screen-pixel coordinates over the rendering camera's viewport at
    /// [`Canvas::plane_distance`] in front of the camera. When camera context is supplied, the
    /// canvas rectangle matches the camera viewport and rendering is depth-tested against
    /// rendered world surfaces (including transparent geometry and tilemaps): objects closer than
    /// the canvas plane occlude it, and a plane outside
    /// the camera's near/far range is hidden. A canvas without camera context falls back to the
    /// full screen rectangle without camera context, and is hidden when the plane falls outside
    /// the near/far range. Camera-space canvases draw and hit-test above `WorldSpace` canvases
    /// and below `ScreenSpaceOverlay` canvases; `sorting_order` orders canvases within the same
    /// render class. They are rendered inside their camera pass, while `ScreenSpaceOverlay`
    /// canvases are drawn once after all cameras.
    ScreenSpaceCamera,
    /// Places the canvas in world space. The canvas GameObject's transform and its
    /// [`RectTransform`](super::RectTransform) define a local plane that is projected through the
    /// active camera when a camera view is supplied to layout or rendering.
    WorldSpace,
}

/// Root of a UI tree.
///
/// `ScreenSpaceOverlay` canvases use screen pixels with the origin at the bottom-left and fill the
/// layout screen area. `ScreenSpaceCamera` canvases also use screen pixels, and fill the current
/// camera's viewport when camera context is supplied (otherwise the full layout screen). A
/// `WorldSpace` canvas is laid out in canvas-local units: its own
/// [`RectTransform`](super::RectTransform) `size_delta` and `pivot` define the canvas rectangle in
/// local space (anchors and anchored position are ignored on the canvas root). When that
/// component is absent, a world-space canvas uses a centered fallback rectangle of `640 x 480`
/// local units. The GameObject's scene transform supplies the canvas world matrix.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Canvas {
    /// Coordinate space and rendering mode; defaults to [`CanvasRenderMode::ScreenSpaceOverlay`].
    pub render_mode: CanvasRenderMode,
    /// Sort key within a render class: higher values draw on top and hit-test first. Render
    /// classes, from lowest to highest, are `WorldSpace`, `ScreenSpaceCamera` and
    /// `ScreenSpaceOverlay`, regardless of sorting order.
    pub sorting_order: i32,
    /// When false, the canvas and its descendants are skipped by layout, rendering and hit tests.
    pub enabled: bool,
    /// Scale multiplier applied to child layout positions and sizes (default `1.0`). Non-finite or
    /// non-positive values fall back to `1.0` and values are clamped to a safe range. Anchors
    /// keep referring to the unscaled canvas rectangle, so a factor of `2.0` doubles a fixed
    /// `100 x 50` child to `200 x 100` screen pixels while keeping it centered.
    pub scale_factor: f32,
    /// Distance in front of the camera for `ScreenSpaceCamera` canvases (default `100.0`).
    /// One layout pixel maps to one target pixel across the camera viewport, while rendering
    /// tests the canvas plane at this distance against the world-surface depth buffer. Geometry
    /// closer than the plane occludes the canvas; a non-positive or non-finite distance falls
    /// back to `100.0`, and a plane outside the camera's near/far range is hidden.
    #[serde(default = "default_plane_distance")]
    pub plane_distance: f32,
}

impl Default for Canvas {
    fn default() -> Self {
        Self {
            render_mode: CanvasRenderMode::ScreenSpaceOverlay,
            sorting_order: 0,
            enabled: true,
            scale_factor: 1.0,
            plane_distance: default_plane_distance(),
        }
    }
}

impl Canvas {
    /// Creates an enabled overlay canvas with sorting order 0, scale factor 1.0 and plane distance
    /// 100.0.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates an enabled canvas with the given render mode and default remaining fields.
    pub fn with_render_mode(mode: CanvasRenderMode) -> Self {
        Self {
            render_mode: mode,
            ..Self::default()
        }
    }

    /// Sets the canvas sorting order and returns the modified canvas.
    pub fn with_sorting_order(mut self, order: i32) -> Self {
        self.sorting_order = order;
        self
    }

    /// Sets the canvas render mode and returns the modified canvas.
    pub fn with_mode(mut self, mode: CanvasRenderMode) -> Self {
        self.render_mode = mode;
        self
    }

    /// Sets the canvas scale factor (non-finite values fall back to `1.0`) and returns the
    /// modified canvas.
    pub fn with_scale_factor(mut self, scale_factor: f32) -> Self {
        self.scale_factor = if scale_factor.is_finite() {
            scale_factor.clamp(MIN_SCALE, MAX_SCALE)
        } else {
            1.0
        };
        self
    }

    /// Sets `plane_distance` for `ScreenSpaceCamera` canvases; non-finite or non-positive values
    /// fall back to the default `100.0`, and returns the modified canvas.
    pub fn with_plane_distance(mut self, distance: f32) -> Self {
        self.plane_distance = if distance.is_finite() && distance > 0.0 {
            distance
        } else {
            default_plane_distance()
        };
        self
    }

    /// Effective plane distance after sanitizing: non-finite or non-positive values become the
    /// default `100.0`.
    pub fn effective_plane_distance(&self) -> f32 {
        if self.plane_distance.is_finite() && self.plane_distance > 0.0 {
            self.plane_distance
        } else {
            default_plane_distance()
        }
    }

    /// Effective scale factor after sanitizing: non-finite or non-positive values become `1.0`
    /// and the result is clamped to a safe positive range.
    pub(crate) fn effective_scale(&self) -> f32 {
        if self.scale_factor.is_finite() && self.scale_factor > 0.0 {
            self.scale_factor.clamp(MIN_SCALE, MAX_SCALE)
        } else {
            1.0
        }
    }
}

crate::impl_component!(Canvas, "Canvas");

/// Enables pointer raycasts for the Canvas it is attached to. A Canvas without this
/// component also accepts raycasts (defaults to enabled).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GraphicRaycaster {
    /// When false, hit tests skip this canvas; defaults to true.
    pub enabled: bool,
}

impl Default for GraphicRaycaster {
    fn default() -> Self {
        Self { enabled: true }
    }
}

impl GraphicRaycaster {
    /// Creates an enabled raycaster.
    pub fn new() -> Self {
        Self::default()
    }
}

crate::impl_component!(GraphicRaycaster, "GraphicRaycaster");
