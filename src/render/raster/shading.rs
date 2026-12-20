//! Surface shading and unlit/soft-disc shaders.

use crate::math::{Mathf, Vec2, Vec3};
use crate::render::{CullMode, LightKind, Material, RenderSettings, ShaderKind, Texture2D};

use super::color::{add3, mix3, mul3, rgb_of, safe3, scale3, Rgb};
use super::lighting::{shadow_visibility, Lighting, PreparedLight};
use super::triangle::Fragment;

// ---------------------------------------------------------------------------
// Surface shading
// ---------------------------------------------------------------------------

fn light_attenuation(light: &PreparedLight, frag: &Fragment) -> (Vec3, f32) {
    match light.kind {
        LightKind::Directional => (-light.direction, 1.0),
        LightKind::Point => {
            let to = light.position - frag.world_pos;
            let dist = to.magnitude();
            if dist >= light.range || dist < 1e-8 {
                (Vec3::UP, 0.0)
            } else {
                let x = 1.0 - dist / light.range;
                (to / dist, x * x)
            }
        }
        LightKind::Spot => {
            let to = light.position - frag.world_pos;
            let dist = to.magnitude();
            if dist >= light.range || dist < 1e-8 {
                (Vec3::UP, 0.0)
            } else {
                let dir = to / dist;
                let x = 1.0 - dist / light.range;
                // Angle between the light's forward axis and the direction to the fragment.
                let cos_angle = light.direction.dot(-dir).clamp(-1.0, 1.0);
                let spot = if cos_angle >= light.spot_cos {
                    let t = Mathf::inverse_lerp(light.spot_cos, light.inner_cos, cos_angle);
                    t * t * (3.0 - 2.0 * t)
                } else {
                    0.0
                };
                (dir, x * x * spot)
            }
        }
    }
}

