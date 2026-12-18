use axum::extract::{Extension, Path, Query, State};
use axum::http::header;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;
use mongodb::bson::{doc, oid::ObjectId};

use crate::database::oid_from_hex;
use crate::middleware::AppState;
use crate::middleware::auth::{CurrentUser, require_admin};
use crate::services::public_service::PublicService;
use crate::services::registration_service::RegistrationService;
use crate::models::registration::RegistrationQuery;
use crate::models::admin::AddAdminInput;
use crate::errors::AppError;

fn require(admin_user: &CurrentUser) -> Result<(), crate::errors::AppError> {
    if admin_user.role == "admin" {
        Ok(())
    } else {
        Err(crate::errors::AppError::Forbidden("Admins only.".into()))
    }
}

pub async fn admin_fest(
    State(state): State<AppState>,
    Extension(_current_user): Extension<CurrentUser>,
    axum::extract::Json(body): axum::extract::Json<serde_json::Value>,
) -> Result<impl IntoResponse, crate::errors::AppError> {
    require(&_current_user)?;
    let svc = PublicService::new(state.db.clone());
    let input: crate::models::fest::FestInfoInput = serde_json::from_value(body)
        .map_err(|e| crate::errors::AppError::Validation(e.to_string()))?;
    let fest = svc.update_fest(input).await?;
    let value = serde_json::json!({ "fest": fest });
    Ok(Json(value))
}

