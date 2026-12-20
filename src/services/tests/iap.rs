//! In-app purchase tests for the local IAP provider.

use super::super::*;

fn demo_iap() -> LocalIapProvider {
    LocalIapProvider::new(vec![
        IapProduct::new("coins_100", "100 Coins", 0.99, "USD"),
        IapProduct::new("remove_ads", "Remove Ads", 2.99, "USD").non_consumable(),
        IapProduct::new("vip", "VIP", 5.0, "USD").subscription(),
    ])
}

#[test]
fn iap_consumable_and_subscription_purchases() {
    let mut iap = demo_iap();
    let products = iap.products();
    assert_eq!(products.len(), 3);
    assert_eq!(products[0].kind, IapProductKind::Consumable);
    assert_eq!(products[1].kind, IapProductKind::NonConsumable);
    assert_eq!(products[2].kind, IapProductKind::Subscription);

    let r1 = iap.purchase("coins_100").unwrap();
    assert_eq!(r1.product_id, "coins_100");
    assert_eq!(r1.transaction_id, "local-tx-000001");
    assert_eq!(r1.quantity, 1);
    assert_eq!(r1.purchased_at, 1.0);
    assert!(
        !iap.is_owned("coins_100"),
        "consumables are not owned after purchase"
    );
    // Consumables can be bought repeatedly.
    let r2 = iap.purchase("coins_100").unwrap();
    assert_eq!(r2.transaction_id, "local-tx-000002");
    assert_eq!(r2.purchased_at, 2.0);
    assert_ne!(r1.transaction_id, r2.transaction_id);

    // Subscriptions can be renewed (purchased repeatedly) and count as owned.
    let s1 = iap.purchase("vip").unwrap();
    let s2 = iap.purchase("vip").unwrap();
    assert_eq!(s1.transaction_id, "local-tx-000003");
    assert_eq!(s2.transaction_id, "local-tx-000004");
    assert!(iap.is_owned("vip"));
    assert_eq!(iap.receipts_for("coins_100").len(), 2);
    assert_eq!(iap.receipts_for("vip").len(), 2);
    assert!(iap.receipts_for("remove_ads").is_empty());

    let restored = iap.restore_purchases().unwrap();
    assert_eq!(restored.len(), 4);
    assert_eq!(restored[0], r1);
    assert_eq!(restored[3], s2);
    assert_eq!(iap.purchases(), restored);

    // Deterministic receipts: a second provider yields the same transaction ids.
    let mut other = demo_iap();
    assert_eq!(other.purchase("coins_100").unwrap(), r1);

    // Reset clears receipts and numbering but keeps the catalog.
    iap.reset_purchases();
    assert!(iap.purchases().is_empty());
    assert_eq!(
        iap.purchase("coins_100").unwrap().transaction_id,
        "local-tx-000001"
    );
    assert_eq!(iap.products().len(), 3);
}

#[test]
fn iap_non_consumable_ownership_and_errors() {
    let mut iap = demo_iap();
    let first = iap.purchase("remove_ads").unwrap();
    assert!(iap.is_owned("remove_ads"));
    let err = iap.purchase("remove_ads").unwrap_err();
    assert_eq!(err, IapError::AlreadyOwned("remove_ads".to_string()));
    assert!(err.to_string().contains("already owned"));
    // The failed purchase did not create a receipt or consume a transaction number.
    assert_eq!(iap.purchases().len(), 1);
    assert_eq!(
        iap.purchase("coins_100").unwrap().transaction_id,
        "local-tx-000002"
    );
    assert_eq!(
        iap.restore_purchases().unwrap(),
        vec![first, iap.purchases()[1].clone()]
    );

    // Unknown products.
    let err = iap.purchase("does_not_exist").unwrap_err();
    assert_eq!(err, IapError::UnknownProduct("does_not_exist".to_string()));
    assert_eq!(err.to_string(), "unknown IAP product: does_not_exist");
    assert!(!iap.is_owned("does_not_exist"));

    // Invalid products cannot be added or purchased.
    assert!(IapProduct::new("", "No Id", 1.0, "USD").validate().is_err());
    assert!(IapProduct::new("x", " ", 1.0, "USD").validate().is_err());
    assert!(IapProduct::new("x", "Bad Price", f64::NAN, "USD")
        .validate()
        .is_err());
    assert!(IapProduct::new("x", "Bad Price", -1.0, "USD")
        .validate()
        .is_err());
    assert!(IapProduct::new("x", "No Currency", 1.0, "")
        .validate()
        .is_err());
    let bad = IapProduct::new("bad", "Bad", -5.0, "USD");
    assert!(iap.add_product(bad).is_err());
    assert!(iap
        .add_product(IapProduct::new("coins_100", "Duplicate", 1.0, "USD"))
        .is_err());
    assert_eq!(iap.products().len(), 3);

    let mut filtered = LocalIapProvider::new(vec![
        IapProduct::new("good", "Good", 1.0, "USD"),
        IapProduct::new("", "No id", 1.0, "USD"),
        IapProduct::new("good", "Duplicate", 2.0, "USD"),
        IapProduct::new("neg", "Negative", -2.0, "USD"),
    ]);
    assert_eq!(filtered.products().len(), 1);
    assert_eq!(filtered.products()[0].id, "good");
    assert_eq!(
        filtered.purchase("").unwrap_err(),
        IapError::UnknownProduct(String::new())
    );
    assert!(filtered.purchase("good").is_ok());
}
