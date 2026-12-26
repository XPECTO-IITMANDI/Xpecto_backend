use mongodb::bson::{doc, oid::ObjectId, Document};
use mongodb::Collection;
use tracing::{error, info};

use crate::database::{find_all, find_all_as, now, oid_from_hex, AppDatabase};
use crate::errors::{AppError, AppResult};
use crate::models::iso;
use crate::models::registration::{Payment, Registration, RegistrationQuery, RegistrationView, TeamMemberReg};
use crate::models::user::User;

/// The event, workshop or pronite a user wants to register for.
pub struct Target {
    pub name: String,
    pub amount: i64,
    /// The most team members that can be listed; 0 when it is not a team event.
    pub max_members: usize,
}

pub struct RegistrationService {
    db: AppDatabase,
}

impl RegistrationService {
    pub fn new(db: AppDatabase) -> Self {
        Self { db }
    }

    async fn claim_txn(&self, txn: &str) -> AppResult<()> {
        self.db.transactions.insert_one(doc! { "transaction_id": txn, "created_at": now() }, None).await.map_err(|e| {
            if is_duplicate_key(&e) {
                AppError::Conflict("This transaction ID is already used.".into())
            } else {
                AppError::Internal(e.to_string())
            }
        })?;
        Ok(())
    }

    async fn release_txn(&self, txn: &str) {
        let _ = self.db.transactions.delete_one(doc! { "transaction_id": txn }, None).await;
    }

    /// Checks everything that can be checked before the payment proof is stored.
    pub async fn registration_target(&self, user_id: &ObjectId, kind: &str, target_id: &ObjectId) -> AppResult<Target> {
        let target = match kind {
            "event" => {
                let event = self.db.events.find_one(doc! { "_id": target_id }, None).await?
                    .ok_or_else(|| AppError::NotFound("Event not found.".into()))?;
                if !event.get_bool("registration_open").unwrap_or(false) {
                    return Err(AppError::Validation("Registration is closed for this event.".into()));
                }
                let max_members = match event.get_document("team_size") {
                    Ok(size) => whole_number(size, "max")?,
                    Err(_) => 1,
                };
                let max_members = if max_members > 1 { max_members as usize } else { 0 };
                Target { name: event.get_str("name").unwrap_or("").to_string(), amount: whole_number(&event, "registration_fee")?, max_members }
            }
            "workshop" | "pronite" => {
                if kind == "pronite" {
                    self.ensure_open("pronitesOpen").await?;
                }
                let item = self.db.seated_coll(kind).find_one(doc! { "_id": target_id }, None).await?
                    .ok_or_else(|| AppError::NotFound(format!("This {kind} was not found.")))?;
                if whole_number(&item, "seats_left")? <= 0 {
                    return Err(sold_out(kind));
                }
                Target { name: item.get_str("title").unwrap_or("").to_string(), amount: whole_number(&item, "fee")?, max_members: 0 }
            }
            _ => return Err(AppError::Validation("Choose an event, a workshop or a pronite.".into())),
        };
        let active = doc! { "user_id": user_id, "target_id": target_id, "status": { "$in": ["pending", "approved"] } };
        if self.db.reg_coll(kind).find_one(active, None).await?.is_some() {
            return Err(AppError::Conflict(ACTIVE_TARGET.into()));
        }
        Ok(target)
    }

    /// Pronites, mess and accommodation stay closed until an admin opens them in Fest Info.
    pub async fn ensure_open(&self, switch: &str) -> AppResult<()> {
        let fest = self.db.fest_info.find_one(doc! {}, None).await?;
        if fest.is_some_and(|f| f.get_bool(switch).unwrap_or(false)) {
            Ok(())
        } else {
            Err(AppError::Validation("Registration is not open yet.".into()))
        }
    }

    pub async fn ensure_no_active_mess(&self, user_id: &ObjectId) -> AppResult<()> {
        let active = doc! { "user_id": user_id, "kind": "mess", "status": { "$in": ["pending", "approved"] } };
        match self.db.registrations.find_one(active, None).await? {
            Some(_) => Err(AppError::Conflict(ACTIVE_MESS.into())),
            None => Ok(()),
        }
    }

