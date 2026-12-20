//! Camera component and projection helpers.

use serde::{Deserialize, Serialize};

use crate::math::{Color, Mat4, Quat, Ray, Rect, Vec2, Vec3, Vec4};

/// How the camera fills pixels that are not covered by scene geometry.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BackgroundMode {
    /// Draws a procedural gradient sky using the sky colors and sun glow from
    /// [`RenderSettings`](crate::render::RenderSettings).
    Skybox,
    /// Clears the target to [`Camera::clear_color`].
    SolidColor,
}

/// Camera component that defines the view and projection used to render a scene or viewport.
///
/// The camera looks along its local +Z axis. Attach it to a GameObject; the engine renders
/// through every active, enabled camera in ascending [`Camera::depth`] order.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Camera {
    /// Vertical field of view in degrees for perspective projection (default 60.0).
    pub field_of_view: f32,
    /// Near clipping plane distance in world units (default 0.3).
    pub near_clip_plane: f32,
    /// Far clipping plane distance in world units (default 1000.0).
    pub far_clip_plane: f32,
    /// When true, renders with an orthographic projection; otherwise perspective.
    pub orthographic: bool,
    /// Half-height of the orthographic view in world units (default 5.0).
    pub orthographic_size: f32,
    /// Color used to clear the target in [`BackgroundMode::SolidColor`] mode.
    pub clear_color: Color,
    /// Selects the procedural sky gradient or a solid clear color for uncovered pixels.
    pub background_mode: BackgroundMode,
    /// Normalized viewport inside the render target: x, y from top-left, width, height in 0..=1.
    pub viewport: Rect,
    /// Multi-camera sorting key: [`Engine::render`](crate::engine::Engine::render) draws active
    /// cameras in ascending depth order, so higher values draw on top. Cameras with equal depth
    /// keep scene walk order.
    pub depth: i32,
    /// Layer mask for 3D meshes and tilemaps: an entity with layer `0..=31` is skipped when its
    /// layer bit is clear in this mask, while other layer values are always drawn. Sprites,
    /// lines, trails, billboards and shadow-map casters do not test this mask.
    pub culling_mask: u32,
    /// When false, the camera is skipped when the engine looks for an active camera.
    pub enabled: bool,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            field_of_view: 60.0,
            near_clip_plane: 0.3,
            far_clip_plane: 1000.0,
            orthographic: false,
            orthographic_size: 5.0,
            clear_color: Color::from_rgb8(20, 28, 44),
            background_mode: BackgroundMode::Skybox,
            viewport: Rect::new(0.0, 0.0, 1.0, 1.0),
            depth: 0,
            culling_mask: u32::MAX,
            enabled: true,
        }
    }
}

crate::impl_component!(Camera, "Camera");

impl Camera {
    /// Creates a perspective camera with the default 3D settings (60° field of view,
    /// skybox background).
    pub fn default_3d() -> Self {
        Self::default()
    }

    /// Creates an orthographic camera with a solid background and size 5.0, the default
    /// setup for 2D scenes.
    pub fn default_2d() -> Self {
        Self {
            orthographic: true,
            orthographic_size: 5.0,
            background_mode: BackgroundMode::SolidColor,
            ..Self::default()
        }
    }

    /// View matrix from camera world matrix (camera looks along local +Z).
    pub fn view_matrix(&self, camera_world: Mat4) -> Mat4 {
        camera_world.inverse().unwrap_or(Mat4::IDENTITY)
    }

    /// Builds the camera projection matrix for the given viewport aspect ratio
    /// (width / height). Invalid or non-positive aspect and clip-plane values are clamped
    /// to safe defaults.
    pub fn projection_matrix(&self, aspect: f32) -> Mat4 {
        let near = self.near_clip_plane.max(1e-4);
        let far = self.far_clip_plane.max(near + 1e-3);
        let aspect = if aspect.is_finite() && aspect > 1e-5 {
            aspect
        } else {
            1.0
        };
        if self.orthographic {
            let half_h = self.orthographic_size.abs().max(1e-4);
            let half_w = half_h * aspect;
            Mat4::orthographic_lh(-half_w, half_w, -half_h, half_h, near, far)
        } else {
            Mat4::perspective_lh(self.field_of_view, aspect, near, far)
        }
    }

    /// Returns `projection_matrix(aspect) * view_matrix(camera_world)`, which maps world
    /// space to clip space.
    pub fn view_projection(&self, camera_world: Mat4, aspect: f32) -> Mat4 {
        self.projection_matrix(aspect) * self.view_matrix(camera_world)
    }