pub(super) fn shade_material(
    mat: &Material,
    frag: &Fragment,
    lighting: &Lighting,
    settings: &RenderSettings,
    receive_shadows: bool,
) -> [f32; 4] {
    let base = mat.albedo.to_linear();
    let mut albedo: Rgb = [base.r, base.g, base.b];
    let mut alpha = base.a;
    if let Some(tex) = &mat.texture {
        let uv = Vec2::new(
            frag.uv.x * mat.tiling.x + mat.offset.x,
            frag.uv.y * mat.tiling.y + mat.offset.y,
        );
        let t = tex
            .sample_with_settings(uv, &mat.texture_settings)
            .to_linear();
        albedo = [albedo[0] * t.r, albedo[1] * t.g, albedo[2] * t.b];
        alpha *= t.a;
    }
    let tint = frag.tint.to_linear();
    albedo = [albedo[0] * tint.r, albedo[1] * tint.g, albedo[2] * tint.b];
    alpha *= tint.a;
    let emission = rgb_of(mat.emission);
    let mut normal = frag.normal;
    if mat.cull_mode == CullMode::Off && normal.dot(frag.view_dir) < 0.0 {
        normal = -normal;
    }
    let view_dir = frag.view_dir;
    let ndotv = normal.dot(view_dir).max(0.0);
    let ambient = lighting.ambient;

    let rgb: Rgb = match mat.shader {
        ShaderKind::Unlit => {
            let mut c = add3(albedo, emission);
            if mat.rim > 0.0 {
                let rim = (1.0 - ndotv).clamp(0.0, 1.0).powi(2) * mat.rim;
                c = add3(c, scale3(albedo, rim));
            }
            c
        }
        ShaderKind::Wireframe => {
            let edge_w = 0.045;
            let wire = frag.bary.x.min(frag.bary.y).min(frag.bary.z) < edge_w;
            if wire {
                add3(scale3(albedo, 1.1), emission)
            } else {
                add3(scale3(albedo, 0.16), scale3(ambient, 0.25))
            }
        }
        ShaderKind::Lambert => {
            let mut c = add3(
                [
                    albedo[0] * ambient[0],
                    albedo[1] * ambient[1],
                    albedo[2] * ambient[2],
                ],
                emission,
            );
            for light in &lighting.lights {
                let (ldir, atten) = light_attenuation(light, frag);
                let ndotl = normal.dot(ldir).max(0.0);
                if ndotl <= 0.0 || atten <= 0.0 {
                    continue;
                }
                let vis = if receive_shadows && light.use_shadow_map {
                    match &lighting.shadow {
                        Some(sh) => shadow_visibility(frag.world_pos, sh, light.shadow_strength),
                        None => 1.0,
                    }
                } else {
                    1.0
                };
                let radiance = scale3(light.color, atten * ndotl * vis);
                c = add3(c, mul3(albedo, radiance));
            }
            c
        }
        ShaderKind::Phong => {
            let shininess = 2.0 + mat.smoothness.clamp(0.0, 1.0).powi(2) * 254.0;
            let spec_strength = 0.04 + mat.metallic.clamp(0.0, 1.0) * 0.96;
            let spec_color_base = {
                let sc = mat.specular_color.to_linear();
                [sc.r, sc.g, sc.b]
            };
            let spec_tint = mix3([1.0, 1.0, 1.0], albedo, mat.metallic.clamp(0.0, 1.0));
            let spec_color = mul3(spec_color_base, spec_tint);
            let mut c = add3(
                [
                    albedo[0] * ambient[0],
                    albedo[1] * ambient[1],
                    albedo[2] * ambient[2],
                ],
                emission,
            );
            for light in &lighting.lights {
                let (ldir, atten) = light_attenuation(light, frag);
                let ndotl = normal.dot(ldir).max(0.0);
                if ndotl <= 0.0 || atten <= 0.0 {
                    continue;
                }
                let vis = if receive_shadows && light.use_shadow_map {
                    match &lighting.shadow {
                        Some(sh) => shadow_visibility(frag.world_pos, sh, light.shadow_strength),
                        None => 1.0,
                    }
                } else {
                    1.0
                };
                let half = (ldir + view_dir).normalized();
                let spec = normal.dot(half).max(0.0).powf(shininess) * spec_strength;
                let diffuse = scale3(albedo, 1.0 - mat.metallic.clamp(0.0, 1.0) * 0.35);
                let term = add3(diffuse, scale3(spec_color, spec));
                let radiance = scale3(light.color, atten * ndotl * vis);
                c = add3(c, mul3(term, radiance));
            }
            c
        }
        ShaderKind::Pbr => {
            let metallic = mat.metallic.clamp(0.0, 1.0);
            let roughness = (1.0 - mat.smoothness.clamp(0.0, 1.0)).clamp(0.045, 1.0);
            let a = roughness * roughness;
            let a2 = a * a;
            let f0 = mix3([0.04, 0.04, 0.04], albedo, metallic);
            let mut c = add3(
                [
                    albedo[0] * ambient[0] * (1.0 - 0.5 * metallic),
                    albedo[1] * ambient[1] * (1.0 - 0.5 * metallic),
                    albedo[2] * ambient[2] * (1.0 - 0.5 * metallic),
                ],
                emission,
            );
            for light in &lighting.lights {
                let (ldir, atten) = light_attenuation(light, frag);
                let ndotl = normal.dot(ldir).max(0.0);
                if ndotl <= 0.0 || atten <= 0.0 {
                    continue;
                }
                let vis = if receive_shadows && light.use_shadow_map {
                    match &lighting.shadow {
                        Some(sh) => shadow_visibility(frag.world_pos, sh, light.shadow_strength),
                        None => 1.0,
                    }
                } else {
                    1.0
                };
                let half = (ldir + view_dir).normalized();
                let ndoth = normal.dot(half).max(0.0);
                let vdoth = view_dir.dot(half).max(0.0);
                let denom = ndoth * ndoth * (a2 - 1.0) + 1.0;
                let d = a2 / (std::f32::consts::PI * denom * denom + 1e-7);
                let k = ((roughness + 1.0) * (roughness + 1.0)) / 8.0;
                let g_l = ndotl / (ndotl * (1.0 - k) + k);
                let g_v = ndotv.max(1e-4) / (ndotv.max(1e-4) * (1.0 - k) + k);
                let g = g_l * g_v;
                let fresnel = {
                    let t = (1.0 - vdoth).clamp(0.0, 1.0).powi(5);
                    [
                        f0[0] + (1.0 - f0[0]) * t,
                        f0[1] + (1.0 - f0[1]) * t,
                        f0[2] + (1.0 - f0[2]) * t,
                    ]
                };
                let spec = scale3(fresnel, d * g / (4.0 * ndotl * ndotv.max(1e-4) + 1e-4));
                let kd = [1.0 - fresnel[0], 1.0 - fresnel[1], 1.0 - fresnel[2]];
                let diffuse = scale3(mul3(kd, albedo), (1.0 - metallic) / std::f32::consts::PI);
                let radiance = scale3(light.color, atten * ndotl * vis);
                c = add3(c, mul3(add3(diffuse, spec), radiance));
            }
            // Cheap ambient specular sheen.
            let sheen = (1.0 - roughness).powi(3) * ambient[0];
            c = add3(c, scale3(f0, sheen * 0.5));
            c
        }
        ShaderKind::Toon => {
            let mut c = add3(
                [
                    albedo[0] * ambient[0],
                    albedo[1] * ambient[1],
                    albedo[2] * ambient[2],
                ],
                emission,
            );
            let mut rim_light: Rgb = [0.0; 3];
            for light in &lighting.lights {
                let (ldir, atten) = light_attenuation(light, frag);
                let ndotl = normal.dot(ldir);
                if atten <= 0.0 || ndotl <= 0.0 {
                    continue;
                }
                let vis = if receive_shadows && light.use_shadow_map {
                    match &lighting.shadow {
                        Some(sh) => shadow_visibility(frag.world_pos, sh, light.shadow_strength),
                        None => 1.0,
                    }
                } else {
                    1.0
                };
                let band = if ndotl > 0.72 {
                    1.0
                } else if ndotl > 0.38 {
                    0.62
                } else if ndotl > 0.06 {
                    0.3
                } else {
                    0.0
                };
                let radiance = scale3(light.color, atten * band * vis);
                c = add3(c, mul3(albedo, radiance));
                rim_light = add3(rim_light, light.color);
            }
            let rim = (1.0 - ndotv).clamp(0.0, 1.0).powi(2) * mat.rim;
            if rim > 0.0 {
                c = add3(c, scale3(mul3(albedo, scale3(rim_light, 0.5)), rim));
            }
            c
        }
    };

    let mut rgb = safe3(rgb);
    if settings.fog_enabled && settings.fog_end > settings.fog_start {
        let t = Mathf::clamp01(
            (frag.view_dist - settings.fog_start) / (settings.fog_end - settings.fog_start),
        );
        let t = t * t * (3.0 - 2.0 * t);
        rgb = mix3(rgb, rgb_of(settings.fog_color), t);
    }
    [rgb[0], rgb[1], rgb[2], alpha.clamp(0.0, 1.0)]
}

