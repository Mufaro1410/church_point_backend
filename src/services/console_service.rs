use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    errors::{AppError, AppResult, AuthError, FocError},
    middleware::platform::PlatformStaff,
    repositories::console_repository as repo,
    state::SharedState,
};

const STATUSES: [&str; 3] = ["pending", "approved", "suspended"];

fn text(label: &str, v: &str, max: usize) -> AppResult<String> {
    let t = v.trim();
    if t.is_empty() || t.chars().count() > max {
        return Err(AppError::Validation(format!("{label} is required (up to {max} characters).")));
    }
    Ok(t.to_string())
}

pub async fn overview(state: &SharedState) -> AppResult<Value> {
    Ok(repo::overview(&state.db).await?)
}

pub async fn list_focs(state: &SharedState, status: Option<String>, q: Option<String>, limit: Option<i64>, offset: Option<i64>) -> AppResult<Vec<Value>> {
    if let Some(s) = status.as_deref() {
        if !STATUSES.contains(&s) {
            return Err(AppError::Validation("status must be pending, approved or suspended.".into()));
        }
    }
    let q = q.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    Ok(repo::list_focs(&state.db, status.as_deref(), q.as_deref(), limit.unwrap_or(50).clamp(1, 200), offset.unwrap_or(0).max(0)).await?)
}

pub async fn foc_detail(state: &SharedState, id: Uuid) -> AppResult<Value> {
    repo::foc_detail(&state.db, id).await?.ok_or_else(|| FocError::NotFound.into())
}

pub async fn set_status(state: &SharedState, who: &PlatformStaff, id: Uuid, status: String, note: Option<String>, reason: Option<String>) -> AppResult<Value> {
    who.require_owner()?;
    if !STATUSES.contains(&status.as_str()) {
        return Err(AppError::Validation("status must be pending, approved or suspended.".into()));
    }
    let note = note.map(|n| n.trim().to_string()).filter(|n| !n.is_empty());
    if note.as_ref().is_some_and(|n| n.chars().count() > 500) {
        return Err(AppError::Validation("The note can be up to 500 characters.".into()));
    }
    let reason = reason.map(|r| r.trim().to_lowercase()).filter(|r| !r.is_empty());
    let suspended_for = if status == "suspended" {
        match reason.as_deref() {
            Some(r @ ("nonpayment" | "other")) => Some(r.to_string()),
            _ => return Err(AppError::Validation("Say why it is suspended: nonpayment or other.".into())),
        }
    } else {
        None
    };
    let (r, old) = repo::set_status(&state.db, id, &status, note.as_deref(), suspended_for.as_deref()).await?.ok_or(FocError::NotFound)?;
    state.clear_auth_cache();
    repo::audit(&state.db, who, &format!("church.{status}"), "church", &id.to_string(), json!({ "name": r["name"], "note": note, "reason": suspended_for, "was": old })).await?;
    if old != status {
        tell_church(state, id, r["name"].as_str().unwrap_or("your church"), &old, &status, suspended_for.as_deref());
    }
    Ok(r)
}