    /// Takes one seat, unless the last one has just gone.
    async fn claim_seat(&self, kind: &str, target_id: &ObjectId) -> AppResult<()> {
        let taken = self.db.seated_coll(kind)
            .update_one(doc! { "_id": target_id, "seats_left": { "$gt": 0 } }, doc! { "$inc": { "seats_left": -1 } }, None)
            .await?;
        if taken.modified_count == 0 {
            return Err(sold_out(kind));
        }
        Ok(())
    }

    async fn release_seat(&self, kind: &str, target_id: &ObjectId) {
        if let Err(e) = self.db.seated_coll(kind).update_one(doc! { "_id": target_id }, doc! { "$inc": { "seats_left": 1 } }, None).await {
            error!("seat not returned to {} {}: {}", kind, target_id, e);
        }
    }

    /// Stores a paid registration. The transaction ID is claimed first, so it can't pay for anything
    /// else, and given back if the registration can't be stored.
    async fn store_paid(&self, registration: Registration, taken: &str) -> AppResult<Registration> {
        let txn = registration.transaction_id.clone();
        self.claim_txn(&txn).await?;
        let stored = self.store_with_seat(registration, taken).await;
        if stored.is_err() {
            self.release_txn(&txn).await;
        }
        stored
    }

    /// Takes a seat first for workshops and pronites; other kinds have no seat limit.
    async fn store_with_seat(&self, registration: Registration, taken: &str) -> AppResult<Registration> {
        let kind = registration.kind.clone();
        let target_id = match registration.target_id {
            Some(id) if matches!(kind.as_str(), "workshop" | "pronite") => id,
            _ => return self.store(registration, false, taken).await,
        };
        self.claim_seat(&kind, &target_id).await?;
        let stored = self.store(registration, true, taken).await;
        if stored.is_err() {
            self.release_seat(&kind, &target_id).await;
        }
        stored
    }

    /// Unique indexes allow one active registration of each kind per person (per event, workshop or
    /// pronite). `taken` is the message for someone who already has one.
    async fn store(&self, mut registration: Registration, seat_held: bool, taken: &str) -> AppResult<Registration> {
        let mut document = registration.document();
        if seat_held {
            document.insert("seat_held", true); // tells a later rejection to give the seat back
        }
        match self.db.reg_coll(&registration.kind).insert_one(document, None).await {
            Ok(inserted) => registration.id = inserted.inserted_id.as_object_id(),
            Err(e) if is_duplicate_key(&e) => return Err(AppError::Conflict(taken.into())),
            Err(e) => {
                error!("{} registration insert failed: {}", registration.kind, e);
                return Err(e.into());
            }
        }
        info!("{} registration created: user={} txn={}", registration.kind, registration.user_id, registration.transaction_id);
        Ok(registration)
    }

    /// Registers for an event, workshop or pronite. Call `registration_target` first.
    pub async fn create_event_registration(
        &self,
        user_id: &ObjectId,
        kind: &str,
        target_id: &ObjectId,
        target_name: &str,
        team_name: Option<String>,
        team_members: Vec<TeamMemberReg>,
        payment: Payment,
    ) -> AppResult<Registration> {
        let registration = Registration {
            target_id: Some(*target_id),
            target_name: target_name.into(),
            team_name,
            team_members,
            ..Registration::pending(kind, user_id, payment)
        };
        self.store_paid(registration, ACTIVE_TARGET).await
    }

    pub async fn create_mess_registration(
        &self,
        user_id: &ObjectId,
        mess_option: &str,
        mess_name: &str,
        payment: Payment,
    ) -> AppResult<Registration> {
        let registration = Registration {
            mess_option: Some(mess_option.into()),
            mess_name: mess_name.into(),
            ..Registration::pending("mess", user_id, payment)
        };
        self.store_paid(registration, ACTIVE_MESS).await
    }

