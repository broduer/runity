//! Computed layout data for a UI tree, including camera projection context for world-space
//! canvases.

use std::collections::{BTreeMap, HashMap};

use crate::core::{Entity, Scene};
use crate::math::{Mat4, Vec2, Vec3, Vec4};
use crate::render::Camera;
use crate::ui::components::{Canvas, CanvasRenderMode, Mask, RectMask2D, ScrollRect};

use super::compute::collect_ui_children;
use super::measure::entity_preferred_size;
use super::rect::UiRect;

/// Camera state needed to project and pick world-space canvases.
///
/// The view-projection matrix maps world space to clip space for the camera's viewport aspect.
/// Screen points use UI coordinates: pixels from the bottom-left of the render target with +Y up.
/// The stored [`UiCamera::viewport`] uses top-left pixel coordinates, matching
/// [`Camera::viewport_pixels`](crate::render::Camera::viewport_pixels).
#[derive(Clone, Debug)]
pub struct UiCamera {
    /// Entity that owns the camera component used for this view.
    pub camera_entity: Entity,
    /// World matrix of the camera entity (`camera_world`), used to place camera-space planes
    /// such as `ScreenSpaceCamera` canvases at their `plane_distance`.
    pub camera_world: Mat4,
    /// World-space to clip-space matrix (`projection * view`).
    pub view_projection: Mat4,
    /// Inverse of [`UiCamera::view_projection`], when the matrix is invertible.
    pub inverse_view_projection: Option<Mat4>,
    /// Render target size in pixels used to build the projection.
    pub target_size: Vec2,
    /// Camera viewport in target pixels, with `x` and `y` measured from the top-left.
    pub viewport: UiRect,
    /// Camera near clip distance in world units, sanitized to match the projection.
    pub near_clip: f32,
    /// Camera far clip distance in world units, sanitized to match the projection.
    pub far_clip: f32,
    /// True when the camera uses an orthographic projection.
    pub orthographic: bool,
}

impl UiCamera {
    /// Camera viewport in UI screen coordinates (origin bottom-left, +Y up), in target pixels.
    pub fn viewport_ui_rect(&self) -> UiRect {
        UiRect::new(
            self.viewport.x,
            self.target_size.y - (self.viewport.y + self.viewport.height),
            self.viewport.width,
            self.viewport.height,
        )
    }

    /// Normalized device depth (`0` near, `1` far) of the fronto-parallel plane at `distance`
    /// camera units in front of the camera. Returns `None` for an invalid distance or when the
    /// plane lies outside the camera's near/far clip range.
    pub fn plane_ndc_z(&self, distance: f32) -> Option<f32> {
        if !distance.is_finite() || distance <= 0.0 || !self.camera_world.is_finite() {
            return None;
        }
        let world = self
            .camera_world
            .transform_point(Vec3::new(0.0, 0.0, distance));
        if !world.is_finite() {
            return None;
        }
        let clip = self
            .view_projection
            .mul_vec4(Vec4::new(world.x, world.y, world.z, 1.0));
        if !clip.is_finite() || clip.w.abs() < 1e-8 {
            return None;
        }
        let z = clip.z / clip.w;
        if z.is_finite() && (0.0..=1.0).contains(&z) {
            Some(z)
        } else {
            None
        }
    }

    /// Normalized device depth tolerance at `ndc_z` that corresponds to a 0.001-unit world-space
    /// separation for this camera's clip range and projection. Keeps the occlusion test stable
    /// near the camera without letting distant canvases collapse into a tie.
    pub(crate) fn depth_tolerance(&self, ndc_z: f32) -> f32 {
        const WORLD_EPSILON: f32 = 1e-3;
        const MIN_NDC_EPSILON: f32 = 1e-7;
        if !ndc_z.is_finite() {
            return MIN_NDC_EPSILON;
        }
        let range = self.far_clip - self.near_clip;
        if !range.is_finite() || range <= 0.0 {
            return 1e-4;
        }
        let ndc_eps = if self.orthographic {
            WORLD_EPSILON / range
        } else {
            let z_const = self.far_clip / range;
            let denom = (z_const - ndc_z).max(1e-6);
            let distance = (self.near_clip * self.far_clip) / (range * denom);
            if !distance.is_finite() || distance <= 0.0 {
                return MIN_NDC_EPSILON;
            }
            WORLD_EPSILON * denom / distance
        };
        if ndc_eps.is_finite() {
            ndc_eps.max(MIN_NDC_EPSILON)
        } else {
            MIN_NDC_EPSILON
        }
    }

