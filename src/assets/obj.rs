//! Wavefront OBJ mesh import with MTL material libraries and PNG texture links.
//!
//! [`load_obj`] parses geometry, `usemtl` material groups, `mtllib` links and relative paths.
//! Material definitions come from MTL files; `map_Kd` textures load through the existing PNG
//! decoder in [`crate::render::Texture2D::load_png`]. [`ExternalMesh`] components stored in
//! scenes and prefabs resolve their paths relative to the file that contains them when that
//! file is loaded through [`crate::core::Scene::load`], [`crate::core::Prefab::load`],
//! [`crate::assets::load_scene`] or [`crate::assets::load_prefab`].

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::core::{GameObject, Prefab, Scene};
use crate::math::{Color, Vec2, Vec3};
use crate::render::{
    Material, Mesh, MeshFilter, MeshRenderer, ShaderKind, SubMesh, Texture2D, Vertex,
};

use super::record::AssetResult;

/// Result of importing one Wavefront OBJ file and its linked materials and textures.
#[derive(Clone, Debug)]
pub struct ObjModel {
    /// Imported mesh. One submesh exists per used material, in first-use order, and the submesh
    /// ranges match the indices in [`ObjModel::materials`].
    pub mesh: Mesh,
    /// Materials in submesh order. Objects before any `usemtl` use a default material.
    pub materials: Vec<Material>,
    /// Material library (`.mtl`) files loaded for this model, in declaration order.
    pub material_libraries: Vec<PathBuf>,
    /// PNG textures loaded through `map_Kd`, in first-use order without duplicates.
    pub texture_paths: Vec<PathBuf>,
    /// Path passed to [`load_obj`].
    pub source_path: PathBuf,
}

/// Component that references an external mesh file by asset path.
///
/// Loading a scene or prefab from a file resolves each `ExternalMesh` path relative to the
/// scene or prefab file (or uses it directly when absolute) and attaches a [`MeshFilter`] and
/// [`MeshRenderer`] loaded through [`load_obj`]. The component remains on the object so saving
/// the scene or prefab keeps the reference.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExternalMesh {
    /// Path to the OBJ file. Relative paths use forward or backward slashes and resolve from
    /// the folder that contains the scene, prefab or other source file.
    pub path: String,
}

impl ExternalMesh {
    /// Creates an external mesh reference with `path`.
    pub fn new(path: impl Into<String>) -> Self {
        Self { path: path.into() }
    }
}

crate::impl_component!(ExternalMesh, "ExternalMesh");

/// Resolves an asset path written inside `source_file` (a scene, prefab, OBJ or MTL file).
///
/// Relative paths resolve against the folder containing `source_file`; absolute paths are
/// returned as written. Backslashes are accepted as separators. Empty paths, whitespace-only
/// paths and paths containing a NUL byte return an error.
pub fn resolve_asset_path(source_file: impl AsRef<Path>, asset_path: &str) -> AssetResult<PathBuf> {
    let trimmed = asset_path.trim();
    if trimmed.is_empty() {
        return Err("asset path is empty".to_string());
    }
    if trimmed.contains('\0') {
        return Err("asset path contains a NUL byte".to_string());
    }
    let normalized = trimmed.replace('\\', "/");
    let reference = Path::new(&normalized);
    if reference.is_absolute() {
        return Ok(reference.to_path_buf());
    }
    let source_file = source_file.as_ref();
    let base = source_file
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    Ok(base.join(reference))
}

