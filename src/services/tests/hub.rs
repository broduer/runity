//! ServiceHub integration smoke test.

use super::super::*;
use super::TempDir;

#[test]
fn service_hub_smoke_test() {
    let dir = TempDir::new("hub");
    let cloud = CloudSave::open(&dir.path).unwrap();
    let mut hub = ServiceHub::new().with_cloud_save(cloud);

    // Analytics + remote config.
    hub.analytics.log_event("session_start");
    hub.remote_config.set_default("difficulty", "normal");
    hub.remote_config
        .apply_json(r#"{"difficulty": "hard"}"#)
        .unwrap();
    assert_eq!(
        hub.remote_config.get_string("difficulty").as_deref(),
        Some("hard")
    );
    let json = hub.analytics.flush_json().unwrap();
    assert!(json.contains("session_start"));

    // Cloud save persists through the hub's store.
    hub.cloud_save.set("player", "coins", 50).unwrap();
    assert_eq!(hub.cloud_save.get_as::<i64>("player", "coins"), Some(50));
    drop(hub);
    let reopened = CloudSave::open(&dir.path).unwrap();
    assert_eq!(reopened.get_as::<i64>("player", "coins"), Some(50));

    // Default hub has a local IAP catalog, ads and leaderboard.
    let mut hub = ServiceHub::new();
    let product_ids: Vec<String> = hub.iap.products().into_iter().map(|p| p.id).collect();
    assert!(product_ids.contains(&"coins_100".to_string()));
    let receipt = hub.iap.purchase("coins_100").unwrap();
    assert_eq!(receipt.transaction_id, "local-tx-000001");
    assert_eq!(
        hub.iap.purchase("coins_100").unwrap().transaction_id,
        "local-tx-000002"
    );
    assert_eq!(hub.iap.restore_purchases().unwrap().len(), 2);
    assert!(hub.ads.show(AdType::Rewarded).unwrap().reward_granted);
    assert!(hub.leaderboard.submit("player_a", 77).unwrap());
    assert_eq!(hub.leaderboard.rank("player_a"), Some(1));

    // Custom providers can be injected through the builder.
    let custom_iap =
        LocalIapProvider::new(vec![IapProduct::new("gem_pack", "Gem Pack", 4.99, "USD")]);
    let custom_ads = LocalAdProvider::with_ready(false, true);
    let mut custom = ServiceHub::new()
        .with_iap(Box::new(custom_iap))
        .with_ads(Box::new(custom_ads));
    assert_eq!(custom.iap.products()[0].id, "gem_pack");
    assert!(custom.ads.show(AdType::Interstitial).is_err());
    assert!(
        custom.iap.purchase("coins_100").is_err(),
        "replaced catalog no longer has default products"
    );
    // Debug output does not panic.
    let text = format!("{:?}", ServiceHub::new());
    assert!(text.contains("ServiceHub"));
}