pub async fn admin_fest_delete(
    State(state): State<AppState>,
    Extension(_current_user): Extension<CurrentUser>,
) -> Result<impl IntoResponse, crate::errors::AppError> {
    require(&_current_user)?;
    let svc = PublicService::new(state.db.clone());
    svc.delete_fest().await?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn admin_payment_info(
    State(state): State<AppState>,
    Extension(_current_user): Extension<CurrentUser>,
    axum::extract::Json(body): axum::extract::Json<serde_json::Value>,
) -> Result<impl IntoResponse, crate::errors::AppError> {
    require(&_current_user)?;
    let svc = PublicService::new(state.db.clone());
    let input: crate::models::payment::PaymentInfoInput = serde_json::from_value(body)
        .map_err(|e| crate::errors::AppError::Validation(e.to_string()))?;
    let payment = svc.update_payment_info(input).await?;
    let value = serde_json::json!({ "payment": payment });
    Ok(Json(value))
}

pub async fn admin_payment_delete(
    State(state): State<AppState>,
    Extension(_current_user): Extension<CurrentUser>,
) -> Result<impl IntoResponse, crate::errors::AppError> {
    require(&_current_user)?;
    let svc = PublicService::new(state.db.clone());
    svc.delete_payment_info().await?;
    Ok(Json(json!({ "ok": true })))
}

// --- events ---

pub async fn admin_event_create(
    State(state): State<AppState>,
    Extension(_current_user): Extension<CurrentUser>,
    axum::extract::Json(body): axum::extract::Json<serde_json::Value>,
) -> Result<impl IntoResponse, crate::errors::AppError> {
    require(&_current_user)?;
    let svc = PublicService::new(state.db.clone());
    let input: crate::models::event::EventInput = serde_json::from_value(body)
        .map_err(|e| crate::errors::AppError::Validation(e.to_string()))?;
    let item = svc.create_event(input).await?;
    let value = serde_json::json!({ "event": item });
    Ok(Json(value))
}

pub async fn admin_event_update(
    State(state): State<AppState>,
    Extension(_current_user): Extension<CurrentUser>,
    Path(id): Path<String>,
    axum::extract::Json(body): axum::extract::Json<serde_json::Value>,
) -> Result<impl IntoResponse, crate::errors::AppError> {
    require(&_current_user)?;
    let svc = PublicService::new(state.db.clone());
    let input: crate::models::event::EventInput = serde_json::from_value(body)
        .map_err(|e| crate::errors::AppError::Validation(e.to_string()))?;
    let item = svc.update_event(&id, input).await?;
    let value = serde_json::json!({ "event": item });
    Ok(Json(value))
}

pub async fn admin_event_delete(
    State(state): State<AppState>,
    Extension(_current_user): Extension<CurrentUser>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, crate::errors::AppError> {
    require(&_current_user)?;
    let svc = PublicService::new(state.db.clone());
    svc.delete_event(&id).await?;
    Ok(Json(json!({ "ok": true })))
}

// --- workshops ---

pub async fn admin_workshop_create(
    State(state): State<AppState>,
    Extension(_current_user): Extension<CurrentUser>,
    axum::extract::Json(body): axum::extract::Json<serde_json::Value>,
) -> Result<impl IntoResponse, crate::errors::AppError> {
    require(&_current_user)?;
    let svc = PublicService::new(state.db.clone());
    let input: crate::models::workshop::WorkshopInput = serde_json::from_value(body)
        .map_err(|e| crate::errors::AppError::Validation(e.to_string()))?;
    let item = svc.create_workshop("workshop", input).await?;
    Ok(Json(json!({ "workshop": item })))
}

pub async fn admin_workshop_update(
    State(state): State<AppState>,
    Extension(_current_user): Extension<CurrentUser>,
    Path(id): Path<String>,
    axum::extract::Json(body): axum::extract::Json<serde_json::Value>,
) -> Result<impl IntoResponse, crate::errors::AppError> {
    require(&_current_user)?;
    let svc = PublicService::new(state.db.clone());
    let input: crate::models::workshop::WorkshopInput = serde_json::from_value(body)
        .map_err(|e| crate::errors::AppError::Validation(e.to_string()))?;
    let item = svc.update_workshop("workshop", &id, input).await?;
    Ok(Json(json!({ "workshop": item })))
}

pub async fn admin_workshop_delete(
    State(state): State<AppState>,
    Extension(_current_user): Extension<CurrentUser>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, crate::errors::AppError> {
    require(&_current_user)?;
    let svc = PublicService::new(state.db.clone());
    svc.delete_workshop("workshop", &id).await?;
    Ok(Json(json!({ "ok": true })))
}

// --- team ---

pub async fn admin_team_create(
    State(state): State<AppState>,
    Extension(_current_user): Extension<CurrentUser>,
    axum::extract::Json(body): axum::extract::Json<serde_json::Value>,
) -> Result<impl IntoResponse, crate::errors::AppError> {
    require(&_current_user)?;
    let svc = PublicService::new(state.db.clone());
    let input: crate::models::team::TeamMemberInput = serde_json::from_value(body)
        .map_err(|e| crate::errors::AppError::Validation(e.to_string()))?;
    let item = svc.create_team_member(input).await?;
    Ok(Json(json!({ "team": item })))
}

pub async fn admin_team_update(
    State(state): State<AppState>,
    Extension(_current_user): Extension<CurrentUser>,
    Path(id): Path<String>,
    axum::extract::Json(body): axum::extract::Json<serde_json::Value>,
) -> Result<impl IntoResponse, crate::errors::AppError> {
    require(&_current_user)?;
    let svc = PublicService::new(state.db.clone());
    let input: crate::models::team::TeamMemberInput = serde_json::from_value(body)
        .map_err(|e| crate::errors::AppError::Validation(e.to_string()))?;
    let item = svc.update_team_member(&id, input).await?;
    Ok(Json(json!({ "team": item })))
}

pub async fn admin_team_delete(
    State(state): State<AppState>,
    Extension(_current_user): Extension<CurrentUser>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, crate::errors::AppError> {
    require(&_current_user)?;
    let svc = PublicService::new(state.db.clone());
    svc.delete_team_member(&id).await?;
    Ok(Json(json!({ "ok": true })))
}

// --- sponsors ---

pub async fn admin_sponsor_create(
    State(state): State<AppState>,
    Extension(_current_user): Extension<CurrentUser>,
    axum::extract::Json(body): axum::extract::Json<serde_json::Value>,
) -> Result<impl IntoResponse, crate::errors::AppError> {
    require(&_current_user)?;
    let svc = PublicService::new(state.db.clone());
    let input: crate::models::sponsor::SponsorInput = serde_json::from_value(body)
        .map_err(|e| crate::errors::AppError::Validation(e.to_string()))?;
    let item = svc.create_sponsor(input).await?;
    Ok(Json(json!({ "sponsor": item })))
}

pub async fn admin_sponsor_update(
    State(state): State<AppState>,
    Extension(_current_user): Extension<CurrentUser>,
    Path(id): Path<String>,
    axum::extract::Json(body): axum::extract::Json<serde_json::Value>,
) -> Result<impl IntoResponse, crate::errors::AppError> {
    require(&_current_user)?;
    let svc = PublicService::new(state.db.clone());
    let input: crate::models::sponsor::SponsorInput = serde_json::from_value(body)
        .map_err(|e| crate::errors::AppError::Validation(e.to_string()))?;
    let item = svc.update_sponsor(&id, input).await?;
    Ok(Json(json!({ "sponsor": item })))
}

pub async fn admin_sponsor_delete(
    State(state): State<AppState>,
    Extension(_current_user): Extension<CurrentUser>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, crate::errors::AppError> {
    require(&_current_user)?;
    let svc = PublicService::new(state.db.clone());
    svc.delete_sponsor(&id).await?;
    Ok(Json(json!({ "ok": true })))
}

// --- gallery ---

pub async fn admin_photo_create(
    State(state): State<AppState>,
    Extension(_current_user): Extension<CurrentUser>,
    axum::extract::Json(body): axum::extract::Json<serde_json::Value>,
) -> Result<impl IntoResponse, crate::errors::AppError> {
    require(&_current_user)?;
    let svc = PublicService::new(state.db.clone());
    let input: crate::models::gallery::PhotoInput = serde_json::from_value(body)
        .map_err(|e| crate::errors::AppError::Validation(e.to_string()))?;
    svc.create_photo(input).await?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn admin_photo_update(
    State(state): State<AppState>,
    Extension(_current_user): Extension<CurrentUser>,
    Path(id): Path<String>,
    axum::extract::Json(body): axum::extract::Json<serde_json::Value>,
) -> Result<impl IntoResponse, crate::errors::AppError> {
    require(&_current_user)?;
    let svc = PublicService::new(state.db.clone());
    let input: crate::models::gallery::PhotoInput = serde_json::from_value(body)
        .map_err(|e| crate::errors::AppError::Validation(e.to_string()))?;
    svc.update_photo(&id, input).await?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn admin_photo_delete(
    State(state): State<AppState>,
    Extension(_current_user): Extension<CurrentUser>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, crate::errors::AppError> {
    require(&_current_user)?;
    let svc = PublicService::new(state.db.clone());
    svc.delete_photo(&id).await?;
    Ok(Json(json!({ "ok": true })))
}

// --- mess options ---

pub async fn admin_mess_option_create(
    State(state): State<AppState>,
    Extension(_current_user): Extension<CurrentUser>,
    axum::extract::Json(body): axum::extract::Json<serde_json::Value>,
) -> Result<impl IntoResponse, crate::errors::AppError> {
    require(&_current_user)?;
    let svc = PublicService::new(state.db.clone());
    let input: crate::models::mess::MessOptionInput = serde_json::from_value(body)
        .map_err(|e| crate::errors::AppError::Validation(e.to_string()))?;
    let item = svc.create_mess_option(input).await?;
    Ok(Json(json!({ "mess": item })))
}

pub async fn admin_mess_option_update(
    State(state): State<AppState>,
    Extension(_current_user): Extension<CurrentUser>,
    Path(id): Path<String>,
    axum::extract::Json(body): axum::extract::Json<serde_json::Value>,
) -> Result<impl IntoResponse, crate::errors::AppError> {
    require(&_current_user)?;
    let svc = PublicService::new(state.db.clone());
    let input: crate::models::mess::MessOptionInput = serde_json::from_value(body)
        .map_err(|e| crate::errors::AppError::Validation(e.to_string()))?;
    let item = svc.update_mess_option(&id, input).await?;
    Ok(Json(json!({ "mess": item })))
}

pub async fn admin_mess_option_delete(
    State(state): State<AppState>,
    Extension(_current_user): Extension<CurrentUser>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, crate::errors::AppError> {
    require(&_current_user)?;
    let svc = PublicService::new(state.db.clone());
    svc.delete_mess_option(&id).await?;
    Ok(Json(json!({ "ok": true })))
}

// --- registrations ---

pub async fn admin_registrations(
    State(state): State<AppState>,
    Extension(_current_user): Extension<CurrentUser>,
    Query(query): Query<RegistrationQuery>,
) -> Result<impl IntoResponse, crate::errors::AppError> {
    require(&_current_user)?;
    let svc = RegistrationService::new(state.db.clone());
    let regs = svc.list_registrations(&query).await?;
    Ok(Json(json!({ "registrations": regs })))
}

pub async fn admin_mess_registrations(
    state: State<AppState>,
    user: Extension<CurrentUser>,
    Query(mut query): Query<RegistrationQuery>,
) -> Result<impl IntoResponse, crate::errors::AppError> {
    query.kind = Some("mess".into());
    admin_registrations(state, user, Query(query)).await
}

pub async fn admin_create_registrations (
    State(state): State<AppState>,
    Extension(_current_user): Extension<CurrentUser>,
    axum::extract::Json(body): axum::extract::Json<serde_json::Value>,
) -> Result<impl IntoResponse, crate::errors::AppError> {
    require(&_current_user)?;

    // Extracting fields
    let participant_name = body.get("participantName").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let participant_email = body.get("participantEmail").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let participant_phone = body.get("participantPhone").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let college = body.get("college").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let visit_days = body.get("visitDays").and_then(|v| v.as_i64()).unwrap_or(0);
    let competition_ids: Vec<String> = body
        .get("competitions")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();

    // Validate
    if participant_name.trim().is_empty()
        || participant_email.trim().is_empty()
        || college.trim().is_empty()
        || visit_days < 1
        || competition_ids.is_empty()
    {
        return Err(AppError::Validation(
            "Participant name, email, college, at least 1 visit day and at least one competition are required.".into(),
        ));
    }

    // Resolve the participant's user id from their email (email is uniquely indexed).
    let user_doc = state
        .db
        .users
        .find_one(doc! { "email": participant_email.trim() }, None)
        .await
        .map_err(|e| AppError::Internal(e.to_string()))?
        .ok_or_else(|| {
            return AppError::Validation("No user account exists with this email. Ask them to sign up first.".into())
        })?;

    let user_id = user_doc.get_object_id("_id").unwrap_or_default();
    let svc = RegistrationService::new(state.db.clone());
    let mut created = Vec::new();

    // One registration per selected competition (frontend sends multiple target ids)
    for comp_id_s in &competition_ids {
        let target_id = oid_from_hex(comp_id_s).map_err(|_| AppError::Validation("Invalid competition id".into()))?;
        let target_name = state
            .db
            .events
            .find_one(doc! { "_id": target_id }, None)
            .await
            .map_err(|e| AppError::Internal(e.to_string()))?
            .and_then(|ev| ev.get_str("name").ok().map(str::to_string))
            .unwrap_or_default();

        let reg = svc.admin_create_event_registration(&user_id, &target_id, &target_name).await?;
        created.push(reg);
    }
    Ok(Json(json!({
        "registration": created.first(),
        "participantName": participant_name,
        "participantPhone": participant_phone,
        "college": college,
        "visitDays": visit_days,
        "competitions": created,
    })))
}

/// Finds an account by email, ignoring capitals (accounts keep the capitals they signed up with).
async fn user_by_email(state: &AppState, email: &str) -> Result<mongodb::bson::Document, AppError> {
    let email = email.trim();
    let escaped: String = email.chars().flat_map(|c| {
        let special = "\\.^$|?*+()[]{}".contains(c);
        special.then_some('\\').into_iter().chain(std::iter::once(c))
    }).collect();
    let filter = doc! { "$or": [
        { "email": email },
        { "email": { "$regex": format!("^{escaped}$"), "$options": "i" } },
    ] };
    state.db.users.find_one(filter, None).await
        .map_err(|e| AppError::Internal(e.to_string()))?
        .ok_or_else(|| AppError::Validation("No user account exists with this email. Ask them to sign up first.".into()))
}

/// Assigns a mess to a participant: approved straight away, no payment proof.
pub async fn admin_assign_mess(
    State(state): State<AppState>,
    Extension(current_user): Extension<CurrentUser>,
    axum::extract::Json(body): axum::extract::Json<serde_json::Value>,
) -> Result<impl IntoResponse, AppError> {
    require(&current_user)?;
    let email = body.get("participantEmail").and_then(|v| v.as_str()).unwrap_or("");
    let option_id = body.get("messOption").and_then(|v| v.as_str()).unwrap_or("").trim();
    if email.trim().is_empty() || option_id.is_empty() {
        return Err(AppError::Validation("Enter the participant's email and choose a mess.".into()));
    }
    let user = user_by_email(&state, email).await?;
    let user_id = user.get_object_id("_id").map_err(|e| AppError::Internal(e.to_string()))?;
    let option = state.db.mess_options
        .find_one(crate::services::public_service::mess_id_filter(option_id), None).await
        .map_err(|e| AppError::Internal(e.to_string()))?
        .ok_or_else(|| AppError::Validation("Unknown mess option.".into()))?;
    // Store the option's own id, as participant registrations do, so check-in QRs match it.
    let stored_id = match option.get("_id") {
        Some(mongodb::bson::Bson::ObjectId(id)) => id.to_hex(),
        Some(mongodb::bson::Bson::String(id)) => id.clone(),
        _ => option_id.to_string(),
    };
    let name = option.get_str("name").unwrap_or("").to_string();
    let reg = RegistrationService::new(state.db.clone())
        .admin_create_mess_registration(&user_id, &stored_id, &name).await?;
    Ok(Json(json!({
        "registration": reg,
        "participantName": user.get_str("name").unwrap_or(""),
        "participantEmail": user.get_str("email").unwrap_or(""),
    })))
}

/// Every account, with its registrations and check-in count.
pub async fn admin_participants(
    State(state): State<AppState>,
    Extension(current_user): Extension<CurrentUser>,
) -> Result<impl IntoResponse, AppError> {
    require(&current_user)?;
    let participants = RegistrationService::new(state.db.clone()).participants().await?;
    Ok(Json(json!({ "participants": participants })))
}

pub async fn admin_decide_registration(
    State(state): State<AppState>,
    Extension(_current_user): Extension<CurrentUser>,
    Path((id, action)): Path<(String, String)>,
    body: Option<axum::extract::Json<serde_json::Value>>,
) -> Result<impl IntoResponse, crate::errors::AppError> {
    require(&_current_user)?;
    if action != "approve" && action != "reject" {
        return Err(crate::errors::AppError::NotFound("Invalid action".into()));
    }
    let reason = body
        .and_then(|axum::extract::Json(body)| {
            body.get("reason")
                .and_then(|v| v.as_str())
                .map(str::to_string)
        });
    let svc = RegistrationService::new(state.db.clone());
    let reg = svc.decide_registration(&id, &action, reason.as_deref()).await?;
    // Email the participant (approval with details, or rejection with the reason).
    // Runs in the background so a slow/failed mail server never blocks or fails the admin action.
    let reg_for_mail = reg.clone();
    tokio::spawn(async move {
        crate::services::mailer_service::send_decision_email(&reg_for_mail).await;
    });
    let value = serde_json::json!({ "registration": reg });
    Ok(Json(value))
}

pub async fn admin_export_csv(
    State(state): State<AppState>,
    Extension(_current_user): Extension<CurrentUser>,
) -> Result<impl IntoResponse, crate::errors::AppError> {
    require(&_current_user)?;
    let svc = RegistrationService::new(state.db.clone());
    let csv = svc.export_csv().await?;
    Ok((
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8"),
            (header::CONTENT_DISPOSITION, "attachment; filename=\"registrations.csv\""),
        ],
        csv,
    )
        .into_response())
}

// --- admins ---

pub async fn admin_admins_list(
    State(state): State<AppState>,
    Extension(_current_user): Extension<CurrentUser>,
) -> Result<Json<serde_json::Value>, crate::errors::AppError> {
    require(&_current_user)?;
    let mut cursor = state.db.admins.find(mongodb::bson::doc! {}, None).await.map_err(|e| crate::errors::AppError::Internal(e.to_string()))?;
    let mut emails = Vec::new();
    while cursor.advance().await.map_err(|e| crate::errors::AppError::Internal(e.to_string()))? {
        let doc = cursor.deserialize_current().map_err(|e| crate::errors::AppError::Internal(e.to_string()))?;
        emails.push(doc.get_str("email").unwrap_or("").to_string());
    }
    let value = serde_json::json!({ "admins": emails });
    Ok(Json(value))
}

pub async fn admin_add_admin(
    State(state): State<AppState>,
    Extension(_current_user): Extension<CurrentUser>,
    axum::extract::Json(body): axum::extract::Json<AddAdminInput>,
) -> Result<impl IntoResponse, crate::errors::AppError> {
    require(&_current_user)?;
    let now = crate::database::now();
    let exists = state.db.admins.count_documents(mongodb::bson::doc! { "email": &body.email }, None).await.map_err(|e| crate::errors::AppError::Internal(e.to_string()))?;
    if exists > 0 {
        let value = serde_json::json!({ "ok": true });
        return Ok(Json(value));
    }
    state.db.admins.insert_one(mongodb::bson::doc! { "email": &body.email, "created_at": now }, None).await.map_err(|e| crate::errors::AppError::Internal(e.to_string()))?;
    let _ = state.db.users.update_one(
        mongodb::bson::doc! { "email": &body.email },
        mongodb::bson::doc! { "$set": { "role": "admin", "updated_at": now } },
        None,
    ).await;
    let value = serde_json::json!({ "ok": true });
    Ok(Json(value))
}

pub async fn admin_remove_admin(
    State(state): State<AppState>,
    Extension(_current_user): Extension<CurrentUser>,
    Path(email): Path<String>,
) -> Result<impl IntoResponse, crate::errors::AppError> {
    require(&_current_user)?;
    let now = crate::database::now();
    state.db.admins.delete_one(mongodb::bson::doc! { "email": &email }, None).await.map_err(|e| crate::errors::AppError::Internal(e.to_string()))?;
    let _ = state.db.users.update_one(
        mongodb::bson::doc! { "email": &email },
        mongodb::bson::doc! { "$set": { "role": "user", "updated_at": now } },
        None,
    ).await;
    let value = serde_json::json!({ "ok": true });
    Ok(Json(value))
}

// --- notices ---

fn notice_json(d: &mongodb::bson::Document) -> serde_json::Value {
    json!({
        "id": d.get_object_id("_id").ok().map(|v| v.to_hex()).unwrap_or_default(),
        "title": d.get_str("title").unwrap_or(""),
        "message": d.get_str("message").unwrap_or(""),
        "link": d.get_str("link").unwrap_or(""),
        "priority": d.get_i32("priority").unwrap_or(d.get_i64("priority").unwrap_or(0) as i32),
        "active": d.get_bool("active").unwrap_or(true),
        "expiresAt": d.get_datetime("expires_at").ok().map(|v| v.to_rfc3339_string()).unwrap_or_default(),
    })
}

pub async fn admin_list_notices(
    State(state): State<AppState>,
    Extension(_current_user): Extension<CurrentUser>,
) -> Result<Json<serde_json::Value>, crate::errors::AppError> {
    require(&_current_user)?;
    let mut cursor = state.db.notices.find(mongodb::bson::doc! {}, None).await
        .map_err(|e| crate::errors::AppError::Internal(e.to_string()))?;
    let mut notices = Vec::new();
    while cursor.advance().await.map_err(|e| crate::errors::AppError::Internal(e.to_string()))? {
        notices.push(notice_json(&cursor.deserialize_current().map_err(|e| crate::errors::AppError::Internal(e.to_string()))?));
    }
    Ok(Json(json!({ "notices": notices })))
}

pub async fn admin_add_notice(
    State(state): State<AppState>,
    Extension(_current_user): Extension<CurrentUser>,
    axum::extract::Json(body): axum::extract::Json<serde_json::Value>,
) -> Result<impl IntoResponse, crate::errors::AppError> {
    require(&_current_user)?;
    let title = body.get("title").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let message = body.get("message").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    if title.is_empty() || message.is_empty() {
        return Err(AppError::Validation("Title and message are required.".into()));
    }
    let link = body.get("link").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let priority = body.get("priority").and_then(|v| v.as_i64()).unwrap_or(0);
    let active = body.get("active").and_then(|v| v.as_bool()).unwrap_or(true);
    let expires_at = parse_optional_datetime(body.get("expiresAt").and_then(|v| v.as_str()).unwrap_or(""));
    let now = crate::database::now();
    let mut doc = mongodb::bson::doc! {
        "title": title.clone(),
        "message": message.clone(),
        "link": link.clone(),
        "priority": priority,
        "active": active,
        "created_at": now,
        "updated_at": now,
    };
    if let Some(expires) = expires_at { doc.insert("expires_at", expires); }
    let result = state.db.notices.insert_one(doc, None).await
        .map_err(|e| crate::errors::AppError::Internal(e.to_string()))?;
    let id = result.inserted_id.as_object_id().unwrap_or_default();
    Ok(Json(json!({ "notice": { "id": id.to_hex(), "title": title, "message": message, "link": link, "priority": priority, "active": active } })))
}

fn parse_optional_datetime(value: &str) -> Option<mongodb::bson::DateTime> {
    if value.trim().is_empty() { return None; }
    chrono::DateTime::parse_from_rfc3339(value)
        .ok()
        .map(|d| mongodb::bson::DateTime::from_millis(d.timestamp_millis()))
}

pub async fn admin_update_notice(
    State(state): State<AppState>,
    Extension(_current_user): Extension<CurrentUser>,
    Path(id): Path<String>,
    axum::extract::Json(body): axum::extract::Json<serde_json::Value>,
) -> Result<impl IntoResponse, crate::errors::AppError> {
    require(&_current_user)?;
    let oid = oid_from_hex(&id).map_err(|e| AppError::Validation(e.to_string()))?;
    let title = body.get("title").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let message = body.get("message").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    if title.is_empty() || message.is_empty() {
        return Err(AppError::Validation("Title and message are required.".into()));
    }
    let mut set = mongodb::bson::doc! {
        "title": title,
        "message": message,
        "link": body.get("link").and_then(|v| v.as_str()).unwrap_or("").trim(),
        "priority": body.get("priority").and_then(|v| v.as_i64()).unwrap_or(0),
        "active": body.get("active").and_then(|v| v.as_bool()).unwrap_or(true),
        "updated_at": crate::database::now(),
    };
    if let Some(expires) = parse_optional_datetime(body.get("expiresAt").and_then(|v| v.as_str()).unwrap_or("")) {
        set.insert("expires_at", expires);
    } else {
        set.insert("expires_at", mongodb::bson::Bson::Null);
    }
    state.db.notices.update_one(mongodb::bson::doc! { "_id": oid }, mongodb::bson::doc! { "$set": set }, None).await
        .map_err(|e| AppError::Internal(e.to_string()))?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn admin_remove_notice(
    State(state): State<AppState>,
    Extension(_current_user): Extension<CurrentUser>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, crate::errors::AppError> {
    require(&_current_user)?;
    let oid = oid_from_hex(&id).map_err(|e| AppError::Validation(e.to_string()))?;
    state.db.notices.delete_one(mongodb::bson::doc! { "_id": oid }, None).await
        .map_err(|e| AppError::Internal(e.to_string()))?;
    Ok(Json(json!({ "ok": true })))
}