/// Loads a Wavefront OBJ file, its `mtllib` material libraries and their `map_Kd` PNG textures.
///
/// The mesh gets one submesh per material used by faces, in first-use order. OBJ texture
/// coordinates are converted from bottom-left origin to the crate's top-left texture origin by
/// flipping V. Missing or malformed OBJ, MTL or PNG files return an error naming the source
/// line or file.
pub fn load_obj(path: impl AsRef<Path>) -> AssetResult<ObjModel> {
    let path = path.as_ref();
    if path.as_os_str().is_empty() {
        return Err("cannot load OBJ: path is empty".to_string());
    }
    let text = fs::read_to_string(path)
        .map_err(|e| format!("cannot read OBJ file '{}': {e}", path.display()))?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("OBJ")
        .to_string();

    // First pass: load every material library so `usemtl` can be resolved in any order.
    let mut material_libraries: Vec<PathBuf> = Vec::new();
    let mut library_materials: HashMap<String, Material> = HashMap::new();
    let mut texture_paths: Vec<PathBuf> = Vec::new();
    let mut texture_cache: HashMap<PathBuf, Texture2D> = HashMap::new();
    for (line_index, raw) in text.lines().enumerate() {
        let line = strip_comment(raw);
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let (keyword, rest) = split_word(trimmed);
        if !keyword.eq_ignore_ascii_case("mtllib") {
            continue;
        }
        let rest = rest.trim();
        if rest.is_empty() {
            return Err(format!(
                "OBJ '{}' line {}: mtllib is missing a file name",
                path.display(),
                line_index + 1
            ));
        }
        // A quoted value is one path; otherwise prefer an existing path with spaces and fall
        // back to space-separated library names when the whole string is not a file.
        let references: Vec<String> = if rest.starts_with('"') || rest.starts_with('\'') {
            vec![strip_quotes(rest).trim().to_string()]
        } else {
            let whole = resolve_asset_path(path, rest)?;
            if whole.is_file() || rest.split_whitespace().count() <= 1 {
                vec![rest.to_string()]
            } else {
                rest.split_whitespace().map(str::to_string).collect()
            }
        };
        for reference in references {
            let resolved = resolve_asset_path(path, &reference)?;
            if material_libraries.contains(&resolved) {
                continue;
            }
            let mtl_text = fs::read_to_string(&resolved).map_err(|e| {
                format!(
                    "cannot read material library '{}' referenced by '{}': {e}",
                    resolved.display(),
                    path.display()
                )
            })?;
            parse_mtl_into(
                &mtl_text,
                &resolved,
                &mut library_materials,
                &mut texture_paths,
                &mut texture_cache,
            )?;
            material_libraries.push(resolved);
        }
    }

    let mut positions: Vec<(Vec3, Color)> = Vec::new();
    let mut position_normals: Vec<Vec3> = Vec::new();
    let mut vertex_positions: Vec<usize> = Vec::new();
    let mut uvs: Vec<Vec2> = Vec::new();
    let mut normals: Vec<Vec3> = Vec::new();
    let mut vertices: Vec<Vertex> = Vec::new();
    let mut vertex_map: HashMap<(usize, Option<usize>, Option<usize>), u32> = HashMap::new();
    let mut slots: Vec<MaterialSlot> = Vec::new();
    let mut current_material: Option<String> = None;
    let mut face_count = 0usize;

    for (line_index, raw) in text.lines().enumerate() {
        let line = strip_comment(raw);
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let line_no = line_index + 1;
        let (keyword, rest) = split_word(trimmed);
        let context =
            |message: String| format!("OBJ '{}' line {line_no}: {message}", path.display());
        match keyword.to_ascii_lowercase().as_str() {
            "v" => {
                let tokens: Vec<&str> = rest.split_whitespace().collect();
                let coords = parse_vec3(&tokens, "vertex position").map_err(&context)?;
                let color = match tokens.len() {
                    3 | 4 => Color::WHITE,
                    6 => linear_vertex_color(
                        parse_f32(tokens[3], "vertex color red").map_err(&context)?,
                        parse_f32(tokens[4], "vertex color green").map_err(&context)?,
                        parse_f32(tokens[5], "vertex color blue").map_err(&context)?,
                        1.0,
                    ),
                    7 => linear_vertex_color(
                        parse_f32(tokens[3], "vertex color red").map_err(&context)?,
                        parse_f32(tokens[4], "vertex color green").map_err(&context)?,
                        parse_f32(tokens[5], "vertex color blue").map_err(&context)?,
                        parse_f32(tokens[6], "vertex color alpha").map_err(&context)?,
                    ),
                    _ => {
                        return Err(context(format!(
                            "vertex has {} values; expected 3 position values or 6-7 with color",
                            tokens.len()
                        )))
                    }
                };
                positions.push((coords, color));
                position_normals.push(Vec3::ZERO);
            }
            "vt" => {
                let tokens: Vec<&str> = rest.split_whitespace().collect();
                if tokens.is_empty() || tokens.len() > 3 {
                    return Err(context(
                        "texture coordinate must have 1 to 3 values".to_string(),
                    ));
                }
                let u = parse_f32(tokens[0], "texture coordinate u").map_err(&context)?;
                let v = if tokens.len() >= 2 {
                    parse_f32(tokens[1], "texture coordinate v").map_err(&context)?
                } else {
                    0.0
                };
                // OBJ UVs use a bottom-left origin; Texture2D uses a top-left origin.
                uvs.push(Vec2::new(u, 1.0 - v));
            }
            "vn" => {
                let tokens: Vec<&str> = rest.split_whitespace().collect();
                if tokens.len() < 3 {
                    return Err(context("normal must have 3 values".to_string()));
                }
                let n = parse_vec3(&tokens, "normal").map_err(&context)?;
                let normalized = n.normalized();
                normals.push(if normalized == Vec3::ZERO {
                    Vec3::ZERO
                } else {
                    normalized
                });
            }
            "usemtl" => {
                let material_name = strip_quotes(rest.trim()).trim();
                if material_name.is_empty() {
                    return Err(context("usemtl is missing a material name".to_string()));
                }
                current_material = Some(material_name.to_string());
            }
            "f" => {
                let tokens: Vec<&str> = rest.split_whitespace().collect();
                if tokens.len() < 3 {
                    return Err(context(format!(
                        "face needs at least 3 vertices, found {}",
                        tokens.len()
                    )));
                }
                let mut corners: Vec<(usize, Option<usize>, Option<usize>)> =
                    Vec::with_capacity(tokens.len());
                for token in &tokens {
                    corners.push(
                        parse_face_corner(token, positions.len(), uvs.len(), normals.len())
                            .map_err(&context)?,
                    );
                }
                let slot_index = match slots.iter().position(|slot| slot.name == current_material) {
                    Some(index) => index,
                    None => {
                        slots.push(MaterialSlot {
                            name: current_material.clone(),
                            indices: Vec::new(),
                        });
                        slots.len() - 1
                    }
                };
                let mut face_indices: Vec<u32> = Vec::with_capacity(corners.len());
                let mut corner_positions: Vec<usize> = Vec::with_capacity(corners.len());
                let mut corner_needs_normal: Vec<bool> = Vec::with_capacity(corners.len());
                for (v_idx, vt_idx, vn_idx) in corners {
                    let key = (v_idx, vt_idx, vn_idx);
                    let index = if let Some(&index) = vertex_map.get(&key) {
                        index
                    } else {
                        let (position, color) = positions[v_idx];
                        let uv = vt_idx.map(|i| uvs[i]).unwrap_or(Vec2::ZERO);
                        let normal = vn_idx.map(|i| normals[i]).unwrap_or(Vec3::ZERO);
                        let index = vertices.len() as u32;
                        vertices.push(Vertex {
                            position,
                            normal,
                            uv,
                            color,
                        });
                        vertex_positions.push(v_idx);
                        vertex_map.insert(key, index);
                        index
                    };
                    face_indices.push(index);
                    corner_positions.push(v_idx);
                    corner_needs_normal.push(vn_idx.is_none());
                }
                for i in 1..face_indices.len() - 1 {
                    let tri = [face_indices[0], face_indices[i], face_indices[i + 1]];
                    slots[slot_index].indices.extend_from_slice(&tri);
                    face_count += 1;
                    if corner_needs_normal[0]
                        || corner_needs_normal[i]
                        || corner_needs_normal[i + 1]
                    {
                        let a = positions[corner_positions[0]].0;
                        let b = positions[corner_positions[i]].0;
                        let c = positions[corner_positions[i + 1]].0;
                        let face_normal = (b - a).cross(c - a);
                        for corner in [0usize, i, i + 1] {
                            if corner_needs_normal[corner] {
                                position_normals[corner_positions[corner]] += face_normal;
                            }
                        }
                    }
                }
            }
            _ => {
                // Grouping, smoothing, lines, points and unknown extension records do not
                // affect triangle geometry imported here.
            }
        }
    }

    if face_count == 0 || slots.iter().all(|slot| slot.indices.is_empty()) {
        return Err(format!("OBJ file '{}' contains no faces", path.display()));
    }

    let mut materials: Vec<Material> = Vec::with_capacity(slots.len());
    let mut indices: Vec<u32> = Vec::new();
    let mut submeshes: Vec<SubMesh> = Vec::with_capacity(slots.len());
    for slot in &slots {
        let start = indices.len();
        indices.extend_from_slice(&slot.indices);
        submeshes.push(SubMesh::new(start, slot.indices.len()));
        let material = match &slot.name {
            Some(name) => library_materials.get(name).cloned().ok_or_else(|| {
                format!(
                    "OBJ '{}' uses material '{}' but no loaded material library defines it",
                    path.display(),
                    name
                )
            })?,
            None => Material::default(),
        };
        materials.push(material);
    }

    let mut mesh = Mesh::new(name, vertices, indices).with_submeshes(submeshes);
    apply_generated_normals(&mut mesh, &vertex_positions, &position_normals);

    Ok(ObjModel {
        mesh,
        materials,
        material_libraries,
        texture_paths,
        source_path: path.to_path_buf(),
    })
}

