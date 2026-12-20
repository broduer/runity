//! In-app purchase products, receipts, errors, trait and local provider.

use std::fmt;

use serde::{Deserialize, Serialize};

/// How a product is owned and whether it can be bought again.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum IapProductKind {
    /// Can be bought repeatedly and is never owned persistently (for example, currency packs).
    Consumable,
    /// Bought once; a second purchase returns [`IapError::AlreadyOwned`].
    NonConsumable,
    /// Can be bought repeatedly and counts as owned after purchase.
    Subscription,
}

impl Default for IapProductKind {
    fn default() -> Self {
        IapProductKind::Consumable
    }
}

/// A product offered by an [`IapProvider`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct IapProduct {
    /// Unique product identifier used in purchase calls and receipts.
    pub id: String,
    /// Human-readable product name.
    pub name: String,
    /// Price in `currency` units. Must be finite and non-negative.
    pub price: f64,
    /// ISO currency code such as `"USD"`.
    pub currency: String,
    /// Product kind that controls repeat purchases and ownership; defaults to
    /// [`IapProductKind::Consumable`].
    pub kind: IapProductKind,
}

impl IapProduct {
    /// Creates a consumable product.
    pub fn new(
        id: impl Into<String>,
        name: impl Into<String>,
        price: f64,
        currency: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            price,
            currency: currency.into(),
            kind: IapProductKind::Consumable,
        }
    }

    /// Sets the product kind and returns the updated product.
    pub fn with_kind(mut self, kind: IapProductKind) -> Self {
        self.kind = kind;
        self
    }

    /// Marks the product as a non-consumable and returns it.
    pub fn non_consumable(mut self) -> Self {
        self.kind = IapProductKind::NonConsumable;
        self
    }

    /// Marks the product as a subscription and returns it.
    pub fn subscription(mut self) -> Self {
        self.kind = IapProductKind::Subscription;
        self
    }

    /// Checks that the product can be purchased.
    pub fn validate(&self) -> Result<(), IapError> {
        if self.id.trim().is_empty() {
            return Err(IapError::InvalidProduct(
                "product id must not be empty".to_string(),
            ));
        }
        if self.name.trim().is_empty() {
            return Err(IapError::InvalidProduct(format!(
                "product '{}' must have a name",
                self.id
            )));
        }
        if !self.price.is_finite() || self.price < 0.0 {
            return Err(IapError::InvalidProduct(format!(
                "product '{}' has an invalid price",
                self.id
            )));
        }
        if self.currency.trim().is_empty() {
            return Err(IapError::InvalidProduct(format!(
                "product '{}' must have a currency",
                self.id
            )));
        }
        Ok(())
    }
}

/// Proof of a completed purchase.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct IapReceipt {
    /// Identifier of the purchased product.
    pub product_id: String,
    /// Deterministic transaction identifier (for example `local-tx-000001`).
    pub transaction_id: String,
    /// Number of units purchased; the local provider always records `1`.
    pub quantity: u32,
    /// Logical purchase time assigned by the provider (1.0 for the first purchase, 2.0 for
    /// the second, and so on).
    pub purchased_at: f64,
}

/// Errors returned by in-app purchase operations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IapError {
    /// No product with the given id exists.
    UnknownProduct(String),
    /// A non-consumable product with the given id was already purchased.
    AlreadyOwned(String),
    /// The product definition is not valid.
    InvalidProduct(String),
    /// The provider does not support the requested operation.
    NotSupported(String),
    /// The purchase failed for the given reason.
    PurchaseFailed(String),
}

impl fmt::Display for IapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            IapError::UnknownProduct(id) => write!(f, "unknown IAP product: {id}"),
            IapError::AlreadyOwned(id) => write!(f, "product already owned: {id}"),
            IapError::InvalidProduct(reason) => write!(f, "invalid IAP product: {reason}"),
            IapError::NotSupported(reason) => write!(f, "IAP operation not supported: {reason}"),
            IapError::PurchaseFailed(reason) => write!(f, "IAP purchase failed: {reason}"),
        }
    }
}

impl std::error::Error for IapError {}

