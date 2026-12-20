//! Audio runtime tests.

use super::*;

#[test]
fn mixer_db_mute_and_effects() {
    assert!((db_to_linear(0.0) - 1.0).abs() < 1e-6);
    assert!((db_to_linear(-6.0206) - 0.5).abs() < 1e-3);
    assert!(db_to_linear(f32::NAN) == 0.0);
    assert!(linear_to_db(0.0) == -80.0);

    let mut mixer = AudioMixer::new();
    mixer.add_bus("SFX");
    assert!(mixer.set_volume_db("SFX", -6.0));
    assert!(mixer.bus("SFX").unwrap().gain() < 0.51);
    assert!(mixer.set_muted("SFX", true));
    assert_eq!(mixer.bus("SFX").unwrap().gain(), 0.0);
    assert!(mixer.add_effect("SFX", BusEffect::LowPass { cutoff_hz: 500.0 }));
    assert!(!mixer.set_volume_db("Missing", 0.0));
    assert!(!mixer.remove_bus("Master"));
    assert!(mixer.remove_bus("SFX"));

    // High-frequency tone is strongly attenuated by a 200 Hz low-pass.
    let mut high = AudioClip::sine("high", 5_000.0, 0.2, 44_100, 0.8).samples;
    let before = rms(&high);
    let mut state = crate::audio::mixer::BusState::new();
    crate::audio::mixer::process_bus(
        &mut high,
        1,
        44_100,
        &[BusEffect::LowPass { cutoff_hz: 200.0 }],
        0.0,
        false,
        &mut state,
    );
    let after = rms(&high[4410..]);
    assert!(
        after < before * 0.05,
        "low-pass should cut 5 kHz strongly: before {before}, after {after}"
    );

    // Low-frequency tone passes; high-pass removes it.
    let mut low = AudioClip::sine("low", 100.0, 0.2, 44_100, 0.8).samples;
    let before_low = rms(&low[4410..]);
    let mut st2 = crate::audio::mixer::BusState::new();
    crate::audio::mixer::process_bus(
        &mut low,
        1,
        44_100,
        &[BusEffect::LowPass { cutoff_hz: 2000.0 }],
        0.0,
        false,
        &mut st2,
    );
    assert!(rms(&low[4410..]) > before_low * 0.8);
    let mut high_pass_buf = AudioClip::sine("low", 100.0, 0.2, 44_100, 0.8).samples;
    let mut st3 = crate::audio::mixer::BusState::new();
    crate::audio::mixer::process_bus(
        &mut high_pass_buf,
        1,
        44_100,
        &[BusEffect::HighPass { cutoff_hz: 2000.0 }],
        0.0,
        false,
        &mut st3,
    );
    assert!(rms(&high_pass_buf[4410..]) < before_low * 0.2);
    let mut st4 = crate::audio::mixer::BusState::new();
    crate::audio::mixer::process_bus(
        &mut high_pass_buf,
        1,
        44_100,
        &[BusEffect::HighPass { cutoff_hz: 2000.0 }],
        -6.0,
        true,
        &mut st4,
    );
    assert!(rms(&high_pass_buf) < 1e-6, "muted bus is silent");

    // Distortion increases harmonic content / changes shape but stays bounded.
    let mut dist = AudioClip::sine("d", 220.0, 0.05, 44_100, 0.5).samples;
    let dry = dist.clone();
    let mut st5 = crate::audio::mixer::BusState::new();
    crate::audio::mixer::process_bus(
        &mut dist,
        1,
        44_100,
        &[BusEffect::Distortion { drive: 0.8 }],
        0.0,
        false,
        &mut st5,
    );
    assert!(dist.iter().all(|s| s.is_finite() && s.abs() <= 1.0 + 1e-5));
    let diff: f32 = dist
        .iter()
        .zip(dry.iter())
        .map(|(a, b)| (a - b).abs())
        .fold(0.0, f32::max);
    assert!(diff > 0.01, "distortion should alter the waveform");
}
