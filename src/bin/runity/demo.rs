//! Showcase generation command (`demo`).

use std::fs;
use std::path::PathBuf;

use serde_json::json;

use runity::math::*;

use crate::artifacts::{html_escape, write_artifacts, write_audio_sample};
use crate::cli::{flag_value, parse_usize_flag};
use crate::showcase::{build_showcase_2d, build_showcase_3d, build_showcase_particles};
use crate::VERSION;

pub(crate) fn cmd_demo(args: &[String]) -> Result<(), String> {
    let out = PathBuf::from(flag_value(args, "--out").unwrap_or_else(|| "showcase".to_string()));
    let width = parse_usize_flag(args, "--width", 960)?;
    let height = parse_usize_flag(args, "--height", 600)?;
    fs::create_dir_all(&out)
        .map_err(|e| format!("cannot create output directory '{}': {e}", out.display()))?;
    println!(
        "Building Runity showcase ({width}x{height}) in {} ...",
        out.display()
    );

    let (engine3d, image3d) = build_showcase_3d(width, height)?;
    image3d.save_png(out.join("3d_scene.png"))?;
    let stats3d = engine3d.last_render_stats;
    let objects3d = engine3d.scene.object_count();

    let (engine2d, image2d) = build_showcase_2d(width, height)?;
    image2d.save_png(out.join("2d_tilemap.png"))?;
    let stats2d = engine2d.last_render_stats;
    let objects2d = engine2d.scene.object_count();
    let player2d = engine2d
        .scene
        .find_game_object("Player")
        .map(|e| engine2d.scene.position(e))
        .unwrap_or(Vec3::ZERO);

    let (engine_p, image_p, particle_count) = build_showcase_particles(width, height)?;
    image_p.save_png(out.join("particles.png"))?;
    let stats_p = engine_p.last_render_stats;

    let chime_path = out.join("samples/chime.wav");
    let chime_duration = write_audio_sample(&chime_path)?;
    let (bundle_entries, extracted_assets) = write_artifacts(&out, &engine3d.scene, &chime_path)?;

    let metrics = json!({
        "engine": "Runity",
        "version": VERSION,
        "resolution": { "width": width, "height": height },
        "scenes": {
            "3d_showcase": {
                "objects": objects3d,
                "triangles_submitted": stats3d.triangles_submitted,
                "triangles_rasterized": stats3d.triangles_rasterized,
                "draw_calls": stats3d.draw_calls,
                "visible_objects": stats3d.visible_objects,
                "ui_elements": stats3d.ui_elements,
                "shadow_casters": stats3d.shadow_casters,
                "simulated_time_seconds": engine3d.time.time,
                "physics_bodies": 3
            },
            "2d_tilemap": {
                "objects": objects2d,
                "triangles_submitted": stats2d.triangles_submitted,
                "draw_calls": stats2d.draw_calls,
                "ui_elements": stats2d.ui_elements,
                "player_rest_position": { "x": player2d.x, "y": player2d.y },
                "simulated_time_seconds": engine2d.time.time
            },
            "particles": {
                "objects": engine_p.scene.object_count(),
                "live_particles": particle_count,
                "transparent_items": stats_p.transparent_items,
                "triangles_submitted": stats_p.triangles_submitted,
                "draw_calls": stats_p.draw_calls
            }
        },
        "audio": {
            "sample": "samples/chime.wav",
            "duration_seconds": chime_duration,
            "sample_rate": 44100,
            "channels": 1,
            "synthesis": "three sine voices with ADSR envelopes, mixed offline"
        },
        "assets": {
            "bundle": "showcase.runitybundle",
            "bundle_entries": bundle_entries,
            "extracted_assets": extracted_assets
        },
        "artifacts": [
            "3d_scene.png", "2d_tilemap.png", "particles.png",
            "scenes/showcase_3d.runity.json", "prefabs/hero_cube.runity.json",
            "samples/chime.wav", "showcase.runitybundle", "assets/database.json",
            "extracted/database.json", "metrics.json"
        ]
    });
    fs::write(
        out.join("metrics.json"),
        serde_json::to_string_pretty(&metrics).map_err(|e| e.to_string())?,
    )
    .map_err(|e| format!("cannot write metrics.json: {e}"))?;

    let html = format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Runity Showcase</title>
<style>
  :root {{ color-scheme: dark; }}
  * {{ box-sizing: border-box; }}
  body {{ margin: 0; font-family: 'Segoe UI', system-ui, -apple-system, sans-serif; background: #0b1018; color: #e6edf7; line-height: 1.5; }}
  header {{ padding: 44px 24px 30px; background: radial-gradient(1200px 400px at 20% -10%, #1d3658 0%, #0b1018 70%); border-bottom: 1px solid #1c2940; }}
  .wrap {{ max-width: 1120px; margin: 0 auto; padding: 0 22px; }}
  h1 {{ margin: 0 0 8px; font-size: 2.1rem; letter-spacing: 0.01em; }}
  h1 span {{ color: #ffc454; }}
  header p {{ margin: 0; color: #9db0cb; max-width: 760px; }}
  .badges {{ margin-top: 18px; display: flex; flex-wrap: wrap; gap: 8px; }}
  .badge {{ font-size: 0.78rem; padding: 5px 11px; border-radius: 999px; background: #142033; border: 1px solid #24385a; color: #b9cce6; }}
  main {{ padding: 30px 0 50px; }}
  h2 {{ font-size: 1.25rem; margin: 34px 0 14px; color: #f2f6fc; }}
  .grid {{ display: grid; grid-template-columns: repeat(auto-fit, minmax(300px, 1fr)); gap: 18px; }}
  figure {{ margin: 0; background: #111a28; border: 1px solid #1e2d45; border-radius: 14px; overflow: hidden; }}
  figure img {{ display: block; width: 100%; height: auto; background: #0d1420; }}
  figcaption {{ padding: 13px 16px 15px; }}
  figcaption strong {{ display: block; margin-bottom: 4px; font-size: 1rem; }}
  figcaption span {{ color: #93a8c5; font-size: 0.86rem; }}
  table {{ width: 100%; border-collapse: collapse; background: #111a28; border: 1px solid #1e2d45; border-radius: 12px; overflow: hidden; }}
  th, td {{ padding: 10px 14px; text-align: left; border-bottom: 1px solid #1c2940; font-size: 0.9rem; }}
  th {{ color: #9db0cb; font-weight: 600; background: #0e1724; }}
  tr:last-child td {{ border-bottom: none; }}
  code {{ background: #0e1724; border: 1px solid #1e2d45; border-radius: 6px; padding: 2px 7px; font-size: 0.85em; }}
  ul.artifacts {{ list-style: none; padding: 0; margin: 0; display: grid; grid-template-columns: repeat(auto-fit, minmax(250px, 1fr)); gap: 10px; }}
  ul.artifacts li {{ background: #111a28; border: 1px solid #1e2d45; border-radius: 10px; padding: 10px 13px; font-size: 0.88rem; }}
  ul.artifacts a {{ color: #8fc7ff; text-decoration: none; }}
  footer {{ border-top: 1px solid #1c2940; padding: 20px 0 34px; color: #7f93ae; font-size: 0.84rem; }}
</style>
</head>
<body>
<header>
  <div class="wrap">
    <h1>RUNITY <span>// Showcase</span></h1>
    <p>A clean-room Rust port of the Unity feature set: deterministic scene graph, CPU PBR renderer with shadows and post effects, 3D/2D physics, tilemaps, terrain, animation, audio, AI, particles, UI, ECS, assets, networking and an editor core.</p>
    <div class="badges">
      <span class="badge">v{version}</span>
      <span class="badge">{width} x {height}</span>
      <span class="badge">CPU rasterizer</span>
      <span class="badge">Offline audio mixer</span>
      <span class="badge">No unsafe code</span>
      <span class="badge">Serde scenes &amp; prefabs</span>
    </div>
  </div>
</header>
<main class="wrap">
  <h2>Rendered frames</h2>
  <div class="grid">
    <figure>
      <img src="3d_scene.png" alt="3D showcase frame with shaded primitives, shadows and HUD">
      <figcaption><strong>3D physics + PBR + HUD</strong><span>Rigid bodies settle on a checker ground, directional shadow map, ACES tonemapping, UI canvas overlay.</span></figcaption>
    </figure>
    <figure>
      <img src="2d_tilemap.png" alt="2D tilemap showcase with sprite and HUD">
      <figcaption><strong>2D tilemap + sprites</strong><span>Tilemap renderer, solid tile colliders, a Rigidbody2D sprite that lands on the ground, and a UI overlay.</span></figcaption>
    </figure>
    <figure>
      <img src="particles.png" alt="Particle fountain rendered with billboards">
      <figcaption><strong>Particle system</strong><span>Seeded bursts, sphere shape, gravity, colour-over-lifetime and soft billboard compositing.</span></figcaption>
    </figure>
  </div>

  <h2>Metrics from this run</h2>
  <table>
    <tr><th>Scene</th><th>Objects</th><th>Triangles submitted</th><th>Draw calls</th><th>Notes</th></tr>
    <tr><td>3D showcase</td><td>{obj3d}</td><td>{tri3d}</td><td>{dc3d}</td><td>{ui3d} UI elements, {shadow3d} shadow casters, {t3d:.2}s simulated</td></tr>
    <tr><td>2D tilemap</td><td>{obj2d}</td><td>{tri2d}</td><td>{dc2d}</td><td>{ui2d} UI elements, player rests at ({px:.2}, {py:.2}) after {t2d:.2}s</td></tr>
    <tr><td>Particles</td><td>{objp}</td><td>{trip}</td><td>{dcp}</td><td>{livep} live particles, {transp} transparent items</td></tr>
  </table>
  <p style="color:#93a8c5;font-size:0.88rem;margin-top:10px">Audio sample <code>samples/chime.wav</code>: {chime:.2}s, 44.1 kHz mono, synthesized offline. Asset bundle <code>showcase.runitybundle</code>: {bundle} entries, {extracted} extracted with checksum validation.</p>

  <h2>Artifacts</h2>
  <ul class="artifacts">
    <li><a href="3d_scene.png">3d_scene.png</a> - rendered 3D frame</li>
    <li><a href="2d_tilemap.png">2d_tilemap.png</a> - rendered 2D tilemap frame</li>
    <li><a href="particles.png">particles.png</a> - particle frame</li>
    <li><a href="scenes/showcase_3d.runity.json">scenes/showcase_3d.runity.json</a> - saved scene</li>
    <li><a href="prefabs/hero_cube.runity.json">prefabs/hero_cube.runity.json</a> - saved prefab</li>
    <li><a href="samples/chime.wav">samples/chime.wav</a> - synthesized WAV</li>
    <li><a href="showcase.runitybundle">showcase.runitybundle</a> - asset bundle</li>
    <li><a href="assets/database.json">assets/database.json</a> - source asset catalog</li>
    <li><a href="extracted/database.json">extracted/database.json</a> - catalog rebuilt by extracting the bundle</li>
    <li><a href="metrics.json">metrics.json</a> - machine-readable metrics</li>
  </ul>
</main>
<footer>
  <div class="wrap">Generated by <code>runity demo</code> from {source}. Fidelity note: Runity ports Unity feature areas and programming model; it does not run C# scripts, Unity assets or GPU backends.</div>
</footer>
</body>
</html>
"#,
        version = VERSION,
        width = width,
        height = height,
        obj3d = objects3d,
        tri3d = stats3d.triangles_submitted,
        dc3d = stats3d.draw_calls,
        ui3d = stats3d.ui_elements,
        shadow3d = stats3d.shadow_casters,
        t3d = engine3d.time.time,
        obj2d = objects2d,
        tri2d = stats2d.triangles_submitted,
        dc2d = stats2d.draw_calls,
        ui2d = stats2d.ui_elements,
        px = player2d.x,
        py = player2d.y,
        t2d = engine2d.time.time,
        objp = engine_p.scene.object_count(),
        trip = stats_p.triangles_submitted,
        dcp = stats_p.draw_calls,
        livep = particle_count,
        transp = stats_p.transparent_items,
        chime = chime_duration,
        bundle = bundle_entries,
        extracted = extracted_assets,
        source = html_escape(&format!("runity {VERSION}")),
    );
    fs::write(out.join("index.html"), html).map_err(|e| format!("cannot write index.html: {e}"))?;

    println!("Showcase written to {}:", out.display());
    println!(
        "  3d_scene.png ({objects3d} objects, {} triangles, {} UI elements)",
        stats3d.triangles_submitted, stats3d.ui_elements
    );
    println!(
        "  2d_tilemap.png ({objects2d} objects, player rests at y={:.2})",
        player2d.y
    );
    println!("  particles.png ({particle_count} live particles)");
    println!("  samples/chime.wav ({chime_duration:.2}s)");
    println!("  scenes/showcase_3d.runity.json, prefabs/hero_cube.runity.json, showcase.runitybundle ({bundle_entries} entries)");
    println!("  metrics.json, index.html");
    println!(
        "Open {} in a browser to view the gallery.",
        out.join("index.html").display()
    );
    Ok(())
}