    pub async fn create_accommodation_registration(
        &self,
        user_id: &ObjectId,
        visit_days: i64,
        competition_names: Vec<String>,
        payment: Payment,
    ) -> AppResult<Registration> {
        let registration = Registration {
            target_name: format!("Accommodation ({} day{})", visit_days, if visit_days == 1 { "" } else { "s" }),
            visit_days,
            competition_names,
            ..Registration::pending("accommodation", user_id, payment)
        };
        self.store_paid(registration, ACTIVE_STAY).await
    }

    /// Admin-created registration: no payment proof, approved immediately.
    pub async fn admin_create_event_registration(
        &self,
        user_id: &ObjectId,
        target_id: &ObjectId,
        target_name: &str,
    ) -> AppResult<Registration> {
        if self.db.events.find_one(doc! { "_id": target_id }, None).await?.is_none() {
            return Err(AppError::NotFound("Event not found.".into()));
        }
        let registration = Registration {
            target_id: Some(*target_id),
            target_name: target_name.into(),
            ..Registration::approved("event", user_id)
        };
        self.store(registration, false, ACTIVE_TARGET).await
    }

    /// Admin-assigned mess: no payment proof, approved immediately. Still one active mess per person
    /// (enforced by the unique partial index as well as this check).
    pub async fn admin_create_mess_registration(
        &self,
        user_id: &ObjectId,
        mess_option: &str,
        mess_name: &str,
    ) -> AppResult<Registration> {
        const TAKEN: &str = "This person already has a mess registration. Reject it under Mess Regs to change it.";
        self.ensure_no_active_mess(user_id).await.map_err(|e| match e {
            AppError::Conflict(_) => AppError::Conflict(TAKEN.into()),
            other => other,
        })?;
        let registration = Registration {
            mess_option: Some(mess_option.into()),
            mess_name: mess_name.into(),
            payment_method: "admin".into(),
            ..Registration::approved("mess", user_id)
        };
        self.store(registration, false, TAKEN).await
    }

    /// Every account with a summary of its registrations (all kinds and statuses) and check-ins.
    pub async fn participants(&self) -> AppResult<Vec<serde_json::Value>> {
        use std::collections::HashMap;

        let mut regs: HashMap<ObjectId, Vec<serde_json::Value>> = HashMap::new();
        for c in self.all_collections() {
            for d in find_all(c, doc! {}, None).await? {
                let Ok(user_id) = d.get_object_id("user_id") else { continue };
                let kind = d.get_str("kind").unwrap_or("");
                let name = if kind == "mess" { d.get_str("mess_name") } else { d.get_str("target_name") }.unwrap_or("");
                regs.entry(user_id).or_default().push(serde_json::json!({
                    "id": d.get_object_id("_id").map(|id| id.to_hex()).unwrap_or_default(),
                    "kind": kind,
                    "name": name,
                    "status": d.get_str("status").unwrap_or(""),
                    "messOption": d.get_str("mess_option").ok(),
                }));
            }
        }

        let mut check_ins: HashMap<ObjectId, i64> = HashMap::new();
        let pipeline = vec![doc! { "$group": { "_id": "$user_id", "n": { "$sum": 1 } } }];
        let mut cursor = self.db.check_ins.aggregate(pipeline, None).await?;
        while cursor.advance().await? {
            let d = cursor.deserialize_current()?;
            if let Ok(id) = d.get_object_id("_id") {
                check_ins.insert(id, whole_number(&d, "n").unwrap_or(0));
            }
        }

        let options = mongodb::options::FindOptions::builder().sort(doc! { "created_at": -1 }).build();
        let mut out = Vec::new();
        for u in find_all(&self.db.users, doc! {}, options).await? {
            let Ok(id) = u.get_object_id("_id") else { continue };
            out.push(serde_json::json!({
                "id": id.to_hex(),
                "name": u.get_str("name").unwrap_or(""),
                "email": u.get_str("email").unwrap_or(""),
                "phone": u.get_str("phone").unwrap_or(""),
                "college": u.get_str("college").unwrap_or(""),
                "state": u.get_str("state").unwrap_or(""),
                "photoUrl": u.get_str("photo_url").unwrap_or(""),
                "role": u.get_str("role").unwrap_or("participant"),
                "createdAt": u.get_datetime("created_at").ok().copied().map(iso),
                "registrations": regs.remove(&id).unwrap_or_default(),
                "checkIns": check_ins.get(&id).copied().unwrap_or(0),
            }));
        }
        Ok(out)
    }

