//! Audio sample, asset bundle and saved-scene artifacts for the showcase.

use std::fs;
use std::path::Path;

use runity::assets::{Asset, AssetBundle, AssetDatabase, BundleEntry};
use runity::audio::{mix_clips, AudioClip};
use runity::core::Scene;
use runity::math::*;
use runity::prelude::*;

pub(crate) fn write_audio_sample(path: &Path) -> Result<f64, String> {
    let a = AudioClip::sine("chime_c", 261.63, 1.2, 44_100, 0.3).with_adsr(0.01, 0.18, 0.55, 0.45);
    let b = AudioClip::sine("chime_e", 329.63, 1.2, 44_100, 0.24).with_adsr(0.02, 0.2, 0.5, 0.5);
    let c = AudioClip::sine("chime_g", 392.0, 1.2, 44_100, 0.22).with_adsr(0.03, 0.22, 0.5, 0.55);
    let chord = mix_clips(&[a, b, c]);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("cannot create sample directory: {e}"))?;
    }
    chord.save_wav(path)?;
    Ok(chord.duration() as f64)
}

pub(crate) fn write_artifacts(
    out: &Path,
    scene3d: &Scene,
    chime_path: &Path,
) -> Result<(usize, usize), String> {
    fs::create_dir_all(out.join("scenes")).map_err(|e| e.to_string())?;
    fs::create_dir_all(out.join("prefabs")).map_err(|e| e.to_string())?;
    fs::create_dir_all(out.join("samples")).map_err(|e| e.to_string())?;

    scene3d.save(out.join("scenes/showcase_3d.runity.json"))?;

    let hero = scene3d
        .find_game_object("Hero Cube")
        .ok_or_else(|| "showcase scene is missing the Hero Cube".to_string())?;
    let prefab = scene3d.to_prefab(hero, "HeroCube")?;
    prefab.save(out.join("prefabs/hero_cube.runity.json"))?;

    let mut db = AssetDatabase::new(out.join("assets"));
    let mesh_id = db.create_asset("ShowcaseCube", Asset::Mesh(Mesh::cube()));
    let tex_id = db.create_asset(
        "ShowcaseChecker",
        Asset::Texture(Texture2D::checker(
            "bundle_checker",
            16,
            4,
            Color::WHITE,
            Color::from_rgb8(60, 70, 90),
        )),
    );
    let prefab_id = db.create_asset("HeroCubePrefab", Asset::Prefab(prefab.clone()));
    let text_id = db.create_asset(
        "ShowcaseReadme",
        Asset::Text("Runity showcase asset bundle".to_string()),
    );
    let audio_bytes =
        fs::read(chime_path).map_err(|e| format!("cannot read generated chime: {e}"))?;
    let audio_id = db.create_asset(
        "Chime",
        Asset::AudioClip(AudioClip::from_wav_bytes(&audio_bytes)?),
    );
    db.save(out.join("assets/database.json"))?;
    let entries = vec![
        BundleEntry::new(mesh_id.clone(), "ShowcaseCube", Asset::Mesh(Mesh::cube())),
        BundleEntry::new(
            tex_id.clone(),
            "ShowcaseChecker",
            Asset::Texture(Texture2D::checker(
                "bundle_checker",
                16,
                4,
                Color::WHITE,
                Color::from_rgb8(60, 70, 90),
            )),
        ),
        BundleEntry::new(prefab_id.clone(), "HeroCubePrefab", Asset::Prefab(prefab)),
        BundleEntry::new(
            text_id.clone(),
            "ShowcaseReadme",
            Asset::Text("Runity showcase asset bundle".to_string()),
        ),
        BundleEntry::new(
            audio_id.clone(),
            "Chime",
            Asset::AudioClip(AudioClip::from_wav_bytes(&audio_bytes)?),
        ),
    ];
    let bundle_path = out.join("showcase.runitybundle");
    AssetBundle::build(entries, &bundle_path)?;
    let bundle = AssetBundle::load(&bundle_path)?;
    let mut target = AssetDatabase::new(out.join("extracted"));
    let extracted = bundle.extract_into(&mut target)?;
    target.save(out.join("extracted/database.json"))?;
    let bundle_entries = bundle.entries.len();
    Ok((bundle_entries, extracted))
}

pub(crate) fn html_escape(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