    /// True when a UI point (origin bottom-left, +Y up) lies inside the camera viewport and the
    /// layout target bounds.
    pub fn contains_screen_point(&self, point: Vec2) -> bool {
        if !point.is_finite()
            || self.target_size.x <= 0.0
            || self.target_size.y <= 0.0
            || point.x < 0.0
            || point.y < 0.0
            || point.x > self.target_size.x
            || point.y > self.target_size.y
        {
            return false;
        }
        let top_y = self.target_size.y - point.y;
        point.x >= self.viewport.x
            && point.x <= self.viewport.x_max()
            && top_y >= self.viewport.y
            && top_y <= self.viewport.y_max()
    }

    /// Projects a world point to UI screen pixels (origin bottom-left, +Y up), or `None` when the
    /// point is behind the camera or outside its depth range.
    pub fn world_to_screen(&self, world: Vec3) -> Option<Vec2> {
        if !world.is_finite() {
            return None;
        }
        let clip = self
            .view_projection
            .mul_vec4(Vec4::new(world.x, world.y, world.z, 1.0));
        if !clip.is_finite() || clip.w.abs() < 1e-8 || clip.w <= 0.0 {
            return None;
        }
        let inv_w = 1.0 / clip.w;
        let ndc_x = clip.x * inv_w;
        let ndc_y = clip.y * inv_w;
        let ndc_z = clip.z * inv_w;
        if !ndc_x.is_finite() || !ndc_y.is_finite() || !(0.0..=1.0).contains(&ndc_z) {
            return None;
        }
        let vx = self.viewport.x;
        let vy = self.viewport.y;
        let vw = self.viewport.width;
        let vh = self.viewport.height;
        let sx = vx + (ndc_x * 0.5 + 0.5) * vw;
        let sy_top = vy + (1.0 - (ndc_y * 0.5 + 0.5)) * vh;
        let sy_ui = self.target_size.y - sy_top;
        if sx.is_finite() && sy_ui.is_finite() {
            Some(Vec2::new(sx, sy_ui))
        } else {
            None
        }
    }

    /// Builds a world-space ray through a UI screen point (origin bottom-left, +Y up). The ray
    /// starts at the near plane and points into the scene. Returns `None` when the point is
    /// outside the viewport or the projection cannot be inverted.
    pub fn screen_ray(&self, screen_point: Vec2) -> Option<(Vec3, Vec3)> {
        if !self.contains_screen_point(screen_point) {
            return None;
        }
        let inv = self.inverse_view_projection?;
        let vx = self.viewport.x;
        let vy = self.viewport.y;
        let vw = self.viewport.width.max(1e-6);
        let vh = self.viewport.height.max(1e-6);
        let top_y = self.target_size.y - screen_point.y;
        let ndc_x = ((screen_point.x - vx) / vw) * 2.0 - 1.0;
        let ndc_y = 1.0 - ((top_y - vy) / vh) * 2.0;
        let near = inv.mul_vec4(Vec4::new(ndc_x, ndc_y, 0.0, 1.0));
        let far = inv.mul_vec4(Vec4::new(ndc_x, ndc_y, 1.0, 1.0));
        if !near.is_finite() || !far.is_finite() {
            return None;
        }
        if near.w.abs() < 1e-9 || far.w.abs() < 1e-9 {
            return None;
        }
        let near_p = Vec3::new(near.x / near.w, near.y / near.w, near.z / near.w);
        let far_p = Vec3::new(far.x / far.w, far.y / far.w, far.z / far.w);
        let dir = far_p - near_p;
        if !near_p.is_finite() || !dir.is_finite() || dir.sqr_magnitude() < 1e-12 {
            return None;
        }
        Some((near_p, dir.normalized()))
    }
}

