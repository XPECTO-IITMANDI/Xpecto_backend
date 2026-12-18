//! Pronites (headline shows). They are stored like workshops: a session with a fee and limited
//! passes. The admin routes are behind `require_admin`.

use axum::extract::{Path, State};
use axum::Json;
use serde_json::{json, Value};

use crate::errors::AppResult;
use crate::middleware::AppState;
use crate::models::workshop::{Workshop, WorkshopInput};
use crate::services::public_service::PublicService;

const KIND: &str = "pronite";

pub async fn list(State(state): State<AppState>) -> AppResult<Json<Vec<Workshop>>> {
    Ok(Json(PublicService::new(state.db).get_workshops(KIND).await?))
}

pub async fn create(State(state): State<AppState>, Json(input): Json<WorkshopInput>) -> AppResult<Json<Workshop>> {
    Ok(Json(PublicService::new(state.db).create_workshop(KIND, input).await?))
}

pub async fn update(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(input): Json<WorkshopInput>,
) -> AppResult<Json<Workshop>> {
    Ok(Json(PublicService::new(state.db).update_workshop(KIND, &id, input).await?))
}

pub async fn remove(State(state): State<AppState>, Path(id): Path<String>) -> AppResult<Json<Value>> {
    PublicService::new(state.db).delete_workshop(KIND, &id).await?;
    Ok(Json(json!({ "ok": true })))
}