    pub async fn my_registrations(&self, user_id: &ObjectId) -> AppResult<Vec<RegistrationView>> {
        let mut out = Vec::new();
        for c in [&self.db.event_registrations, &self.db.workshop_registrations, &self.db.pronite_registrations] {
            out.extend(self.views(c, doc! { "user_id": user_id }).await?);
        }
        Ok(out)
    }

    pub async fn my_mess_registrations(&self, user_id: &ObjectId) -> AppResult<Vec<RegistrationView>> {
        self.views(&self.db.registrations, doc! { "user_id": user_id, "kind": "mess" }).await
    }

    pub async fn my_accommodation_registrations(&self, user_id: &ObjectId) -> AppResult<Vec<RegistrationView>> {
        self.views(&self.db.accommodation_registrations, doc! { "user_id": user_id }).await
    }

    async fn views(&self, collection: &Collection<Document>, filter: Document) -> AppResult<Vec<RegistrationView>> {
        let found: Vec<Registration> = find_all_as(collection, filter, None).await?;
        Ok(found.iter().map(|reg| reg.view(None)).collect())
    }

    /// Price per person per day for accommodation (env ACCOMMODATION_PRICE_PER_DAY, default 300).
    pub fn accommodation_price_per_day() -> i64 {
        std::env::var("ACCOMMODATION_PRICE_PER_DAY")
            .ok()
            .and_then(|v| v.trim().parse::<i64>().ok())
            .filter(|v| *v >= 0)
            .unwrap_or(300)
    }

    pub const ACCOMMODATION_MAX_DAYS: i64 = 7;

    pub async fn ensure_no_active_stay(&self, user_id: &ObjectId) -> AppResult<()> {
        let active = doc! { "user_id": user_id, "status": { "$in": ["pending", "approved"] } };
        match self.db.accommodation_registrations.find_one(active, None).await? {
            Some(_) => Err(AppError::Conflict(ACTIVE_STAY.into())),
            None => Ok(()),
        }
    }

    pub async fn list_registrations(&self, query: &RegistrationQuery) -> AppResult<Vec<RegistrationView>> {
        let mut filter = doc! {};
        if let Some(status) = &query.status {
            filter.insert("status", status);
        }
        if let Some(tid) = &query.target_id {
            if let Ok(oid) = oid_from_hex(tid) {
                filter.insert("target_id", oid);
            }
        }
        if let Some(mo) = &query.mess_option {
            if let Ok(oid) = oid_from_hex(mo) {
                filter.insert("mess_option", doc! { "$in": [mo, oid] });
            } else {
                filter.insert("mess_option", mo);
            }
        }

        let colls: Vec<&Collection<Document>> = match query.kind.as_deref() {
            Some("event") => vec![&self.db.event_registrations],
            Some("workshop") => vec![&self.db.workshop_registrations],
            Some("pronite") => vec![&self.db.pronite_registrations],
            Some("accommodation") => vec![&self.db.accommodation_registrations],
            Some("mess") => vec![&self.db.registrations],
            _ => self.all_collections().to_vec(),
        };

        let mut out = Vec::new();
        for c in colls {
            for d in find_all(c, filter.clone(), None).await? {
                let user = match d.get_object_id("user_id") {
                    Ok(id) => self.user(&id).await?,
                    Err(_) => None,
                };
                out.push(bson::from_document::<Registration>(d)?.view(user.as_ref()));
            }
        }
        Ok(out)
    }

    async fn user(&self, id: &ObjectId) -> AppResult<Option<User>> {
        let found = self.db.users.find_one(doc! { "_id": id }, None).await?;
        Ok(found.map(bson::from_document).transpose()?)
    }

