use axum::extract::{Path, State};
use axum::response::Json;
use mongodb::bson::doc;
use serde_json::{json, Value};

use crate::database::{find_all, now};
use crate::errors::AppResult;
use crate::middleware::AppState;
use crate::models::iso;
use crate::services::public_service::PublicService;

pub async fn get_fest(State(state): State<AppState>) -> AppResult<Json<Value>> {
    Ok(Json(serde_json::to_value(PublicService::new(state.db).get_fest().await?)?))
}

pub async fn get_events(State(state): State<AppState>) -> AppResult<Json<Value>> {
    Ok(Json(serde_json::to_value(PublicService::new(state.db).get_events().await?)?))
}

pub async fn get_event(
    Path(id): Path<String>,
    State(state): State<AppState>,
) -> AppResult<Json<Value>> {
    Ok(Json(serde_json::to_value(PublicService::new(state.db).get_event(&id).await?)?))
}

pub async fn get_workshops(State(state): State<AppState>) -> AppResult<Json<Value>> {
    Ok(Json(serde_json::to_value(PublicService::new(state.db).get_workshops("workshop").await?)?))
}

pub async fn get_team(State(state): State<AppState>) -> AppResult<Json<Value>> {
    Ok(Json(serde_json::to_value(PublicService::new(state.db).get_team().await?)?))
}

pub async fn get_sponsors(State(state): State<AppState>) -> AppResult<Json<Value>> {
    Ok(Json(serde_json::to_value(PublicService::new(state.db).get_sponsors().await?)?))
}

pub async fn get_gallery(State(state): State<AppState>) -> AppResult<Json<Value>> {
    Ok(Json(serde_json::to_value(PublicService::new(state.db).get_gallery().await?)?))
}

pub async fn get_mess_options(State(state): State<AppState>) -> AppResult<Json<Value>> {
    Ok(Json(serde_json::to_value(PublicService::new(state.db).get_mess_options().await?)?))
}

pub async fn get_payment_info(State(state): State<AppState>) -> AppResult<Json<Value>> {
    Ok(Json(serde_json::to_value(PublicService::new(state.db).get_payment_info().await?)?))
}

pub async fn get_notices(State(state): State<AppState>) -> AppResult<Json<Value>> {
    let current = doc! {
        "active": true,
        "$or": [
            { "expires_at": null },
            { "expires_at": { "$gt": now() } }
        ]
    };
    let mut notices = Vec::new();
    for d in find_all(&state.db.notices, current, None).await? {
        notices.push(json!({
            "id": d.get_object_id("_id").ok().map(|v| v.to_hex()).unwrap_or_default(),
            "title": d.get_str("title").unwrap_or(""),
            "message": d.get_str("message").unwrap_or(""),
            "link": d.get_str("link").unwrap_or(""),
            "priority": d.get_i32("priority").unwrap_or(d.get_i64("priority").unwrap_or(0) as i32),
            "createdAt": d.get_datetime("created_at").ok().copied().map(iso).unwrap_or_default(),
        }));
    }
    notices.sort_by(|a, b| {
        let pa = a.get("priority").and_then(|v| v.as_i64()).unwrap_or(0);
        let pb = b.get("priority").and_then(|v| v.as_i64()).unwrap_or(0);
        pb.cmp(&pa).then_with(|| b.get("createdAt").and_then(|v| v.as_str()).cmp(&a.get("createdAt").and_then(|v| v.as_str())))
    });
    Ok(Json(json!({ "notices": notices })))
}
