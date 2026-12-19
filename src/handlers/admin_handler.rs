//! Admin endpoints. Every route here sits behind `require_admin` (see routes/admin.rs), so the
//! handlers don't check the role again.

use axum::extract::{Path, Query, State};
use axum::http::header;
use axum::response::IntoResponse;
use axum::Json;
use mongodb::bson::{doc, Document};
use serde_json::{json, Value};

use crate::database::{find_all, oid_from_hex};
use crate::errors::{AppError, AppResult};
use crate::handlers::parse;
use crate::middleware::AppState;
use crate::models::admin::AddAdminInput;
use crate::models::iso;
use crate::models::registration::RegistrationQuery;
use crate::services::public_service::{mess_id_filter, PublicService};
use crate::services::registration_service::RegistrationService;

/// A text field of a JSON body, or "" when it is missing.
fn text<'a>(body: &'a Value, key: &str) -> &'a str {
    body.get(key).and_then(Value::as_str).unwrap_or("")
}

pub async fn admin_fest(State(state): State<AppState>, Json(body): Json<Value>) -> AppResult<Json<Value>> {
    let fest = PublicService::new(state.db).update_fest(parse(body)?).await?;
    Ok(Json(json!({ "fest": fest })))
}

pub async fn admin_fest_delete(State(state): State<AppState>) -> AppResult<Json<Value>> {
    PublicService::new(state.db).delete_fest().await?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn admin_payment_info(State(state): State<AppState>, Json(body): Json<Value>) -> AppResult<Json<Value>> {
    let payment = PublicService::new(state.db).update_payment_info(parse(body)?).await?;
    Ok(Json(json!({ "payment": payment })))
}

pub async fn admin_payment_delete(State(state): State<AppState>) -> AppResult<Json<Value>> {
    PublicService::new(state.db).delete_payment_info().await?;
    Ok(Json(json!({ "ok": true })))
}

// --- events ---

pub async fn admin_event_create(State(state): State<AppState>, Json(body): Json<Value>) -> AppResult<Json<Value>> {
    let item = PublicService::new(state.db).create_event(parse(body)?).await?;
    Ok(Json(json!({ "event": item })))
}

pub async fn admin_event_update(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let item = PublicService::new(state.db).update_event(&id, parse(body)?).await?;
    Ok(Json(json!({ "event": item })))
}

pub async fn admin_event_delete(State(state): State<AppState>, Path(id): Path<String>) -> AppResult<Json<Value>> {
    PublicService::new(state.db).delete_event(&id).await?;
    Ok(Json(json!({ "ok": true })))
}

// --- workshops ---

pub async fn admin_workshop_create(State(state): State<AppState>, Json(body): Json<Value>) -> AppResult<Json<Value>> {
    let item = PublicService::new(state.db).create_workshop("workshop", parse(body)?).await?;
    Ok(Json(json!({ "workshop": item })))
}

pub async fn admin_workshop_update(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let item = PublicService::new(state.db).update_workshop("workshop", &id, parse(body)?).await?;
    Ok(Json(json!({ "workshop": item })))
}

pub async fn admin_workshop_delete(State(state): State<AppState>, Path(id): Path<String>) -> AppResult<Json<Value>> {
    PublicService::new(state.db).delete_workshop("workshop", &id).await?;
    Ok(Json(json!({ "ok": true })))
}

// --- team ---

pub async fn admin_team_create(State(state): State<AppState>, Json(body): Json<Value>) -> AppResult<Json<Value>> {
    let item = PublicService::new(state.db).create_team_member(parse(body)?).await?;
    Ok(Json(json!({ "team": item })))
}

pub async fn admin_team_update(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let item = PublicService::new(state.db).update_team_member(&id, parse(body)?).await?;
    Ok(Json(json!({ "team": item })))
}

pub async fn admin_team_delete(State(state): State<AppState>, Path(id): Path<String>) -> AppResult<Json<Value>> {
    PublicService::new(state.db).delete_team_member(&id).await?;
    Ok(Json(json!({ "ok": true })))
}

// --- sponsors ---

pub async fn admin_sponsor_create(State(state): State<AppState>, Json(body): Json<Value>) -> AppResult<Json<Value>> {
    let item = PublicService::new(state.db).create_sponsor(parse(body)?).await?;
    Ok(Json(json!({ "sponsor": item })))
}

pub async fn admin_sponsor_update(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let item = PublicService::new(state.db).update_sponsor(&id, parse(body)?).await?;
    Ok(Json(json!({ "sponsor": item })))
}

pub async fn admin_sponsor_delete(State(state): State<AppState>, Path(id): Path<String>) -> AppResult<Json<Value>> {
    PublicService::new(state.db).delete_sponsor(&id).await?;
    Ok(Json(json!({ "ok": true })))
}

// --- gallery ---

pub async fn admin_photo_create(State(state): State<AppState>, Json(body): Json<Value>) -> AppResult<Json<Value>> {
    PublicService::new(state.db).create_photo(parse(body)?).await?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn admin_photo_update(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    PublicService::new(state.db).update_photo(&id, parse(body)?).await?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn admin_photo_delete(State(state): State<AppState>, Path(id): Path<String>) -> AppResult<Json<Value>> {
    PublicService::new(state.db).delete_photo(&id).await?;
    Ok(Json(json!({ "ok": true })))
}

// --- mess options ---

pub async fn admin_mess_option_create(
    State(state): State<AppState>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let item = PublicService::new(state.db).create_mess_option(parse(body)?).await?;
    Ok(Json(json!({ "mess": item })))
}

pub async fn admin_mess_option_update(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let item = PublicService::new(state.db).update_mess_option(&id, parse(body)?).await?;
    Ok(Json(json!({ "mess": item })))
}

pub async fn admin_mess_option_delete(State(state): State<AppState>, Path(id): Path<String>) -> AppResult<Json<Value>> {
    PublicService::new(state.db).delete_mess_option(&id).await?;
    Ok(Json(json!({ "ok": true })))
}

// --- registrations ---

pub async fn admin_registrations(
    State(state): State<AppState>,
    Query(query): Query<RegistrationQuery>,
) -> AppResult<Json<Value>> {
    let regs = RegistrationService::new(state.db).list_registrations(&query).await?;
    Ok(Json(json!({ "registrations": regs })))
}

pub async fn admin_mess_registrations(
    state: State<AppState>,
    Query(mut query): Query<RegistrationQuery>,
) -> AppResult<Json<Value>> {
    query.kind = Some("mess".into());
    admin_registrations(state, Query(query)).await
}

pub async fn admin_create_registrations(
    State(state): State<AppState>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let participant_name = text(&body, "participantName").to_string();
    let participant_email = text(&body, "participantEmail").to_string();
    let participant_phone = text(&body, "participantPhone").to_string();
    let college = text(&body, "college").to_string();
    let visit_days = body.get("visitDays").and_then(|v| v.as_i64()).unwrap_or(0);
    let competition_ids: Vec<String> = body
        .get("competitions")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
        .unwrap_or_default();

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
    let user_doc = state.db.users.find_one(doc! { "email": participant_email.trim() }, None).await?
        .ok_or_else(no_account)?;
    let user_id = user_doc.get_object_id("_id").unwrap_or_default();
    let svc = RegistrationService::new(state.db.clone());
    let mut created = Vec::new();

    // One registration per selected competition (frontend sends multiple target ids)
    for comp_id_s in &competition_ids {
        let target_id = oid_from_hex(comp_id_s).map_err(|_| AppError::Validation("Invalid competition id".into()))?;
        let target_name = state.db.events.find_one(doc! { "_id": target_id }, None).await?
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
async fn user_by_email(state: &AppState, email: &str) -> AppResult<Document> {
    let email = email.trim();
    let escaped: String = email.chars().flat_map(|c| {
        let special = "\\.^$|?*+()[]{}".contains(c);
        special.then_some('\\').into_iter().chain(std::iter::once(c))
    }).collect();
    let filter = doc! { "$or": [
        { "email": email },
        { "email": { "$regex": format!("^{escaped}$"), "$options": "i" } },
    ] };
    state.db.users.find_one(filter, None).await?
        .ok_or_else(no_account)
}

fn no_account() -> AppError {
    AppError::Validation("No user account exists with this email. Ask them to sign up first.".into())
}

/// Assigns a mess to a participant: approved straight away, no payment proof.
pub async fn admin_assign_mess(State(state): State<AppState>, Json(body): Json<Value>) -> AppResult<Json<Value>> {
    let email = text(&body, "participantEmail");
    let option_id = text(&body, "messOption").trim();
    if email.trim().is_empty() || option_id.is_empty() {
        return Err(AppError::Validation("Enter the participant's email and choose a mess.".into()));
    }
    let user = user_by_email(&state, email).await?;
    let user_id = user.get_object_id("_id")?;
    let option = state.db.mess_options.find_one(mess_id_filter(option_id), None).await?
        .ok_or_else(|| AppError::Validation("Unknown mess option.".into()))?;
    // Store the option's own id, as participant registrations do, so check-in QRs match it.
    let stored_id = match option.get("_id") {
        Some(mongodb::bson::Bson::ObjectId(id)) => id.to_hex(),
        Some(mongodb::bson::Bson::String(id)) => id.clone(),
        _ => option_id.to_string(),
    };
    let name = option.get_str("name").unwrap_or("").to_string();
    let reg = RegistrationService::new(state.db).admin_create_mess_registration(&user_id, &stored_id, &name).await?;
    Ok(Json(json!({
        "registration": reg,
        "participantName": user.get_str("name").unwrap_or(""),
        "participantEmail": user.get_str("email").unwrap_or(""),
    })))
}

/// Every account, with its registrations and check-in count.
pub async fn admin_participants(State(state): State<AppState>) -> AppResult<Json<Value>> {
    let participants = RegistrationService::new(state.db).participants().await?;
    Ok(Json(json!({ "participants": participants })))
}

pub async fn admin_decide_registration(
    State(state): State<AppState>,
    Path((id, action)): Path<(String, String)>,
    body: Option<Json<Value>>,
) -> AppResult<Json<Value>> {
    if action != "approve" && action != "reject" {
        return Err(AppError::NotFound("Invalid action".into()));
    }
    let reason = body.and_then(|Json(body)| body.get("reason").and_then(|v| v.as_str()).map(str::to_string));
    let reg = RegistrationService::new(state.db).decide_registration(&id, &action, reason.as_deref()).await?;
    // Email the participant (approval with details, or rejection with the reason).
    // Runs in the background so a slow/failed mail server never blocks or fails the admin action.
    let reg_for_mail = reg.clone();
    tokio::spawn(async move {
        crate::services::mailer_service::send_decision_email(&reg_for_mail).await;
    });
    Ok(Json(json!({ "registration": reg })))
}

pub async fn admin_export_csv(State(state): State<AppState>) -> AppResult<impl IntoResponse> {
    let csv = RegistrationService::new(state.db).export_csv().await?;
    Ok((
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8"),
            (header::CONTENT_DISPOSITION, "attachment; filename=\"registrations.csv\""),
        ],
        csv,
    ))
}

// --- admins ---

pub async fn admin_admins_list(State(state): State<AppState>) -> AppResult<Json<Value>> {
    let admins = find_all(&state.db.admins, doc! {}, None).await?;
    let emails: Vec<&str> = admins.iter().map(|d| d.get_str("email").unwrap_or("")).collect();
    Ok(Json(json!({ "admins": emails })))
}

pub async fn admin_add_admin(State(state): State<AppState>, Json(body): Json<AddAdminInput>) -> AppResult<Json<Value>> {
    let now = crate::database::now();
    let exists = state.db.admins.count_documents(doc! { "email": &body.email }, None).await?;
    if exists > 0 {
        return Ok(Json(json!({ "ok": true })));
    }
    state.db.admins.insert_one(doc! { "email": &body.email, "created_at": now }, None).await?;
    let _ = state.db.users.update_one(
        doc! { "email": &body.email },
        doc! { "$set": { "role": "admin", "updated_at": now } },
        None,
    ).await;
    Ok(Json(json!({ "ok": true })))
}

pub async fn admin_remove_admin(State(state): State<AppState>, Path(email): Path<String>) -> AppResult<Json<Value>> {
    let now = crate::database::now();
    state.db.admins.delete_one(doc! { "email": &email }, None).await?;
    let _ = state.db.users.update_one(
        doc! { "email": &email },
        doc! { "$set": { "role": "user", "updated_at": now } },
        None,
    ).await;
    Ok(Json(json!({ "ok": true })))
}

// --- notices ---

fn notice_json(d: &Document) -> Value {
    json!({
        "id": d.get_object_id("_id").ok().map(|v| v.to_hex()).unwrap_or_default(),
        "title": d.get_str("title").unwrap_or(""),
        "message": d.get_str("message").unwrap_or(""),
        "link": d.get_str("link").unwrap_or(""),
        "priority": d.get_i32("priority").unwrap_or(d.get_i64("priority").unwrap_or(0) as i32),
        "active": d.get_bool("active").unwrap_or(true),
        "expiresAt": d.get_datetime("expires_at").ok().copied().map(iso).unwrap_or_default(),
    })
}

pub async fn admin_list_notices(State(state): State<AppState>) -> AppResult<Json<Value>> {
    let notices: Vec<Value> = find_all(&state.db.notices, doc! {}, None).await?.iter().map(notice_json).collect();
    Ok(Json(json!({ "notices": notices })))
}

pub async fn admin_add_notice(State(state): State<AppState>, Json(body): Json<Value>) -> AppResult<Json<Value>> {
    let title = text(&body, "title").trim().to_string();
    let message = text(&body, "message").trim().to_string();
    if title.is_empty() || message.is_empty() {
        return Err(AppError::Validation("Title and message are required.".into()));
    }
    let link = text(&body, "link").trim().to_string();
    let priority = body.get("priority").and_then(|v| v.as_i64()).unwrap_or(0);
    let active = body.get("active").and_then(|v| v.as_bool()).unwrap_or(true);
    let expires_at = parse_optional_datetime(text(&body, "expiresAt"));
    let now = crate::database::now();
    let mut doc = doc! {
        "title": title.clone(),
        "message": message.clone(),
        "link": link.clone(),
        "priority": priority,
        "active": active,
        "created_at": now,
        "updated_at": now,
    };
    if let Some(expires) = expires_at { doc.insert("expires_at", expires); }
    let result = state.db.notices.insert_one(doc, None).await?;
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
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let oid = oid_from_hex(&id).map_err(|e| AppError::Validation(e.to_string()))?;
    let title = text(&body, "title").trim().to_string();
    let message = text(&body, "message").trim().to_string();
    if title.is_empty() || message.is_empty() {
        return Err(AppError::Validation("Title and message are required.".into()));
    }
    let mut set = doc! {
        "title": title,
        "message": message,
        "link": text(&body, "link").trim(),
        "priority": body.get("priority").and_then(|v| v.as_i64()).unwrap_or(0),
        "active": body.get("active").and_then(|v| v.as_bool()).unwrap_or(true),
        "updated_at": crate::database::now(),
    };
    if let Some(expires) = parse_optional_datetime(text(&body, "expiresAt")) {
        set.insert("expires_at", expires);
    } else {
        set.insert("expires_at", mongodb::bson::Bson::Null);
    }
    state.db.notices.update_one(doc! { "_id": oid }, doc! { "$set": set }, None).await?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn admin_remove_notice(State(state): State<AppState>, Path(id): Path<String>) -> AppResult<Json<Value>> {
    let oid = oid_from_hex(&id).map_err(|e| AppError::Validation(e.to_string()))?;
    state.db.notices.delete_one(doc! { "_id": oid }, None).await?;
    Ok(Json(json!({ "ok": true })))
}