    pub async fn decide_registration(&self, id: &str, action: &str, reason: Option<&str>) -> AppResult<RegistrationView> {
        let oid = oid_from_hex(id).map_err(|_| AppError::NotFound("Invalid registration id.".into()))?;
        let status = match action {
            "approve" => "approved",
            "reject"  => "rejected",
            other     => return Err(AppError::Validation(format!("Invalid action: {}", other))),
        };
        let now = now();
        let mut set_doc = doc! { "status": status, "updated_at": now };
        if let Some(r) = reason {
            set_doc.insert("rejection_reason", r);
        }
        let opts = mongodb::options::FindOneAndUpdateOptions::builder()
            .return_document(mongodb::options::ReturnDocument::After)
            .build();
        let mut doc_found = None;
        for c in self.all_collections() {
            if let Some(d) = c
                .find_one_and_update(doc! { "_id": oid, "status": "pending" }, doc! { "$set": set_doc.clone() }, opts.clone())
                .await?
            {
                doc_found = Some(d);
                break;
            }
        }
        let doc = doc_found;
        match doc {
            Some(d) => {
                let seat_held = d.get_bool("seat_held").unwrap_or(false);
                let reg: Registration = bson::from_document(d)?;
                // A rejected payment shouldn't keep its transaction ID locked: let the user
                // re-submit (e.g. with a corrected ID) or the real owner of that ID use it.
                if status == "rejected" {
                    self.release_txn(reg.transaction_id.trim()).await;
                    if let (true, Some(target_id)) = (seat_held, &reg.target_id) {
                        self.release_seat(&reg.kind, target_id).await;
                    }
                }
                let user = self.user(&reg.user_id).await?;
                Ok(reg.view(user.as_ref()))
            }
            None => match self.find_registration(&oid).await? {
                Some(d) => Err(AppError::Conflict(format!(
                    "This registration was already {}.",
                    d.get_str("status").unwrap_or("decided")
                ))),
                None => Err(AppError::NotFound("Registration not found.".into())),
            },
        }
    }

    /// Finds a registration of any kind by its ID.
    pub async fn find_registration(&self, id: &ObjectId) -> AppResult<Option<Document>> {
        for c in self.all_collections() {
            if let Some(d) = c.find_one(doc! { "_id": id }, None).await? {
                return Ok(Some(d));
            }
        }
        Ok(None)
    }

    /// A user's pending and approved registrations of every kind.
    pub async fn active_for_user(&self, user_id: &ObjectId) -> AppResult<Vec<Document>> {
        let mut out = Vec::new();
        for c in self.all_collections() {
            out.extend(find_all(c, doc! { "user_id": user_id, "status": { "$in": ["pending", "approved"] } }, None).await?);
        }
        Ok(out)
    }

    /// In the order items appear on the check-in page.
    fn all_collections(&self) -> [&Collection<Document>; 5] {
        [
            &self.db.pronite_registrations,
            &self.db.registrations,
            &self.db.event_registrations,
            &self.db.workshop_registrations,
            &self.db.accommodation_registrations,
        ]
    }

