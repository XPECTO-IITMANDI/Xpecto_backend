use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::errors::{AppError, AppResult};

pub mod admin_handler;
pub mod ambassador_handler;
pub mod auth_handler;
pub mod pass_handler;
pub mod pronite_handler;
pub mod public_handler;
pub mod registration_handler;
pub mod upload_handler;
pub mod merchandise;
pub mod page_sections;
pub mod places;

/// Reads a JSON body into its input type; a missing or wrong field is a validation error.
fn parse<T: DeserializeOwned>(body: Value) -> AppResult<T> {
    serde_json::from_value(body).map_err(|e| AppError::Validation(e.to_string()))
}
