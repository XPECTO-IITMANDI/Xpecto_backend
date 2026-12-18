use bson::{oid::ObjectId, DateTime};
use serde::{Deserialize, Serialize};

use crate::models::{deserialize_dt, serialize_dt, serialize_oid};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DepartmentContact {
    pub email: String,
    pub phones: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FestInfo {
    #[serde(rename(serialize = "id", deserialize = "_id"), serialize_with = "serialize_oid")]
    pub id: Option<ObjectId>,
    pub name: String,
    pub tagline: String,
    #[serde(
        default,
        alias = "start_date",
        deserialize_with = "deserialize_dt",
        serialize_with = "serialize_dt"
    )]
    pub start_date: Option<DateTime>,
    #[serde(
        default,
        alias = "end_date",
        deserialize_with = "deserialize_dt",
        serialize_with = "serialize_dt"
    )]
    pub end_date: Option<DateTime>,
    pub venue: String,
    #[serde(alias = "about_html")]
    pub about_html: String,
    #[serde(alias = "hero_image_url")]
    pub hero_image_url: String,
    #[serde(alias = "contact_email")]
    pub contact_email: String,
    #[serde(alias = "contact_phone")]
    pub contact_phone: String,
    pub sponsorship: Option<DepartmentContact>,
    pub publicity: Option<DepartmentContact>,
    #[serde(default)]
    pub trailer_url: String,
    #[serde(default = "original_map_url")]
    pub map_url: String,
    #[serde(default = "original_map_embed")]
    pub map_embed_url: String,
    #[serde(default)]
    pub accommodation_form_url: String,
    /// On-site booking stays closed until an admin opens it.
    #[serde(default)]
    pub accommodation_open: bool,
    #[serde(default)]
    pub mess_open: bool,
    #[serde(default)]
    pub pronites_open: bool,
    #[serde(default)]
    pub instagram_links: Vec<String>,
    #[serde(default)]
    pub additional_phones: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FestInfoInput {
    pub name: String,
    pub tagline: String,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    pub venue: String,
    pub about_html: String,
    pub hero_image_url: Option<String>,
    pub contact_email: String,
    pub contact_phone: String,
    pub sponsorship: Option<DepartmentContact>,
    pub publicity: Option<DepartmentContact>,
    pub accommodation_form_url: Option<String>,
    pub accommodation_open: Option<bool>,
    pub mess_open: Option<bool>,
    pub pronites_open: Option<bool>,
    pub trailer_url: Option<String>,
    pub map_url: Option<String>,
    pub map_embed_url: Option<String>,
    pub instagram_links: Option<Vec<String>>,
    pub additional_phones: Option<Vec<String>>,
}

fn original_map_url() -> String { "https://iitmandi.app/world".into() }
fn original_map_embed() -> String {
    "https://www.openstreetmap.org/export/embed.html?bbox=76.974%2C31.769%2C77.002%2C31.786&layer=mapnik".into()
}
