use super::*;

#[test]
fn paint_layer_updates_and_normalizes_weights() {
    let mut data = TerrainData::new(5, 5, Vec2::new(20.0, 20.0));
    data.add_layer(TerrainLayer::new("Rock", Color::rgb(0.4, 0.4, 0.42)));
    data.add_layer(TerrainLayer::new("Sand", Color::rgb(0.8, 0.75, 0.5)));
    assert_eq!(data.layers.len(), 3);
    data.paint_layer(1, Vec2::new(10.0, 10.0), 2.0, 1.0);
    let center = data.weights_at(10.0, 10.0);
    assert!((center[1] - 1.0).abs() < 1e-4, "center weights {center:?}");
    assert!(center[0].abs() < 1e-4 && center[2].abs() < 1e-4);
    let far = data.weights_at(0.0, 0.0);
    assert!((far[0] - 1.0).abs() < 1e-5, "far weights {far:?}");

    data.paint_layer(2, Vec2::new(10.0, 10.0), 6.0, 0.5);
    let w = data.weights_at(10.0, 10.0);
    assert!(
        (w.iter().sum::<f32>() - 1.0).abs() < 1e-4,
        "weights sum {w:?}"
    );
    assert!(w[2] > 0.45 && w[2] < 0.55, "sand weight {w:?}");
    assert!(w[1] > 0.4, "rock weight lost {w:?}");
    let blended = data.layer_color_at(10.0, 10.0);
    assert!(
        blended.g > 0.3 && blended.r > 0.3,
        "blended color {blended:?}"
    );
    // Invalid layer index or radius must not change anything.
    let before = data.weights_at(10.0, 10.0);
    data.paint_layer(99, Vec2::new(10.0, 10.0), 5.0, 1.0);
    data.paint_layer(0, Vec2::new(10.0, 10.0), 0.0, 1.0);
    data.paint_layer(0, Vec2::new(10.0, 10.0), -2.0, 1.0);
    assert_eq!(before, data.weights_at(10.0, 10.0));
}

#[test]
fn json_round_trip_and_malformed_repair() {
    let mut data = TerrainData::new(5, 7, Vec2::new(30.0, 40.0));
    data.raise(Vec2::new(15.0, 20.0), 8.0, 3.0);
    data.add_layer(TerrainLayer::new("Rock", Color::rgb(0.5, 0.5, 0.5)).with_tile_size(2.0));
    data.paint_layer(1, Vec2::new(15.0, 20.0), 5.0, 0.75);
    let json = data.to_json().unwrap();
    let back = TerrainData::from_json(&json).unwrap();
    assert_eq!(back.resolution_x, 5);
    assert_eq!(back.resolution_z, 7);
    assert_eq!(back.layers.len(), 2);
    assert_eq!(back.splatmaps.len(), 2);
    assert!((back.height_at(15.0, 20.0) - data.height_at(15.0, 20.0)).abs() < 1e-5);
    assert!((back.height_at(5.0, 5.0) - data.height_at(5.0, 5.0)).abs() < 1e-5);
    assert!(TerrainData::from_json("{ not json").is_err());
    assert!(TerrainData::from_json("{}").is_err());

    // Structurally broken data is repaired, not trusted.
    let mut broken = TerrainData::new(4, 4, Vec2::new(10.0, 10.0));
    broken.heights.truncate(3);
    broken.heights.push(f32::NAN);
    broken.splatmaps.clear();
    broken.layers.clear();
    broken.size = Vec2::new(f32::NAN, -1.0);
    broken.sanitize();
    assert_eq!(broken.heights.len(), 16);
    assert_eq!(broken.splatmaps.len(), 1);
    assert!(broken.heights.iter().all(|h| h.is_finite()));
    assert!(broken.validate().is_ok());
    assert!(TerrainData::new(1, 1, Vec2::new(5.0, 5.0))
        .validate()
        .is_ok());
    let mut bad = TerrainData::new(3, 3, Vec2::new(5.0, 5.0));
    bad.heights.pop();
    assert!(bad.validate().is_err());
    bad.heights.push(0.0);
    assert!(bad.validate().is_ok());
}

#[test]
fn layer_texture_tiles_and_multiplies_color() {
    let tex = Texture2D::from_fn("stripes", 2, 2, |x, _y| {
        if x == 0 {
            Color::WHITE
        } else {
            Color::BLACK
        }
    });
    let layer = TerrainLayer::new("Tiled", Color::rgb(1.0, 0.5, 0.5))
        .with_texture(tex.clone())
        .with_tile_size(2.0);
    // With tile_size 2 and a 2x2 texture, local x = 0.5 samples the left texel center and
    // local x = 1.5 samples the right texel center (u = 0.25 and 0.75).
    let a = layer.sample_color(0.5, 0.5);
    let b = layer.sample_color(1.5, 0.5);
    assert!(
        (a.r - 1.0).abs() < 1e-5 && (a.g - 0.5).abs() < 1e-5,
        "left texel {a:?}"
    );
    assert!(
        (b.r - 0.0).abs() < 1e-5 && b.g.abs() < 1e-5,
        "right texel {b:?}"
    );
    let wrapped = layer.sample_color(4.5, 0.5);
    assert!((wrapped.r - a.r).abs() < 1e-5);
    let lone = TerrainLayer::new("Plain", Color::rgb(0.2, 0.3, 0.4));
    assert_eq!(lone.sample_color(99.0, -3.0), Color::rgb(0.2, 0.3, 0.4));
}
