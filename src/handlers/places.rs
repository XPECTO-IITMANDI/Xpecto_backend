//! Campus places (buildings, halls, gates) shown on the map. Events, workshops, pronites and
//! messes are matched to a place by their venue or name against the place's name and aliases.

use axum::{extract::{Path, State}, http::StatusCode, Json};
use mongodb::bson::{self, doc, oid::ObjectId};
use serde::{Deserialize, Serialize};

use crate::{errors::{AppError, AppResult}, middleware::AppState};

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Place {
    name: String,
    #[serde(default)]
    category: String,
    #[serde(default)]
    description: String,
    lat: f64,
    lng: f64,
    /// Other names the venue may be written as, e.g. "LT1", "Lecture Theatre 1".
    #[serde(default)]
    aliases: Vec<String>,
}

impl Place {
    fn document(mut self) -> AppResult<bson::Document> {
        self.name = self.name.trim().to_string();
        if self.name.is_empty() {
            return Err(AppError::Validation("Enter the place's name.".into()));
        }
        if !(-90.0..=90.0).contains(&self.lat) || !(-180.0..=180.0).contains(&self.lng) {
            return Err(AppError::Validation("Pick the place's location on the map.".into()));
        }
        self.aliases = self.aliases.iter().map(|a| a.trim().to_string()).filter(|a| !a.is_empty()).collect();
        bson::to_document(&self).map_err(db_error)
    }
}

fn db_error(error: impl std::fmt::Display) -> AppError { AppError::Internal(error.to_string()) }

fn id_filter(id: &str) -> AppResult<bson::Document> {
    let oid = ObjectId::parse_str(id).map_err(|_| AppError::NotFound("Invalid place ID.".into()))?;
    Ok(doc! { "_id": oid })
}

pub async fn list(State(state): State<AppState>) -> AppResult<Json<serde_json::Value>> {
    let options = mongodb::options::FindOptions::builder().sort(doc! { "name": 1 }).build();
    let mut cursor = state.db.places.find(None, options).await.map_err(db_error)?;
    let mut places = Vec::new();
    while cursor.advance().await.map_err(db_error)? {
        let doc: bson::Document = cursor.deserialize_current().map_err(db_error)?;
        let id = doc.get_object_id("_id").map_err(db_error)?;
        let place: Place = bson::from_document(doc).map_err(db_error)?;
        let mut value = serde_json::to_value(place).map_err(db_error)?;
        value["id"] = id.to_hex().into();
        places.push(value);
    }
    Ok(Json(serde_json::json!({ "places": places })))
}

pub async fn create(State(state): State<AppState>, Json(input): Json<Place>) -> AppResult<StatusCode> {
    state.db.places.insert_one(input.document()?, None).await.map_err(db_error)?;
    Ok(StatusCode::CREATED)
}

pub async fn update(State(state): State<AppState>, Path(id): Path<String>, Json(input): Json<Place>) -> AppResult<StatusCode> {
    let result = state.db.places.update_one(id_filter(&id)?, doc! { "$set": input.document()? }, None).await.map_err(db_error)?;
    if result.matched_count == 0 { return Err(AppError::NotFound("Place not found.".into())); }
    Ok(StatusCode::NO_CONTENT)
}

pub async fn remove(State(state): State<AppState>, Path(id): Path<String>) -> AppResult<StatusCode> {
    let result = state.db.places.delete_one(id_filter(&id)?, None).await.map_err(db_error)?;
    if result.deleted_count == 0 { return Err(AppError::NotFound("Place not found.".into())); }
    Ok(StatusCode::NO_CONTENT)
}
