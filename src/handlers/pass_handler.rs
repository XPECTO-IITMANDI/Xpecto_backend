use axum::extract::{Extension, Path, Query, State};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::config::Config;
use crate::database::oid_from_hex;
use crate::errors::{AppError, AppResult};
use crate::middleware::auth::CurrentUser;
use crate::middleware::AppState;
use crate::services::pass_service::PassService;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckInInput {
    registration_id: String,
    meal: Option<String>,
}

#[derive(Deserialize)]
pub struct StationQuery {
    kind: String,
    #[serde(default)]
    target: String,
    meal: Option<String>,
}

#[derive(Deserialize)]
pub struct ScanInput {
    code: String,
}

/// The QR organisers print, with the latest check-ins.
pub async fn station(State(state): State<AppState>, Query(q): Query<StationQuery>) -> AppResult<Json<Value>> {
    let secret = Config::from_env()?.jwt_secret;
    Ok(Json(PassService::new(state.db).station(&q.kind, &q.target, q.meal.as_deref(), &secret).await?))
}

/// A signed-in participant scanned an organiser's QR.
pub async fn scan(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    Json(input): Json<ScanInput>,
) -> AppResult<Json<Value>> {
    let user_id = oid_from_hex(&user.id).map_err(|e| AppError::Internal(e.to_string()))?;
    let secret = Config::from_env()?.jwt_secret;
    Ok(Json(PassService::new(state.db).scan(&user_id, &input.code, &secret).await?))
}

pub async fn my_check_ins(State(state): State<AppState>, Extension(user): Extension<CurrentUser>) -> AppResult<Json<Value>> {
    let user_id = oid_from_hex(&user.id).map_err(|e| AppError::Internal(e.to_string()))?;
    Ok(Json(PassService::new(state.db).my_check_ins(&user_id).await?))
}

pub async fn verify(State(state): State<AppState>, Path(code): Path<String>) -> AppResult<Json<Value>> {
    Ok(Json(PassService::new(state.db).verify(&code).await?))
}

pub async fn check_in(
    State(state): State<AppState>,
    Extension(staff): Extension<CurrentUser>,
    Json(input): Json<CheckInInput>,
) -> AppResult<Json<Value>> {
    let result = PassService::new(state.db)
        .check_in(&input.registration_id, input.meal.as_deref(), &staff.email)
        .await?;
    Ok(Json(result))
}

pub async fn undo_check_in(State(state): State<AppState>, Path(id): Path<String>) -> AppResult<Json<Value>> {
    PassService::new(state.db).undo_check_in(&id).await?;
    Ok(Json(json!({ "ok": true })))
}
