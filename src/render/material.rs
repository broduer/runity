//! Materials and shader models for the CPU renderer.

use serde::{Deserialize, Serialize};

use crate::math::{Color, Vec2};

use super::Texture2D;

/// Shading model used by the CPU renderer for a [`Material`].
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ShaderKind {
    /// Albedo plus emission, with optional rim lighting; ignores scene lights.
    Unlit,
    /// Ambient plus Lambert diffuse lighting from scene lights.
    Lambert,
    /// Lambert diffuse plus Blinn-Phong specular highlights.
    Phong,
    /// Physically based shading: GGX specular with metalness and smoothness plus Lambert diffuse.
    Pbr,
    /// Diffuse lighting quantized into bands, with optional rim lighting.
    Toon,
    /// Highlights triangle edges over a dark fill.
    Wireframe,
}

/// Triangle face culling mode for rendering a [`Material`].
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CullMode {
    /// Cull back faces (the default).
    Back,
    /// Cull front faces.
    Front,
    /// Draw both faces; back-facing normals are flipped toward the viewer.
    Off,
}

/// Surface appearance and shader parameters for a rendered mesh.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Material {
    /// Display name of the material (default `"Default"`).
    pub name: String,
    /// Shading model used to light the material (default [`ShaderKind::Phong`]).
    pub shader: ShaderKind,
    /// Base RGBA color, multiplied by texture samples and vertex tint; an alpha below 0.999
    /// selects the transparent pass.
    pub albedo: Color,
    /// Optional texture multiplied into `albedo` (RGB) and its alpha, sampled with `tiling`
    /// and `offset`.
    pub texture: Option<Texture2D>,
    /// Wrap and filter settings used when sampling [`Material::texture`] (defaults to repeat
    /// wrapping and bilinear filtering). Missing fields in older saved scenes use the defaults.
    #[serde(default)]
    pub texture_settings: TextureSettings,
    /// 0 = dielectric, 1 = metal (PBR and Phong tinting).
    pub metallic: f32,
    /// 0 = rough, 1 = mirror-like.
    pub smoothness: f32,
    /// Emissive color added to the shaded result (only on edges for [`ShaderKind::Wireframe`]).
    pub emission: Color,
    /// UV scale applied before `offset` (default `(1, 1)`).
    pub tiling: Vec2,
    /// UV offset added after `tiling` (default `(0, 0)`).
    pub offset: Vec2,
    /// Face culling mode (default [`CullMode::Back`]); ignored when
    /// `RenderSettings::backface_culling` is `false`.
    pub cull_mode: CullMode,
    /// Forces the transparent pass even when alpha stays at 1.0.
    pub transparent: bool,
    /// Extra rim lighting (Toon and Unlit).
    pub rim: f32,
    /// Specular highlight color for Phong, tinted toward `albedo` as `metallic` increases
    /// (default white).
    pub specular_color: Color,
}

impl Default for Material {
    fn default() -> Self {
        Self {
            name: "Default".into(),
            shader: ShaderKind::Phong,
            albedo: Color::WHITE,
            texture: None,
            texture_settings: TextureSettings::default(),
            metallic: 0.0,
            smoothness: 0.5,
            emission: Color::BLACK,
            tiling: Vec2::ONE,
            offset: Vec2::ZERO,
            cull_mode: CullMode::Back,
            transparent: false,
            rim: 0.0,
            specular_color: Color::WHITE,
        }
    }
}

impl Material {
    /// Creates a material with the given name, shader and albedo and default remaining
    /// fields.
    pub fn new(name: impl Into<String>, shader: ShaderKind, albedo: Color) -> Self {
        Self {
            name: name.into(),
            shader,
            albedo,
            ..Self::default()
        }
    }

    /// Creates an unlit material named `"Unlit"`.
    pub fn unlit(albedo: Color) -> Self {
        Self::new("Unlit", ShaderKind::Unlit, albedo)
    }

