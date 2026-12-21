//! CPU UI renderer: images, textures, bitmap text and built-in widget visuals.

use crate::core::{Entity, Scene};
use crate::math::{Color, Mat4, Vec2, Vec3, Vec4};
use crate::render::{Camera, ImageBuffer, RenderStats, Texture2D};

use super::components::*;
use super::font;
use super::layout::{self, UiLayout, UiRect};

/// Largest offscreen edge in pixels for a world-space canvas.
const WORLD_MAX_DIM: usize = 2048;
/// Largest offscreen pixel count for a world-space canvas (bounds allocation size).
const WORLD_MAX_PIXELS: usize = 2_097_152;

const EMPTY: UiRect = UiRect {
    x: 0.0,
    y: 0.0,
    width: 0.0,
    height: 0.0,
};

use super::{depth_in_front, ui_depth_tolerance};

struct Painter<'a> {
    target: &'a mut ImageBuffer,
    clip: UiRect,
    /// Local UI coordinate at the bottom-left corner of the target pixel space.
    origin: Vec2,
    /// Target pixels per local layout unit.
    scale: f32,
    /// Optional world-surface depth buffer, plane NDC depth and NDC tolerance for
    /// `ScreenSpaceCamera` canvases.
    plane_depth: Option<(&'a [f32], f32, f32)>,
    draws: usize,
    fragments: usize,
    painted: bool,
}

impl<'a> Painter<'a> {
    fn new(target: &'a mut ImageBuffer, clip: UiRect) -> Self {
        Self::with_mapping(target, clip, Vec2::ZERO, 1.0)
    }

    /// Creates a painter that maps a local UI rectangle range starting at `origin` onto the
    /// target buffer at `scale` pixels per local unit.
    fn with_mapping(target: &'a mut ImageBuffer, clip: UiRect, origin: Vec2, scale: f32) -> Self {
        let origin = if origin.is_finite() {
            origin
        } else {
            Vec2::ZERO
        };
        let scale = if scale.is_finite() && scale > 1e-7 {
            scale
        } else {
            1.0
        };
        Self {
            target,
            clip,
            origin,
            scale,
            plane_depth: None,
            draws: 0,
            fragments: 0,
            painted: false,
        }
    }

    /// Creates a screen-pixel painter whose pixels are rejected when the canvas plane lies behind
    /// rendered world surfaces in `depth`.
    fn with_plane_depth(
        target: &'a mut ImageBuffer,
        clip: UiRect,
        depth: &'a [f32],
        plane_z: f32,
        tolerance: f32,
    ) -> Self {
        let mut painter = Self::with_mapping(target, clip, Vec2::ZERO, 1.0);
        painter.plane_depth = Some((depth, plane_z, tolerance));
        painter
    }

    /// True when the pixel passes the optional camera-plane depth test.
    fn pixel_visible(&self, x: usize, py: usize) -> bool {
        let Some((depth, plane_z, tolerance)) = self.plane_depth else {
            return true;
        };
        let idx = py.saturating_mul(self.target.width).saturating_add(x);
        match depth.get(idx) {
            Some(&scene_z) => depth_in_front(plane_z, scene_z, tolerance),
            None => true,
        }
    }

    /// Blits a local-space axis-aligned rect pixel by pixel. Returns the number of pixels written.
    fn blit_rect(&mut self, rect: UiRect, color: Color) -> usize {
        if !(rect.width > 0.0 && rect.height > 0.0) || !color.a.is_finite() || color.a <= 0.0 {
            return 0;
        }
        if rect.width > 1e5 || rect.height > 1e5 {
            return 0;
        }
        let sx0 = (rect.x - self.origin.x) * self.scale;
        let sx1 = (rect.x_max() - self.origin.x) * self.scale;
        let sy0 = (rect.y - self.origin.y) * self.scale;
        let sy1 = (rect.y_max() - self.origin.y) * self.scale;
        if !(sx0.is_finite() && sx1.is_finite() && sy0.is_finite() && sy1.is_finite()) {
            return 0;
        }
        let h = self.target.height as f32;
        let x0 = sx0.floor() as i32;
        let x1 = sx1.ceil() as i32;
        let py_start = (h - sy1).floor() as i32;
        let py_end = (h - sy0).ceil() as i32;
        let w = self.target.width as i32;
        let th = self.target.height as i32;
        let py_from = py_start.max(0);
        let py_to = py_end.min(th);
        let x_from = x0.max(0);
        let x_to = x1.min(w);
        if py_from >= py_to || x_from >= x_to {
            return 0;
        }
        let mut count = 0usize;
        for py in py_from..py_to {
            let uy = self.origin.y + (h - py as f32 - 0.5) / self.scale;
            if uy < rect.y || uy > rect.y_max() {
                continue;
            }
            if uy < self.clip.y || uy > self.clip.y_max() {
                continue;
            }
            for x in x_from..x_to {
                let ux = self.origin.x + (x as f32 + 0.5) / self.scale;
                if ux < rect.x || ux > rect.x_max() {
                    continue;
                }
                if ux < self.clip.x || ux > self.clip.x_max() {
                    continue;
                }
                if !self.pixel_visible(x as usize, py as usize) {
                    continue;
                }
                self.target.blend_pixel(x, py, color);
                count += 1;
            }
        }
        count
    }

    fn fill_rect(&mut self, rect: UiRect, color: Color) {
        let n = self.blit_rect(rect, color);
        if n > 0 {
            self.draws += 1;
            self.fragments += n;
            self.painted = true;
        }
    }

    /// Draws an outlined rectangle: border in `border`, then the interior inset by `width`.
    fn outline(&mut self, rect: UiRect, fill: Color, border: Color, width: f32) {
        let w = if width.is_finite() {
            width.clamp(0.0, rect.width.min(rect.height) * 0.5)
        } else {
            0.0
        };
        if w > 0.0 {
            self.fill_rect(rect, border);
            if rect.width > 2.0 * w && rect.height > 2.0 * w {
                self.fill_rect(
                    UiRect::new(
                        rect.x + w,
                        rect.y + w,
                        rect.width - 2.0 * w,
                        rect.height - 2.0 * w,
                    ),
                    fill,
                );
            }
        } else {
            self.fill_rect(rect, fill);
        }
    }