    pub async fn export_csv(&self) -> AppResult<String> {
        let mut registrations: Vec<Registration> = Vec::new();
        for c in self.all_collections() {
            registrations.extend(find_all_as(c, doc! {}, None).await?);
        }
        let mut rows: Vec<(String, String)> = Vec::new();
        for reg in registrations {
            let user = self.db.users.find_one(doc! { "_id": reg.user_id }, None).await?.unwrap_or_default();
            let user_text = |key: &str| user.get_str(key).unwrap_or("").to_string();
            let target = if reg.kind == "mess" { reg.mess_name } else { reg.target_name };
            let team_members: Vec<&str> = reg.team_members.iter().map(|m| m.name.as_str()).collect();
            let sort_key = format!("{}:{}", reg.kind, target.to_lowercase());
            let row = [
                reg.id.map(|o| o.to_hex()).unwrap_or_default(),
                user_text("name"),
                user_text("email"),
                user_text("phone"),
                user_text("college"),
                reg.kind,
                target,
                reg.transaction_id,
                reg.amount.to_string(),
                reg.payment_method,
                reg.status,
                reg.created_at.map(iso).unwrap_or_default(),
                reg.team_name.unwrap_or_default(),
                team_members.join("; "),
                reg.screenshot_url,
            ];
            rows.push((sort_key, row.map(|value| csv_cell(&value)).join(",")));
        }
        rows.sort_by(|left, right| left.0.cmp(&right.0));
        let mut csv = vec![
            "registration_id,participant_name,email,phone,college,registration_type,event_or_option,transaction_number,amount,payment_method,status,registered_at,team_name,team_members,payment_proof_url".to_string(),
        ];
        csv.extend(rows.into_iter().map(|(_, row)| row));
        Ok(csv.join("\n"))
    }
}

fn sold_out(kind: &str) -> AppError {
    AppError::Validation(format!("This {kind} is sold out."))
}

const ACTIVE_TARGET: &str = "You are already registered for this.";
const ACTIVE_MESS: &str = "You already have a mess registration. Check your profile for its status.";
const ACTIVE_STAY: &str = "You already have an accommodation booking. Check your profile for its status.";

/// Reads a fee or seat count whatever numeric type it was stored as. Anything else is an error:
/// treating an unreadable fee as 0 would hand out a paid item for free.
pub(crate) fn whole_number(d: &Document, key: &str) -> AppResult<i64> {
    match d.get(key) {
        Some(bson::Bson::Int32(n)) => Ok(i64::from(*n)),
        Some(bson::Bson::Int64(n)) => Ok(*n),
        Some(bson::Bson::Double(n)) if n.is_finite() => Ok(n.ceil() as i64),
        other => Err(AppError::Internal(format!("{key} is not a number: {other:?}"))),
    }
}

fn csv_cell(value: &str) -> String {
    let escaped = value.replace('"', "\"\"");
    format!("\"{}\"", escaped)
}

pub(crate) fn is_duplicate_key(e: &mongodb::error::Error) -> bool {
    let msg = e.to_string();
    msg.contains("E11000") || msg.contains("duplicate key")
}

/// The address printed into QR codes.
pub(crate) fn site_url() -> String {
    let front = std::env::var("CORS_ORIGIN").unwrap_or_else(|_| "http://localhost:5173".into());
    front.trim().trim_end_matches('/').to_string()
}

/// A QR image that opens `path` on this site.
pub(crate) fn generate_qr_url(path: &str) -> String {
    let payload = format!("{}{}", site_url(), path);
    generate_qr_png_data_url(&payload).unwrap_or_default()
}

fn generate_qr_png_data_url(payload: &str) -> Option<String> {
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    use image::ImageEncoder;
    use qrcode::QrCode;

    let code = QrCode::new(payload.as_bytes()).ok()?;
    let module_count = code.width();
    let scale = 8usize;
    let border = 4usize;
    let size = (module_count + border * 2) * scale;
    let mut pixels = vec![255u8; size * size];
    for (y, row) in code.to_colors().chunks(module_count).enumerate() {
        for (x, color) in row.iter().enumerate() {
            let dark = matches!(color, qrcode::Color::Dark);
            if dark {
                let left = (x + border) * scale;
                let top = (y + border) * scale;
                for py in top..top + scale {
                    for px in left..left + scale {
                        let i = py * size + px;
                        pixels[i] = 0;
                    }
                }
            }
        }
    }
    let mut png = Vec::new();
    image::codecs::png::PngEncoder::new(&mut png)
        .write_image(&pixels, size as u32, size as u32, image::ExtendedColorType::L8)
        .ok()?;
    Some(format!("data:image/png;base64,{}", STANDARD.encode(png)))
}

#[cfg(test)]
mod tests {
    use super::whole_number;
    use bson::doc;

