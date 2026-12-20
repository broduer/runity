//! Local ad provider tests.

use super::super::*;

#[test]
fn local_ads_return_deterministic_results() {
    let mut ads = LocalAdProvider::new();
    assert!(ads.is_ready(AdType::Interstitial));
    assert!(ads.is_ready(AdType::Rewarded));
    assert_eq!(ads.impressions, 0);

    let interstitial = ads.show_interstitial().unwrap();
    assert_eq!(
        interstitial,
        AdResult {
            ad_type: AdType::Interstitial,
            shown: true,
            reward_granted: false
        }
    );
    assert_eq!(
        ads.show_interstitial().unwrap(),
        interstitial,
        "results are deterministic"
    );
    let rewarded = ads.show_rewarded().unwrap();
    assert_eq!(
        rewarded,
        AdResult {
            ad_type: AdType::Rewarded,
            shown: true,
            reward_granted: true
        }
    );
    assert_eq!(ads.show(AdType::Rewarded).unwrap(), rewarded);
    assert_eq!(ads.impressions, 4);

    // Not ready -> error, no impression recorded.
    ads.set_ready(AdType::Rewarded, false);
    assert!(!ads.is_ready(AdType::Rewarded));
    assert!(ads.is_ready(AdType::Interstitial));
    let err = ads.show_rewarded().unwrap_err();
    assert_eq!(err, AdError::NotReady(AdType::Rewarded));
    assert!(err.to_string().contains("rewarded"));
    assert_eq!(ads.impressions, 4, "failed shows do not count");
    ads.set_ready(AdType::Interstitial, false);
    assert_eq!(
        ads.show(AdType::Interstitial).unwrap_err(),
        AdError::NotReady(AdType::Interstitial)
    );
    ads.set_ready(AdType::Interstitial, true);
    assert!(ads.show_interstitial().is_ok());
    assert_eq!(ads.impressions, 5);

    let unready = LocalAdProvider::with_ready(false, true);
    assert!(!unready.is_ready(AdType::Interstitial));
    assert!(unready.is_ready(AdType::Rewarded));
    let mut default = LocalAdProvider::default();
    assert!(default.is_ready(AdType::Interstitial) && default.is_ready(AdType::Rewarded));
    assert!(default.show_rewarded().unwrap().reward_granted);
}