/// Resolves and attaches every [`ExternalMesh`] component in `scene`.
///
/// Paths resolve relative to `source_file`, the scene file that contains the references,
/// except references inside a prefab instance subtree, which resolve relative to that
/// instance's prefab file. Each referenced OBJ is imported and applied as [`MeshFilter`] and
/// [`MeshRenderer`] components on the same object. Existing renderer shadow/enabled flags are
/// kept when a renderer is already present. Every referenced model is loaded before any
/// component is changed, so an error leaves existing components unchanged.
pub fn resolve_scene_assets(scene: &mut Scene, source_file: impl AsRef<Path>) -> AssetResult<()> {
    refresh_scene_assets(scene, Some(source_file.as_ref())).map(|_| ())
}

/// Reloads every [`ExternalMesh`] in `scene` using the prefab file of each prefab instance
/// subtree and `default_source` for other objects, and applies loaded models to existing
/// [`MeshFilter`] and [`MeshRenderer`] components.
///
/// Returns the number of external mesh references whose mesh or materials changed. All models
/// are loaded before any object changes, so a missing or invalid asset returns an error and
/// keeps every existing mesh and renderer unchanged. References on objects without a prefab
/// source need `default_source`; an error with `no source file path` is returned otherwise.
pub(crate) fn refresh_scene_assets(
    scene: &mut Scene,
    default_source: Option<&Path>,
) -> AssetResult<usize> {
    let mut loaded: Vec<(crate::core::Entity, Vec<ObjModel>)> = Vec::new();
    for (&entity, object) in &scene.objects {
        let source = scene
            .prefab_source_for_object(entity)
            .or_else(|| default_source.map(Path::to_path_buf));
        let models = load_object_external_meshes(object, source.as_deref())?;
        if !models.is_empty() {
            loaded.push((entity, models));
        }
    }
    let mut changed = 0;
    for (entity, models) in loaded {
        let Some(object) = scene.get_mut(entity) else {
            continue;
        };
        for model in models {
            if apply_obj_model(object, model) {
                changed += 1;
            }
        }
    }
    Ok(changed)
}