    #[test]
    fn fees_are_read_from_any_numeric_type_and_never_default_to_free() {
        let d = doc! { "a": 150_i32, "b": 150_i64, "c": 149.5, "zero": 0_i64, "text": "150", "null": null };
        for key in ["a", "b", "c"] {
            assert_eq!(whole_number(&d, key).unwrap(), 150, "{key}");
        }
        assert_eq!(whole_number(&d, "zero").unwrap(), 0);
        for key in ["text", "null", "missing"] {
            assert!(whole_number(&d, key).is_err(), "{key}");
        }
    }
}

/// Registering and paying, against a real MongoDB. Each test makes its own database and drops it:
/// `TEST_MONGODB_URI=mongodb://localhost:27017 cargo test -- --ignored`
#[cfg(test)]
mod database_tests {
    use std::future::Future;

    use super::*;
    use crate::config::Config;

    async fn with_service<F, Fut>(test: F)
    where
        F: FnOnce(RegistrationService) -> Fut,
        Fut: Future<Output = ()> + Send + 'static,
    {
        let config = Config {
            mongodb_uri: std::env::var("TEST_MONGODB_URI").expect("set TEST_MONGODB_URI"),
            db_name: format!("xpecto_test_{}", uuid::Uuid::new_v4().simple()),
            ..Config::from_env().unwrap()
        };
        let db = AppDatabase::connect(&config).await.unwrap();
        let outcome = tokio::spawn(test(RegistrationService::new(db.clone()))).await;
        db.client.database(&config.db_name).drop(None).await.unwrap();
        outcome.unwrap();
    }

    async fn workshop_with_seats(service: &RegistrationService, seats: i64) -> ObjectId {
        let id = ObjectId::new();
        service.db.workshops.insert_one(doc! { "_id": id, "title": "Rust", "fee": 100_i64, "seats_left": seats }, None).await.unwrap();
        id
    }

    async fn seats_left(service: &RegistrationService, workshop: &ObjectId) -> i64 {
        let found = service.db.workshops.find_one(doc! { "_id": workshop }, None).await.unwrap().unwrap();
        whole_number(&found, "seats_left").unwrap()
    }

    fn paid(txn: &str) -> Payment {
        Payment { transaction_id: txn.into(), method: "upi".into(), screenshot_url: "/uploads/proof.png".into(), amount: 100 }
    }

    async fn register(service: &RegistrationService, user: &ObjectId, kind: &str, target: &ObjectId, txn: &str) -> AppResult<Registration> {
        service.create_event_registration(user, kind, target, "Rust", None, vec![], paid(txn)).await
    }

    async fn book_stay(service: &RegistrationService, user: &ObjectId, txn: &str) -> AppResult<Registration> {
        service.create_accommodation_registration(user, 2, vec![], paid(txn)).await
    }

    async fn join_mess(service: &RegistrationService, user: &ObjectId, txn: &str) -> AppResult<Registration> {
        service.create_mess_registration(user, "veg", "Veg", paid(txn)).await
    }

    fn conflict(result: AppResult<Registration>) -> String {
        match result {
            Err(AppError::Conflict(message)) => message,
            other => panic!("expected a conflict, got {other:?}"),
        }
    }

    #[tokio::test]
    #[ignore = "needs MongoDB"]
    async fn a_transaction_id_pays_for_one_thing_only() {
        with_service(|service| async move {
            let (ann, bob) = (ObjectId::new(), ObjectId::new());
            register(&service, &ann, "event", &ObjectId::new(), "TXN-1").await.unwrap();
            for result in [
                register(&service, &bob, "event", &ObjectId::new(), "TXN-1").await,
                join_mess(&service, &ann, "TXN-1").await,
                book_stay(&service, &bob, "TXN-1").await,
            ] {
                assert_eq!(conflict(result), "This transaction ID is already used.");
            }
            assert!(service.active_for_user(&bob).await.unwrap().is_empty());
        })
        .await;
    }

