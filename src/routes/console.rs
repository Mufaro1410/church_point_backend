use axum::{Router, routing::{get, post, put}};

use crate::{handlers::console as h, state::SharedState};

/// Platform staff only (see `middleware::platform`). Owner-only actions are checked in the service.
pub fn routes() -> Router<SharedState> {
    Router::new()
        .route("/console/me", get(h::me))
        .route("/console/overview", get(h::overview))
        .route("/console/focs", get(h::list_focs))
        .route("/console/focs/{id}", get(h::foc_detail))
        .route("/console/focs/{id}/status", put(h::set_status))
        .route("/console/focs/{id}/export", get(h::export_church))
        .route("/console/focs/{id}/group", put(h::set_group))
        .route("/console/groups", get(h::list_groups).post(h::create_group))
        .route("/console/groups/{id}/provinces", post(h::create_province))
        .route("/console/people", get(h::find_people))
        .route("/console/people/{user_id}/resend-confirmation", post(h::resend_confirmation))
        .route("/console/people/{user_id}/send-reset", post(h::send_reset))
        .route("/console/audit", get(h::list_audit))
        .route("/console/staff", get(h::list_staff).post(h::add_staff))
        .route("/console/staff/{user_id}", put(h::update_staff))
        .route("/console/billing", get(h::list_billing))
        .route("/console/focs/{id}/billing", get(h::billing_detail).put(h::set_billing))
        .route("/console/focs/{id}/payments", post(h::add_payment))
        .route("/console/payments/{id}/void", post(h::void_payment))
}
