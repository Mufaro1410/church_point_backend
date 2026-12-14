use axum::{Extension, Json, extract::State, http::StatusCode};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{ApiResponse, extract::{ApiJson, ApiPath, ApiQuery}};
use crate::{errors::AppResult, middleware::platform::PlatformStaff, services::console_service as svc, state::SharedState};

type Out<T> = AppResult<Json<ApiResponse<T>>>;

fn ok<T: serde::Serialize>(v: T) -> Out<T> {
    Ok(Json(ApiResponse::ok(v)))
}

pub async fn me(Extension(w): Extension<PlatformStaff>) -> Out<Value> {
    ok(json!({ "user_id": w.user_id, "email": w.email, "role": w.role }))
}

pub async fn overview(State(s): State<SharedState>) -> Out<Value> {
    ok(svc::overview(&s).await?)
}

#[derive(Deserialize)]
pub struct FocQuery {
    pub status: Option<String>,
    pub q: Option<String>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

pub async fn list_focs(State(s): State<SharedState>, ApiQuery(f): ApiQuery<FocQuery>) -> Out<Vec<Value>> {
    ok(svc::list_focs(&s, f.status, f.q, f.limit, f.offset).await?)
}

pub async fn foc_detail(State(s): State<SharedState>, ApiPath(id): ApiPath<Uuid>) -> Out<Value> {
    ok(svc::foc_detail(&s, id).await?)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StatusBody {
    pub status: String,
    pub note: Option<String>,
    /// For a suspension: "nonpayment" or "other".
    pub reason: Option<String>,
}

pub async fn set_status(State(s): State<SharedState>, Extension(w): Extension<PlatformStaff>, ApiPath(id): ApiPath<Uuid>, ApiJson(b): ApiJson<StatusBody>) -> Out<Value> {
    ok(svc::set_status(&s, &w, id, b.status, b.note, b.reason).await?)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GroupBody {
    pub church_id: Uuid,
    pub province_id: Option<Uuid>,
}

pub async fn set_group(State(s): State<SharedState>, Extension(w): Extension<PlatformStaff>, ApiPath(id): ApiPath<Uuid>, ApiJson(b): ApiJson<GroupBody>) -> Out<Value> {
    ok(svc::set_group(&s, &w, id, b.church_id, b.province_id).await?)
}

pub async fn list_groups(State(s): State<SharedState>) -> Out<Vec<Value>> {
    ok(svc::list_groups(&s).await?)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NameBody {
    pub name: String,
}

pub async fn create_group(State(s): State<SharedState>, Extension(w): Extension<PlatformStaff>, ApiJson(b): ApiJson<NameBody>) -> Out<Value> {
    ok(svc::create_group(&s, &w, b.name).await?)
}

pub async fn create_province(State(s): State<SharedState>, Extension(w): Extension<PlatformStaff>, ApiPath(id): ApiPath<Uuid>, ApiJson(b): ApiJson<NameBody>) -> Out<Value> {
    ok(svc::create_province(&s, &w, id, b.name).await?)
}

#[derive(Deserialize)]
pub struct PeopleQuery {
    pub q: String,
}

pub async fn find_people(State(s): State<SharedState>, ApiQuery(q): ApiQuery<PeopleQuery>) -> Out<Vec<Value>> {
    ok(svc::find_people(&s, q.q).await?)
}

pub async fn resend_confirmation(State(s): State<SharedState>, Extension(w): Extension<PlatformStaff>, ApiPath(id): ApiPath<Uuid>) -> AppResult<StatusCode> {
    svc::send_email(&s, &w, id, false).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn send_reset(State(s): State<SharedState>, Extension(w): Extension<PlatformStaff>, ApiPath(id): ApiPath<Uuid>) -> AppResult<StatusCode> {
    svc::send_email(&s, &w, id, true).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct Page {
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

pub async fn list_audit(State(s): State<SharedState>, ApiQuery(p): ApiQuery<Page>) -> Out<Vec<Value>> {
    ok(svc::list_audit(&s, p.limit, p.offset).await?)
}

pub async fn list_staff(State(s): State<SharedState>, Extension(w): Extension<PlatformStaff>) -> Out<Vec<Value>> {
    ok(svc::list_staff(&s, &w).await?)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AddStaff {
    pub email: String,
    pub name: Option<String>,
    pub role: String,
}

pub async fn add_staff(State(s): State<SharedState>, Extension(w): Extension<PlatformStaff>, ApiJson(b): ApiJson<AddStaff>) -> Out<Value> {
    ok(svc::add_staff(&s, &w, b.email, b.name, b.role).await?)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateStaff {
    pub role: Option<String>,
    pub active: Option<bool>,
}

pub async fn update_staff(State(s): State<SharedState>, Extension(w): Extension<PlatformStaff>, ApiPath(id): ApiPath<Uuid>, ApiJson(b): ApiJson<UpdateStaff>) -> AppResult<StatusCode> {
    svc::update_staff(&s, &w, id, b.role, b.active).await?;
    Ok(StatusCode::NO_CONTENT)
}

// ---- billing ----

#[derive(Deserialize)]
pub struct BillingQuery {
    pub state: Option<String>,
    pub q: Option<String>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

pub async fn list_billing(State(s): State<SharedState>, ApiQuery(f): ApiQuery<BillingQuery>) -> Out<Vec<Value>> {
    ok(svc::list_billing(&s, f.state, f.q, f.limit, f.offset).await?)
}

pub async fn billing_detail(State(s): State<SharedState>, ApiPath(id): ApiPath<Uuid>) -> Out<Value> {
    ok(svc::billing_detail(&s, id).await?)
}

#[derive(Deserialize)]
pub struct BillingBody {
    pub price_usd: f64,
    pub trial_ends_on: Option<chrono::NaiveDate>,
    pub notes: Option<String>,
}

pub async fn set_billing(State(s): State<SharedState>, Extension(w): Extension<PlatformStaff>, ApiPath(id): ApiPath<Uuid>, ApiJson(b): ApiJson<BillingBody>) -> Out<Value> {
    ok(svc::set_billing(&s, &w, id, b.price_usd, b.trial_ends_on, b.notes).await?)
}

#[derive(Deserialize)]
pub struct PaymentBody {
    pub months: i32,
    pub currency: Option<String>,
    pub amount: f64,
    pub rate: Option<f64>,
    pub method: Option<String>,
    pub reference: Option<String>,
    pub received_on: Option<chrono::NaiveDate>,
    pub note: Option<String>,
}

pub async fn add_payment(State(s): State<SharedState>, Extension(w): Extension<PlatformStaff>, ApiPath(id): ApiPath<Uuid>, ApiJson(b): ApiJson<PaymentBody>) -> Out<Value> {
    let i = svc::PaymentInput { months: b.months, currency: b.currency, amount: b.amount, rate: b.rate, method: b.method, reference: b.reference, received_on: b.received_on, note: b.note };
    ok(svc::add_payment(&s, &w, id, i).await?)
}

#[derive(Deserialize)]
pub struct VoidBody {
    pub reason: String,
}

pub async fn void_payment(State(s): State<SharedState>, Extension(w): Extension<PlatformStaff>, ApiPath(id): ApiPath<Uuid>, ApiJson(b): ApiJson<VoidBody>) -> AppResult<StatusCode> {
    svc::void_payment(&s, &w, id, b.reason).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn export_church(State(s): State<SharedState>, Extension(w): Extension<PlatformStaff>, ApiPath(id): ApiPath<Uuid>) -> AppResult<axum::response::Response> {
    use axum::{http::header, response::IntoResponse};
    let (name, bytes) = svc::export_church(&s, &w, id).await?;
    Ok((
        [(header::CONTENT_TYPE, "application/zip".to_string()),
         (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{name}\"")),
         (header::CACHE_CONTROL, "no-store".to_string())],
        bytes,
    ).into_response())
}