    #[tokio::test]
    #[ignore = "needs MongoDB"]
    async fn a_failed_registration_gives_back_its_seat_and_transaction_id() {
        with_service(|service| async move {
            let (ann, bob, workshop) = (ObjectId::new(), ObjectId::new(), workshop_with_seats(&service, 5).await);
            register(&service, &ann, "workshop", &workshop, "TXN-1").await.unwrap();
            assert_eq!(conflict(register(&service, &ann, "workshop", &workshop, "TXN-2").await), "You are already registered for this.");
            assert_eq!(seats_left(&service, &workshop).await, 4);

            join_mess(&service, &ann, "TXN-3").await.unwrap();
            assert_eq!(conflict(join_mess(&service, &ann, "TXN-4").await), ACTIVE_MESS);
            book_stay(&service, &ann, "TXN-5").await.unwrap();
            assert_eq!(conflict(book_stay(&service, &ann, "TXN-6").await), ACTIVE_STAY);

            // The IDs from the failed attempts are free for whoever really paid with them.
            register(&service, &bob, "workshop", &workshop, "TXN-2").await.unwrap();
            join_mess(&service, &bob, "TXN-4").await.unwrap();
            book_stay(&service, &bob, "TXN-6").await.unwrap();
        })
        .await;
    }

    #[tokio::test]
    #[ignore = "needs MongoDB"]
    async fn two_people_cannot_take_the_last_seat() {
        with_service(|service| async move {
            let (ann, bob, workshop) = (ObjectId::new(), ObjectId::new(), workshop_with_seats(&service, 1).await);
            let (a, b) = tokio::join!(
                register(&service, &ann, "workshop", &workshop, "TXN-1"),
                register(&service, &bob, "workshop", &workshop, "TXN-2"),
            );
            let loser = match (a, b) {
                (Ok(_), Err(AppError::Validation(message))) => (bob, "TXN-2", message),
                (Err(AppError::Validation(message)), Ok(_)) => (ann, "TXN-1", message),
                other => panic!("exactly one should get the seat: {other:?}"),
            };
            assert_eq!(loser.2, "This workshop is sold out.");
            assert_eq!(seats_left(&service, &workshop).await, 0);
            book_stay(&service, &loser.0, loser.1).await.unwrap();
        })
        .await;
    }

    #[tokio::test]
    #[ignore = "needs MongoDB"]
    async fn a_rejected_registration_can_be_redone_with_the_same_payment() {
        with_service(|service| async move {
            let (ann, workshop) = (ObjectId::new(), workshop_with_seats(&service, 1).await);
            let first = register(&service, &ann, "workshop", &workshop, "TXN-1").await.unwrap();
            assert_eq!(first.status, "pending");
            let rejected = service.decide_registration(&first.id.unwrap().to_hex(), "reject", Some("blurry")).await.unwrap();
            assert_eq!((rejected.status.as_str(), rejected.rejection_reason.as_deref()), ("rejected", Some("blurry")));
            assert_eq!(seats_left(&service, &workshop).await, 1);
            register(&service, &ann, "workshop", &workshop, "TXN-1").await.unwrap();
            assert_eq!(seats_left(&service, &workshop).await, 0);
        })
        .await;
    }

    #[tokio::test]
    #[ignore = "needs MongoDB"]
    async fn admins_register_people_without_payment() {
        with_service(|service| async move {
            let (ann, event) = (ObjectId::new(), ObjectId::new());
            service.db.events.insert_one(doc! { "_id": event, "slug": "robo", "name": "Robo Race" }, None).await.unwrap();
            let made = service.admin_create_event_registration(&ann, &event, "Robo Race").await.unwrap();
            assert_eq!((made.status.as_str(), made.amount), ("approved", 0));
            assert_eq!(conflict(service.admin_create_event_registration(&ann, &event, "Robo Race").await), "You are already registered for this.");
            service.admin_create_mess_registration(&ann, "veg", "Veg").await.unwrap();
            assert!(conflict(service.admin_create_mess_registration(&ann, "veg", "Veg").await).starts_with("This person already has a mess"));
            assert_eq!(service.active_for_user(&ann).await.unwrap().len(), 2);
        })
        .await;
    }
}