    fn fill_texture(
        &mut self,
        rect: UiRect,
        texture: &Texture2D,
        uv_rect: UvRect,
        tint: Color,
    ) -> bool {
        if !(rect.width > 0.0 && rect.height > 0.0) || texture.width == 0 || texture.height == 0 {
            return false;
        }
        if rect.width > 1e5 || rect.height > 1e5 || !tint.a.is_finite() || tint.a <= 0.0 {
            return false;
        }
        let sx0 = (rect.x - self.origin.x) * self.scale;
        let sx1 = (rect.x_max() - self.origin.x) * self.scale;
        let sy0 = (rect.y - self.origin.y) * self.scale;
        let sy1 = (rect.y_max() - self.origin.y) * self.scale;
        if !(sx0.is_finite() && sx1.is_finite() && sy0.is_finite() && sy1.is_finite()) {
            return false;
        }
        let h = self.target.height as f32;
        let x0 = sx0.floor() as i32;
        let x1 = sx1.ceil() as i32;
        let py_from = ((h - sy1).floor() as i32).max(0);
        let py_to = ((h - sy0).ceil() as i32).min(self.target.height as i32);
        let x_from = x0.max(0);
        let x_to = x1.min(self.target.width as i32);
        let mut count = 0usize;
        for py in py_from..py_to {
            let uy = self.origin.y + (h - py as f32 - 0.5) / self.scale;
            if uy < rect.y || uy > rect.y_max() || uy < self.clip.y || uy > self.clip.y_max() {
                continue;
            }
            let rel_y = ((uy - rect.y) / rect.height).clamp(0.0, 1.0);
            // Texture V axis points down, UI Y axis points up.
            let v = uv_rect.y + (1.0 - rel_y) * uv_rect.height;
            for x in x_from..x_to {
                let ux = self.origin.x + (x as f32 + 0.5) / self.scale;
                if ux < rect.x || ux > rect.x_max() || ux < self.clip.x || ux > self.clip.x_max() {
                    continue;
                }
                let rel_x = ((ux - rect.x) / rect.width).clamp(0.0, 1.0);
                let u = uv_rect.x + rel_x * uv_rect.width;
                let texel = texture.sample_nearest(Vec2::new(u, v));
                if !self.pixel_visible(x as usize, py as usize) {
                    continue;
                }
                let c = Color::new(
                    texel.r * tint.r,
                    texel.g * tint.g,
                    texel.b * tint.b,
                    texel.a * tint.a,
                );
                self.target.blend_pixel(x, py, c);
                count += 1;
            }
        }
        if count > 0 {
            self.draws += 1;
            self.fragments += count;
            self.painted = true;
        }
        count > 0
    }

    fn finish(self, stats: &mut RenderStats) -> bool {
        stats.draw_calls += self.draws;
        stats.triangles_submitted += self.draws * 2;
        stats.fragments_shaded += self.fragments;
        self.painted
    }
}

