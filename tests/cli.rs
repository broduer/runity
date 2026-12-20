use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

use runity::core::Scene;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_runity")
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "runity_cli_{}_{}_{}",
        tag,
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn run(args: &[&str]) -> Output {
    Command::new(bin())
        .args(args)
        .output()
        .expect("run runity binary")
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).to_string()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).to_string()
}

#[test]
fn version_help_and_features() {
    let out = run(&["version"]);
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    assert!(stdout(&out).contains("runity 0.1.0"), "{}", stdout(&out));

    let out = run(&["features"]);
    assert!(out.status.success());
    let text = stdout(&out);
    for area in [
        "physics",
        "render",
        "ui",
        "networking",
        "terrain",
        "tilemap",
        "ecs",
        "editor",
        "Not ported",
    ] {
        assert!(
            text.contains(area),
            "features output missing '{area}': {text}"
        );
    }

    let out = run(&["help"]);
    assert!(out.status.success());
    assert!(stdout(&out).contains("runity demo"));

    let out = run(&["definitely-not-a-command"]);
    assert!(!out.status.success(), "unknown command must fail");
    assert!(stderr(&out).contains("unknown command"));
}

#[test]
fn new_run_and_render_3d_template() {
    let dir = temp_dir("new3d");
    let project = dir.join("my_game");
    let p = project.to_str().unwrap();

    let out = run(&["new", p, "--template", "3d"]);
    assert!(out.status.success(), "new failed: {}", stderr(&out));
    assert!(project.join("project.json").is_file());
    assert!(project.join("Scenes/Main.runity.json").is_file());
    assert!(project.join("Assets/assets.json").is_file());

    let render_path = dir.join("frames").join("preview.png");
    let r = render_path.to_str().unwrap();
    let out = run(&[
        "run", p, "--frames", "12", "--render", r, "--width", "160", "--height", "100",
    ]);
    assert!(out.status.success(), "run failed: {}", stderr(&out));
    let text = stdout(&out);
    assert!(text.contains("Ran 'my_game'"), "{text}");
    assert!(text.contains("12 frames"), "{text}");
    let bytes = fs::read(&render_path).expect("render exists");
    assert!(
        bytes.starts_with(&[0x89, b'P', b'N', b'G']),
        "render must be a PNG"
    );

    // Creating the same project again must fail without touching files.
    let out = run(&["new", p]);
    assert!(!out.status.success(), "new on non-empty dir must fail");
    assert!(stderr(&out).contains("already exists"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn new_2d_and_empty_templates() {
    let dir = temp_dir("templates");
    for template in ["2d", "empty"] {
        let project = dir.join(format!("proj_{template}"));
        let p = project.to_str().unwrap();
        let out = run(&["new", p, "--template", template]);
        assert!(
            out.status.success(),
            "new {template} failed: {}",
            stderr(&out)
        );
        let out = run(&["run", p, "--frames", "5"]);
        assert!(
            out.status.success(),
            "run {template} failed: {}",
            stderr(&out)
        );
        let out = run(&["new", p, "--template", "bogus"]);
        assert!(!out.status.success());
    }
    let out = run(&["run", dir.join("missing_project").to_str().unwrap()]);
    assert!(!out.status.success(), "missing project must fail");

    // 2D template renders through the orthographic camera and tilemap overlay.
    let project = dir.join("proj_2d");
    let r = dir.join("2d.png");
    let out = run(&[
        "run",
        project.to_str().unwrap(),
        "--frames",
        "10",
        "--render",
        r.to_str().unwrap(),
        "--width",
        "160",
        "--height",
        "100",
    ]);
    assert!(out.status.success(), "2d render failed: {}", stderr(&out));
    assert!(r.is_file());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn demo_generates_gallery_artifacts_and_metrics() {
    let dir = temp_dir("demo");
    let out = run(&[
        "demo",
        "--out",
        dir.to_str().unwrap(),
        "--width",
        "240",
        "--height",
        "150",
    ]);
    assert!(out.status.success(), "demo failed: {}", stderr(&out));
    assert!(stdout(&out).contains("Showcase written"));

    for rel in [
        "3d_scene.png",
        "2d_tilemap.png",
        "particles.png",
        "index.html",
        "metrics.json",
        "scenes/showcase_3d.runity.json",
        "prefabs/hero_cube.runity.json",
        "samples/chime.wav",
        "showcase.runitybundle",
        "assets/database.json",
        "extracted/database.json",
    ] {
        assert!(dir.join(rel).is_file(), "demo missing artifact {rel}");
    }
    for img in ["3d_scene.png", "2d_tilemap.png", "particles.png"] {
        let bytes = fs::read(dir.join(img)).unwrap();
        assert!(
            bytes.starts_with(&[0x89, b'P', b'N', b'G']),
            "{img} is not a PNG"
        );
    }
    let wav = fs::read(dir.join("samples/chime.wav")).unwrap();
    assert_eq!(&wav[0..4], b"RIFF");
    assert_eq!(&wav[8..12], b"WAVE");

    let metrics: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(dir.join("metrics.json")).unwrap()).unwrap();
    assert_eq!(metrics["engine"], "Runity");
    assert_eq!(metrics["version"], "0.1.0");
    assert_eq!(metrics["resolution"]["width"], 240);
    assert!(
        metrics["scenes"]["3d_showcase"]["triangles_submitted"]
            .as_u64()
            .unwrap()
            > 100
    );
    assert!(
        metrics["scenes"]["3d_showcase"]["ui_elements"]
            .as_u64()
            .unwrap()
            >= 1
    );
    assert!(
        metrics["scenes"]["particles"]["live_particles"]
            .as_u64()
            .unwrap()
            > 0
    );
    assert_eq!(metrics["assets"]["bundle_entries"], 5);
    assert_eq!(metrics["assets"]["extracted_assets"], 5);
    let extracted: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(dir.join("extracted/database.json")).unwrap())
            .unwrap();
    assert_eq!(extracted["assets"].as_array().map(|a| a.len()), Some(5));

    let html = fs::read_to_string(dir.join("index.html")).unwrap();
    for needle in [
        "Runity Showcase",
        "3d_scene.png",
        "2d_tilemap.png",
        "particles.png",
        "metrics.json",
        "showcase.runitybundle",
        "extracted/database.json",
        "assets/database.json",
    ] {
        assert!(html.contains(needle), "index.html missing '{needle}'");
    }

    // Saved scene and prefab load back through the library.
    let scene =
        Scene::load(dir.join("scenes/showcase_3d.runity.json")).expect("showcase scene loads");
    assert!(scene.find_game_object("Hero Cube").is_some());
    assert!(scene.find_game_object("HUD Canvas").is_some());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn edit_repl_script_creates_and_saves_scene() {
    let dir = temp_dir("edit");
    let project = dir.join("proj");
    let out = run(&["new", project.to_str().unwrap(), "--template", "empty"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let scene_path = project.join("Scenes/Main.runity.json");
    let saved_path = dir.join("edited.runity.json");
    let script_path = dir.join("script.txt");
    fs::write(
        &script_path,
        format!(
            "# comment line\ncreate Edited Cube\nmove 1 2 3\nrename Hero\nfrobnicate\nls\ninspect\nsave {}\nundo\nundo\nplay\nstep\nstop\nmode\nquit\n",
            saved_path.to_str().unwrap()
        ),
    )
    .unwrap();

    let out = run(&[
        "edit",
        scene_path.to_str().unwrap(),
        "--script",
        script_path.to_str().unwrap(),
    ]);
    assert!(out.status.success(), "edit failed: {}", stderr(&out));
    let text = stdout(&out);
    assert!(text.contains("Opened"), "{text}");
    assert!(text.contains("Created"), "{text}");
    assert!(
        text.contains("Error:"),
        "unknown command must report an error: {text}"
    );

    let scene = Scene::load(&saved_path).expect("edited scene saved");
    let hero = scene
        .find_game_object("Hero")
        .expect("renamed object exists");
    let p = scene.position(hero);
    assert!(
        (p - runity::math::Vec3::new(1.0, 2.0, 3.0)).magnitude() < 1e-4,
        "position {p:?}"
    );

    // Interactive mode with closed stdin exits cleanly.
    let mut child = Command::new(bin())
        .args(["edit", scene_path.to_str().unwrap()])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    drop(child.stdin.take());
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let _ = fs::remove_dir_all(&dir);
}
