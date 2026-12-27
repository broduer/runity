//! Asset database, asset bundles, project settings and scene/prefab file helpers.
//!
//! The database is a local, file-backed catalog of typed [`Asset`] values identified by
//! stable [`AssetId`] strings. Individual assets can be stored as small JSON envelopes under
//! the database root ([`AssetDatabase::create_asset_at_path`]) and rediscovered with
//! [`AssetDatabase::scan_dir`]. The whole catalog persists as one versioned JSON project
//! file with [`AssetDatabase::save`] / [`AssetDatabase::load`].

mod asset;
mod bundle;
mod database;
mod files;
mod id;
mod obj;
mod record;
mod settings;
mod storage;
#[cfg(test)]
mod tests;

pub use asset::{Asset, AssetContent};
pub use bundle::{crc32, fnv1a64, AssetBundle, BundleEntry, BUNDLE_MAGIC, BUNDLE_VERSION};
pub use database::AssetDatabase;
pub(crate) use files::{
    linked_downmix_needed, normalize_source_path, resolve_prefab_downmix_presets,
    resolve_prefab_instance_downmix_presets, resolve_scene_downmix_presets,
    resolve_scene_instance_downmix_presets,
};
pub use files::{
    load_downmix_presets, load_prefab, load_scene, save_downmix_presets, save_prefab, save_scene,
};
pub use id::AssetId;
pub use obj::{
    load_obj, resolve_asset_path, resolve_prefab_assets, resolve_scene_assets, ExternalMesh,
    ObjModel,
};
pub(crate) use obj::{refresh_prefab_assets, refresh_scene_assets};
pub use record::{AssetRecord, AssetResult};
pub use settings::ProjectSettings;

/// Current version of the database project file and asset envelope formats.
pub const DATABASE_VERSION: u32 = 1;
/// Current version of the project settings format.
pub const PROJECT_SETTINGS_VERSION: u32 = 1;
/// Valid project templates accepted by [`ProjectSettings`].
pub const PROJECT_TEMPLATES: [&str; 3] = ["3d", "2d", "empty"];

const DEFAULT_SCENE_PATH: &str = "Assets/Scenes/Main.scene.json";