/// Emails the church's admins about the change, in the background. A failure is only logged.
fn tell_church(state: &SharedState, foc: Uuid, name: &str, old: &str, new: &str, reason: Option<&str>) {
    if !state.mailer.is_on() {
        return;
    }
    let support = state.settings.support_email.clone().unwrap_or_else(|| "Church Point support".into());
    let (subject, body) = match (new, reason) {
        ("approved", _) => (
            format!("{name} is approved on Church Point"),
            format!("Good news: {name} has been approved on Church Point.\n\nYou can now sign in at https://admin.churchpointorg.com and invite your members to join in the mobile app.\n\nYour 30-day free trial has started. If you need help getting going, contact {support}.\n\nChurch Point"),
        ),
        ("suspended", _) if old == "pending" => (
            format!("Your Church Point registration for {name}"),
            format!("We could not approve the registration for {name}.\n\nIf you think this is a mistake, or you would like to apply again, please contact {support}.\n\nChurch Point"),
        ),
        ("suspended", Some("nonpayment")) => (
            format!("{name} is suspended on Church Point"),
            format!("The Church Point account for {name} has been suspended because a payment is overdue.\n\nNo data has been deleted. Once the payment is made and recorded, access is restored. To pay or ask about your balance, contact {support}.\n\nChurch Point"),
        ),
        ("suspended", _) => (
            format!("{name} is suspended on Church Point"),
            format!("The Church Point account for {name} has been suspended.\n\nNo data has been deleted. To find out why and how to restore access, please contact {support}.\n\nChurch Point"),
        ),
        ("pending", _) if old == "suspended" => (
            format!("{name} is back under review"),
            format!("The Church Point account for {name} is waiting for approval again. We will email you when it is approved. Questions? Contact {support}.\n\nChurch Point"),
        ),
        _ => return,
    };
    let state = state.clone();
    tokio::spawn(async move {
        match repo::admin_emails(&state.db, foc).await {
            Ok(to) => {
                if let Err(e) = state.mailer.send(&to, &subject, &body).await {
                    tracing::warn!(church = %foc, "status email not sent: {e}");
                }
            }
            Err(e) => tracing::warn!(church = %foc, "could not read church admins for the status email: {e}"),
        }
    });
}

pub async fn set_group(state: &SharedState, who: &PlatformStaff, id: Uuid, church: Uuid, province: Option<Uuid>) -> AppResult<Value> {
    who.require_owner()?;
    if !repo::group_exists(&state.db, church).await? {
        return Err(AppError::Validation("That group does not exist.".into()));
    }
    if let Some(p) = province {
        if !repo::province_in_church(&state.db, p, church).await? {
            return Err(AppError::Validation("That province does not belong to the group.".into()));
        }
    }
    let r = repo::set_group(&state.db, id, church, province).await?.ok_or(FocError::NotFound)?;
    state.clear_auth_cache();
    repo::audit(&state.db, who, "church.group_set", "church", &id.to_string(), json!({ "church_id": church, "province_id": province })).await?;
    Ok(r)
}

pub async fn list_groups(state: &SharedState) -> AppResult<Vec<Value>> {
    Ok(repo::list_groups(&state.db).await?)
}

pub async fn create_group(state: &SharedState, who: &PlatformStaff, name: String) -> AppResult<Value> {
    who.require_owner()?;
    let name = text("Name", &name, 120)?;
    let r = repo::create_group(&state.db, &name).await?;
    repo::audit(&state.db, who, "group.created", "group", r["id"].as_str().unwrap_or(""), json!({ "name": name })).await?;
    Ok(r)
}

pub async fn create_province(state: &SharedState, who: &PlatformStaff, group: Uuid, name: String) -> AppResult<Value> {
    who.require_owner()?;
    let name = text("Name", &name, 120)?;
    if !repo::group_exists(&state.db, group).await? {
        return Err(AppError::Validation("That group does not exist.".into()));
    }
    let r = repo::create_province(&state.db, group, &name).await?;
    repo::audit(&state.db, who, "province.created", "group", &group.to_string(), json!({ "name": name })).await?;
    Ok(r)
}

pub async fn find_people(state: &SharedState, q: String) -> AppResult<Vec<Value>> {
    let q = q.trim().to_string();
    if q.chars().count() < 2 {
        return Err(AppError::Validation("Type at least 2 characters to search.".into()));
    }
    Ok(repo::find_people(&state.db, &q).await?)
}

/// `reset` = send a password-reset email; otherwise send the confirmation email again.
pub async fn send_email(state: &SharedState, who: &PlatformStaff, user_id: Uuid, reset: bool) -> AppResult<()> {
    let email = repo::email_of_user(&state.db, user_id).await?.ok_or_else(|| AppError::Validation("That person has no login yet.".into()))?;
    if reset {
        state.supabase.recover(&email, state.settings.password_reset_redirect.as_deref()).await?;
    } else {
        state.supabase.resend_confirmation(&email, state.settings.email_confirm_redirect.as_deref()).await?;
    }
    let action = if reset { "person.reset_sent" } else { "person.confirmation_resent" };
    repo::audit(&state.db, who, action, "person", &user_id.to_string(), json!({ "email": email })).await?;
    Ok(())
}