    /// Viewport in target pixels: `(x, y, width, height)`.
    pub fn viewport_pixels(
        &self,
        target_width: usize,
        target_height: usize,
    ) -> (f32, f32, f32, f32) {
        let tw = target_width as f32;
        let th = target_height as f32;
        let vx = self.viewport.x * tw;
        let vy = self.viewport.y * th;
        let vw = (self.viewport.width * tw).max(1.0);
        let vh = (self.viewport.height * th).max(1.0);
        (vx, vy, vw, vh)
    }

    /// Projects a world point to screen pixels. Returns `(x, y, ndc_z)` when visible.
    pub fn world_to_screen(
        &self,
        camera_world: Mat4,
        target_width: usize,
        target_height: usize,
        world_point: Vec3,
    ) -> Option<Vec3> {
        let aspect = {
            let (_, _, vw, vh) = self.viewport_pixels(target_width, target_height);
            vw / vh.max(1.0)
        };
        let vp = self.view_projection(camera_world, aspect);
        let clip = vp.mul_vec4(Vec4::new(world_point.x, world_point.y, world_point.z, 1.0));
        if clip.w.abs() < 1e-8 || clip.w < 0.0 {
            return None;
        }
        let ndc = Vec3::new(clip.x / clip.w, clip.y / clip.w, clip.z / clip.w);
        if ndc.z < 0.0 || ndc.z > 1.0 {
            return None;
        }
        let (vx, vy, vw, vh) = self.viewport_pixels(target_width, target_height);
        let sx = vx + (ndc.x * 0.5 + 0.5) * vw;
        let sy = vy + (1.0 - (ndc.y * 0.5 + 0.5)) * vh;
        Some(Vec3::new(sx, sy, ndc.z))
    }

    /// Builds a world-space ray through a screen pixel (origin is at the near plane).
    pub fn screen_ray(
        &self,
        camera_world: Mat4,
        target_width: usize,
        target_height: usize,
        screen_x: f32,
        screen_y: f32,
    ) -> Ray {
        let (vx, vy, vw, vh) = self.viewport_pixels(target_width, target_height);
        let aspect = vw / vh.max(1.0);
        let ndc_x = ((screen_x - vx) / vw) * 2.0 - 1.0;
        let ndc_y = 1.0 - ((screen_y - vy) / vh) * 2.0;
        let vp = self.view_projection(camera_world, aspect);
        let inv = vp.inverse().unwrap_or(Mat4::IDENTITY);
        let near = inv.mul_vec4(Vec4::new(ndc_x, ndc_y, 0.0, 1.0));
        let far = inv.mul_vec4(Vec4::new(ndc_x, ndc_y, 1.0, 1.0));
        let near_p = if near.w.abs() > 1e-9 {
            Vec3::new(near.x / near.w, near.y / near.w, near.z / near.w)
        } else {
            Vec3::ZERO
        };
        let far_p = if far.w.abs() > 1e-9 {
            Vec3::new(far.x / far.w, far.y / far.w, far.z / far.w)
        } else {
            Vec3::FORWARD
        };
        Ray::new(near_p, far_p - near_p)
    }

    /// Current camera basis in world space: right, up, forward.
    pub fn basis(camera_world: Mat4) -> (Vec3, Vec3, Vec3) {
        let m = camera_world
            .inverse()
            .map(|v| v.transpose())
            .unwrap_or(Mat4::IDENTITY);
        let right = m.transform_vector(Vec3::RIGHT).normalized();
        let up = m.transform_vector(Vec3::UP).normalized();
        let forward = m.transform_vector(Vec3::FORWARD).normalized();
        let right = if right == Vec3::ZERO {
            Vec3::RIGHT
        } else {
            right
        };
        let up = if up == Vec3::ZERO { Vec3::UP } else { up };
        let forward = if forward == Vec3::ZERO {
            Vec3::FORWARD
        } else {
            forward
        };
        (right, up, forward)
    }

    /// World-space camera direction from a rotation quaternion (safe helper).
    pub fn forward(rotation: Quat) -> Vec3 {
        let f = rotation.normalized() * Vec3::FORWARD;
        if f == Vec3::ZERO {
            Vec3::FORWARD
        } else {
            f
        }
    }

    /// Converts a viewport-local pixel into normalized device coordinates.
    pub fn pixel_to_ndc(&self, target_width: usize, target_height: usize, screen: Vec2) -> Vec2 {
        let (vx, vy, vw, vh) = self.viewport_pixels(target_width, target_height);
        Vec2::new(
            ((screen.x - vx) / vw) * 2.0 - 1.0,
            1.0 - ((screen.y - vy) / vh) * 2.0,
        )
    }
}
