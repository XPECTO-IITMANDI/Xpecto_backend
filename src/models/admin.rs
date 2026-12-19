use serde::Deserialize;

#[derive(Debug, Deserialize)]
pub struct AddAdminInput {
    pub email: String,
}
