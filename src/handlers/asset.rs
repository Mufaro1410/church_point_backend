use axum::{Extension, Json, extract::State, http::StatusCode};
use serde_json::Value;
use uuid::Uuid;

use super::{ApiResponse, extract::{ApiJson, ApiPath, ApiQuery}};
use crate::{
    errors::AppResult,
    middleware::authentication::AuthUser,
    models::asset::{AssetQuery, CreateAsset, DisposeAsset, ReinstateAsset, UpdateAsset},
    services::asset_service as svc,
    state::SharedState,
};

type St = State<SharedState>;
type Me = Extension<AuthUser>;
type Reply<T> = Json<ApiResponse<T>>;

pub async fn list(State(s): St, Extension(a): Me, ApiQuery(q): ApiQuery<AssetQuery>) -> AppResult<Reply<Vec<Value>>> {
    Ok(Json(ApiResponse::ok(svc::list(&s, &a, q).await?)))
}
pub async fn summary(State(s): St, Extension(a): Me) -> AppResult<Reply<Value>> {
    Ok(Json(ApiResponse::ok(svc::summary(&s, &a).await?)))
}
pub async fn get(State(s): St, Extension(a): Me, ApiPath(id): ApiPath<Uuid>) -> AppResult<Reply<Value>> {
    Ok(Json(ApiResponse::ok(svc::get(&s, &a, id).await?)))
}
pub async fn create(State(s): St, Extension(a): Me, ApiJson(b): ApiJson<CreateAsset>) -> AppResult<(StatusCode, Reply<Value>)> {
    Ok((StatusCode::CREATED, Json(ApiResponse::ok(svc::create(&s, &a, b).await?))))
}
pub async fn update(State(s): St, Extension(a): Me, ApiPath(id): ApiPath<Uuid>, ApiJson(b): ApiJson<UpdateAsset>) -> AppResult<Reply<Value>> {
    Ok(Json(ApiResponse::ok(svc::update(&s, &a, id, b).await?)))
}
pub async fn dispose(State(s): St, Extension(a): Me, ApiPath(id): ApiPath<Uuid>, ApiJson(b): ApiJson<DisposeAsset>) -> AppResult<Reply<Value>> {
    Ok(Json(ApiResponse::ok(svc::dispose(&s, &a, id, b.reason, b.disposed_on).await?)))
}
pub async fn reinstate(State(s): St, Extension(a): Me, ApiPath(id): ApiPath<Uuid>, ApiJson(b): ApiJson<ReinstateAsset>) -> AppResult<Reply<Value>> {
    Ok(Json(ApiResponse::ok(svc::reinstate(&s, &a, id, b.reason).await?)))
}
/// Raw JPEG bytes in; the asset with its new photo out.
pub async fn photo_file(State(s): St, Extension(a): Me, ApiPath(id): ApiPath<Uuid>, body: axum::body::Bytes) -> AppResult<Reply<Value>> {
    Ok(Json(ApiResponse::ok(svc::photo_file(&s, &a, id, body.to_vec()).await?)))
}
pub async fn photo_delete(State(s): St, Extension(a): Me, ApiPath(id): ApiPath<Uuid>) -> AppResult<Reply<Value>> {
    Ok(Json(ApiResponse::ok(svc::photo_delete(&s, &a, id).await?)))
}
