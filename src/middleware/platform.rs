use axum::{
    extract::{Request, State},
    http::header::AUTHORIZATION,
    middleware::Next,
    response::Response,
};
use uuid::Uuid;

use crate::{
    errors::{AppError, AuthError},
    repositories::console_repository,
    state::SharedState,
    utils::jwt,
};

/// A signed-in person who runs Church Point itself (not a church member).
#[derive(Debug, Clone)]
pub struct PlatformStaff {
    pub user_id: Uuid,
    pub email: String,
    pub role: String,
}

impl PlatformStaff {
    pub fn is_owner(&self) -> bool {
        self.role == "owner"
    }

    /// Changes that affect churches are for owners only.
    pub fn require_owner(&self) -> Result<(), AuthError> {
        if self.is_owner() { Ok(()) } else { Err(AuthError::Forbidden) }
    }
}

pub async fn authenticate_staff(State(state): State<SharedState>, mut req: Request, next: Next) -> Result<Response, AppError> {
    let token = req
        .headers()
        .get(AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .ok_or(AuthError::MissingToken)?;
    let claims = jwt::verify_supabase_token(token, &state.settings.supabase_jwt_secret)?;
    // Looked up on every request, so removing someone takes effect at once.
    let staff = console_repository::find_staff(&state.db, claims.sub).await?.ok_or(AuthError::Forbidden)?;
    req.extensions_mut().insert(staff);
    Ok(next.run(req).await)
}
