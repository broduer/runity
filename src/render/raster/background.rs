//! Skybox, gradient and solid-color background fill.

use crate::math::{Mat4, Vec3};
use crate::render::{Camera, CameraClearFlags, RenderSettings};

use super::color::{add3, mix3, rgb_of, scale3, Rgb};
use super::triangle::Frame;

pub(super) fn fill_background(
    frame: &mut Frame,
    camera: &Camera,
    camera_world: Mat4,
    viewport: (f32, f32, f32, f32),
    settings: &RenderSettings,
    sun: Option<(Vec3, Rgb)>,
) {
    let (vx, vy, vw, vh) = viewport;
    match camera.clear_flags() {
        CameraClearFlags::DepthOnly | CameraClearFlags::Nothing => return,
        CameraClearFlags::SolidColor => {
            let clear = rgb_of(camera.clear_color);
            frame.color.fill(clear);
            frame.coverage.fill(1.0);
            return;
        }
        CameraClearFlags::Skybox => {}
    }
    let (right, up, forward) = Camera::basis(camera_world);
    let aspect = vw / vh.max(1.0);
    let tan_half = (camera.field_of_view.clamp(1.0, 179.0) * 0.5)
        .to_radians()
        .tan();
    let zenith = rgb_of(settings.sky_zenith);
    let horizon = rgb_of(settings.sky_horizon);
    let ground = rgb_of(settings.sky_ground);
    let w = frame.width;
    let h = frame.height;
    for y in 0..h {
        for x in 0..w {
            let dir = if camera.orthographic {
                forward
            } else {
                let ndc_x = ((x as f32 + 0.5 - vx) / vw.max(1.0)) * 2.0 - 1.0;
                let ndc_y = 1.0 - ((y as f32 + 0.5 - vy) / vh.max(1.0)) * 2.0;
                (forward + right * (ndc_x * aspect * tan_half) + up * (ndc_y * tan_half))
                    .normalized()
            };
            let d = if dir == Vec3::ZERO { forward } else { dir };
            let mut c = if d.y >= 0.0 {
                let t = d.y.clamp(0.0, 1.0).powf(0.45);
                mix3(horizon, zenith, t)
            } else {
                let t = (-d.y).clamp(0.0, 1.0).powf(0.5);
                mix3(horizon, ground, t)
            };
            if let Some((sun_dir, sun_color)) = sun {
                let s = d.dot(sun_dir).max(0.0);
                let glow = s.powi(48) * settings.sun_glow + s.powi(6) * settings.sun_glow * 0.18;
                c = add3(c, scale3(sun_color, glow));
            }
            frame.color[y * w + x] = c;
        }
    }
    frame.coverage.fill(1.0);
}