/// Resolves and attaches every [`ExternalMesh`] component in `prefab`.
///
/// Paths resolve relative to `source_file`, the prefab file that contains the references,
/// except references inside a nested prefab instance subtree, which resolve relative to that
/// nested prefab file.
pub fn resolve_prefab_assets(
    prefab: &mut Prefab,
    source_file: impl AsRef<Path>,
) -> AssetResult<()> {
    refresh_prefab_assets(prefab, Some(source_file.as_ref())).map(|_| ())
}

/// Reloads every [`ExternalMesh`] in `prefab` and returns the number of changed mesh
/// references. Loading is transactional: every referenced model loads before any object
/// changes.
pub(crate) fn refresh_prefab_assets(
    prefab: &mut Prefab,
    default_source: Option<&Path>,
) -> AssetResult<usize> {
    let mut loaded: Vec<Vec<ObjModel>> = Vec::with_capacity(prefab.objects.len());
    for object in &prefab.objects {
        let source = prefab
            .prefab_source_for_object(object.id)
            .or_else(|| default_source.map(Path::to_path_buf));
        loaded.push(load_object_external_meshes(object, source.as_deref())?);
    }
    let mut changed = 0;
    for (object, models) in prefab.objects.iter_mut().zip(loaded) {
        for model in models {
            if apply_obj_model(object, model) {
                changed += 1;
            }
        }
    }
    Ok(changed)
}

