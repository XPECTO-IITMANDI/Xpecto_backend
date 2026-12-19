use axum::extract::{Path, State};
use axum::Json;
use serde_json::{json, Value};

use crate::errors::AppResult;
use crate::handlers::parse;
use crate::middleware::AppState;
use crate::services::public_service::PublicService;

pub async fn create_ambassador(State(state): State<AppState>, Json(body): Json<Value>) -> AppResult<Json<Value>> {
    let ambassador = PublicService::new(state.db).create_ambassador(parse(body)?).await?;
    Ok(Json(json!({ "ambassador": ambassador })))
}

// The two handlers below are behind `require_admin` (see routes/ambassador.rs).

pub async fn list_ambassadors(State(state): State<AppState>) -> AppResult<Json<Value>> {
    let ambassadors = PublicService::new(state.db).list_ambassadors().await?;
    Ok(Json(json!({ "ambassadors": ambassadors })))
}

pub async fn decide_ambassador(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let status = body.get("status").and_then(Value::as_str).unwrap_or("approved");
    let ambassador = PublicService::new(state.db).update_ambassador_status(&id, status).await?;
    Ok(Json(json!({ "ambassador": ambassador })))
}
