use axum::extract::{Extension, Multipart, State};
use axum::response::Json;
use serde_json::json;

use crate::middleware::AppState;
use crate::middleware::auth::{CurrentUser, require_auth};
use crate::services::registration_service::{whole_number, RegistrationService};
use crate::database::oid_from_hex;
use crate::errors::{AppError, AppResult};

/// Read every multipart part once, in any order (text fields + the file sent as `file_field`).
pub(crate) async fn read_parts(mp: &mut Multipart, file_field: &str) -> AppResult<(std::collections::HashMap<String, String>, Option<Vec<u8>>)> {
    let mut texts = std::collections::HashMap::new();
    let mut file = None;
    while let Some(field) = mp.next_field().await.map_err(|e| AppError::Internal(e.to_string()))? {
        let name = field.name().unwrap_or("").to_string();
        if name == file_field {
            let bytes = field.bytes().await.map_err(|e| AppError::Internal(e.to_string()))?.to_vec();
            file = Some(bytes);
        } else {
            texts.insert(name, field.text().await.map_err(|e| AppError::Internal(e.to_string()))?);
        }
    }
    Ok((texts, file))
}

struct Payment {
    transaction_id: String,
    method: String,
    screenshot_url: String,
}

/// Validates the payment fields and stores the proof. Free items need neither; they get a
/// placeholder ID because transaction IDs are unique.
async fn take_payment(
    texts: &std::collections::HashMap<String, String>,
    file: Option<Vec<u8>>,
    amount: i64,
) -> AppResult<Payment> {
    if amount <= 0 {
        return Ok(Payment {
            transaction_id: format!("FREE-{}", mongodb::bson::oid::ObjectId::new().to_hex()),
            method: String::new(),
            screenshot_url: String::new(),
        });
    }
    let method = texts.get("paymentMethod").map(|v| v.trim().to_lowercase()).filter(|v| !v.is_empty()).unwrap_or_else(|| "upi".to_string());
    if !matches!(method.as_str(), "upi" | "neft" | "cheque") {
        return Err(AppError::Validation("Unknown payment method.".into()));
    }
    let transaction_id = required(texts, "transactionId")?;
    if transaction_id.len() < 6 {
        return Err(AppError::Validation("Transaction ID / reference is too short.".into()));
    }
    let bytes = file.ok_or_else(|| AppError::Validation("screenshot is required".into()))?;
    let uploads = crate::services::upload_service::UploadService::new(&crate::config::Config::from_env()?);
    let screenshot_url = uploads.save_uploaded_file(&bytes).await?;
    Ok(Payment { transaction_id, method, screenshot_url })
}

fn required(texts: &std::collections::HashMap<String, String>, key: &str) -> AppResult<String> {
    texts.get(key).map(|v| v.trim().to_string()).filter(|v| !v.is_empty()).ok_or_else(|| AppError::Validation(format!("{} is required", key)))
}

pub async fn create_registration(
    State(state): State<AppState>,
    Extension(current_user): Extension<CurrentUser>,
    mut mp: Multipart,
) -> Result<Json<serde_json::Value>, AppError> {
    let (texts, file) = read_parts(&mut mp, "screenshot").await?;
    let kind = required(&texts, "kind")?;
    let target_id = oid_from_hex(&required(&texts, "targetId")?).map_err(|_| AppError::Validation("Invalid targetId".into()))?;
    let user_id = oid_from_hex(&current_user.id).map_err(|_| AppError::Validation("Invalid user id".into()))?;
    let team_name = texts.get("teamName").cloned().unwrap_or_default();
    let team_members: Vec<crate::models::registration::TeamMemberReg> = texts
        .get("teamMembers")
        .and_then(|v| serde_json::from_str(v).ok())
        .unwrap_or_default();

    let svc = RegistrationService::new(state.db.clone());
    let target = svc.registration_target(&user_id, &kind, &target_id).await?;
    // One check-in admits the whole team, so its size has to be enforced here.
    if team_members.len() > target.max_members {
        return Err(AppError::Validation(match target.max_members {
            0 => "This is not a team event.".into(),
            max => format!("A team can have at most {max} members."),
        }));
    }
    let payment = take_payment(&texts, file, target.amount).await?;
    let reg = svc.create_event_registration(
        &user_id, &kind, &target_id, &target.name, &payment.transaction_id, &payment.screenshot_url, target.amount, Some(team_name), team_members, &payment.method,
    ).await?;

    Ok(Json(json!({ "registration": reg })))
}

