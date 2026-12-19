use axum::{extract::{Path, State}, http::StatusCode, Json};
use mongodb::{bson::doc, options::UpdateOptions};
use serde::{Deserialize, Serialize};
use crate::{database::find_all, errors::AppError, middleware::AppState};

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    name: String,
    image_url: String,
    description: String,
}

fn check_slot(slot: &str) -> Result<(), AppError> {
    if slot.is_empty() || slot.len() > 80 || !slot.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_') {
        return Err(AppError::Validation("Invalid merchandise ID.".into()));
    }
    Ok(())
}

pub async fn list(State(state): State<AppState>) -> Result<Json<std::collections::BTreeMap<String, Item>>, AppError> {
    let mut items = std::collections::BTreeMap::new();
    for record in find_all(&state.db.merchandise, doc! {}, None).await? {
        let slot = record.get_str("_id")?.to_owned();
        items.insert(slot, mongodb::bson::from_document(record)?);
    }
    Ok(Json(items))
}

pub async fn save(State(state): State<AppState>, Path(slot): Path<String>, Json(item): Json<Item>) -> Result<StatusCode, AppError> {
    check_slot(&slot)?;
    if item.name.trim().is_empty() {
        return Err(AppError::Validation("Enter a merchandise name.".into()));
    }
    let fields = doc! { "name": item.name.trim(), "description": item.description.trim(), "imageUrl": item.image_url.trim() };
    let options = UpdateOptions::builder().upsert(true).build();
    state.db.merchandise.update_one(doc! {"_id": slot}, doc! {"$set": fields}, options).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn remove(State(state): State<AppState>, Path(slot): Path<String>) -> Result<StatusCode, AppError> {
    check_slot(&slot)?;
    state.db.merchandise.delete_one(doc! {"_id": slot}, None).await?;
    Ok(StatusCode::NO_CONTENT)
}