fn load_object_external_meshes(
    object: &GameObject,
    source_file: Option<&Path>,
) -> AssetResult<Vec<ObjModel>> {
    let references: Vec<String> = object
        .all::<ExternalMesh>()
        .map(|reference| reference.path.clone())
        .collect();
    if references.is_empty() {
        return Ok(Vec::new());
    }
    let Some(source_file) = source_file else {
        return Err(format!(
            "cannot refresh external meshes on '{}': no source file path",
            object.name
        ));
    };
    let mut models = Vec::with_capacity(references.len());
    for reference in references {
        let resolved = resolve_asset_path(source_file, &reference)?;
        let model = load_obj(&resolved).map_err(|e| {
            format!(
                "failed to resolve external mesh '{}' from '{}': {e}",
                reference,
                source_file.display()
            )
        })?;
        models.push(model);
    }
    Ok(models)
}

fn apply_obj_model(object: &mut GameObject, model: ObjModel) -> bool {
    let ObjModel {
        mesh, materials, ..
    } = model;
    let mut changed = false;
    if object
        .get::<MeshFilter>()
        .and_then(|filter| filter.mesh.as_ref())
        != Some(&mesh)
    {
        if let Some(filter) = object.get_mut::<MeshFilter>() {
            filter.mesh = Some(mesh);
        } else {
            object.add(MeshFilter { mesh: Some(mesh) });
        }
        changed = true;
    }
    if object
        .get::<MeshRenderer>()
        .map_or(true, |renderer| renderer.materials != materials)
    {
        if let Some(renderer) = object.get_mut::<MeshRenderer>() {
            renderer.materials = materials;
        } else {
            let mut renderer = MeshRenderer::new(materials.first().cloned().unwrap_or_default());
            renderer.materials = materials;
            object.add(renderer);
        }
        changed = true;
    }
    changed
}

struct MaterialSlot {
    name: Option<String>,
    indices: Vec<u32>,
}

struct MtlBuilder {
    name: String,
    material: Material,
    illum: Option<i32>,
    pbr: bool,
}

impl MtlBuilder {
    fn new(name: String) -> Self {
        Self {
            material: Material {
                name: name.clone(),
                shader: ShaderKind::Phong,
                ..Material::default()
            },
            name,
            illum: None,
            pbr: false,
        }
    }

    fn finish(self) -> Material {
        let mut material = self.material;
        if self.pbr {
            material.shader = ShaderKind::Pbr;
        } else if let Some(illum) = self.illum {
            material.shader = match illum {
                0 => ShaderKind::Unlit,
                1 => ShaderKind::Lambert,
                _ => ShaderKind::Phong,
            };
        }
        material.name = self.name;
        material
    }
}