pub async fn my_registrations(
    State(state): State<AppState>,
    Extension(current_user): Extension<CurrentUser>,
) -> Result<Json<serde_json::Value>, AppError> {
    let user_id = oid_from_hex(&current_user.id).map_err(|_| AppError::Validation("Invalid user id".into()))?;
    let svc = RegistrationService::new(state.db.clone());
    let regs = svc.my_registrations(&user_id).await?;
    Ok(Json(json!({ "registrations": regs })))
}

pub async fn create_mess_registration(
    State(state): State<AppState>,
    Extension(current_user): Extension<CurrentUser>,
    mut mp: Multipart,
) -> Result<Json<serde_json::Value>, AppError> {
    let (texts, file) = read_parts(&mut mp, "screenshot").await?;
    let mess_option = required(&texts, "messOption")?;
    let user_id = oid_from_hex(&current_user.id).map_err(|_| AppError::Validation("Invalid user id".into()))?;

    let svc = RegistrationService::new(state.db.clone());
    svc.ensure_open("messOpen").await?;
    svc.ensure_no_active_mess(&user_id).await?;
    let option = state.db.mess_options.find_one(
        crate::services::public_service::mess_id_filter(&mess_option), None
    ).await.map_err(|e| AppError::Internal(e.to_string()))?
        .ok_or_else(|| AppError::Validation("Unknown mess option.".into()))?;
    let amount = whole_number(&option, "price")?;
    let name = option.get_str("name").unwrap_or("").to_string();

    let payment = take_payment(&texts, file, amount).await?;
    let reg = svc.create_mess_registration(&user_id, &mess_option, &name, &payment.transaction_id, &payment.screenshot_url, amount, &payment.method).await?;

    Ok(Json(json!({ "registration": reg })))
}

pub async fn my_mess_registrations(
    State(state): State<AppState>,
    Extension(current_user): Extension<CurrentUser>,
) -> Result<Json<serde_json::Value>, AppError> {
    let user_id = oid_from_hex(&current_user.id).map_err(|_| AppError::Validation("Invalid user id".into()))?;
    let svc = RegistrationService::new(state.db.clone());
    let regs = svc.my_mess_registrations(&user_id).await?;
    Ok(Json(json!({ "registrations": regs })))
}

/// Public: pricing for accommodation so the form can show the amount.
pub async fn accommodation_info() -> Json<serde_json::Value> {
    Json(json!({
        "pricePerDay": RegistrationService::accommodation_price_per_day(),
        "maxDays": RegistrationService::ACCOMMODATION_MAX_DAYS,
    }))
}

pub async fn create_accommodation_registration(
    State(state): State<AppState>,
    Extension(current_user): Extension<CurrentUser>,
    mut mp: Multipart,
) -> Result<Json<serde_json::Value>, AppError> {
    let (texts, file) = read_parts(&mut mp, "screenshot").await?;
    let visit_days: i64 = required(&texts, "visitDays")?
        .parse()
        .map_err(|_| AppError::Validation("visitDays must be a number".into()))?;
    if !(1..=RegistrationService::ACCOMMODATION_MAX_DAYS).contains(&visit_days) {
        return Err(AppError::Validation(format!(
            "Number of days must be between 1 and {}.",
            RegistrationService::ACCOMMODATION_MAX_DAYS
        )));
    }
    let competitions: Vec<String> = texts
        .get("competitions")
        .and_then(|v| serde_json::from_str::<Vec<String>>(v).ok())
        .unwrap_or_default()
        .into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .take(50)
        .collect();

    let user_id = oid_from_hex(&current_user.id).map_err(|_| AppError::Validation("Invalid user id".into()))?;

    let svc = RegistrationService::new(state.db.clone());
    svc.ensure_open("accommodationOpen").await?;
    svc.ensure_no_active_stay(&user_id).await?;
    let payment = take_payment(&texts, file, visit_days * RegistrationService::accommodation_price_per_day()).await?;
    let reg = svc
        .create_accommodation_registration(&user_id, visit_days, competitions, &payment.method, &payment.transaction_id, &payment.screenshot_url)
        .await?;
    Ok(Json(json!({ "registration": reg })))
}

pub async fn my_accommodation_registrations(
    State(state): State<AppState>,
    Extension(current_user): Extension<CurrentUser>,
) -> Result<Json<serde_json::Value>, AppError> {
    let user_id = oid_from_hex(&current_user.id).map_err(|_| AppError::Validation("Invalid user id".into()))?;
    let svc = RegistrationService::new(state.db.clone());
    let regs = svc.my_accommodation_registrations(&user_id).await?;
    Ok(Json(json!({ "registrations": regs })))
}