    /// Creates a Lambert material named `"Lambert"`.
    pub fn lambert(albedo: Color) -> Self {
        Self::new("Lambert", ShaderKind::Lambert, albedo)
    }

    /// Creates a Phong material named `"Phong"`.
    pub fn phong(albedo: Color) -> Self {
        Self::new("Phong", ShaderKind::Phong, albedo)
    }

    /// Creates a PBR material named `"PBR"` with `metallic` and `smoothness` clamped to
    /// `0..=1`.
    pub fn pbr(albedo: Color, metallic: f32, smoothness: f32) -> Self {
        Self {
            metallic: metallic.clamp(0.0, 1.0),
            smoothness: smoothness.clamp(0.0, 1.0),
            ..Self::new("PBR", ShaderKind::Pbr, albedo)
        }
    }

    /// Creates a toon material named `"Toon"` with `smoothness` 0.1 and `rim` 0.35.
    pub fn toon(albedo: Color) -> Self {
        Self {
            smoothness: 0.1,
            rim: 0.35,
            ..Self::new("Toon", ShaderKind::Toon, albedo)
        }
    }

    /// Creates a wireframe material named `"Wireframe"`.
    pub fn wireframe(albedo: Color) -> Self {
        Self {
            ..Self::new("Wireframe", ShaderKind::Wireframe, albedo)
        }
    }

    /// Sets the albedo texture and returns the material.
    pub fn with_texture(mut self, texture: Texture2D) -> Self {
        self.texture = Some(texture);
        self
    }

    /// Sets the texture wrap and filter settings and returns the material.
    pub fn with_texture_settings(mut self, settings: TextureSettings) -> Self {
        self.texture_settings = settings;
        self
    }

    /// Sets the emission color and returns the material.
    pub fn with_emission(mut self, emission: Color) -> Self {
        self.emission = emission;
        self
    }

    /// Sets the face culling mode and returns the material.
    pub fn with_cull(mut self, cull: CullMode) -> Self {
        self.cull_mode = cull;
        self
    }

    /// Sets the alpha of `albedo` clamped to `0..=1` and returns the material.
    ///
    /// This does not change the `transparent` flag. An alpha below 0.999 already selects the
    /// transparent pass.
    pub fn with_alpha(mut self, alpha: f32) -> Self {
        self.albedo.a = alpha.clamp(0.0, 1.0);
        self
    }

    /// True when the material should go through the transparent pass.
    pub fn is_transparent(&self) -> bool {
        self.transparent || self.albedo.a < 0.999
    }
}

/// Texture import settings for repeat, filtering and anisotropy.
///
/// `wrap_repeat` and `filter_bilinear` control sampling of [`Material::texture`]. The CPU
/// sampler has no anisotropic filtering, so `aniso_level` is kept for scene parity and tooling.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextureSettings {
    /// Whether textures repeat outside the `0..=1` UV range (default `true`); when `false`,
    /// sampling clamps to the edge texel.
    pub wrap_repeat: bool,
    /// Whether textures use bilinear rather than nearest filtering (default `true`).
    pub filter_bilinear: bool,
    /// Anisotropic filtering level (default `1`); stored for parity, not used by the CPU
    /// sampler.
    pub aniso_level: u8,
}

impl Default for TextureSettings {
    fn default() -> Self {
        Self {
            wrap_repeat: true,
            filter_bilinear: true,
            aniso_level: 1,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn material_texture_settings_default_when_missing_from_saved_data() {
        let value = serde_json::to_value(Material::default()).unwrap();
        let mut object = value.as_object().unwrap().clone();
        object.remove("texture_settings");
        let restored: Material = serde_json::from_value(serde_json::Value::Object(object)).unwrap();
        assert_eq!(restored.texture_settings, TextureSettings::default());
        let custom = TextureSettings {
            wrap_repeat: false,
            filter_bilinear: false,
            aniso_level: 4,
        };
        let mat = Material::unlit(Color::WHITE).with_texture_settings(custom.clone());
        assert_eq!(mat.texture_settings, custom);
    }
}
