use axum::{Router, middleware::from_fn, routing::{delete, get, post, put}};

use crate::{handlers::asset as h, middleware::authorization::require_perm, state::SharedState};

/// Assets are never deleted: they are disposed with a reason (there is deliberately no DELETE route for an asset).
pub fn routes() -> Router<SharedState> {
    Router::new()
        .route("/assets", get(h::list).post(h::create))
        .route("/assets/summary", get(h::summary))
        .route("/assets/{id}", get(h::get).patch(h::update))
        .route("/assets/{id}/dispose", post(h::dispose))
        .route("/assets/{id}/reinstate", post(h::reinstate))
        .route("/assets/{id}/photo/file", put(h::photo_file))
        .route("/assets/{id}/photo", delete(h::photo_delete))
        .route_layer(from_fn(|req, next| require_perm(&["assets"], req, next)))
}
