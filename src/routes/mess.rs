use axum::extract::DefaultBodyLimit;
use axum::middleware;
use axum::routing::{get, post};
use axum::Router;

use crate::handlers::registration_handler;
use crate::middleware::auth::require_auth;
use crate::middleware::AppState;
use crate::middleware::rate_limit::public_write_limiter;

pub fn routes(state: AppState) -> Router {
    Router::new()
        .route(
            "/mess/registrations",
            post(registration_handler::create_mess_registration)
                .layer(DefaultBodyLimit::max(6 * 1024 * 1024))
                .route_layer(middleware::from_fn(public_write_limiter)),
        )
        .route("/mess/registrations/me", get(registration_handler::my_mess_registrations))
        .route_layer(middleware::from_fn_with_state(state.clone(), require_auth))
        .with_state(state)
}