/// Seam for real store backends. Implementations own their product catalog and receipts.
pub trait IapProvider {
    /// All products offered by the store (valid products only).
    fn products(&self) -> Vec<IapProduct>;
    /// Purchases `product_id`. Consumables and subscriptions may be bought repeatedly;
    /// non-consumables return [`IapError::AlreadyOwned`] on a second purchase.
    fn purchase(&mut self, product_id: &str) -> Result<IapReceipt, IapError>;
    /// Restores previously completed purchases in purchase order.
    fn restore_purchases(&mut self) -> Result<Vec<IapReceipt>, IapError>;
    /// Every receipt recorded by the provider, oldest first.
    fn purchases(&self) -> Vec<IapReceipt>;
}

/// Deterministic, offline in-app purchase provider.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LocalIapProvider {
    products: Vec<IapProduct>,
    receipts: Vec<IapReceipt>,
    next_transaction: u64,
}

impl Default for LocalIapProvider {
    fn default() -> Self {
        Self::with_default_products()
    }
}

impl LocalIapProvider {
    /// Creates a provider from `products`. Invalid products (empty id/name/currency, bad
    /// price) and duplicate ids are skipped, so they can never be purchased.
    pub fn new(products: Vec<IapProduct>) -> Self {
        let mut provider = Self {
            products: Vec::new(),
            receipts: Vec::new(),
            next_transaction: 1,
        };
        for product in products {
            let _ = provider.add_product(product);
        }
        provider
    }

    /// Creates a provider with a small deterministic demo catalog: `coins_100`
    /// (consumable), `remove_ads` (non-consumable) and `vip_monthly` (subscription).
    pub fn with_default_products() -> Self {
        Self::new(vec![
            IapProduct::new("coins_100", "100 Coins", 0.99, "USD"),
            IapProduct::new("remove_ads", "Remove Ads", 2.99, "USD").non_consumable(),
            IapProduct::new("vip_monthly", "VIP Monthly", 9.99, "USD").subscription(),
        ])
    }

    /// Adds a product. Invalid products and duplicate ids return an error and change nothing.
    pub fn add_product(&mut self, product: IapProduct) -> Result<(), IapError> {
        product.validate()?;
        if self.products.iter().any(|p| p.id == product.id) {
            return Err(IapError::InvalidProduct(format!(
                "duplicate product id '{}'",
                product.id
            )));
        }
        self.products.push(product);
        Ok(())
    }

    /// Looks up a product by id.
    pub fn product(&self, product_id: &str) -> Option<&IapProduct> {
        self.products.iter().find(|p| p.id == product_id)
    }

    /// True when the player owns an entitlement for `product_id`. Consumables are never
    /// "owned" (they are spent); non-consumables and subscriptions are owned after purchase.
    pub fn is_owned(&self, product_id: &str) -> bool {
        let Some(product) = self.product(product_id) else {
            return false;
        };
        if product.kind == IapProductKind::Consumable {
            return false;
        }
        self.receipts.iter().any(|r| r.product_id == product_id)
    }

    /// All receipts for one product, oldest first.
    pub fn receipts_for(&self, product_id: &str) -> Vec<IapReceipt> {
        self.receipts
            .iter()
            .filter(|r| r.product_id == product_id)
            .cloned()
            .collect()
    }

    /// Clears all recorded receipts and resets transaction numbering. The catalog is kept.
    pub fn reset_purchases(&mut self) {
        self.receipts.clear();
        self.next_transaction = 1;
    }
}

impl IapProvider for LocalIapProvider {
    fn products(&self) -> Vec<IapProduct> {
        self.products.clone()
    }

    fn purchase(&mut self, product_id: &str) -> Result<IapReceipt, IapError> {
        let Some(product) = self.products.iter().find(|p| p.id == product_id).cloned() else {
            return Err(IapError::UnknownProduct(product_id.to_string()));
        };
        product.validate()?;
        if product.kind == IapProductKind::NonConsumable
            && self.receipts.iter().any(|r| r.product_id == product_id)
        {
            return Err(IapError::AlreadyOwned(product_id.to_string()));
        }
        let number = self.next_transaction;
        self.next_transaction = self.next_transaction.saturating_add(1);
        let receipt = IapReceipt {
            product_id: product.id,
            transaction_id: format!("local-tx-{number:06}"),
            quantity: 1,
            purchased_at: number as f64,
        };
        self.receipts.push(receipt.clone());
        Ok(receipt)
    }

    fn restore_purchases(&mut self) -> Result<Vec<IapReceipt>, IapError> {
        Ok(self.receipts.clone())
    }

    fn purchases(&self) -> Vec<IapReceipt> {
        self.receipts.clone()
    }
}
