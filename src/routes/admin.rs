use axum::extract::DefaultBodyLimit;
use axum::middleware;
use axum::routing::{delete, get, post, put};
use axum::Router;

use crate::handlers::{admin_handler, upload_handler};
use crate::middleware::auth::require_admin;
use crate::middleware::AppState;

pub fn routes(state: AppState) -> Router {
    Router::new()
        .route("/admin/page-sections", post(crate::handlers::page_sections::create))
        .route("/admin/page-sections/{id}", put(crate::handlers::page_sections::update).delete(crate::handlers::page_sections::remove))
        .route("/admin/merchandise/{slot}", put(crate::handlers::merchandise::save).delete(crate::handlers::merchandise::remove))
        // Axum's default multipart body limit is 2 MiB; uploads themselves are
        // validated to 5 MiB by UploadService.
        .route(
            "/admin/uploads",
            post(upload_handler::upload_file).layer(DefaultBodyLimit::max(6 * 1024 * 1024)),
        )
        .route(
            "/admin/fest",
            put(admin_handler::admin_fest).delete(admin_handler::admin_fest_delete),
        )
        .route(
            "/admin/payment-info",
            put(admin_handler::admin_payment_info).delete(admin_handler::admin_payment_delete),
        )
        .route("/admin/events", post(admin_handler::admin_event_create))
        .route(
            "/admin/events/{id}",
            put(admin_handler::admin_event_update).delete(admin_handler::admin_event_delete),
        )
        .route("/admin/workshops", post(admin_handler::admin_workshop_create))
        .route(
            "/admin/workshops/{id}",
            put(admin_handler::admin_workshop_update).delete(admin_handler::admin_workshop_delete),
        )
        .route("/admin/team", post(admin_handler::admin_team_create))
        .route(
            "/admin/team/{id}",
            put(admin_handler::admin_team_update).delete(admin_handler::admin_team_delete),
        )
        .route("/admin/sponsors", post(admin_handler::admin_sponsor_create))
        .route(
            "/admin/sponsors/{id}",
            put(admin_handler::admin_sponsor_update).delete(admin_handler::admin_sponsor_delete),
        )
        .route("/admin/gallery", post(admin_handler::admin_photo_create))
        .route(
            "/admin/gallery/{id}",
            put(admin_handler::admin_photo_update).delete(admin_handler::admin_photo_delete),
        )
        .route("/admin/mess-options", post(admin_handler::admin_mess_option_create))
        .route(
            "/admin/mess-options/{id}",
            put(admin_handler::admin_mess_option_update).delete(admin_handler::admin_mess_option_delete),
        )
        .route("/admin/registrations", get(admin_handler::admin_registrations))
        .route("/admin/registrations", post(admin_handler::admin_create_registrations))
        .route(
            "/admin/registrations/{id}/{action}",
            post(admin_handler::admin_decide_registration),
        )
        .route(
            "/admin/registrations/{id}/verify",
            get(admin_handler::admin_verify_registration),
        )
        .route("/admin/mess/registrations", get(admin_handler::admin_mess_registrations))
        .route(
            "/admin/mess/registrations/{id}/{action}",
            post(admin_handler::admin_decide_registration),
        )
        .route(
            "/admin/registrations/export.csv",
            get(admin_handler::admin_export_csv),
        )
        .route("/admin/admins", get(admin_handler::admin_admins_list).post(admin_handler::admin_add_admin))
        .route("/admin/admins/{email}", delete(admin_handler::admin_remove_admin))
        .route("/admin/qrs", get(admin_handler::admin_list_qrs).post(admin_handler::admin_add_qr))
        .route("/admin/qrs/{id}", delete(admin_handler::admin_remove_qr))
        .route("/admin/notices", get(admin_handler::admin_list_notices).post(admin_handler::admin_add_notice))
        .route("/admin/notices/{id}", delete(admin_handler::admin_remove_notice).put(admin_handler::admin_update_notice))
        .route_layer(middleware::from_fn_with_state(state.clone(), require_admin))
        .with_state(state)
}