/// Builds camera projection context for UI layout and rendering. Invalid sizes become zero; the
/// viewport is clamped to a positive size so the projection matrix stays finite.
pub(crate) fn camera_view_from(
    camera_entity: Entity,
    camera: &Camera,
    camera_world: Mat4,
    screen_size: Vec2,
) -> UiCamera {
    let sw = if screen_size.x.is_finite() {
        screen_size.x.max(0.0)
    } else {
        0.0
    };
    let sh = if screen_size.y.is_finite() {
        screen_size.y.max(0.0)
    } else {
        0.0
    };
    let vp = camera.viewport;
    let safe = |v: f32, fallback: f32| if v.is_finite() { v } else { fallback };
    let vx = safe(vp.x, 0.0) * sw;
    let vy = safe(vp.y, 0.0) * sh;
    let vw = (safe(vp.width, 1.0) * sw).max(1.0);
    let vh = (safe(vp.height, 1.0) * sh).max(1.0);
    let aspect = (vw / vh).max(1e-5);
    let view_projection = camera.view_projection(camera_world, aspect);
    let inverse_view_projection = view_projection.inverse();
    let near_clip = camera.near_clip_plane.max(1e-4);
    let far_clip = camera.far_clip_plane.max(near_clip + 1e-3);
    UiCamera {
        camera_entity,
        camera_world,
        view_projection,
        inverse_view_projection,
        target_size: Vec2::new(sw, sh),
        viewport: UiRect::new(vx, vy, vw, vh),
        near_clip,
        far_clip,
        orthographic: camera.orthographic,
    }
}

/// Result of UI layout for one or more canvases, sorted by draw order.
///
/// Rectangles in [`UiLayout::rects`] use screen pixels (origin bottom-left, +Y up) for
/// `ScreenSpaceOverlay` and `ScreenSpaceCamera` canvases. `ScreenSpaceCamera` canvases fill the
/// camera viewport when camera context is supplied and the full screen otherwise. For
/// `WorldSpace` canvases the rectangles are canvas-local units on the canvas plane; they are
/// projected through [`UiLayout::camera_view`] when rendering and hit testing.
#[derive(Clone, Debug, Default)]
pub struct UiLayout {
    /// Canvas screen size in pixels used for the layout pass.
    pub screen_size: Vec2,
    /// Final rectangles for every active UI element under an enabled Canvas. Screen-space canvases
    /// use screen pixels; world-space canvases use canvas-local units.
    pub rects: BTreeMap<Entity, UiRect>,
    /// Back-to-front draw and hit-test order: `WorldSpace` canvases first, then
    /// `ScreenSpaceCamera` canvases, then `ScreenSpaceOverlay` canvases. Within each class,
    /// lower [`sorting_order`](crate::ui::Canvas::sorting_order) comes first, then hierarchy
    /// order. Entries later in the list are on top.
    pub order: Vec<Entity>,
    /// Canvas entities included in this layout, in draw order: `WorldSpace` first, then
    /// `ScreenSpaceCamera`, then `ScreenSpaceOverlay`, ordered by sorting order within each class.
    pub canvases: Vec<Entity>,
    /// Canvas that owns each UI element.
    pub canvas_of: HashMap<Entity, Entity>,
    /// Nearest RectTransform ancestor of each element (None when parented directly to a canvas).
    pub parent_ui: HashMap<Entity, Option<Entity>>,
    /// Camera view used to project and hit-test world-space canvases, when supplied to layout or
    /// attached by [`render_ui_with_camera`](crate::ui::render_ui_with_camera).
    pub camera_view: Option<UiCamera>,
    /// Render mode of each canvas included in the layout.
    pub canvas_modes: HashMap<Entity, CanvasRenderMode>,
    /// Scaled root rectangle of each canvas. Overlay canvases cover the layout screen area;
    /// screen-space camera canvases cover the camera viewport when camera context is supplied
    /// and the screen area otherwise. World-space canvas rectangles are in canvas-local units
    /// and follow the canvas `RectTransform` size and pivot.
    pub canvas_rects: HashMap<Entity, UiRect>,
    /// Clipping bounds of each canvas in its own layout units. Screen-space canvases use the
    /// screen rectangle; world-space canvases use the union of the root rectangle, all laid-out
    /// elements and open dropdown popups so content and popups outside the root rectangle still
    /// render.
    pub canvas_bounds: HashMap<Entity, UiRect>,
    /// Effective `Canvas::scale_factor` applied to each canvas during layout.
    pub canvas_scales: HashMap<Entity, f32>,
}

impl UiLayout {
    /// Final rectangle computed for `entity`, if it is part of the layout. Screen-space canvases
    /// return screen pixels; world-space canvases return canvas-local units.
    pub fn rect(&self, entity: Entity) -> Option<UiRect> {
        self.rects.get(&entity).copied()
    }

