use bson::oid::ObjectId;
use serde::{Deserialize, Serialize};
use crate::models::serialize_oid;

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Photo {
    #[serde(rename(serialize = "id", deserialize = "_id"), serialize_with = "serialize_oid")]
    pub id: Option<ObjectId>,
    pub caption: String,
    pub image_url: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PhotoInput {
    pub caption: String,
    pub image_url: String,
}

impl PhotoInput {
    pub fn document(self) -> crate::errors::AppResult<bson::Document> {
        if self.image_url.trim().is_empty() {
            return Err(crate::errors::AppError::Validation("Choose a gallery image.".into()));
        }
        Ok(bson::doc! { "caption": self.caption.trim(), "imageUrl": self.image_url.trim() })
    }
}