pub async fn list_audit(state: &SharedState, limit: Option<i64>, offset: Option<i64>) -> AppResult<Vec<Value>> {
    Ok(repo::list_audit(&state.db, limit.unwrap_or(50).clamp(1, 200), offset.unwrap_or(0).max(0)).await?)
}

pub async fn list_staff(state: &SharedState, who: &PlatformStaff) -> AppResult<Vec<Value>> {
    who.require_owner()?;
    Ok(repo::list_staff(&state.db).await?)
}

pub async fn add_staff(state: &SharedState, who: &PlatformStaff, email: String, name: Option<String>, role: String) -> AppResult<Value> {
    who.require_owner()?;
    if !["owner", "support"].contains(&role.as_str()) {
        return Err(AppError::Validation("role must be owner or support.".into()));
    }
    let email = text("Email", &email, 200)?.to_lowercase();
    let uid = repo::user_id_by_email(&state.db, &email).await?
        .ok_or_else(|| AppError::Validation("No account with that email. They must sign up (and confirm their email) first.".into()))?;
    let name = name.map(|n| n.trim().to_string()).filter(|n| !n.is_empty());
    let r = repo::add_staff(&state.db, uid, &email, name.as_deref(), &role).await?;
    repo::audit(&state.db, who, "staff.added", "staff", &uid.to_string(), json!({ "email": email, "role": role })).await?;
    Ok(r)
}

pub async fn update_staff(state: &SharedState, who: &PlatformStaff, user_id: Uuid, role: Option<String>, active: Option<bool>) -> AppResult<()> {
    who.require_owner()?;
    if user_id == who.user_id && (active == Some(false) || role.as_deref() == Some("support")) {
        return Err(AppError::Validation("You cannot remove your own owner access.".into()));
    }
    if let Some(r) = role.as_deref() {
        if !["owner", "support"].contains(&r) {
            return Err(AppError::Validation("role must be owner or support.".into()));
        }
    }
    if !repo::update_staff(&state.db, user_id, role.as_deref(), active).await? {
        return Err(AuthError::Forbidden.into());
    }
    repo::audit(&state.db, who, "staff.updated", "staff", &user_id.to_string(), json!({ "role": role, "active": active })).await?;
    Ok(())
}

// ---- billing ----

const BILLING_STATES: [&str; 4] = ["trial", "paid", "due", "paused"];

pub async fn list_billing(state: &SharedState, status: Option<String>, q: Option<String>, limit: Option<i64>, offset: Option<i64>) -> AppResult<Vec<Value>> {
    if let Some(s) = status.as_deref() {
        if !BILLING_STATES.contains(&s) {
            return Err(AppError::Validation("state must be trial, paid, due or paused.".into()));
        }
    }
    let q = q.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    Ok(repo::list_billing(&state.db, status.as_deref(), q.as_deref(), limit.unwrap_or(50).clamp(1, 200), offset.unwrap_or(0).max(0)).await?)
}

pub async fn billing_detail(state: &SharedState, id: Uuid) -> AppResult<Value> {
    repo::billing_detail(&state.db, id).await?.ok_or_else(|| FocError::NotFound.into())
}

fn opt_text(label: &str, v: Option<String>, max: usize) -> AppResult<Option<String>> {
    let v = v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    if v.as_ref().is_some_and(|s| s.chars().count() > max) {
        return Err(AppError::Validation(format!("{label} can be up to {max} characters.")));
    }
    Ok(v)
}

pub async fn set_billing(state: &SharedState, who: &PlatformStaff, id: Uuid, price_usd: f64, trial_ends_on: Option<chrono::NaiveDate>, notes: Option<String>) -> AppResult<Value> {
    who.require_owner()?;
    if !price_usd.is_finite() || !(0.0..=100_000.0).contains(&price_usd) {
        return Err(AppError::Validation("Price must be between 0 and 100000 USD.".into()));
    }
    let notes = opt_text("Notes", notes, 500)?;
    repo::billing_detail(&state.db, id).await?.ok_or(FocError::NotFound)?;
    repo::set_billing(&state.db, id, price_usd, trial_ends_on, notes.as_deref()).await?;
    repo::audit(&state.db, who, "billing.settings", "church", &id.to_string(), json!({ "price_usd": price_usd, "trial_ends_on": trial_ends_on })).await?;
    billing_detail(state, id).await
}

