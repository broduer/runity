use serde::{Deserialize, Serialize};

use crate::ai::NavMesh;
use crate::animation::{AnimationClip, AnimatorController, TimelineAsset};
use crate::audio::AudioClip;
use crate::core::{Prefab, Scene};
use crate::render::{Material, Mesh, Texture2D};

/// A typed asset stored in the [`AssetDatabase`](crate::assets::AssetDatabase) or an [`AssetBundle`](crate::assets::AssetBundle).
///
/// Serialized as `{"kind": "<Variant>", "data": ...}` so unknown content never collides.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", content = "data")]
pub enum Asset {
    /// Procedural mesh geometry.
    Mesh(Mesh),
    /// CPU texture with pixel data.
    Texture(Texture2D),
    /// Surface material parameters and optional texture.
    Material(Material),
    /// Audio clip with waveform or sample data.
    AudioClip(AudioClip),
    /// Keyframe animation clip.
    AnimationClip(AnimationClip),
    /// Animator state machine with parameters, states and transitions.
    AnimatorController(AnimatorController),
    /// Reusable object subtree snapshot.
    Prefab(Prefab),
    /// Scene snapshot with objects and hierarchy links.
    Scene(Scene),
    /// Walkable navigation mesh.
    NavMesh(NavMesh),
    /// Timeline asset with tracks and clips.
    Timeline(TimelineAsset),
    /// Raw binary data.
    Bytes(Vec<u8>),
    /// UTF-8 text data.
    Text(String),
}

impl Asset {
    /// Returns the stable type label used by [`AssetDatabase::find_by_type`](crate::assets::AssetDatabase::find_by_type).
    pub fn type_name(&self) -> &'static str {
        match self {
            Asset::Mesh(_) => "Mesh",
            Asset::Texture(_) => "Texture",
            Asset::Material(_) => "Material",
            Asset::AudioClip(_) => "AudioClip",
            Asset::AnimationClip(_) => "AnimationClip",
            Asset::AnimatorController(_) => "AnimatorController",
            Asset::Prefab(_) => "Prefab",
            Asset::Scene(_) => "Scene",
            Asset::NavMesh(_) => "NavMesh",
            Asset::Timeline(_) => "Timeline",
            Asset::Bytes(_) => "Bytes",
            Asset::Text(_) => "Text",
        }
    }
}

/// Typed access to an [`Asset`] variant.
///
/// Implemented for every payload type, so `db.get_typed::<AudioClip>(&id)` and
/// `db.get_typed::<String>(&id)` both work.
pub trait AssetContent: Sized + 'static {
    /// Type label matching [`Asset::type_name`].
    const TYPE_NAME: &'static str;

    /// Borrows this payload from an asset, or returns `None` for another variant.
    fn from_asset(asset: &Asset) -> Option<&Self>;

    /// Mutably borrows this payload from an asset, or returns `None` for another variant.
    fn from_asset_mut(asset: &mut Asset) -> Option<&mut Self>;
}

macro_rules! impl_asset_content {
    ($ty:ty, $variant:ident) => {
        impl AssetContent for $ty {
            const TYPE_NAME: &'static str = stringify!($variant);

            fn from_asset(asset: &Asset) -> Option<&Self> {
                match asset {
                    Asset::$variant(value) => Some(value),
                    _ => None,
                }
            }

            fn from_asset_mut(asset: &mut Asset) -> Option<&mut Self> {
                match asset {
                    Asset::$variant(value) => Some(value),
                    _ => None,
                }
            }
        }
    };
}

impl_asset_content!(Mesh, Mesh);
impl_asset_content!(Texture2D, Texture);
impl_asset_content!(Material, Material);
impl_asset_content!(AudioClip, AudioClip);
impl_asset_content!(AnimationClip, AnimationClip);
impl_asset_content!(AnimatorController, AnimatorController);
impl_asset_content!(Prefab, Prefab);
impl_asset_content!(Scene, Scene);
impl_asset_content!(NavMesh, NavMesh);
impl_asset_content!(TimelineAsset, Timeline);
impl_asset_content!(Vec<u8>, Bytes);
impl_asset_content!(String, Text);