fn parse_mtl_into(
    text: &str,
    mtl_path: &Path,
    materials: &mut HashMap<String, Material>,
    texture_paths: &mut Vec<PathBuf>,
    texture_cache: &mut HashMap<PathBuf, Texture2D>,
) -> AssetResult<()> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut current: Option<MtlBuilder> = None;
    let flush = |current: &mut Option<MtlBuilder>, materials: &mut HashMap<String, Material>| {
        if let Some(builder) = current.take() {
            materials.insert(builder.name.clone(), builder.finish());
        }
    };
    for (line_index, raw) in text.lines().enumerate() {
        let line = strip_comment(raw);
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let line_no = line_index + 1;
        let context =
            |message: String| format!("MTL '{}' line {line_no}: {message}", mtl_path.display());
        let (keyword, rest) = split_word(trimmed);
        let key = keyword.to_ascii_lowercase();
        if key == "newmtl" {
            let name = strip_quotes(rest.trim()).trim();
            if name.is_empty() {
                return Err(context("newmtl is missing a material name".to_string()));
            }
            flush(&mut current, materials);
            current = Some(MtlBuilder::new(name.to_string()));
            continue;
        }
        let Some(builder) = current.as_mut() else {
            return Err(context(format!(
                "'{keyword}' appears before any newmtl statement"
            )));
        };
        match key.as_str() {
            "kd" => {
                let tokens: Vec<&str> = rest.split_whitespace().collect();
                let rgb = parse_vec3(&tokens, "Kd color").map_err(&context)?;
                let mut color = linear_color(rgb.x, rgb.y, rgb.z);
                color.a = builder.material.albedo.a;
                builder.material.albedo = color;
            }
            "ks" => {
                let tokens: Vec<&str> = rest.split_whitespace().collect();
                let rgb = parse_vec3(&tokens, "Ks color").map_err(&context)?;
                builder.material.specular_color = linear_color(rgb.x, rgb.y, rgb.z);
            }
            "ke" => {
                let tokens: Vec<&str> = rest.split_whitespace().collect();
                let rgb = parse_vec3(&tokens, "Ke color").map_err(&context)?;
                builder.material.emission = linear_color(rgb.x, rgb.y, rgb.z);
            }
            "d" => {
                let tokens: Vec<&str> = rest.split_whitespace().collect();
                let alpha = parse_f32(
                    *tokens
                        .first()
                        .ok_or_else(|| context("d is missing a value".to_string()))?,
                    "d opacity",
                )
                .map_err(&context)?;
                builder.material.albedo.a = alpha.clamp(0.0, 1.0);
            }
            "tr" => {
                let tokens: Vec<&str> = rest.split_whitespace().collect();
                let transparency = parse_f32(
                    *tokens
                        .first()
                        .ok_or_else(|| context("Tr is missing a value".to_string()))?,
                    "Tr transparency",
                )
                .map_err(&context)?;
                builder.material.albedo.a = (1.0 - transparency).clamp(0.0, 1.0);
            }
            "ns" => {
                let tokens: Vec<&str> = rest.split_whitespace().collect();
                let exponent = parse_f32(
                    *tokens
                        .first()
                        .ok_or_else(|| context("Ns is missing a value".to_string()))?,
                    "Ns shininess",
                )
                .map_err(&context)?;
                let smoothness = if exponent > 2.0 {
                    ((exponent - 2.0) / 254.0).sqrt().clamp(0.0, 1.0)
                } else {
                    0.0
                };
                builder.material.smoothness = smoothness;
            }
            "pm" => {
                let tokens: Vec<&str> = rest.split_whitespace().collect();
                let metallic = parse_f32(
                    *tokens
                        .first()
                        .ok_or_else(|| context("Pm is missing a value".to_string()))?,
                    "Pm metallic",
                )
                .map_err(&context)?;
                builder.material.metallic = metallic.clamp(0.0, 1.0);
                builder.pbr = true;
            }
            "pr" => {
                let tokens: Vec<&str> = rest.split_whitespace().collect();
                let roughness = parse_f32(
                    *tokens
                        .first()
                        .ok_or_else(|| context("Pr is missing a value".to_string()))?,
                    "Pr roughness",
                )
                .map_err(&context)?;
                builder.material.smoothness = (1.0 - roughness).clamp(0.0, 1.0);
                builder.pbr = true;
            }
            "illum" => {
                let tokens: Vec<&str> = rest.split_whitespace().collect();
                let model = tokens
                    .first()
                    .and_then(|token| token.parse::<i32>().ok())
                    .ok_or_else(|| context("illum needs an integer value".to_string()))?;
                builder.illum = Some(model);
            }
            "map_kd" => {
                let filename = parse_map_filename(rest);
                if filename.is_empty() {
                    return Err(context("map_Kd is missing a file name".to_string()));
                }
                let resolved = resolve_asset_path(mtl_path, &filename)?;
                let texture = if let Some(cached) = texture_cache.get(&resolved) {
                    cached.clone()
                } else {
                    let loaded = Texture2D::load_png(&resolved).map_err(|e| {
                        context(format!(
                            "failed to load texture '{}': {e}",
                            resolved.display()
                        ))
                    })?;
                    texture_cache.insert(resolved.clone(), loaded.clone());
                    loaded
                };
                if !texture_paths.contains(&resolved) {
                    texture_paths.push(resolved);
                }
                builder.material.texture = Some(texture);
            }
            _ => {
                // Unsupported MTL properties (illumination maps, bump maps, etc.) are ignored.
            }
        }
    }
    flush(&mut current, materials);
    Ok(())
}

fn parse_map_filename(rest: &str) -> String {
    let tokens: Vec<&str> = rest.split_whitespace().collect();
    let mut i = 0usize;
    while i < tokens.len() {
        let token = tokens[i];
        if !token.starts_with('-') {
            break;
        }
        i += 1;
        match token.to_ascii_lowercase().as_str() {
            "-blendu" | "-blendv" | "-cc" | "-clamp" | "-imfchan" | "-texres" | "-type" | "-bm"
            | "-boost" => {
                i += 1;
            }
            "-mm" => {
                i += 2;
            }
            "-o" | "-s" | "-t" => {
                let mut consumed = 0;
                while i < tokens.len() && consumed < 3 && tokens[i].parse::<f32>().is_ok() {
                    i += 1;
                    consumed += 1;
                }
            }
            _ => {
                if i < tokens.len() && tokens[i].parse::<f32>().is_err() {
                    i += 1;
                }
            }
        }
    }
    if i >= tokens.len() {
        return String::new();
    }
    let joined = tokens[i..].join(" ");
    strip_quotes(joined.trim()).trim().to_string()
}

