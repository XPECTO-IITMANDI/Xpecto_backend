use bson::DateTime;
use mongodb::bson::{doc, oid::ObjectId};
use tracing::{error, info};

use crate::database::{AppDatabase, now, oid_from_hex};
use crate::errors::{AppError, AppResult};
use crate::models::registration::{Registration, RegistrationQuery, RegistrationView, TeamMemberReg};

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
        self.db
            .transactions
            .insert_one(doc! { "transaction_id": txn, "created_at": now() }, None)
            .await
            .map_err(|e| {
                if is_duplicate_key(&e) {
                    AppError::Conflict("This transaction ID is already used.".into())
                } else {
                    AppError::Internal(e.to_string())
                }
            })?;
        Ok(())
    }

    async fn release_txn(&self, txn: &str) {
        let _ = self
            .db
            .transactions
            .delete_one(doc! { "transaction_id": txn }, None)
            .await;
    }

    fn to_view(
        &self,
        d: mongodb::bson::Document,
        user: Option<&crate::models::user::User>,
    ) -> AppResult<RegistrationView> {
        let reg: Registration = bson::from_bson(bson::Bson::Document(d))
            .map_err(|e| AppError::Internal(e.to_string()))?;
        Ok(reg.view(user))
    }

    /// Checks everything that can be checked before the payment proof is stored.
    pub async fn registration_target(&self, user_id: &ObjectId, kind: &str, target_id: &ObjectId) -> AppResult<Target> {
        let target = match kind {
            "event" => {
                let event = self.db.events.find_one(doc! { "_id": target_id }, None).await
                    .map_err(|e| AppError::Internal(e.to_string()))?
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
                let item = self.db.seated_coll(kind).find_one(doc! { "_id": target_id }, None).await
                    .map_err(|e| AppError::Internal(e.to_string()))?
                    .ok_or_else(|| AppError::NotFound(format!("This {kind} was not found.")))?;
                if whole_number(&item, "seats_left")? <= 0 {
                    return Err(sold_out(kind));
                }
                Target { name: item.get_str("title").unwrap_or("").to_string(), amount: whole_number(&item, "fee")?, max_members: 0 }
            }
            _ => return Err(AppError::Validation("Choose an event, a workshop or a pronite.".into())),
        };
        let active = doc! { "user_id": user_id, "target_id": target_id, "status": { "$in": ["pending", "approved"] } };
        if self.db.reg_coll(kind).find_one(active, None).await.map_err(|e| AppError::Internal(e.to_string()))?.is_some() {
            return Err(AppError::Conflict("You are already registered for this.".into()));
        }
        Ok(target)
    }

    /// Pronites, mess and accommodation stay closed until an admin opens them in Fest Info.
    pub async fn ensure_open(&self, switch: &str) -> AppResult<()> {
        let fest = self.db.fest_info.find_one(doc! {}, None).await.map_err(|e| AppError::Internal(e.to_string()))?;
        if fest.is_some_and(|f| f.get_bool(switch).unwrap_or(false)) {
            Ok(())
        } else {
            Err(AppError::Validation("Registration is not open yet.".into()))
        }
    }

    pub async fn ensure_no_active_mess(&self, user_id: &ObjectId) -> AppResult<()> {
        let active = doc! { "user_id": user_id, "kind": "mess", "status": { "$in": ["pending", "approved"] } };
        match self.db.registrations.find_one(active, None).await.map_err(|e| AppError::Internal(e.to_string()))? {
            Some(_) => Err(AppError::Conflict(ACTIVE_MESS.into())),
            None => Ok(()),
        }
    }

    /// Takes one seat, unless the last one has just gone.
    async fn claim_seat(&self, kind: &str, target_id: &ObjectId) -> AppResult<()> {
        let taken = self.db.seated_coll(kind)
            .update_one(doc! { "_id": target_id, "seats_left": { "$gt": 0 } }, doc! { "$inc": { "seats_left": -1 } }, None)
            .await
            .map_err(|e| AppError::Internal(e.to_string()))?;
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

    /// Create an event/workshop/pronite registration. Call `registration_target` first.
    /// Duplicate prevention relies on unique indexes:
    ///  - transaction_id globally unique  -> 409 DUPLICATE_TRANSACTION
    ///  - (user_id, target_id) unique among pending/approved only -> 409 ALREADY_REGISTERED
    ///    (a rejected registration can be redone; its transaction ID is released on reject)
    pub async fn create_event_registration(
        &self,
        user_id: &ObjectId,
        kind: &str,
        target_id: &ObjectId,
        target_name: &str,
        transaction_id: &str,
        screenshot_url: &str,
        amount: i64,
        team_name: Option<String>,
        team_members: Vec<TeamMemberReg>,
        payment_method: &str,
    ) -> AppResult<Registration> {
        self.claim_txn(transaction_id.trim()).await?;
        let takes_seat = matches!(kind, "workshop" | "pronite");
        if takes_seat {
            if let Err(e) = self.claim_seat(kind, target_id).await {
                self.release_txn(transaction_id.trim()).await;
                return Err(e);
            }
        }

        let now = now();
        let doc = doc! {
            "kind": kind,
            "user_id": user_id,
            "target_id": target_id,
            "target_name": target_name,
            "transaction_id": transaction_id,
            "screenshot_url": screenshot_url,
            "status": "pending",
            "amount": amount,
            "payment_method": payment_method,
            "seat_held": takes_seat,
                    "team_name": team_name.clone(),
                    "team_members": team_members
                .iter()
                .map(|m| doc! { "name": &m.name })
                .collect::<Vec<_>>(),
            "created_at": now,
            "updated_at": now,
        };

        match self.db.reg_coll(kind).insert_one(doc, None).await {
            Ok(insert) => {
                info!(
                    "registration created: user={} kind={} target={} txn={}",
                    user_id, kind, target_id, transaction_id
                );
                Ok(Registration {
                    id: insert.inserted_id.as_object_id(),
                    kind: kind.to_string(),
                    user_id: *user_id,
                    target_id: Some(*target_id),
                    target_name: target_name.to_string(),
                    mess_option: None,
                    mess_name: String::new(),
                    transaction_id: transaction_id.to_string(),
                    screenshot_url: screenshot_url.to_string(),
                    status: "pending".to_string(),
                    amount,
                    team_name,
                    team_members,
                    rejection_reason: None,
                    visit_days: 0,
                    competition_names: vec![],
                    payment_method: payment_method.to_string(),
                    created_at: Some(now),
                    updated_at: Some(now),
                })
            }
            Err(e) => {
                self.release_txn(transaction_id.trim()).await;
                if takes_seat {
                    self.release_seat(kind, target_id).await;
                }
                if is_duplicate_key(&e) {
                    return Err(AppError::Conflict("You are already registered for this.".into()));
                }
                error!("registration insert failed: {}", e);
                Err(AppError::Internal(e.to_string()))
            }
        }
    }

    /// Admin-created registration: no payment proof, approved immediately.
    pub async fn admin_create_event_registration(
        &self,
        user_id: &ObjectId,
        target_id: &ObjectId,
        target_name: &str,
    ) -> AppResult<Registration> {
        let _ = self
            .db
            .events
            .find_one(doc! { "_id": target_id }, None)
            .await
            .map_err(|e| AppError::Internal(e.to_string()))?
            .ok_or_else(|| AppError::NotFound("Event not found.".into()))?;
        let now = now();
        let doc = doc! {
            "kind": "event",
            "user_id": user_id,
            "target_id": target_id,
            "target_name": target_name,
            "transaction_id": "",
            "screenshot_url": "",
            "status": "approved",
            "amount": 0,
            "payment_method": "",
            "team_name": None::<String>,
            "team_members": Vec::<bson::Document>::new(),
            "created_at": now,
            "updated_at": now,
        };
        let result = self
            .db
            .reg_coll("event")
            .insert_one(doc, None)
            .await
            .map_err(|e| {
                if is_duplicate_key(&e) {
                    AppError::Conflict("You are already registered for this.".into())
                } else {
                    AppError::Internal(e.to_string())
                }
            })?;
        let id = result.inserted_id.as_object_id().unwrap_or_default();
        info!("admin registration: user={} target={}", user_id, target_id);

        Ok(Registration {
            id: Some(id),
            kind: "event".to_string(),
            user_id: *user_id,
            target_id: Some(*target_id),
            target_name: target_name.to_string(),
            mess_option: None,
            mess_name: String::new(),
            transaction_id: String::new(),
            screenshot_url: String::new(),
            status: "approved".to_string(),
            amount: 0,
            team_name: None,
            team_members: Vec::new(),
            rejection_reason: None,
            visit_days: 0,
            competition_names: Vec::new(),
            payment_method: String::new(),
            created_at: Some(now),
            updated_at: Some(now),
        })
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
        let now = now();
        let doc = doc! {
            "kind": "mess",
            "user_id": user_id,
            "mess_option": mess_option,
            "mess_name": mess_name,
            "transaction_id": "",
            "screenshot_url": "",
            "status": "approved",
            "amount": 0,
            "payment_method": "admin",
            "created_at": now,
            "updated_at": now,
        };
        let insert = self.db.registrations.insert_one(doc, None).await.map_err(|e| {
            if is_duplicate_key(&e) {
                AppError::Conflict(TAKEN.into())
            } else {
                AppError::Internal(e.to_string())
            }
        })?;
        info!("admin mess assignment: user={} option={}", user_id, mess_option);
        Ok(Registration {
            id: insert.inserted_id.as_object_id(),
            kind: "mess".to_string(),
            user_id: *user_id,
            target_id: None,
            target_name: String::new(),
            mess_option: Some(mess_option.to_owned()),
            mess_name: mess_name.to_string(),
            transaction_id: String::new(),
            screenshot_url: String::new(),
            status: "approved".to_string(),
            amount: 0,
            team_name: None,
            team_members: vec![],
            rejection_reason: None,
            visit_days: 0,
            competition_names: vec![],
            payment_method: "admin".to_string(),
            created_at: Some(now),
            updated_at: Some(now),
        })
    }

    /// Every account with a summary of its registrations (all kinds and statuses) and check-ins.
    pub async fn participants(&self) -> AppResult<Vec<serde_json::Value>> {
        use std::collections::HashMap;
        let internal = |e: mongodb::error::Error| AppError::Internal(e.to_string());

        let mut regs: HashMap<ObjectId, Vec<serde_json::Value>> = HashMap::new();
        for c in self.all_collections() {
            let mut cursor = c.find(doc! {}, None).await.map_err(internal)?;
            while cursor.advance().await.map_err(internal)? {
                let d = cursor.deserialize_current().map_err(internal)?;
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
        let mut cursor = self.db.check_ins.aggregate(pipeline, None).await.map_err(internal)?;
        while cursor.advance().await.map_err(internal)? {
            let d = cursor.deserialize_current().map_err(internal)?;
            if let Ok(id) = d.get_object_id("_id") {
                check_ins.insert(id, whole_number(&d, "n").unwrap_or(0));
            }
        }

        let options = mongodb::options::FindOptions::builder().sort(doc! { "created_at": -1 }).build();
        let mut cursor = self.db.users.find(doc! {}, options).await.map_err(internal)?;
        let mut out = Vec::new();
        while cursor.advance().await.map_err(internal)? {
            let u = cursor.deserialize_current().map_err(internal)?;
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
                "createdAt": u.get_datetime("created_at").ok().map(|d| d.to_rfc3339_string()),
                "registrations": regs.remove(&id).unwrap_or_default(),
                "checkIns": check_ins.get(&id).copied().unwrap_or(0),
            }));
        }
        Ok(out)
    }

    /// Create a mess registration.
    pub async fn create_mess_registration(
        &self,
        user_id: &ObjectId,
        mess_option: &str,
        mess_name: &str,
        transaction_id: &str,
        screenshot_url: &str,
        amount: i64,
        payment_method: &str,
    ) -> AppResult<Registration> {
        self.claim_txn(transaction_id.trim()).await?;

        let now = now();
        let doc = doc! {
            "kind": "mess",
            "user_id": user_id,
            "mess_option": mess_option,
            "mess_name": mess_name,
            "transaction_id": transaction_id,
            "screenshot_url": screenshot_url,
            "status": "pending",
            "amount": amount,
            "payment_method": payment_method,
            "created_at": now,
            "updated_at": now,
        };

        match self.db.registrations.insert_one(doc, None).await {
            Ok(insert) => {
                info!(
                    "mess registration created: user={} option={} txn={}",
                    user_id, mess_option, transaction_id
                );
                Ok(Registration {
                    id: insert.inserted_id.as_object_id(),
                    kind: "mess".to_string(),
                    user_id: *user_id,
                    target_id: None,
                    target_name: String::new(),
                    mess_option: Some(mess_option.to_owned()),
                    mess_name: mess_name.to_string(),
                    transaction_id: transaction_id.to_string(),
                    screenshot_url: screenshot_url.to_string(),
                    status: "pending".to_string(),
                    amount,
                    team_name: None,
                    team_members: vec![],
                    rejection_reason: None,
                    visit_days: 0,
                    competition_names: vec![],
                    payment_method: payment_method.to_string(),
                    created_at: Some(now),
                    updated_at: Some(now),
                })
            }
            Err(e) => {
                self.release_txn(transaction_id.trim()).await;
                if is_duplicate_key(&e) {
                    return Err(AppError::Conflict(ACTIVE_MESS.into()));
                }
                error!("mess registration insert failed: {}", e);
                Err(AppError::Internal(e.to_string()))
            }
        }
    }

    pub async fn my_registrations(&self, user_id: &ObjectId) -> AppResult<Vec<RegistrationView>> {
        let mut out = Vec::new();
        for c in [&self.db.event_registrations, &self.db.workshop_registrations, &self.db.pronite_registrations] {
            let mut cursor = c
                .find(doc! { "user_id": user_id }, None)
                .await
                .map_err(|e| AppError::Internal(e.to_string()))?;
            while cursor.advance().await.map_err(|e| AppError::Internal(e.to_string()))? {
                let d = cursor.deserialize_current().map_err(|e| AppError::Internal(e.to_string()))?;
                out.push(self.to_view(d, None)?);
            }
        }
        Ok(out)
    }

    pub async fn my_mess_registrations(&self, user_id: &ObjectId) -> AppResult<Vec<RegistrationView>> {
        let mut cursor = self
            .db
            .registrations
            .find(doc! { "user_id": user_id, "kind": "mess" }, None)
            .await
            .map_err(|e| AppError::Internal(e.to_string()))?;
        let mut out = Vec::new();
        while cursor.advance().await.map_err(|e| AppError::Internal(e.to_string()))? {
            let d = cursor.deserialize_current().map_err(|e| AppError::Internal(e.to_string()))?;
            out.push(self.to_view(d, None)?);
        }
        Ok(out)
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
        match self.db.accommodation_registrations.find_one(active, None).await.map_err(|e| AppError::Internal(e.to_string()))? {
            Some(_) => Err(AppError::Conflict(ACTIVE_STAY.into())),
            None => Ok(()),
        }
    }

    /// Create an accommodation booking (stored in `accommodation_registrations`).
    /// Goes through the same pending -> approve/reject admin flow as everything else.
    pub async fn create_accommodation_registration(
        &self,
        user_id: &ObjectId,
        visit_days: i64,
        competition_names: Vec<String>,
        payment_method: &str,
        transaction_id: &str,
        screenshot_url: &str,
    ) -> AppResult<Registration> {
        let amount = visit_days * Self::accommodation_price_per_day();
        let target_name = format!("Accommodation ({} day{})", visit_days, if visit_days == 1 { "" } else { "s" });
        self.claim_txn(transaction_id.trim()).await?;

        let now = now();
        let doc = doc! {
            "kind": "accommodation",
            "user_id": user_id,
            "target_name": &target_name,
            "transaction_id": transaction_id.trim(),
            "screenshot_url": screenshot_url,
            "status": "pending",
            "amount": amount,
            "visit_days": visit_days,
            "competition_names": competition_names.clone(),
            "payment_method": payment_method,
            "created_at": now,
            "updated_at": now,
        };

        match self.db.accommodation_registrations.insert_one(doc, None).await {
            Ok(insert) => {
                info!(
                    "accommodation booking created: user={} days={} txn={}",
                    user_id, visit_days, transaction_id
                );
                Ok(Registration {
                    id: insert.inserted_id.as_object_id(),
                    kind: "accommodation".to_string(),
                    user_id: *user_id,
                    target_id: None,
                    target_name,
                    mess_option: None,
                    mess_name: String::new(),
                    transaction_id: transaction_id.trim().to_string(),
                    screenshot_url: screenshot_url.to_string(),
                    status: "pending".to_string(),
                    amount,
                    team_name: None,
                    team_members: vec![],
                    rejection_reason: None,
                    visit_days,
                    competition_names,
                    payment_method: payment_method.to_string(),
                    created_at: Some(now),
                    updated_at: Some(now),
                })
            }
            Err(e) => {
                self.release_txn(transaction_id.trim()).await;
                if is_duplicate_key(&e) {
                    return Err(AppError::Conflict(ACTIVE_STAY.into()));
                }
                error!("accommodation insert failed: {}", e);
                Err(AppError::Internal(e.to_string()))
            }
        }
    }

    pub async fn my_accommodation_registrations(&self, user_id: &ObjectId) -> AppResult<Vec<RegistrationView>> {
        let mut cursor = self
            .db
            .accommodation_registrations
            .find(doc! { "user_id": user_id }, None)
            .await
            .map_err(|e| AppError::Internal(e.to_string()))?;
        let mut out = Vec::new();
        while cursor.advance().await.map_err(|e| AppError::Internal(e.to_string()))? {
            let d = cursor.deserialize_current().map_err(|e| AppError::Internal(e.to_string()))?;
            out.push(self.to_view(d, None)?);
        }
        Ok(out)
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

        let colls: Vec<&mongodb::Collection<mongodb::bson::Document>> = match query.kind.as_deref() {
            Some("event") => vec![&self.db.event_registrations],
            Some("workshop") => vec![&self.db.workshop_registrations],
            Some("pronite") => vec![&self.db.pronite_registrations],
            Some("accommodation") => vec![&self.db.accommodation_registrations],
            Some("mess") => vec![&self.db.registrations],
            _ => self.all_collections().to_vec(),
        };

        let mut out = Vec::new();
        for c in colls {
            let mut cursor = c
                .find(filter.clone(), None)
                .await
                .map_err(|e| AppError::Internal(e.to_string()))?;
            while cursor.advance().await.map_err(|e| AppError::Internal(e.to_string()))? {
                let d = cursor.deserialize_current().map_err(|e| AppError::Internal(e.to_string()))?;
                let uid = d.get_object_id("user_id").ok();
                let user: Option<crate::models::user::User> = match uid {
                    Some(u) => self
                        .db
                        .users
                        .find_one(doc! { "_id": u }, None)
                        .await
                        .map_err(|e| AppError::Internal(e.to_string()))?
                        .map(|x| bson::from_bson(bson::Bson::Document(x)))
                        .transpose()
                        .map_err(|e| AppError::Internal(e.to_string()))?,
                    None => None,
                };
                out.push(self.to_view(d, user.as_ref())?);
            }
        }
        Ok(out)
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
                .await
                .map_err(|e| AppError::Internal(e.to_string()))?
            {
                doc_found = Some(d);
                break;
            }
        }
        let doc = doc_found;
        match doc {
            Some(d) => {
                let seat_held = d.get_bool("seat_held").unwrap_or(false);
                let reg: Registration = bson::from_bson(bson::Bson::Document(d))
                    .map_err(|e| AppError::Internal(e.to_string()))?;
                // A rejected payment shouldn't keep its transaction ID locked: let the user
                // re-submit (e.g. with a corrected ID) or the real owner of that ID use it.
                if status == "rejected" {
                    self.release_txn(reg.transaction_id.trim()).await;
                    if let (true, Some(target_id)) = (seat_held, &reg.target_id) {
                        self.release_seat(&reg.kind, target_id).await;
                    }
                }
                let user_doc = self
                    .db
                    .users
                    .find_one(doc! { "_id": reg.user_id }, None)
                    .await
                    .map_err(|e| AppError::Internal(e.to_string()))?;
                let user: Option<crate::models::user::User> = user_doc
                    .map(|d| bson::from_bson(bson::Bson::Document(d)))
                    .transpose()
                    .map_err(|e| AppError::Internal(e.to_string()))?;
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
    pub async fn find_registration(&self, id: &ObjectId) -> AppResult<Option<mongodb::bson::Document>> {
        for c in self.all_collections() {
            if let Some(d) = c.find_one(doc! { "_id": id }, None).await.map_err(|e| AppError::Internal(e.to_string()))? {
                return Ok(Some(d));
            }
        }
        Ok(None)
    }

    /// A user's pending and approved registrations of every kind.
    pub async fn active_for_user(&self, user_id: &ObjectId) -> AppResult<Vec<mongodb::bson::Document>> {
        let mut out = Vec::new();
        for c in self.all_collections() {
            let mut cursor = c
                .find(doc! { "user_id": user_id, "status": { "$in": ["pending", "approved"] } }, None)
                .await
                .map_err(|e| AppError::Internal(e.to_string()))?;
            while cursor.advance().await.map_err(|e| AppError::Internal(e.to_string()))? {
                out.push(cursor.deserialize_current().map_err(|e| AppError::Internal(e.to_string()))?);
            }
        }
        Ok(out)
    }

    /// In the order items appear on the check-in page.
    fn all_collections(&self) -> [&mongodb::Collection<mongodb::bson::Document>; 5] {
        [
            &self.db.pronite_registrations,
            &self.db.registrations,
            &self.db.event_registrations,
            &self.db.workshop_registrations,
            &self.db.accommodation_registrations,
        ]
    }

    pub async fn export_csv(&self) -> AppResult<String> {
        let mut rows: Vec<(String, String)> = Vec::new();
        for c in self.all_collections() {
        let mut cursor = c
            .find(doc! {}, None)
            .await
            .map_err(|e| AppError::Internal(e.to_string()))?;
        while cursor.advance().await.map_err(|e| AppError::Internal(e.to_string()))? {
            let doc = cursor.deserialize_current().map_err(|e| AppError::Internal(e.to_string()))?;
            let reg: Registration = bson::from_bson(bson::Bson::Document(doc))
                .map_err(|e| AppError::Internal(e.to_string()))?;
            let user = self
                .db
                .users
                .find_one(doc! { "_id": reg.user_id }, None)
                .await
                .map_err(|e| AppError::Internal(e.to_string()))?;
            let email = user
                .as_ref()
                .and_then(|u| u.get_str("email").ok())
                .unwrap_or("")
                .to_string();
            let participant_name = user
                .as_ref()
                .and_then(|u| u.get_str("name").ok())
                .unwrap_or("")
                .to_string();
            let phone = user
                .as_ref()
                .and_then(|u| u.get_str("phone").ok())
                .unwrap_or("")
                .to_string();
            let college = user
                .as_ref()
                .and_then(|u| u.get_str("college").ok())
                .unwrap_or("")
                .to_string();
            let target = if reg.kind == "mess" {
                reg.mess_name.clone()
            } else {
                reg.target_name.clone()
            };
            let id = reg.id.map(|o| o.to_hex()).unwrap_or_default();
            let team_members = reg
                .team_members
                .iter()
                .map(|member| member.name.as_str())
                .collect::<Vec<_>>()
                .join("; ");
            let row = [
                id,
                participant_name,
                email,
                phone,
                college,
                reg.kind.clone(),
                target.clone(),
                reg.transaction_id.clone(),
                reg.amount.to_string(),
                reg.payment_method.clone(),
                reg.status.clone(),
                reg.created_at.map(|date| date.to_rfc3339_string()).unwrap_or_default(),
                reg.team_name.unwrap_or_default(),
                team_members,
                reg.screenshot_url.clone(),
            ]
            .into_iter()
            .map(|value| csv_cell(&value))
            .collect::<Vec<_>>()
            .join(",");
            rows.push((format!("{}:{}", reg.kind, target.to_lowercase()), row));
        }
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

const ACTIVE_MESS: &str = "You already have a mess registration. Check your profile for its status.";
const ACTIVE_STAY: &str = "You already have an accommodation booking. Check your profile for its status.";

/// Reads a fee or seat count whatever numeric type it was stored as. Anything else is an error:
/// treating an unreadable fee as 0 would hand out a paid item for free.
pub(crate) fn whole_number(d: &mongodb::bson::Document, key: &str) -> AppResult<i64> {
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
    use image::{Luma, ImageEncoder};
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

fn url_encode(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | '~') {
                c.to_string()
            } else {
                format!("%{:02X}", c as u32)
            }
        })
        .collect()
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