pub struct PaymentInput {
    pub months: i32,
    pub currency: Option<String>,
    pub amount: f64,
    pub rate: Option<f64>,
    pub method: Option<String>,
    pub reference: Option<String>,
    pub received_on: Option<chrono::NaiveDate>,
    pub note: Option<String>,
}

pub async fn add_payment(state: &SharedState, who: &PlatformStaff, id: Uuid, i: PaymentInput) -> AppResult<Value> {
    who.require_owner()?;
    if !(1..=36).contains(&i.months) {
        return Err(AppError::Validation("Months must be between 1 and 36.".into()));
    }
    if !i.amount.is_finite() || i.amount <= 0.0 || i.amount > 100_000_000.0 {
        return Err(AppError::Validation("Enter the amount received.".into()));
    }
    let currency = i.currency.as_deref().unwrap_or("USD").trim().to_uppercase();
    if currency.len() < 3 || currency.len() > 5 || !currency.chars().all(|c| c.is_ascii_alphabetic()) {
        return Err(AppError::Validation("Currency must be a code such as USD or ZWG.".into()));
    }
    // rate = units of the currency per 1 USD, so dollars need none
    let rate = if currency == "USD" {
        1.0
    } else {
        match i.rate {
            Some(r) if r.is_finite() && r > 0.0 => r,
            _ => return Err(AppError::Validation(format!("Enter the rate: how many {currency} make 1 USD."))),
        }
    };
    let usd = (i.amount / rate * 100.0).round() / 100.0;
    if usd <= 0.0 {
        return Err(AppError::Validation("That amount is under one cent in USD.".into()));
    }
    let method = opt_text("Method", i.method, 40)?;
    let reference = opt_text("Reference", i.reference, 80)?;
    let note = opt_text("Note", i.note, 300)?;
    repo::billing_detail(&state.db, id).await?.ok_or(FocError::NotFound)?;
    let p = repo::NewPayment {
        foc_id: id, months: i.months, currency: &currency, amount_local: i.amount, rate,
        method: method.as_deref(), reference: reference.as_deref(), received_on: i.received_on, note: note.as_deref(), recorded_by: &who.email,
    };
    let r = repo::add_payment(&state.db, &p).await?;
    repo::audit(&state.db, who, "billing.payment", "church", &id.to_string(), json!({ "payment_id": r["id"], "months": i.months, "amount_usd": r["amount_usd"], "currency": currency })).await?;
    Ok(r)
}

pub async fn void_payment(state: &SharedState, who: &PlatformStaff, payment: Uuid, reason: String) -> AppResult<()> {
    who.require_owner()?;
    let reason = text("Reason", &reason, 300)?;
    let foc = repo::void_payment(&state.db, payment, &reason).await?.ok_or(FocError::NotFound)?;
    repo::audit(&state.db, who, "billing.void", "church", &foc.to_string(), json!({ "payment_id": payment, "reason": reason })).await?;
    Ok(())
}

/// A church's records as a ZIP of spreadsheets. Owners only, and always written to the audit trail.
pub async fn export_church(state: &SharedState, who: &PlatformStaff, id: Uuid) -> AppResult<(String, Vec<u8>)> {
    who.require_owner()?;
    let (name, bytes, counts) = crate::services::export_service::church_export(&state.db, id).await?;
    let rows: serde_json::Map<String, Value> = counts.into_iter().map(|(f, n)| (f, json!(n))).collect();
    repo::audit(&state.db, who, "church.export", "church", &id.to_string(), json!({ "file": name, "bytes": bytes.len(), "rows": rows })).await?;
    Ok((name, bytes))
}
