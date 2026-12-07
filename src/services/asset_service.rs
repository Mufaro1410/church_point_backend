//! Asset register: what the church owns and who looks after it. Assets are never deleted: they are disposed with a reason,
//! and every change is written to the asset's history.

use chrono::NaiveDate;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    errors::{AppError, AppResult},
    middleware::authentication::AuthUser,
    models::asset::{AssetQuery, CATEGORIES, CONDITIONS, CreateAsset, STATUSES, UpdateAsset},
    repositories::{asset_repository as repo, finance_repository},
    state::SharedState,
    utils::validation::{optional_block, optional_line, required_line},
};

fn bad(m: &str) -> AppError { AppError::Validation(m.into()) }

fn check_in(field: &str, v: &str, allowed: &[&str]) -> AppResult<()> {
    if allowed.contains(&v) { Ok(()) } else { Err(bad(&format!("{field} must be one of: {}.", allowed.join(", ")))) }
}

fn photo_path(foc: Uuid, id: Uuid) -> String { format!("Assets/{foc}/{id}.jpg") }

pub async fn list(state: &SharedState, auth: &AuthUser, q: AssetQuery) -> AppResult<Vec<Value>> {
    if let Some(s) = &q.status { check_in("status", s, &["in_use", "in_storage", "under_repair", "lost", "disposed"])?; }
    if let Some(c) = &q.category { check_in("category", c, CATEGORIES)?; }
    Ok(repo::list(&state.db, auth.require_foc()?, &q).await?)
}

pub async fn summary(state: &SharedState, auth: &AuthUser) -> AppResult<Value> {
    Ok(repo::summary(&state.db, auth.require_foc()?).await?)
}

pub async fn get(state: &SharedState, auth: &AuthUser, id: Uuid) -> AppResult<Value> {
    let foc = auth.require_foc()?;
    let mut a = repo::get(&state.db, foc, id).await?.ok_or_else(|| bad("Asset not found."))?;
    a["history"] = json!(repo::history(&state.db, foc, id).await?);
    Ok(a)
}

/// Checks money and person references against this church.
async fn check_refs(state: &SharedState, foc: Uuid, r: &repo::Row) -> AppResult<()> {
    let mut c = state.db.acquire().await?;
    if let Some(m) = r.custodian_id && repo::member_name(&mut c, foc, m).await?.is_none() {
        return Err(bad("custodian_id does not match a member of your church."));
    }
    match (r.cost, r.currency_id) {
        (Some(_), None) => return Err(bad("Choose the currency of the cost.")),
        (_, Some(cur)) => {
            finance_repository::currency_for_foc(&mut c, foc, cur).await?.ok_or(crate::errors::FinanceError::CurrencyNotEnabled)?;
        }
        _ => {}
    }
    Ok(())
}

fn check_cost(cost: Option<rust_decimal::Decimal>) -> AppResult<()> {
    if let Some(c) = cost && (c.is_sign_negative() || c > rust_decimal::Decimal::new(99_999_999_999, 0)) {
        return Err(bad("The cost must be zero or more."));
    }
    Ok(())
}

pub async fn create(state: &SharedState, auth: &AuthUser, req: CreateAsset) -> AppResult<Value> {
    let foc = auth.require_foc()?;
    let category = req.category.unwrap_or_else(|| "other".into());
    let condition = req.condition.unwrap_or_else(|| "good".into());
    let status = req.status.unwrap_or_else(|| "in_use".into());
    check_in("category", &category, CATEGORIES)?;
    check_in("condition", &condition, CONDITIONS)?;
    check_in("status", &status, STATUSES)?;
    check_cost(req.cost)?;
    let row = repo::Row {
        name: required_line("name", &req.name, 150)?,
        category, condition, status,
        description: optional_block("description", req.description, 1000)?,
        location: optional_line("location", req.location, 150)?,
        custodian_id: req.custodian_id,
        acquired_on: req.acquired_on,
        cost: req.cost,
        currency_id: if req.cost.is_some() { req.currency_id } else { None },
        serial_no: optional_line("serial_no", req.serial_no, 80)?,
        note: optional_block("note", req.note, 500)?,
    };
    check_refs(state, foc, &row).await?;
    let mut tx = state.db.begin().await?;
    let id = repo::insert(&mut tx, foc, auth.member_id, &row).await?;
    repo::add_history(&mut tx, foc, id, auth.member_id, "added", Some(&row.name)).await?;
    tx.commit().await?;
    get(state, auth, id).await
}