    /// True when `entity` has a computed rectangle in the layout.
    pub fn contains(&self, entity: Entity) -> bool {
        self.rects.contains_key(&entity)
    }

    /// Number of laid-out UI elements.
    pub fn len(&self) -> usize {
        self.rects.len()
    }

    /// True when no UI elements were laid out.
    pub fn is_empty(&self) -> bool {
        self.rects.is_empty()
    }

    /// Iterates over `(entity, rectangle)` pairs in draw order (back to front).
    pub fn iter(&self) -> impl Iterator<Item = (Entity, UiRect)> + '_ {
        self.order
            .iter()
            .filter_map(|e| self.rects.get(e).map(|r| (*e, *r)))
    }

    /// Render mode of `canvas`, if it was included in this layout.
    pub fn canvas_mode(&self, canvas: Entity) -> Option<CanvasRenderMode> {
        self.canvas_modes.get(&canvas).copied()
    }

    /// Root rectangle of `canvas` in its layout units (scaled for `scale_factor`).
    pub fn canvas_rect(&self, canvas: Entity) -> Option<UiRect> {
        self.canvas_rects.get(&canvas).copied()
    }

    /// Clipping bounds of `canvas` in its layout units.
    pub fn canvas_bounds(&self, canvas: Entity) -> Option<UiRect> {
        self.canvas_bounds.get(&canvas).copied()
    }

    /// Canvas that owns `entity`, if it was laid out.
    pub fn canvas_for(&self, entity: Entity) -> Option<Entity> {
        self.canvas_of.get(&entity).copied()
    }

    /// Render mode of the canvas that owns `entity`, defaulting to screen-space overlay when the
    /// entity was not laid out.
    pub fn canvas_mode_for(&self, entity: Entity) -> CanvasRenderMode {
        self.canvas_of
            .get(&entity)
            .and_then(|canvas| self.canvas_modes.get(canvas))
            .copied()
            .unwrap_or(CanvasRenderMode::ScreenSpaceOverlay)
    }

    /// Effective scale factor of the canvas that owns `entity` (1.0 when unknown).
    pub fn canvas_scale_for(&self, entity: Entity) -> f32 {
        self.canvas_of
            .get(&entity)
            .and_then(|canvas| self.canvas_scales.get(canvas))
            .copied()
            .unwrap_or(1.0)
    }

    /// True when `entity` belongs to a `WorldSpace` canvas.
    pub fn is_world_space(&self, entity: Entity) -> bool {
        self.canvas_mode_for(entity) == CanvasRenderMode::WorldSpace
    }

    /// Converts a UI screen point (origin bottom-left, +Y up) into the local layout space of the
    /// canvas that owns `entity`.
    ///
    /// Screen-space canvases return the point unchanged. World-space canvases project a camera ray
    /// through the screen point onto the canvas plane (`z = 0` in canvas-local space) and return
    /// the local X/Y coordinates. Returns `None` when the entity is not laid out, no camera view
    /// is attached, the point is outside the camera viewport, or the ray does not hit the canvas
    /// plane in front of the camera.
    pub fn pointer_to_local(
        &self,
        scene: &Scene,
        entity: Entity,
        screen_point: Vec2,
    ) -> Option<Vec2> {
        self.pointer_to_local_with_depth(scene, entity, screen_point)
            .map(|(local, _)| local)
    }

    /// Converts a UI screen point into the local layout space of the owning canvas and returns the
    /// canvas surface's normalized device depth at that point.
    ///
    /// Overlay canvases and camera-space canvases without camera context return `None` for the
    /// depth. `ScreenSpaceCamera` canvases use their `plane_distance`; a plane outside the camera
    /// near/far range returns `None` because that canvas is not rendered. `WorldSpace` canvases
    /// return the NDC depth where the camera ray hits the canvas plane.
    pub fn pointer_to_local_with_depth(
        &self,
        scene: &Scene,
        entity: Entity,
        screen_point: Vec2,
    ) -> Option<(Vec2, Option<f32>)> {
        if !screen_point.is_finite() {
            return None;
        }
        let canvas = self.canvas_of.get(&entity).copied()?;
        let mode = self
            .canvas_modes
            .get(&canvas)
            .copied()
            .unwrap_or(CanvasRenderMode::ScreenSpaceOverlay);
        match mode {
            CanvasRenderMode::ScreenSpaceOverlay => Some((screen_point, None)),
            CanvasRenderMode::ScreenSpaceCamera => {
                let Some(view) = self.camera_view.as_ref() else {
                    return Some((screen_point, None));
                };
                let plane_distance = scene
                    .get(canvas)
                    .and_then(|o| o.get::<Canvas>())
                    .map(|c| c.effective_plane_distance())
                    .unwrap_or(100.0);
                let plane_z = view.plane_ndc_z(plane_distance)?;
                Some((screen_point, Some(plane_z)))
            }
            CanvasRenderMode::WorldSpace => {
                let view = self.camera_view.as_ref()?;
                let (ray_origin, ray_dir) = view.screen_ray(screen_point)?;
                let world = scene.world_matrix(canvas);
                let inv_world = world.inverse()?;
                let plane_point = world.transform_point(Vec3::ZERO);
                let mut normal = world.transform_vector(Vec3::FORWARD);
                if !plane_point.is_finite() || !normal.is_finite() || normal.sqr_magnitude() < 1e-16
                {
                    return None;
                }
                normal = normal.normalized();
                let denom = ray_dir.dot(normal);
                if denom.abs() < 1e-7 {
                    return None;
                }
                let t = (plane_point - ray_origin).dot(normal) / denom;
                if !t.is_finite() || t < -1e-4 {
                    return None;
                }
                let hit = ray_origin + ray_dir * t.max(0.0);
                let clip = view
                    .view_projection
                    .mul_vec4(Vec4::new(hit.x, hit.y, hit.z, 1.0));
                if !clip.is_finite() || clip.w <= 0.0 {
                    return None;
                }
                let ndc_z = clip.z / clip.w;
                if !(0.0..=1.0).contains(&ndc_z) {
                    return None;
                }
                let local = inv_world.transform_point(hit);
                if local.is_finite() {
                    Some((Vec2::new(local.x, local.y), Some(ndc_z)))
                } else {
                    None
                }
            }
        }
    }

    /// Projects a canvas-local layout point for `entity` to UI screen pixels (origin bottom-left,
    /// +Y up). Screen-space canvases return the point unchanged. Returns `None` for world-space
    /// canvases when no camera view is attached or the point is behind the camera.
    pub fn local_to_screen(
        &self,
        scene: &Scene,
        entity: Entity,
        local_point: Vec2,
    ) -> Option<Vec2> {
        if !local_point.is_finite() {
            return None;
        }
        let canvas = self.canvas_of.get(&entity).copied()?;
        let mode = self
            .canvas_modes
            .get(&canvas)
            .copied()
            .unwrap_or(CanvasRenderMode::ScreenSpaceOverlay);
        if mode != CanvasRenderMode::WorldSpace {
            return Some(local_point);
        }
        let view = self.camera_view.as_ref()?;
        let world = scene.world_matrix(canvas);
        let world_point = world.transform_point(Vec3::new(local_point.x, local_point.y, 0.0));
        view.world_to_screen(world_point)
    }

    /// Converts a screen-space pointer movement `screen_delta` into local layout units for the
    /// canvas that owns `entity`. For world-space canvases both the current point and the
    /// previous point (`screen_point - screen_delta`) are projected onto the canvas plane.
    pub fn pointer_delta_to_local(
        &self,
        scene: &Scene,
        entity: Entity,
        screen_point: Vec2,
        screen_delta: Vec2,
    ) -> Option<Vec2> {
        if !screen_point.is_finite() || !screen_delta.is_finite() {
            return None;
        }
        if !self.is_world_space(entity) {
            return Some(screen_delta);
        }
        let current = self.pointer_to_local(scene, entity, screen_point)?;
        let previous = self.pointer_to_local(scene, entity, screen_point - screen_delta)?;
        let delta = current - previous;
        if delta.is_finite() {
            Some(delta)
        } else {
            None
        }
    }

    /// True when a screen point lies inside the visible area of the canvas owning `entity`.
    /// Overlay canvases use the layout screen bounds, `ScreenSpaceCamera` canvases use their
    /// camera-viewport canvas rectangle, and world-space canvases require a valid projection onto
    /// the canvas plane inside the canvas clip bounds.
    pub fn pointer_in_canvas_area(
        &self,
        scene: &Scene,
        entity: Entity,
        screen_point: Vec2,
    ) -> bool {
        let canvas = self.canvas_of.get(&entity).copied();
        let world = canvas
            .and_then(|c| self.canvas_modes.get(&c))
            .map(|m| *m == CanvasRenderMode::WorldSpace)
            .unwrap_or(false);
        if !world {
            let inside_screen = screen_point.is_finite()
                && screen_point.x >= 0.0
                && screen_point.y >= 0.0
                && screen_point.x < self.screen_size.x
                && screen_point.y < self.screen_size.y;
            if !inside_screen {
                return false;
            }
            return canvas
                .and_then(|c| self.canvas_rects.get(&c).copied())
                .map(|rect| rect.contains(screen_point))
                .unwrap_or(true);
        }
        let Some(local) = self.pointer_to_local(scene, entity, screen_point) else {
            return false;
        };
        canvas
            .and_then(|c| self.canvas_bounds.get(&c))
            .map(|bounds| bounds.contains(local))
            .unwrap_or(false)
    }

    /// Topmost screen-space element whose rectangle contains `point` in draw order (ignores
    /// raycast flags and clipping; see [`UiLayout::clip_rect`]). World-space elements are skipped
    /// because their rectangles are in canvas-local units; use
    /// [`hit_test`](crate::ui::hit_test) for camera-aware picking.
    pub fn topmost_at(&self, point: Vec2) -> Option<Entity> {
        self.order.iter().rev().copied().find(|e| {
            if self.is_world_space(*e) {
                return false;
            }
            self.rects
                .get(e)
                .map(|r| r.contains(point))
                .unwrap_or(false)
        })
    }

    /// Intersection of all clipping ancestors (Canvas, Mask, RectMask2D, ScrollRect) of `entity`.
    /// The coordinate space follows the owning canvas: screen pixels for screen-space canvases,
    /// canvas-local units for world-space canvases. Returns the canvas bounds when nothing clips
    /// the element.
    pub fn clip_rect(&self, scene: &Scene, entity: Entity) -> UiRect {
        let canvas = self.canvas_of.get(&entity).copied();
        let world = canvas
            .and_then(|c| self.canvas_modes.get(&c))
            .map(|m| *m == CanvasRenderMode::WorldSpace)
            .unwrap_or(false);
        let bounds = if world {
            canvas
                .and_then(|c| self.canvas_bounds.get(&c).copied())
                .unwrap_or(UiRect::new(0.0, 0.0, 0.0, 0.0))
        } else {
            let screen = UiRect::new(
                0.0,
                0.0,
                self.screen_size.x.max(0.0),
                self.screen_size.y.max(0.0),
            );
            canvas
                .and_then(|c| self.canvas_rects.get(&c).copied())
                .unwrap_or(screen)
        };
        let mut clip = bounds;
        let mut cur = scene.parent(entity);
        let mut guard = 0usize;
        while let Some(parent) = cur {
            guard += 1;
            if guard > scene.object_count() + 2 {
                break;
            }
            let Some(obj) = scene.get(parent) else { break };
            if obj.has::<Canvas>() {
                break;
            }
            let clips = obj.get::<ScrollRect>().map(|s| s.enabled).unwrap_or(false)
                || obj.get::<RectMask2D>().map(|m| m.enabled).unwrap_or(false)
                || obj.get::<Mask>().map(|m| m.enabled).unwrap_or(false);
            if clips {
                if let Some(r) = self.rects.get(&parent) {
                    match clip.intersect(*r) {
                        Some(i) => clip = i,
                        None => return UiRect::new(clip.x, clip.y, 0.0, 0.0),
                    }
                }
            }
            cur = scene.parent(parent);
        }
        clip
    }

    /// Direct UI children of `entity` (first RectTransform descendants; empty groups without a
    /// RectTransform are traversed).
    pub fn ui_children(&self, scene: &Scene, entity: Entity) -> Vec<Entity> {
        let mut out = Vec::new();
        collect_ui_children(scene, self, entity, &mut out);
        out
    }

    /// Preferred size of an element based on its LayoutElement, Text, layout group or children.
    pub fn preferred_size(&self, scene: &Scene, entity: Entity) -> Vec2 {
        entity_preferred_size(scene, self, entity, &self.ui_children(scene, entity))
    }
}
