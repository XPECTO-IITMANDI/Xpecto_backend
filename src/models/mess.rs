use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessOption {
    #[serde(rename(serialize = "id", deserialize = "_id"), deserialize_with = "read_id")]
    pub id: Option<String>,
    pub name: String,
    #[serde(alias = "description")]
    pub description: String,
    pub price: i64,
    #[serde(alias = "image_url")]
    pub image_url: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessOptionInput {
    pub name: String,
    pub description: String,
    pub price: Option<i64>,
    pub image_url: Option<String>,
}

pub(super) fn read_id<'de, D: serde::Deserializer<'de>>(de: D) -> Result<Option<String>, D::Error> {
    match Option::<bson::Bson>::deserialize(de)? {
        Some(bson::Bson::ObjectId(id)) => Ok(Some(id.to_hex())),
        Some(bson::Bson::String(id)) => Ok(Some(id)),
        None => Ok(None),
        _ => Err(serde::de::Error::custom("Invalid mess option ID")),
    }
}
