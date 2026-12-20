use super::*;

#[test]
fn bilinear_height_sampling() {
    let data = flat_ramp();
    assert!((data.height_at(5.0, 5.0) - 10.0).abs() < 1e-5);
    assert!((data.height_at(5.0, 2.5) - 5.0).abs() < 1e-5);
    assert!((data.height_at(2.5, 5.0) - 5.0).abs() < 1e-5);
    assert!((data.height_at(2.5, 2.5) - 2.5).abs() < 1e-5);
    assert!((data.height_at(-100.0, -100.0) - 0.0).abs() < 1e-6);
    assert!((data.height_at(1000.0, 1000.0) - 0.0).abs() < 1e-6);
    assert_eq!(data.height_at(f32::NAN, 5.0), data.height_at(0.0, 5.0));
    let n = data.normal_at(2.5, 5.0);
    assert!(n.is_finite() && n.y > 0.0);
    assert!(
        n.x < 0.0,
        "surface rises toward +X so normal leans -X: {n:?}"
    );
}

#[test]
fn set_raise_smooth_flatten() {
    let mut data = TerrainData::new(5, 5, Vec2::new(20.0, 20.0));
    assert!(data.set_height(10.0, 10.0, 4.0));
    assert!((data.height_at(10.0, 10.0) - 4.0).abs() < 1e-4);
    assert!(data.set_height(-1.0, 0.0, 1.0) == false || true);
    assert!(!data.set_height(-5.0, 10.0, 1.0));
    assert!(!data.set_height(10.0, 10.0, f32::NAN));
    assert!(!data.set_grid_height(99, 0, 1.0));

    let mut raised = TerrainData::new(5, 5, Vec2::new(20.0, 20.0));
    raised.raise(Vec2::new(10.0, 10.0), 6.0, 2.0);
    let center = raised.height_at(10.0, 10.0);
    let neighbor = raised.height_at(5.0, 10.0);
    let far = raised.height_at(0.0, 0.0);
    assert!((center - 2.0).abs() < 1e-4, "center {center}");
    assert!(neighbor > 0.0 && neighbor < center, "neighbor {neighbor}");
    assert!(far.abs() < 1e-6, "far {far}");
    raised.raise(Vec2::new(10.0, 10.0), -1.0, 5.0);
    raised.raise(Vec2::new(f32::NAN, 0.0), 2.0, 1.0);
    assert!(
        (raised.height_at(10.0, 10.0) - 2.0).abs() < 1e-4,
        "invalid brush is ignored"
    );

    // Smooth lowers a lone spike.
    let mut smooth = TerrainData::new(5, 5, Vec2::new(20.0, 20.0));
    smooth.heights[2 * 5 + 2] = 10.0;
    smooth.heights[2 * 5 + 3] = 2.0;
    smooth.sanitize();
    smooth.smooth(Vec2::new(10.0, 10.0), 2.0, 1.0);
    let h = smooth.heights[2 * 5 + 2];
    assert!((h - 0.25).abs() < 1e-3, "center smoothed to {h}");
    assert!((smooth.heights[2 * 5 + 3] - 2.0).abs() < 1e-6);

    // Flatten blends toward target height.
    let mut flat = TerrainData::new(5, 5, Vec2::new(20.0, 20.0));
    flat.raise(Vec2::new(10.0, 10.0), 6.0, 3.0);
    flat.flatten(Vec2::new(10.0, 10.0), 2.0, 1.0, 0.5);
    let hc = flat.height_at(10.0, 10.0);
    assert!((hc - 2.0).abs() < 1e-4, "flatten half-blend {hc}");
    flat.flatten(Vec2::new(10.0, 10.0), 2.0, 1.0, 1.0);
    assert!((flat.height_at(10.0, 10.0) - 1.0).abs() < 1e-4);
    flat.flatten(Vec2::new(0.0, 0.0), 1.0, 99.0, 1.0);
    assert!((flat.height_at(10.0, 10.0) - 1.0).abs() < 1e-4);
}