/// Simple RGBA rectangle used as a UV region (normalized, origin top-left).
#[derive(Copy, Clone, Debug)]
struct UvRect {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

fn fit_aspect(rect: UiRect, tex_w: usize, tex_h: usize) -> UiRect {
    if tex_w == 0 || tex_h == 0 || rect.width <= 0.0 || rect.height <= 0.0 {
        return rect;
    }
    let tex_aspect = tex_w as f32 / tex_h as f32;
    let rect_aspect = rect.width / rect.height;
    if rect_aspect > tex_aspect {
        let w = rect.height * tex_aspect;
        UiRect::new(rect.x + (rect.width - w) * 0.5, rect.y, w, rect.height)
    } else {
        let h = rect.width / tex_aspect;
        UiRect::new(rect.x, rect.y + (rect.height - h) * 0.5, rect.width, h)
    }
}

fn draw_text_lines(
    painter: &mut Painter,
    text: &str,
    rect: UiRect,
    font_size: f32,
    color: Color,
    alignment: TextAlignment,
    wrap: bool,
    line_spacing: f32,
) {
    if text.is_empty() || !color.a.is_finite() || color.a <= 0.0 {
        return;
    }
    let scale = font::font_scale(font_size);
    let advance = font::char_advance(font_size);
    let lh = font::line_height(font_size);
    let spacing = if line_spacing.is_finite() {
        line_spacing.clamp(0.25, 4.0)
    } else {
        1.0
    };
    let line_step = lh * spacing;
    let lines = font::wrap_lines(text, font_size, rect.width, wrap);
    let n = lines.len();
    let total_h = if n == 0 {
        0.0
    } else {
        lh + (n - 1) as f32 * line_step
    };
    let v = alignment.vertical();
    let top = rect.y_max() - (rect.height - total_h).max(0.0) * v;
    let h_align = alignment.horizontal();
    let mut total_pixels = 0usize;
    for (li, line) in lines.iter().enumerate() {
        let lw = font::line_width(line, font_size);
        let start_x = rect.x + (rect.width - lw).max(0.0) * h_align;
        let line_top = top - li as f32 * line_step;
        for (ci, ch) in line.chars().enumerate() {
            if ch == ' ' {
                continue;
            }
            let gx = start_x + ci as f32 * advance;
            for row in 0..font::GLYPH_HEIGHT {
                for col in 0..font::GLYPH_WIDTH {
                    if font::glyph_pixel(ch, col, row) {
                        let px = gx + (col * scale) as f32;
                        let py = line_top - ((row + 1) * scale) as f32;
                        total_pixels += painter
                            .blit_rect(UiRect::new(px, py, scale as f32, scale as f32), color);
                    }
                }
            }
        }
    }
    if total_pixels > 0 {
        painter.draws += 1;
        painter.fragments += total_pixels;
        painter.painted = true;
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_text_in(
    painter: &mut Painter,
    text: &str,
    rect: UiRect,
    font_size: f32,
    color: Color,
    alignment: TextAlignment,
    wrap: bool,
    line_spacing: f32,
) {
    let old_clip = painter.clip;
    painter.clip = match old_clip.intersect(rect) {
        Some(c) => c,
        None => EMPTY,
    };
    draw_text_lines(
        painter,
        text,
        rect,
        font_size,
        color,
        alignment,
        wrap,
        line_spacing,
    );
    painter.clip = old_clip;
}

fn draw_button_visual(painter: &mut Painter, button: &Button, rect: UiRect, has_image: bool) {
    if !button.enabled {
        if !has_image {
            painter.outline(
                rect,
                button.disabled_color,
                Color::from_rgb8(30, 34, 42),
                1.0,
            );
        }
        return;
    }
    if !has_image {
        painter.outline(
            rect,
            button.current_tint(),
            Color::from_rgb8(30, 34, 42),
            1.0,
        );
        return;
    }
    if button.transition == SelectableTransition::ColorTint {
        // Overlay a translucent tint so the existing image reflects hover/press state.
        if button.is_pressed {
            painter.fill_rect(rect, Color::new(0.0, 0.0, 0.0, 0.22));
        } else if button.is_hovered {
            painter.fill_rect(rect, Color::new(1.0, 1.0, 1.0, 0.12));
        }
    }
}

fn draw_toggle_visual(painter: &mut Painter, toggle: &Toggle, rect: UiRect, unit_scale: f32) {
    let unit_scale = if unit_scale.is_finite() && unit_scale > 0.0 {
        unit_scale
    } else {
        1.0
    };
    let box_s = if toggle.box_size.is_finite() && toggle.box_size > 0.0 {
        (toggle.box_size * unit_scale).min(rect.height.min(rect.width))
    } else {
        (rect.height - 4.0).clamp(6.0, 28.0).min(rect.width)
    };
    if box_s <= 0.0 {
        return;
    }
    let box_rect = UiRect::new(rect.x, rect.y + (rect.height - box_s) * 0.5, box_s, box_s);
    let border = if !toggle.interactable || !toggle.enabled {
        Color::from_rgb8(70, 74, 84)
    } else {
        Color::from_rgb8(30, 34, 42)
    };
    let fill = if !toggle.interactable || !toggle.enabled {
        Color::from_rgb8(150, 154, 162)
    } else {
        toggle.box_color
    };
    painter.outline(box_rect, fill, border, 1.0);
    if toggle.is_on {
        let inset = (box_s * 0.24).max(2.0);
        if box_s > inset * 2.0 + 1.0 {
            let check_color = if !toggle.interactable {
                Color::from_rgb8(120, 124, 132)
            } else {
                toggle.check_color
            };
            painter.fill_rect(
                UiRect::new(
                    box_rect.x + inset,
                    box_rect.y + inset,
                    box_s - inset * 2.0,
                    box_s - inset * 2.0,
                ),
                check_color,
            );
            // Small bright center for a check-like highlight.
            let center = (box_s * 0.16).max(1.0);
            painter.fill_rect(
                UiRect::new(
                    box_rect.center().x - center,
                    box_rect.center().y - center,
                    center * 2.0,
                    center * 2.0,
                ),
                Color::new(1.0, 1.0, 1.0, 0.75),
            );
        }
    }
}

fn draw_slider_visual(
    painter: &mut Painter,
    slider: &Slider,
    rect: UiRect,
    slider_entity: Entity,
    focused: Option<Entity>,
) {
    let t = slider.normalized_value();
    let horizontal = matches!(
        slider.direction,
        SliderDirection::LeftToRight | SliderDirection::RightToLeft
    );
    let dim = !slider.interactable || !slider.enabled;
    let track_color = if dim {
        Color::new(
            slider.track_color.r * 0.6,
            slider.track_color.g * 0.6,
            slider.track_color.b * 0.6,
            slider.track_color.a,
        )
    } else {
        slider.track_color
    };
    let fill_color = if dim {
        Color::new(
            slider.fill_color.r * 0.6,
            slider.fill_color.g * 0.6,
            slider.fill_color.b * 0.6,
            0.7,
        )
    } else {
        slider.fill_color
    };
    let (track, fill) = if horizontal {
        let th = (rect.height * 0.35).clamp(4.0, 12.0).min(rect.height);
        let track = UiRect::new(rect.x, rect.y + (rect.height - th) * 0.5, rect.width, th);
        let fill_w = rect.width * t;
        let fill = match slider.direction {
            SliderDirection::LeftToRight => UiRect::new(rect.x, track.y, fill_w, th),
            _ => UiRect::new(rect.x + rect.width - fill_w, track.y, fill_w, th),
        };
        (track, fill)
    } else {
        let tw = (rect.width * 0.35).clamp(4.0, 12.0).min(rect.width);
        let track = UiRect::new(rect.x + (rect.width - tw) * 0.5, rect.y, tw, rect.height);
        let fill_h = rect.height * t;
        let fill = match slider.direction {
            SliderDirection::BottomToTop => UiRect::new(track.x, rect.y, tw, fill_h),
            _ => UiRect::new(track.x, rect.y + rect.height - fill_h, tw, fill_h),
        };
        (track, fill)
    };
    painter.fill_rect(track, track_color);
    painter.fill_rect(fill, fill_color);
    let handle_s = if horizontal {
        (rect.height * 0.9)
            .clamp(8.0, 24.0)
            .min(rect.height.max(8.0))
    } else {
        (rect.width * 0.9).clamp(8.0, 24.0).min(rect.width.max(8.0))
    };
    let (axis_pos, cross) = layout::directional_point(rect, t, slider.direction);
    let handle = if horizontal {
        UiRect::new(
            axis_pos - handle_s * 0.5,
            cross - handle_s * 0.5,
            handle_s,
            handle_s,
        )
    } else {
        UiRect::new(
            cross - handle_s * 0.5,
            axis_pos - handle_s * 0.5,
            handle_s,
            handle_s,
        )
    };
    let border = if focused == Some(slider_entity) {
        slider.fill_color
    } else {
        Color::from_rgb8(24, 28, 36)
    };
    let handle_color = if dim {
        Color::from_rgb8(150, 154, 162)
    } else {
        slider.handle_color
    };
    painter.outline(handle, handle_color, border, 1.0);
}

fn draw_scrollbar_visual(painter: &mut Painter, sb: &Scrollbar, rect: UiRect) {
    let dim = !sb.interactable || !sb.enabled;
    let track_color = if dim {
        Color::new(
            sb.track_color.r * 0.6,
            sb.track_color.g * 0.6,
            sb.track_color.b * 0.6,
            sb.track_color.a,
        )
    } else {
        sb.track_color
    };
    let handle_color = if dim {
        Color::from_rgb8(120, 124, 132)
    } else {
        sb.handle_color
    };
    painter.fill_rect(rect, track_color);
    let frac = sb.size.clamp(0.05, 1.0);
    let v = sb.value.clamp(0.0, 1.0);
    let handle = match sb.direction {
        SliderDirection::LeftToRight => {
            let hw = (rect.width * frac)
                .clamp(4.0, rect.width.max(4.0))
                .min(rect.width);
            UiRect::new(rect.x + (rect.width - hw) * v, rect.y, hw, rect.height)
        }
        SliderDirection::RightToLeft => {
            let hw = (rect.width * frac)
                .clamp(4.0, rect.width.max(4.0))
                .min(rect.width);
            UiRect::new(
                rect.x + (rect.width - hw) * (1.0 - v),
                rect.y,
                hw,
                rect.height,
            )
        }
        SliderDirection::BottomToTop => {
            let hh = (rect.height * frac)
                .clamp(4.0, rect.height.max(4.0))
                .min(rect.height);
            UiRect::new(rect.x, rect.y + (rect.height - hh) * v, rect.width, hh)
        }
        SliderDirection::TopToBottom => {
            let hh = (rect.height * frac)
                .clamp(4.0, rect.height.max(4.0))
                .min(rect.height);
            UiRect::new(
                rect.x,
                rect.y + (rect.height - hh) * (1.0 - v),
                rect.width,
                hh,
            )
        }
    };
    painter.outline(handle, handle_color, Color::from_rgb8(24, 28, 36), 1.0);
}

fn render_input_field(painter: &mut Painter, field: &InputField, rect: UiRect, has_image: bool) {
    if !has_image {
        let border = if !field.interactable || !field.enabled {
            Color::from_rgb8(60, 64, 72)
        } else {
            Color::from_rgb8(110, 120, 140)
        };
        painter.outline(
            rect,
            if field.enabled {
                field.background_color
            } else {
                Color::from_rgb8(24, 26, 30)
            },
            border,
            1.0,
        );
    } else if !field.interactable || !field.enabled {
        painter.fill_rect(rect, Color::new(0.0, 0.0, 0.0, 0.25));
    }
    let font_size = (rect.height * 0.52).clamp(8.0, 18.0);
    let color = if field.enabled {
        field.text_color
    } else {
        Color::new(
            field.text_color.r,
            field.text_color.g,
            field.text_color.b,
            0.5,
        )
    };
    let old_clip = painter.clip;
    let inner = rect.inset(6.0, 6.0, 2.0, 2.0);
    let clipped = old_clip
        .intersect(inner)
        .or_else(|| old_clip.intersect(rect));
    painter.clip = match clipped {
        Some(c) => c,
        None => EMPTY,
    };
    let display = if field.password {
        field.display_text()
    } else {
        field.text.clone()
    };
    if display.is_empty() {
        // Placeholder-like caret mark so an empty focused-looking field is still visible.
        let lh = font::glyph_height(font_size);
        painter.fill_rect(
            UiRect::new(inner.x, inner.y + (inner.height - lh) * 0.5, 1.0, lh),
            Color::new(color.r, color.g, color.b, 0.35),
        );
    } else {
        draw_text_lines(
            painter,
            &display,
            inner,
            font_size,
            color,
            TextAlignment::MiddleLeft,
            false,
            1.0,
        );
    }
    painter.clip = old_clip;
}

fn render_dropdown_header(painter: &mut Painter, dd: &Dropdown, rect: UiRect, has_image: bool) {
    if !has_image {
        let border = if !dd.interactable || !dd.enabled {
            Color::from_rgb8(60, 64, 72)
        } else if dd.is_open {
            Color::from_rgb8(90, 160, 255)
        } else {
            Color::from_rgb8(70, 78, 94)
        };
        painter.outline(
            rect,
            if dd.enabled {
                dd.background_color
            } else {
                Color::from_rgb8(24, 26, 30)
            },
            border,
            1.0,
        );
    } else if dd.is_open {
        painter.fill_rect(rect, Color::new(0.27, 0.58, 1.0, 0.18));
    }
    let font_size = (rect.height * 0.52).clamp(8.0, 18.0);
    let label_rect = UiRect::new(rect.x, rect.y, (rect.width - 20.0).max(0.0), rect.height);
    let text_color = if dd.enabled {
        dd.text_color
    } else {
        Color::new(dd.text_color.r, dd.text_color.g, dd.text_color.b, 0.45)
    };
    draw_text_in(
        painter,
        dd.selected_text(),
        label_rect.inset(6.0, 4.0, 2.0, 2.0),
        font_size,
        text_color,
        TextAlignment::MiddleLeft,
        false,
        1.0,
    );
    // Chevron.
    let cx = rect.x_max() - 12.0;
    let cy = rect.center().y;
    let arrow_color = Color::from_rgb8(200, 206, 218);
    if dd.is_open {
        painter.fill_rect(UiRect::new(cx - 1.0, cy, 2.0, 2.0), arrow_color);
        painter.fill_rect(UiRect::new(cx - 1.0, cy + 2.0, 2.0, 2.0), arrow_color);
    } else {
        painter.fill_rect(UiRect::new(cx - 1.0, cy - 1.0, 2.0, 2.0), arrow_color);
        painter.fill_rect(UiRect::new(cx - 1.0, cy - 3.0, 2.0, 2.0), arrow_color);
    }
}

fn render_dropdown_popup(painter: &mut Painter, dd: &Dropdown, rect: UiRect, unit_scale: f32) {
    if dd.options.is_empty() {
        return;
    }
    let unit_scale = if unit_scale.is_finite() && unit_scale > 0.0 {
        unit_scale
    } else {
        1.0
    };
    let item_height = dd.item_height * unit_scale;
    let opts = layout::dropdown_option_rects(rect, dd.options.len(), item_height);
    let font_size = (item_height * 0.5).clamp(8.0, 16.0);
    for (i, opt_rect) in opts.iter().enumerate() {
        let bg = if i == dd.selected_index {
            dd.highlight_color
        } else {
            Color::new(
                (dd.background_color.r * 0.85).max(0.0),
                (dd.background_color.g * 0.85).max(0.0),
                (dd.background_color.b * 0.85).max(0.0),
                0.98,
            )
        };
        painter.fill_rect(*opt_rect, bg);
        painter.fill_rect(
            UiRect::new(opt_rect.x, opt_rect.y, opt_rect.width, 1.0),
            Color::new(1.0, 1.0, 1.0, 0.08),
        );
        let label = dd.options.get(i).map(|s| s.as_str()).unwrap_or("");
        draw_text_in(
            painter,
            label,
            opt_rect.inset(6.0, 4.0, 2.0, 2.0),
            font_size,
            dd.text_color,
            TextAlignment::MiddleLeft,
            false,
            1.0,
        );
    }
}

/// Paints one UI entity. Returns true when at least one pixel was drawn.
///
/// `occlusion` is an optional world-surface depth buffer and plane NDC depth for
/// `ScreenSpaceCamera` canvases; when present, pixels behind scene surfaces are skipped.
fn render_entity(
    scene: &Scene,
    layout: &UiLayout,
    entity: Entity,
    target: &mut ImageBuffer,
    stats: &mut RenderStats,
    origin: Vec2,
    scale: f32,
    occlusion: Option<(&[f32], f32)>,
) -> bool {
    let Some(obj) = scene.get(entity) else {
        return false;
    };
    let Some(rect) = layout.rects.get(&entity).copied() else {
        return false;
    };
    if rect.width <= 0.0 || rect.height <= 0.0 {
        return false;
    }
    let has_image = obj.get::<Image>().map(|i| i.enabled).unwrap_or(false);
    let has_raw = obj.get::<RawImage>().map(|r| r.enabled).unwrap_or(false);
    let has_text = obj.get::<Text>().map(|t| t.enabled).unwrap_or(false);
    let has_widget = obj.has::<Button>()
        || obj.has::<Toggle>()
        || obj.has::<Slider>()
        || obj.has::<Scrollbar>()
        || obj.has::<InputField>()
        || obj.has::<Dropdown>();
    if !(has_image || has_raw || has_text || has_widget) {
        return false;
    }
    if let Some(mask) = obj.get::<Mask>() {
        if mask.enabled && !mask.show_mask_graphic {
            return false;
        }
    }
    let clip = layout.clip_rect(scene, entity);
    if clip.width <= 0.0 || clip.height <= 0.0 {
        return false;
    }
    let unit_scale = layout.canvas_scale_for(entity);
    let mut painter = match occlusion {
        Some((depth, plane_z)) => Painter::with_plane_depth(
            target,
            clip,
            depth,
            plane_z,
            ui_depth_tolerance(layout, plane_z),
        ),
        None => Painter::with_mapping(target, clip, origin, scale),
    };

    // Base graphic.
    if let Some(image) = obj.get::<Image>() {
        if image.enabled {
            if let Some(tex) = &image.texture {
                let draw_rect = if image.preserve_aspect {
                    fit_aspect(rect, tex.width, tex.height)
                } else {
                    rect
                };
                painter.fill_texture(
                    draw_rect,
                    tex,
                    UvRect {
                        x: 0.0,
                        y: 0.0,
                        width: 1.0,
                        height: 1.0,
                    },
                    image.color,
                );
            } else {
                painter.fill_rect(rect, image.color);
            }
        }
    }
    if let Some(raw) = obj.get::<RawImage>() {
        if raw.enabled {
            if let Some(tex) = &raw.texture {
                let uv = raw.uv_rect;
                painter.fill_texture(
                    rect,
                    tex,
                    UvRect {
                        x: uv.x,
                        y: uv.y,
                        width: uv.width,
                        height: uv.height,
                    },
                    raw.color,
                );
            } else {
                painter.fill_rect(rect, raw.color);
            }
        }
    }

    // Button background / tint.
    if let Some(button) = obj.get::<Button>() {
        draw_button_visual(&mut painter, button, rect, has_image);
    }

    // Text component.
    if let Some(text) = obj.get::<Text>() {
        if text.enabled {
            draw_text_lines(
                &mut painter,
                &text.text,
                rect,
                text.font_size * unit_scale,
                text.color,
                text.alignment,
                text.wrap,
                text.line_spacing,
            );
        }
    }

    // Slider and scrollbar draw their own track/handle graphics.
    if let Some(slider) = obj.get::<Slider>() {
        draw_slider_visual(&mut painter, slider, rect, entity, None);
    }
    if let Some(sb) = obj.get::<Scrollbar>() {
        draw_scrollbar_visual(&mut painter, sb, rect);
    }
    if let Some(toggle) = obj.get::<Toggle>() {
        draw_toggle_visual(&mut painter, toggle, rect, unit_scale);
    }
    if let Some(field) = obj.get::<InputField>() {
        if field.enabled {
            render_input_field(&mut painter, field, rect, has_image);
        }
    }
    if let Some(dd) = obj.get::<Dropdown>() {
        if dd.enabled {
            render_dropdown_header(&mut painter, dd, rect, has_image);
        }
    }

    painter.finish(stats)
}

/// Renders one screen-pixel canvas (overlay or camera-space) with optional plane depth gating.
/// Dropdown popups draw after the canvas's regular elements and before the next canvas.
fn render_screen_canvas(
    scene: &Scene,
    layout: &UiLayout,
    canvas: Entity,
    target: &mut ImageBuffer,
    stats: &mut RenderStats,
    occlusion: Option<(&[f32], f32)>,
) {
    for &entity in &layout.order {
        if layout.canvas_of.get(&entity) != Some(&canvas) {
            continue;
        }
        if render_entity(
            scene,
            layout,
            entity,
            target,
            stats,
            Vec2::ZERO,
            1.0,
            occlusion,
        ) {
            stats.ui_elements += 1;
        }
    }
    for &entity in &layout.order {
        if layout.canvas_of.get(&entity) != Some(&canvas) {
            continue;
        }
        let Some(dd) = scene.get(entity).and_then(|o| o.get::<Dropdown>()) else {
            continue;
        };
        if !dd.enabled || !dd.is_open {
            continue;
        }
        let Some(rect) = layout.rects.get(&entity).copied() else {
            continue;
        };
        let screen = UiRect::new(
            0.0,
            0.0,
            layout.screen_size.x.max(0.0),
            layout.screen_size.y.max(0.0),
        );
        let clip = layout
            .clip_rect(scene, entity)
            .intersect(screen)
            .unwrap_or(EMPTY);
        if clip.width <= 0.0 || clip.height <= 0.0 {
            continue;
        }
        let unit_scale = layout.canvas_scale_for(entity);
        let mut painter = match occlusion {
            Some((depth, plane_z)) => Painter::with_plane_depth(
                target,
                clip,
                depth,
                plane_z,
                ui_depth_tolerance(layout, plane_z),
            ),
            None => Painter::new(target, clip),
        };
        render_dropdown_popup(&mut painter, dd, rect, unit_scale);
        if painter.finish(stats) {
            stats.ui_elements += 1;
        }
    }
}

/// Renders a `ScreenSpaceCamera` canvas. With camera context the canvas is placed at its
/// `Canvas::plane_distance`; it is hidden when that plane is outside the near/far range and
/// depth-tested against `depth` when supplied. Without camera context it falls back to overlay
/// rendering.
fn render_screen_camera_canvas(
    scene: &Scene,
    layout: &UiLayout,
    canvas: Entity,
    target: &mut ImageBuffer,
    stats: &mut RenderStats,
    depth: Option<&[f32]>,
) {
    let plane_distance = scene
        .get(canvas)
        .and_then(|o| o.get::<Canvas>())
        .map(|c| c.effective_plane_distance())
        .unwrap_or(100.0);
    let plane_z = match layout.camera_view.as_ref() {
        Some(view) => match view.plane_ndc_z(plane_distance) {
            Some(z) => Some(z),
            None => return,
        },
        None => None,
    };
    let occlusion = match (depth, plane_z) {
        (Some(d), Some(z)) => Some((d, z)),
        _ => None,
    };
    render_screen_canvas(scene, layout, canvas, target, stats, occlusion);
}

/// Renders world-space and `ScreenSpaceCamera` canvases in layout order. `depth` is the world
/// surface depth buffer for the camera; when supplied, fragments behind scene geometry are
/// skipped. Overlapping world-space canvases compare depth, while `ScreenSpaceCamera` canvases
/// draw after them. `ScreenSpaceOverlay` canvases are not drawn.
fn render_camera_layers(
    scene: &Scene,
    layout: &UiLayout,
    target: &mut ImageBuffer,
    stats: &mut RenderStats,
    depth: Option<&[f32]>,
) {
    // Nearest world-space canvas surface per pixel, used to depth-sort overlapping world-space
    // canvases while keeping screen-space layers above them.
    let mut world_ui_depth: Vec<f32> = Vec::new();
    for &canvas in &layout.canvases {
        match layout.canvas_mode(canvas) {
            Some(CanvasRenderMode::WorldSpace) => {
                if world_ui_depth.len() != target.width * target.height {
                    world_ui_depth = vec![f32::INFINITY; target.width * target.height];
                }
                render_world_canvas(
                    scene,
                    layout,
                    canvas,
                    target,
                    stats,
                    depth,
                    Some(world_ui_depth.as_mut_slice()),
                );
            }
            Some(CanvasRenderMode::ScreenSpaceCamera) => {
                render_screen_camera_canvas(scene, layout, canvas, target, stats, depth);
            }
            _ => {}
        }
    }
}

/// Renders only `ScreenSpaceOverlay` canvases in layout order.
fn render_overlay_layers(
    scene: &Scene,
    layout: &UiLayout,
    target: &mut ImageBuffer,
    stats: &mut RenderStats,
) {
    for &canvas in &layout.canvases {
        if layout.canvas_mode(canvas) == Some(CanvasRenderMode::ScreenSpaceOverlay) {
            render_screen_canvas(scene, layout, canvas, target, stats, None);
        }
    }
}

/// Renders all UI elements in `layout` into `target` (alpha blended) without a world-surface
/// depth buffer.
///
/// World-space canvases render first into an offscreen buffer and are composited through the
/// camera stored in [`UiLayout::camera_view`]; they are skipped when no camera context is present.
/// `ScreenSpaceCamera` canvases still test their `plane_distance` against the camera near/far
/// range when camera context exists. `ScreenSpaceOverlay` canvases render last. For occlusion
/// against 3D geometry, use [`render_ui_with_depth`].
pub fn render_ui(
    scene: &Scene,
    layout: &UiLayout,
    target: &mut ImageBuffer,
    stats: &mut RenderStats,
) {
    if target.width == 0 || target.height == 0 || layout.is_empty() {
        return;
    }
    render_camera_layers(scene, layout, target, stats, None);
    render_overlay_layers(scene, layout, target, stats);
}

/// Like [`render_ui`], but depth-tests `WorldSpace` and `ScreenSpaceCamera` canvases against the
/// world-surface depth buffer `depth` (row-major, top row first, as returned in
/// [`RenderFrame::depth`](crate::render::RenderFrame::depth)).
///
/// Each world-space canvas fragment and each camera-plane canvas pixel is skipped when its NDC
/// depth lies behind the stored scene depth. Overlapping world-space canvases compare depth and
/// keep the nearest surface; equal depths keep draw order. `ScreenSpaceOverlay` canvases do not
/// use the depth buffer and draw last.
pub fn render_ui_with_depth(
    scene: &Scene,
    layout: &UiLayout,
    target: &mut ImageBuffer,
    stats: &mut RenderStats,
    depth: &[f32],
) {
    if target.width == 0 || target.height == 0 || layout.is_empty() {
        return;
    }
    render_camera_layers(scene, layout, target, stats, Some(depth));
    render_overlay_layers(scene, layout, target, stats);
}

/// Renders only the camera-bound UI layers: `WorldSpace` canvases and `ScreenSpaceCamera`
/// canvases, in layout order, depth-tested against `depth` when supplied.
///
/// `ScreenSpaceOverlay` canvases are skipped so a multi-camera renderer can call this once per
/// camera and call [`render_ui_overlay`] once at the end, after every camera has composited.
pub fn render_ui_camera_layers(
    scene: &Scene,
    layout: &UiLayout,
    target: &mut ImageBuffer,
    stats: &mut RenderStats,
    depth: Option<&[f32]>,
) {
    if target.width == 0 || target.height == 0 || layout.is_empty() {
        return;
    }
    render_camera_layers(scene, layout, target, stats, depth);
}

/// Renders only `ScreenSpaceOverlay` canvases in layout order. Use after all camera passes in a
/// multi-camera renderer.
pub fn render_ui_overlay(
    scene: &Scene,
    layout: &UiLayout,
    target: &mut ImageBuffer,
    stats: &mut RenderStats,
) {
    if target.width == 0 || target.height == 0 || layout.is_empty() {
        return;
    }
    render_overlay_layers(scene, layout, target, stats);
}

/// Like [`render_ui`], but attaches `camera_entity`/`camera`/`camera_world` as camera context
/// before rendering so world-space and camera-space canvases in a layout computed without a
/// camera become visible and camera-plane distance clipping is applied.
///
/// The camera projection uses `layout.screen_size` as the target size and the viewport from the
/// camera component. No depth buffer is attached, so occlusion by 3D geometry requires
/// [`render_ui_with_depth`] or [`render_ui_camera_layers`].
pub fn render_ui_with_camera(
    scene: &Scene,
    layout: &UiLayout,
    target: &mut ImageBuffer,
    stats: &mut RenderStats,
    camera_entity: Entity,
    camera: &Camera,
    camera_world: Mat4,
) {
    let mut contextual = layout.clone();
    contextual.camera_view = Some(layout::camera_view_from(
        camera_entity,
        camera,
        camera_world,
        layout.screen_size,
    ));
    render_ui(scene, &contextual, target, stats);
}

/// Computes an offscreen resolution for a world-space canvas, capping both dimensions and total
/// pixels. Returns `(width, height, pixels_per_local_unit)`.
fn offscreen_resolution(bounds: UiRect) -> Option<(usize, usize, f32)> {
    let w = bounds.width as f64;
    let h = bounds.height as f64;
    if !w.is_finite() || !h.is_finite() || w <= 1e-5 || h <= 1e-5 {
        return None;
    }
    let area = w * h;
    if !area.is_finite() || area <= 0.0 {
        return None;
    }
    let max_dim = WORLD_MAX_DIM as f64;
    let max_pixels = WORLD_MAX_PIXELS as f64;
    let mut scale = 1.0_f64
        .min(max_dim / w)
        .min(max_dim / h)
        .min((max_pixels / area).sqrt());
    if !scale.is_finite() || scale <= 0.0 {
        return None;
    }
    for _ in 0..8 {
        let ow = ((w * scale).ceil() as usize).clamp(1, WORLD_MAX_DIM);
        let oh = ((h * scale).ceil() as usize).clamp(1, WORLD_MAX_DIM);
        if ow.saturating_mul(oh) <= WORLD_MAX_PIXELS {
            return Some((ow, oh, scale as f32));
        }
        scale *= 0.9;
        if !scale.is_finite() || scale <= 0.0 {
            return None;
        }
    }
    None
}

#[derive(Copy, Clone, Debug)]
struct WorldClipVertex {
    x: f32,
    y: f32,
    z: f32,
    w: f32,
    u: f32,
    v: f32,
}

fn clip_world_polygon(
    poly: &[WorldClipVertex],
    distance: impl Fn(&WorldClipVertex) -> f32,
) -> Vec<WorldClipVertex> {
    let mut out = Vec::with_capacity(poly.len() + 1);
    let n = poly.len();
    if n == 0 {
        return out;
    }
    let lerp = |a: &WorldClipVertex, b: &WorldClipVertex, t: f32| WorldClipVertex {
        x: a.x + (b.x - a.x) * t,
        y: a.y + (b.y - a.y) * t,
        z: a.z + (b.z - a.z) * t,
        w: a.w + (b.w - a.w) * t,
        u: a.u + (b.u - a.u) * t,
        v: a.v + (b.v - a.v) * t,
    };
    for i in 0..n {
        let cur = poly[i];
        let next = poly[(i + 1) % n];
        let dc = distance(&cur);
        let dn = distance(&next);
        let cur_in = dc >= 0.0;
        let next_in = dn >= 0.0;
        if cur_in {
            out.push(cur);
        }
        if cur_in != next_in {
            let denom = dc - dn;
            if denom.abs() > 1e-12 {
                let t = (dc / denom).clamp(0.0, 1.0);
                let p = lerp(&cur, &next, t);
                if p.x.is_finite()
                    && p.y.is_finite()
                    && p.z.is_finite()
                    && p.w.is_finite()
                    && p.u.is_finite()
                    && p.v.is_finite()
                {
                    out.push(p);
                }
            }
        }
    }
    out
}

#[derive(Copy, Clone, Debug)]
struct ScreenVertex {
    sx: f32,
    sy: f32,
    /// Normalized device depth (`0` near, `1` far) at the vertex.
    z: f32,
    inv_w: f32,
    u: f32,
    v: f32,
}

#[inline]
fn edge_fn(ax: f32, ay: f32, bx: f32, by: f32, px: f32, py: f32) -> f32 {
    (bx - ax) * (py - ay) - (by - ay) * (px - ax)
}

fn raster_offscreen_triangle(
    tri: [ScreenVertex; 3],
    offscreen: &ImageBuffer,
    target: &mut ImageBuffer,
    view: &super::layout::UiCamera,
    depth: Option<&[f32]>,
    mut world_ui_depth: Option<&mut [f32]>,
    clip: (i32, i32, i32, i32),
) -> usize {
    let [a, b, c] = tri;
    let area = edge_fn(a.sx, a.sy, b.sx, b.sy, c.sx, c.sy);
    if !area.is_finite() || area.abs() < 1e-7 {
        return 0;
    }
    let (clip_x0, clip_y0, clip_x1, clip_y1) = clip;
    if clip_x0 > clip_x1 || clip_y0 > clip_y1 {
        return 0;
    }
    let min_x = a.sx.min(b.sx).min(c.sx).floor() as i32;
    let max_x = a.sx.max(b.sx).max(c.sx).ceil() as i32;
    let min_y = a.sy.min(b.sy).min(c.sy).floor() as i32;
    let max_y = a.sy.max(b.sy).max(c.sy).ceil() as i32;
    if min_x > clip_x1 || max_x < clip_x0 || min_y > clip_y1 || max_y < clip_y0 {
        return 0;
    }
    let x0 = min_x.max(clip_x0);
    let x1 = max_x.min(clip_x1);
    let y0 = min_y.max(clip_y0);
    let y1 = max_y.min(clip_y1);
    if x0 > x1 || y0 > y1 {
        return 0;
    }
    let inv_area = 1.0 / area;
    let mut written = 0usize;
    for py in y0..=y1 {
        let cy = py as f32 + 0.5;
        for px in x0..=x1 {
            let cx = px as f32 + 0.5;
            let b0 = edge_fn(b.sx, b.sy, c.sx, c.sy, cx, cy) * inv_area;
            let b1 = edge_fn(c.sx, c.sy, a.sx, a.sy, cx, cy) * inv_area;
            let b2 = edge_fn(a.sx, a.sy, b.sx, b.sy, cx, cy) * inv_area;
            if b0 < -1e-4 || b1 < -1e-4 || b2 < -1e-4 {
                continue;
            }
            let b0 = b0.max(0.0);
            let b1 = b1.max(0.0);
            let b2 = b2.max(0.0);
            let z = b0 * a.z + b1 * b.z + b2 * c.z;
            if !z.is_finite() || !(0.0..=1.0).contains(&z) {
                continue;
            }
            let iw = b0 * a.inv_w + b1 * b.inv_w + b2 * c.inv_w;
            if !iw.is_finite() || iw.abs() < 1e-12 {
                continue;
            }
            let u = (b0 * a.u * a.inv_w + b1 * b.u * b.inv_w + b2 * c.u * c.inv_w) / iw;
            let v = (b0 * a.v * a.inv_w + b1 * b.v * b.inv_w + b2 * c.v * c.inv_w) / iw;
            if !u.is_finite() || !v.is_finite() {
                continue;
            }
            let ox = ((u.clamp(0.0, 1.0) * offscreen.width as f32).floor() as i32)
                .clamp(0, offscreen.width as i32 - 1);
            let oy = (((1.0 - v.clamp(0.0, 1.0)) * offscreen.height as f32).floor() as i32)
                .clamp(0, offscreen.height as i32 - 1);
            let src = offscreen.pixel(ox as usize, oy as usize);
            if !src.a.is_finite() || src.a <= 0.0 {
                continue;
            }
            let idx = py as usize * target.width + px as usize;
            if idx >= target.pixels.len() {
                continue;
            }
            if let Some(depth) = depth {
                if let Some(&scene_z) = depth.get(idx) {
                    if !depth_in_front(z, scene_z, view.depth_tolerance(scene_z)) {
                        continue;
                    }
                }
            }
            if let Some(ui_depth) = world_ui_depth.as_deref() {
                if let Some(&stored) = ui_depth.get(idx) {
                    if stored.is_finite()
                        && !depth_in_front(z, stored, view.depth_tolerance(stored))
                    {
                        continue;
                    }
                }
            }
            let alpha = src.a.clamp(0.0, 1.0);
            let dst = target.pixels[idx];
            let inv = 1.0 - alpha;
            // Offscreen buffers start transparent, so their RGB is already premultiplied by alpha.
            target.pixels[idx] = Color::new(
                src.r + dst.r * inv,
                src.g + dst.g * inv,
                src.b + dst.b * inv,
                (alpha + dst.a * inv).clamp(0.0, 1.0),
            );
            if let Some(ui_depth) = world_ui_depth.as_deref_mut() {
                if let Some(stored) = ui_depth.get_mut(idx) {
                    if z < *stored {
                        *stored = z;
                    }
                }
            }
            written += 1;
        }
    }
    written
}

/// Projects a world-space canvas rectangle through the camera and composites its offscreen
/// buffer with perspective-correct UV interpolation. Returns the number of target pixels written.
fn composite_world_canvas(
    view: &super::layout::UiCamera,
    canvas_world: Mat4,
    bounds: UiRect,
    offscreen: &ImageBuffer,
    target: &mut ImageBuffer,
    depth: Option<&[f32]>,
    mut world_ui_depth: Option<&mut [f32]>,
) -> usize {
    let (x0, y0) = (bounds.x, bounds.y);
    let (x1, y1) = (bounds.x_max(), bounds.y_max());
    let corners = [
        (x0, y0, 0.0_f32, 0.0_f32),
        (x1, y0, 1.0_f32, 0.0_f32),
        (x1, y1, 1.0_f32, 1.0_f32),
        (x0, y1, 0.0_f32, 1.0_f32),
    ];
    let mut poly: Vec<WorldClipVertex> = Vec::with_capacity(4);
    for (lx, ly, u, v) in corners {
        let world = canvas_world.transform_point(Vec3::new(lx, ly, 0.0));
        if !world.is_finite() {
            return 0;
        }
        let clip = view
            .view_projection
            .mul_vec4(Vec4::new(world.x, world.y, world.z, 1.0));
        if !clip.is_finite() {
            return 0;
        }
        poly.push(WorldClipVertex {
            x: clip.x,
            y: clip.y,
            z: clip.z,
            w: clip.w,
            u,
            v,
        });
    }
    // Clip to the near plane in homogeneous clip space: w > 0 and NDC z >= 0.
    poly = clip_world_polygon(&poly, |v| v.w - 1e-4);
    if poly.len() < 3 {
        return 0;
    }
    poly = clip_world_polygon(&poly, |v| v.z);
    if poly.len() < 3 {
        return 0;
    }
    // Clip to the far plane (NDC z <= 1, i.e. w - z >= 0).
    poly = clip_world_polygon(&poly, |v| v.w - v.z);
    if poly.len() < 3 {
        return 0;
    }
    let vp = view.viewport;
    let scale_x = if view.target_size.x > 1e-6 {
        target.width as f32 / view.target_size.x
    } else {
        1.0
    };
    let scale_y = if view.target_size.y > 1e-6 {
        target.height as f32 / view.target_size.y
    } else {
        1.0
    };
    let mut projected: Vec<ScreenVertex> = Vec::with_capacity(poly.len());
    for vert in &poly {
        if vert.w.abs() < 1e-7 || vert.w <= 0.0 {
            return 0;
        }
        let ndc_x = vert.x / vert.w;
        let ndc_y = vert.y / vert.w;
        if !ndc_x.is_finite() || !ndc_y.is_finite() {
            return 0;
        }
        let sx = (vp.x + (ndc_x * 0.5 + 0.5) * vp.width) * scale_x;
        let sy = (vp.y + (1.0 - (ndc_y * 0.5 + 0.5)) * vp.height) * scale_y;
        if !sx.is_finite() || !sy.is_finite() {
            return 0;
        }
        projected.push(ScreenVertex {
            sx,
            sy,
            z: vert.z / vert.w,
            inv_w: 1.0 / vert.w,
            u: vert.u,
            v: vert.v,
        });
    }
    // Restrict rasterization to the camera viewport, scaled to the actual target size.
    let clip_x0 = ((vp.x * scale_x).floor() as i32).max(0);
    let clip_y0 = ((vp.y * scale_y).floor() as i32).max(0);
    let clip_x1 = ((((vp.x + vp.width) * scale_x).ceil() as i32) - 1).min(target.width as i32 - 1);
    let clip_y1 =
        ((((vp.y + vp.height) * scale_y).ceil() as i32) - 1).min(target.height as i32 - 1);
    let clip = (clip_x0, clip_y0, clip_x1, clip_y1);
    let mut written = 0usize;
    for i in 1..projected.len() - 1 {
        written += raster_offscreen_triangle(
            [projected[0], projected[i], projected[i + 1]],
            offscreen,
            target,
            view,
            depth,
            world_ui_depth.as_deref_mut(),
            clip,
        );
    }
    written
}

/// Renders one world-space canvas into an offscreen local-unit buffer and composites it onto the
/// target through the layout's camera view, depth-testing each fragment against `depth` when
/// present.
fn render_world_canvas(
    scene: &Scene,
    layout: &UiLayout,
    canvas_entity: Entity,
    target: &mut ImageBuffer,
    stats: &mut RenderStats,
    depth: Option<&[f32]>,
    world_ui_depth: Option<&mut [f32]>,
) {
    let Some(view) = layout.camera_view.as_ref() else {
        return;
    };
    if view.target_size.x <= 0.0 || view.target_size.y <= 0.0 {
        return;
    }
    let Some(bounds) = layout.canvas_bounds.get(&canvas_entity).copied() else {
        return;
    };
    let Some((ow, oh, render_scale)) = offscreen_resolution(bounds) else {
        return;
    };
    let entities: Vec<Entity> = layout
        .order
        .iter()
        .copied()
        .filter(|entity| layout.canvas_of.get(entity) == Some(&canvas_entity))
        .collect();
    if entities.is_empty() {
        return;
    }
    let origin = Vec2::new(bounds.x, bounds.y);
    let mut offscreen = ImageBuffer::new(ow, oh, Color::new(0.0, 0.0, 0.0, 0.0));
    let mut local_stats = RenderStats::default();
    for &entity in &entities {
        if render_entity(
            scene,
            layout,
            entity,
            &mut offscreen,
            &mut local_stats,
            origin,
            render_scale,
            None,
        ) {
            local_stats.ui_elements += 1;
        }
    }
    for &entity in &entities {
        let Some(dd) = scene.get(entity).and_then(|o| o.get::<Dropdown>()) else {
            continue;
        };
        if !dd.enabled || !dd.is_open {
            continue;
        }
        let Some(rect) = layout.rects.get(&entity).copied() else {
            continue;
        };
        let clip = layout.clip_rect(scene, entity);
        if clip.width <= 0.0 || clip.height <= 0.0 {
            continue;
        }
        let unit_scale = layout.canvas_scale_for(entity);
        let mut painter = Painter::with_mapping(&mut offscreen, clip, origin, render_scale);
        render_dropdown_popup(&mut painter, dd, rect, unit_scale);
        if painter.finish(&mut local_stats) {
            local_stats.ui_elements += 1;
        }
    }
    if local_stats.ui_elements == 0 {
        return;
    }
    let canvas_world = scene.world_matrix(canvas_entity);
    let composited = composite_world_canvas(
        view,
        canvas_world,
        bounds,
        &offscreen,
        target,
        depth,
        world_ui_depth,
    );
    // Only count work that reached the target; a canvas behind the camera or outside the view is
    // not visible UI.
    if composited > 0 {
        stats.ui_elements += local_stats.ui_elements;
        stats.draw_calls += local_stats.draw_calls + 1;
        stats.triangles_submitted += local_stats.triangles_submitted + 2;
        stats.fragments_shaded += local_stats.fragments_shaded + composited;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offscreen_resolution_caps_huge_canvases_and_rejects_invalid_bounds() {
        let normal = offscreen_resolution(UiRect::new(-10.0, -5.0, 200.0, 100.0)).unwrap();
        assert_eq!((normal.0, normal.1), (200, 100));
        assert!((normal.2 - 1.0).abs() < 1e-6);

        let huge = offscreen_resolution(UiRect::new(0.0, 0.0, 1.0e9, 1.0e9)).unwrap();
        assert!(huge.0 <= WORLD_MAX_DIM && huge.1 <= WORLD_MAX_DIM);
        assert!(huge.0.saturating_mul(huge.1) <= WORLD_MAX_PIXELS);
        assert!(huge.2.is_finite() && huge.2 > 0.0);

        let tall = offscreen_resolution(UiRect::new(0.0, 0.0, 10.0, 1.0e8)).unwrap();
        assert!(tall.0 <= WORLD_MAX_DIM && tall.1 <= WORLD_MAX_DIM);
        assert!(tall.0.saturating_mul(tall.1) <= WORLD_MAX_PIXELS);

        assert!(offscreen_resolution(UiRect::new(0.0, 0.0, 0.0, 10.0)).is_none());
        assert!(offscreen_resolution(UiRect::new(0.0, 0.0, f32::NAN, 10.0)).is_none());
        assert!(offscreen_resolution(UiRect::new(0.0, 0.0, f32::INFINITY, 10.0)).is_none());
    }
}
