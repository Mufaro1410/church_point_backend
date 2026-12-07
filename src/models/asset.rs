use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::Deserialize;
use uuid::Uuid;

use super::{common::double_option, finance::{de_amount, de_amount_opt}};

pub const CATEGORIES: &[&str] = &["equipment", "furniture", "vehicle", "electronics", "instruments", "property", "other"];
pub const CONDITIONS: &[&str] = &["new", "good", "fair", "poor"];
/// A disposed asset only gets there through the dispose action, so it is not a status that can be set directly.
pub const STATUSES: &[&str] = &["in_use", "in_storage", "under_repair", "lost"];

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateAsset {
    pub name: String,
    pub category: Option<String>,
    pub description: Option<String>,
    pub location: Option<String>,
    pub custodian_id: Option<Uuid>,
    pub acquired_on: Option<NaiveDate>,
    #[serde(default, deserialize_with = "de_amount_opt")]
    pub cost: Option<Decimal>,
    pub currency_id: Option<Uuid>,
    pub serial_no: Option<String>,
    pub condition: Option<String>,
    pub status: Option<String>,
    pub note: Option<String>,
}

/// A money amount sent as a number or a string.
#[derive(Debug)]
pub struct AmountIn(pub Decimal);
impl<'de> Deserialize<'de> for AmountIn {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        de_amount(d).map(AmountIn)
    }
}

/// Every field is optional. For the ones that can be cleared, `null` clears and leaving it out keeps it.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateAsset {
    pub name: Option<String>,
    pub category: Option<String>,
    #[serde(default, deserialize_with = "double_option")]
    pub description: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    pub location: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    pub custodian_id: Option<Option<Uuid>>,
    #[serde(default, deserialize_with = "double_option")]
    pub acquired_on: Option<Option<NaiveDate>>,
    #[serde(default, deserialize_with = "double_option")]
    pub cost: Option<Option<AmountIn>>,
    #[serde(default, deserialize_with = "double_option")]
    pub currency_id: Option<Option<Uuid>>,
    #[serde(default, deserialize_with = "double_option")]
    pub serial_no: Option<Option<String>>,
    pub condition: Option<String>,
    pub status: Option<String>,
    #[serde(default, deserialize_with = "double_option")]
    pub note: Option<Option<String>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DisposeAsset {
    pub reason: String,
    pub disposed_on: Option<NaiveDate>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReinstateAsset {
    pub reason: String,
}

#[derive(Debug, Deserialize)]
pub struct AssetQuery {
    pub q: Option<String>,
    pub status: Option<String>,
    pub category: Option<String>,
    pub custodian_id: Option<Uuid>,
    #[serde(default)]
    pub include_disposed: bool,
}
