//! UI layout tests.

use super::*;

#[test]
fn dropdown_option_rects_and_directional_math() {
    let r = UiRect::new(10.0, 100.0, 120.0, 24.0);
    let opts = dropdown_option_rects(r, 3, 24.0);
    assert_eq!(opts.len(), 3);
    assert!(
        (opts[0].y - 76.0).abs() < 1e-4
            && (opts[1].y - 52.0).abs() < 1e-4
            && (opts[2].y - 28.0).abs() < 1e-4
    );
    let track = UiRect::new(0.0, 0.0, 200.0, 20.0);
    assert!(
        (directional_fraction(track, Vec2::new(50.0, 10.0), SliderDirection::LeftToRight) - 0.25)
            .abs()
            < 1e-4
    );
    assert!(
        (directional_fraction(track, Vec2::new(50.0, 10.0), SliderDirection::RightToLeft) - 0.75)
            .abs()
            < 1e-4
    );
    let (x, _) = directional_point(track, 0.25, SliderDirection::LeftToRight);
    assert!((x - 50.0).abs() < 1e-4);
    assert!(directional_fraction(
        track,
        Vec2::new(f32::NAN, 0.0),
        SliderDirection::LeftToRight
    )
    .is_finite());
}
