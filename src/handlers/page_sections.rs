use axum::{extract::{Path, State}, http::StatusCode, Json};
use mongodb::bson::{self, doc, oid::ObjectId};
use serde::{Deserialize, Serialize};
use crate::{errors::{AppError, AppResult}, middleware::AppState};

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Section {
    page: String,
    title: String,
    body: String,
    #[serde(default)]
    order: i32,
}

impl Section {
    fn document(&self) -> AppResult<bson::Document> {
        if !self.page.starts_with('/') || self.title.trim().is_empty() {
            return Err(AppError::Validation("Choose a page and enter a heading.".into()));
        }
        bson::to_document(self).map_err(db_error)
    }
}

fn db_error(error: impl std::fmt::Display) -> AppError { AppError::Internal(error.to_string()) }
fn id_filter(id: &str) -> AppResult<bson::Document> {
    let oid = ObjectId::parse_str(id).map_err(|_| AppError::NotFound("Invalid section ID.".into()))?;
    Ok(doc! { "_id": oid })
}

pub async fn list(State(state): State<AppState>) -> AppResult<Json<Vec<serde_json::Value>>> {
    let options = mongodb::options::FindOptions::builder().sort(doc! { "order": 1, "_id": 1 }).build();
    let mut cursor = state.db.page_sections.find(None, options).await.map_err(db_error)?;
    let mut sections = Vec::new();
    while cursor.advance().await.map_err(db_error)? {
        let doc: bson::Document = cursor.deserialize_current().map_err(db_error)?;
        let id = doc.get_object_id("_id").map_err(db_error)?;
        let section: Section = bson::from_document(doc).map_err(db_error)?;
        let mut value = serde_json::to_value(section).map_err(db_error)?;
        value["id"] = id.to_hex().into();
        sections.push(value);
    }
    Ok(Json(sections))
}

pub async fn create(State(state): State<AppState>, Json(input): Json<Section>) -> AppResult<StatusCode> {
    state.db.page_sections.insert_one(input.document()?, None).await.map_err(db_error)?;
    Ok(StatusCode::CREATED)
}

pub async fn update(State(state): State<AppState>, Path(id): Path<String>, Json(input): Json<Section>) -> AppResult<StatusCode> {
    let result = state.db.page_sections.update_one(id_filter(&id)?, doc! { "$set": input.document()? }, None).await.map_err(db_error)?;
    if result.matched_count == 0 { return Err(AppError::NotFound("Section not found.".into())); }
    Ok(StatusCode::NO_CONTENT)
}

pub async fn remove(State(state): State<AppState>, Path(id): Path<String>) -> AppResult<StatusCode> {
    let result = state.db.page_sections.delete_one(id_filter(&id)?, None).await.map_err(db_error)?;
    if result.deleted_count == 0 { return Err(AppError::NotFound("Section not found.".into())); }
    Ok(StatusCode::NO_CONTENT)
}