pub(super) fn shade_unlit_texture(texture: Option<&Texture2D>, frag: &Fragment) -> [f32; 4] {
    let tint = frag.tint.to_linear();
    let (tr, tg, tb, ta) = match texture {
        Some(tex) => {
            let t = tex.sample(frag.uv).to_linear();
            (t.r, t.g, t.b, t.a)
        }
        None => (1.0, 1.0, 1.0, 1.0),
    };
    let r = tr * tint.r;
    let g = tg * tint.g;
    let b = tb * tint.b;
    let a = ta * tint.a;
    [
        if r.is_finite() { r.max(0.0) } else { 0.0 },
        if g.is_finite() { g.max(0.0) } else { 0.0 },
        if b.is_finite() { b.max(0.0) } else { 0.0 },
        a.clamp(0.0, 1.0),
    ]
}

/// Soft radial alpha falloff for a billboard quad whose UV spans `0..1` across the disc.
pub(super) fn shade_soft_disc(frag: &Fragment) -> [f32; 4] {
    let dx = frag.uv.x * 2.0 - 1.0;
    let dy = frag.uv.y * 2.0 - 1.0;
    let d2 = dx * dx + dy * dy;
    if !d2.is_finite() || d2 > 1.0 {
        return [0.0, 0.0, 0.0, 0.0];
    }
    let falloff = (1.0 - d2).max(0.0).sqrt();
    let c = frag.tint.to_linear();
    let clamp = |v: f32| if v.is_finite() { v.max(0.0) } else { 0.0 };
    [
        clamp(c.r),
        clamp(c.g),
        clamp(c.b),
        (c.a * falloff).clamp(0.0, 1.0),
    ]
}