fn parse_face_corner(
    token: &str,
    position_count: usize,
    uv_count: usize,
    normal_count: usize,
) -> AssetResult<(usize, Option<usize>, Option<usize>)> {
    let parts: Vec<&str> = token.split('/').collect();
    if parts.is_empty() || parts.len() > 3 || parts[0].is_empty() {
        return Err(format!("invalid face corner '{token}'"));
    }
    let v = resolve_index(parts[0], position_count, "vertex")?;
    let vt = if parts.len() >= 2 && !parts[1].is_empty() {
        Some(resolve_index(parts[1], uv_count, "texture coordinate")?)
    } else {
        None
    };
    let vn = if parts.len() >= 3 && !parts[2].is_empty() {
        Some(resolve_index(parts[2], normal_count, "normal")?)
    } else {
        None
    };
    Ok((v, vt, vn))
}

fn resolve_index(raw: &str, count: usize, what: &str) -> AssetResult<usize> {
    let value: i64 = raw
        .parse()
        .map_err(|_| format!("invalid {what} index '{raw}'"))?;
    if value == 0 {
        return Err(format!(
            "{what} index 0 is invalid; OBJ indices are 1-based"
        ));
    }
    let index = if value > 0 {
        value - 1
    } else {
        count as i64 + value
    };
    if index < 0 || index >= count as i64 {
        return Err(format!(
            "{what} index {raw} is out of range for {count} values"
        ));
    }
    Ok(index as usize)
}

fn split_word(text: &str) -> (&str, &str) {
    let trimmed = text.trim_start();
    match trimmed.find(char::is_whitespace) {
        Some(index) => (&trimmed[..index], trimmed[index..].trim_start()),
        None => (trimmed, ""),
    }
}

fn strip_comment(line: &str) -> &str {
    match line.find('#') {
        Some(index) => &line[..index],
        None => line,
    }
}

fn strip_quotes(text: &str) -> &str {
    let trimmed = text.trim();
    for quote in ['"', '\''] {
        if trimmed.len() >= 2 && trimmed.starts_with(quote) && trimmed.ends_with(quote) {
            return &trimmed[1..trimmed.len() - 1];
        }
    }
    trimmed
}

fn parse_f32(token: &str, what: &str) -> AssetResult<f32> {
    let value: f32 = token
        .parse()
        .map_err(|_| format!("invalid {what} value '{token}'"))?;
    if !value.is_finite() {
        return Err(format!("{what} value '{token}' is not finite"));
    }
    Ok(value)
}

fn parse_vec3(tokens: &[&str], what: &str) -> AssetResult<Vec3> {
    if tokens.len() < 3 {
        return Err(format!("{what} needs 3 values, found {}", tokens.len()));
    }
    Ok(Vec3::new(
        parse_f32(tokens[0], what)?,
        parse_f32(tokens[1], what)?,
        parse_f32(tokens[2], what)?,
    ))
}

fn linear_color(r: f32, g: f32, b: f32) -> Color {
    Color::rgb(r.clamp(0.0, 1.0), g.clamp(0.0, 1.0), b.clamp(0.0, 1.0)).from_linear()
}

fn linear_vertex_color(r: f32, g: f32, b: f32, a: f32) -> Color {
    let mut color = linear_color(r, g, b);
    color.a = a.clamp(0.0, 1.0);
    color
}

fn apply_generated_normals(mesh: &mut Mesh, vertex_positions: &[usize], position_normals: &[Vec3]) {
    for (index, vertex) in mesh.vertices.iter_mut().enumerate() {
        if vertex.normal == Vec3::ZERO || !vertex.normal.is_finite() {
            let accumulated = vertex_positions
                .get(index)
                .and_then(|&position_index| position_normals.get(position_index))
                .copied()
                .unwrap_or(Vec3::ZERO);
            let normal = accumulated.normalized();
            vertex.normal = if normal == Vec3::ZERO || !normal.is_finite() {
                Vec3::UP
            } else {
                normal
            };
        }
    }
}
