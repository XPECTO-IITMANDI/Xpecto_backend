use axum::{
    extract::{Extension, Multipart, State},
    http::HeaderMap,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;
use validator::Validate;

use crate::config::Config;
use crate::database::oid_from_hex;
use crate::errors::AppError;
use crate::handlers::registration_handler::read_parts;
use crate::middleware::AppState;
use crate::middleware::auth::CurrentUser;
use crate::services::auth_service::AuthService;
use crate::models::user::{
    ForgotPasswordInput, LoginInput, ResetPasswordInput, SignupInput,
};

fn json_user(user: &crate::models::user::UserView) -> serde_json::Value {
    json!({ "user": user })
}

/// A form rather than JSON, because it carries the person's `photo`.
pub async fn signup(
    State(state): State<AppState>,
    mut form: Multipart,
) -> Result<Response, AppError> {
    let (mut texts, photo) = read_parts(&mut form, "photo").await?;
    let mut text = |key: &str| texts.remove(key).unwrap_or_default();
    let input = SignupInput {
        name: text("name"),
        email: text("email"),
        password: text("password"),
        phone: text("phone"),
        college: text("college"),
        state: text("state"),
    };
    input.validate().map_err(|e| {
        let message = e.field_errors().values().flat_map(|list| list.iter()).find_map(|x| x.message.clone());
        AppError::Validation(message.map(|m| m.to_string()).unwrap_or_else(|| "Check your details.".into()))
    })?;
    let photo = photo.ok_or_else(no_photo)?;

    let config = Config::from_env()?;
    let auth_service = AuthService::new(state.db.clone(), config.clone());
    let (user, token) = auth_service.signup(input, &photo).await?;
    let mut headers = HeaderMap::new();
    headers.insert(
        axum::http::header::SET_COOKIE,
        auth_service.set_token_cookie(&token),
    );
    Ok((headers, Json(json_user(&user))).into_response())
}

fn no_photo() -> AppError {
    AppError::Validation("Add a photo of yourself.".into())
}

/// Adds or replaces the signed-in user's photo.
pub async fn set_photo(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    mut form: Multipart,
) -> Result<Json<serde_json::Value>, AppError> {
    let photo = read_parts(&mut form, "photo").await?.1.ok_or_else(no_photo)?;
    let user_id = oid_from_hex(&user.id)?;
    let photo_url = AuthService::new(state.db, Config::from_env()?).set_photo(&user_id, &photo).await?;
    Ok(Json(json!({ "photoUrl": photo_url })))
}

pub async fn forgot_password(
    State(state): State<AppState>,
    Json(payload): Json<ForgotPasswordInput>,
) -> Result<Json<serde_json::Value>, crate::errors::AppError> {
    let config = Config::from_env()?;
    match AuthService::new(state.db, config)
        .forgot_password(payload)
        .await
    {
        Ok(()) | Err(crate::errors::AppError::RateLimited(_)) => Ok(Json(json!({
            "ok": true,
            "message": "If this address is registered and eligible, a reset code will arrive shortly. Reset emails are limited to five per email in any rolling 30-day period."
        }))),
        Err(error) => Err(error),
    }
}

pub async fn reset_password(
    State(state): State<AppState>,
    Json(payload): Json<ResetPasswordInput>,
) -> Result<Json<serde_json::Value>, crate::errors::AppError> {
    let config = Config::from_env()?;
    AuthService::new(state.db, config).reset_password(payload).await?;
    Ok(Json(json!({"ok": true, "message": "Password reset successfully."})))
}

pub async fn login(
    State(state): State<AppState>,
    Json(payload): Json<LoginInput>,
) -> Result<Response, crate::errors::AppError> {
    let config = Config::from_env()?;
    let auth_service = AuthService::new(state.db.clone(), config.clone());
    let (user, token) = auth_service.login(payload).await?;
    let mut headers = HeaderMap::new();
    headers.insert(
        axum::http::header::SET_COOKIE,
        auth_service.set_token_cookie(&token),
    );
    Ok((headers, Json(json_user(&user))).into_response())
}

pub async fn logout() -> Result<Response, crate::errors::AppError> {
    let config = Config::from_env()?;
    let mut headers = HeaderMap::new();
    headers.insert(
        axum::http::header::SET_COOKIE,
        crate::services::auth_service::clear_token_cookie(&config),
    );
    Ok((headers, Json(json!({ "ok": true }))).into_response())
}

pub async fn me(
    Extension(current_user): Extension<CurrentUser>,
) -> Result<Json<serde_json::Value>, crate::errors::AppError> {
    Ok(Json(json!({ "user": {
        "id": current_user.id,
        "name": current_user.name,
        "email": current_user.email,
        "phone": current_user.phone,
        "college": current_user.college,
        "state": current_user.state,
        "photoUrl": current_user.photo_url,
        "role": current_user.role,
    } })))
}