pub async fn update(state: &SharedState, auth: &AuthUser, id: Uuid, req: UpdateAsset) -> AppResult<Value> {
    let foc = auth.require_foc()?;
    let mut tx = state.db.begin().await?;
    let old = repo::row(&mut tx, foc, id).await?.ok_or_else(|| bad("Asset not found."))?;
    if old.status == "disposed" { return Err(bad("This asset was disposed. Reinstate it before changing it.")); }
    let mut new = old.clone();
    if let Some(v) = req.name { new.name = required_line("name", &v, 150)?; }
    if let Some(v) = req.category { check_in("category", &v, CATEGORIES)?; new.category = v; }
    if let Some(v) = req.condition { check_in("condition", &v, CONDITIONS)?; new.condition = v; }
    if let Some(v) = req.status { check_in("status", &v, STATUSES)?; new.status = v; }
    if let Some(v) = req.description { new.description = optional_block("description", v, 1000)?; }
    if let Some(v) = req.location { new.location = optional_line("location", v, 150)?; }
    if let Some(v) = req.serial_no { new.serial_no = optional_line("serial_no", v, 80)?; }
    if let Some(v) = req.note { new.note = optional_block("note", v, 500)?; }
    if let Some(v) = req.custodian_id { new.custodian_id = v; }
    if let Some(v) = req.acquired_on { new.acquired_on = v; }
    if let Some(v) = req.cost { new.cost = v.map(|a| a.0); }
    if let Some(v) = req.currency_id { new.currency_id = v; }
    if new.cost.is_none() { new.currency_id = None; }
    check_cost(new.cost)?;
    check_refs(state, foc, &new).await?;

    let who = |x: &Option<String>| x.clone().unwrap_or_else(|| "none".into());
    let mut log: Vec<(&str, String)> = Vec::new();
    if old.location != new.location { log.push(("moved", format!("{} → {}", who(&old.location), who(&new.location)))); }
    if old.custodian_id != new.custodian_id {
        let from = match old.custodian_id { Some(m) => repo::member_name(&mut tx, foc, m).await?, None => None };
        let to = match new.custodian_id { Some(m) => repo::member_name(&mut tx, foc, m).await?, None => None };
        log.push(("handed_over", format!("{} → {}", who(&from), who(&to))));
    }
    if old.status != new.status { log.push(("status", format!("{} → {}", old.status, new.status))); }
    if old.condition != new.condition { log.push(("condition", format!("{} → {}", old.condition, new.condition))); }
    let mut other: Vec<&str> = Vec::new();
    if old.name != new.name { other.push("name"); }
    if old.category != new.category { other.push("category"); }
    if old.description != new.description { other.push("description"); }
    if old.serial_no != new.serial_no { other.push("serial number"); }
    if old.acquired_on != new.acquired_on { other.push("date acquired"); }
    if old.cost != new.cost || old.currency_id != new.currency_id { other.push("cost"); }
    if old.note != new.note { other.push("note"); }
    if !other.is_empty() { log.push(("updated", other.join(", "))); }

    repo::save(&mut tx, foc, id, &new).await?;
    for (action, detail) in &log { repo::add_history(&mut tx, foc, id, auth.member_id, action, Some(detail)).await?; }
    tx.commit().await?;
    get(state, auth, id).await
}

pub async fn dispose(state: &SharedState, auth: &AuthUser, id: Uuid, reason: String, on: Option<NaiveDate>) -> AppResult<Value> {
    let foc = auth.require_foc()?;
    let reason = required_line("reason", &reason, 300)?;
    let mut tx = state.db.begin().await?;
    let old = repo::row(&mut tx, foc, id).await?.ok_or_else(|| bad("Asset not found."))?;
    if old.status == "disposed" { return Err(bad("This asset is already disposed.")); }
    repo::dispose(&mut tx, foc, id, on, &reason).await?;
    repo::add_history(&mut tx, foc, id, auth.member_id, "disposed", Some(&reason)).await?;
    tx.commit().await?;
    get(state, auth, id).await
}

/// For a disposal recorded by mistake. It goes back into storage, and the history keeps both entries.
pub async fn reinstate(state: &SharedState, auth: &AuthUser, id: Uuid, reason: String) -> AppResult<Value> {
    let foc = auth.require_foc()?;
    let reason = required_line("reason", &reason, 300)?;
    let mut tx = state.db.begin().await?;
    let old = repo::row(&mut tx, foc, id).await?.ok_or_else(|| bad("Asset not found."))?;
    if old.status != "disposed" { return Err(bad("This asset is not disposed.")); }
    repo::reinstate(&mut tx, foc, id).await?;
    repo::add_history(&mut tx, foc, id, auth.member_id, "reinstated", Some(&reason)).await?;
    tx.commit().await?;
    get(state, auth, id).await
}

// ── photo: the browser sends a small JPEG (it shrinks the picture first); Axum checks it, stores it and links it ──

pub async fn photo_file(state: &SharedState, auth: &AuthUser, id: Uuid, bytes: Vec<u8>) -> AppResult<Value> {
    let foc = auth.require_foc()?;
    get(state, auth, id).await?; // must be your asset, before anything is stored
    if bytes.is_empty() { return Err(bad("No photo was received.")); }
    if !bytes.starts_with(&[0xFF, 0xD8, 0xFF]) { return Err(bad("The photo must be a JPEG picture.")); }
    let path = photo_path(foc, id);
    state.supabase.upload_object(&path, bytes, "image/jpeg").await?;
    // a version number in the link makes a replaced photo show up straight away
    let url = format!("{}?v={}", state.supabase.public_url(&path)?, chrono::Utc::now().timestamp());
    repo::set_photo(&state.db, foc, id, Some(&url)).await?;
    let mut c = state.db.acquire().await?;
    repo::add_history(&mut c, foc, id, auth.member_id, "photo", Some("Photo added or replaced")).await?;
    get(state, auth, id).await
}

pub async fn photo_delete(state: &SharedState, auth: &AuthUser, id: Uuid) -> AppResult<Value> {
    let foc = auth.require_foc()?;
    get(state, auth, id).await?;
    state.supabase.remove_object(&photo_path(foc, id)).await?;
    repo::set_photo(&state.db, foc, id, None).await?;
    let mut c = state.db.acquire().await?;
    repo::add_history(&mut c, foc, id, auth.member_id, "photo", Some("Photo removed")).await?;
    get(state, auth, id).await
}
