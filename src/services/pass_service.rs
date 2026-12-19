//! Check-ins. Organisers show a printed QR for an event, stay or meal; participants scan it while
//! signed in. Staff can also look a person up and check them in by hand.

use std::collections::HashMap;

use chrono::{FixedOffset, NaiveDate, TimeZone};
use jsonwebtoken::{crypto, Algorithm, DecodingKey, EncodingKey};
use mongodb::bson::{doc, oid::ObjectId, DateTime, Document};
use serde_json::{json, Value};

use crate::database::{now, AppDatabase};
use crate::errors::{AppError, AppResult};
use crate::services::registration_service::{generate_qr_url, is_duplicate_key, site_url, RegistrationService};
use crate::services::public_service::mess_id_filter;

pub const MEALS: [&str; 3] = ["breakfast", "lunch", "dinner"];

/// What one printed QR checks people in to.
#[derive(Debug, Clone, PartialEq)]
pub struct Station {
    pub kind: String,
    /// Event, workshop, pronite or mess option ID. Empty for accommodation.
    pub target: String,
    /// Set only for mess.
    pub meal: Option<String>,
}

impl Station {
    fn parse(kind: &str, target: &str, meal: Option<&str>) -> Option<Self> {
        let meal = meal.filter(|m| !m.is_empty());
        let valid = match kind {
            "event" | "workshop" | "pronite" => ObjectId::parse_str(target).is_ok() && meal.is_none(),
            "mess" => !target.is_empty() && meal.is_some_and(|m| MEALS.contains(&m)),
            "accommodation" => target.is_empty() && meal.is_none(),
            _ => false,
        };
        valid.then(|| Self { kind: kind.into(), target: target.into(), meal: meal.map(Into::into) })
    }

    /// Identifies the station in stored check-ins.
    fn key(&self) -> String {
        format!("{}:{}", self.kind, self.target)
    }

    /// The signed code in the printed QR: "<signature>.<kind>.<meal>.<target>". It never changes, so
    /// prints stay valid for as long as JWT_SECRET does.
    fn code(&self, secret: &str) -> AppResult<String> {
        let payload = format!("{}.{}.{}", self.kind, self.meal.as_deref().unwrap_or(""), self.target);
        let signature = crypto::sign(signed_message(&payload).as_bytes(), &EncodingKey::from_secret(secret.as_bytes()), Algorithm::HS256)
            .map_err(internal)?;
        Ok(format!("{signature}.{payload}"))
    }

    fn from_code(code: &str, secret: &str) -> Option<Self> {
        let (signature, payload) = code.trim().split_once('.')?;
        let genuine = crypto::verify(signature, signed_message(payload).as_bytes(), &DecodingKey::from_secret(secret.as_bytes()), Algorithm::HS256);
        if !matches!(genuine, Ok(true)) {
            return None;
        }
        let mut parts = payload.splitn(3, '.');
        let (kind, meal, target) = (parts.next()?, parts.next()?, parts.next()?);
        Self::parse(kind, target, Some(meal))
    }
}

/// The prefix keeps these signatures distinct from login tokens, which share the secret.
fn signed_message(payload: &str) -> String {
    format!("check-in:{payload}")
}

/// The station key that a registration belongs to.
fn station_key(registration: &Document) -> String {
    let kind = registration.get_str("kind").unwrap_or("");
    let target = match kind {
        "mess" => registration.get_str("mess_option").unwrap_or("").to_string(),
        _ => registration.get_object_id("target_id").map(|id| id.to_hex()).unwrap_or_default(),
    };
    format!("{kind}:{target}")
}

fn item_name(registration: &Document) -> &str {
    let key = if registration.get_str("kind") == Ok("mess") { "mess_name" } else { "target_name" };
    registration.get_str(key).unwrap_or("")
}

fn ist_date(at: DateTime) -> Option<NaiveDate> {
    let ist = FixedOffset::east_opt(5 * 3600 + 1800)?;
    Some(ist.timestamp_millis_opt(at.timestamp_millis()).single()?.date_naive())
}

/// The date in IST ("2027-02-20"). Meals are counted per day, on any day (not only fest days).
fn ist_day(at: DateTime) -> Option<String> {
    ist_date(at).map(|d| d.format("%Y-%m-%d").to_string())
}

/// The unique key that makes a check-in single-use. Meals are counted per person rather than
/// per registration, so nobody can eat twice by holding two mess registrations.
fn check_in_key(registration: &ObjectId, user: &ObjectId, meal: Option<(&str, &str)>) -> String {
    match meal {
        Some((day, meal)) => format!("meal:{}:{}:{}", user.to_hex(), day, meal),
        None => format!("reg:{}", registration.to_hex()),
    }
}

fn internal(e: impl std::fmt::Display) -> AppError {
    AppError::Internal(e.to_string())
}

fn check_in_json(d: &Document, for_staff: bool) -> Value {
    let mut out = json!({
        "day": d.get_str("day").ok(),
        "meal": d.get_str("meal").ok(),
        "at": d.get_datetime("created_at").ok().and_then(|t| t.try_to_rfc3339_string().ok()),
    });
    if for_staff {
        out["id"] = json!(d.get_object_id("_id").map(|o| o.to_hex()).unwrap_or_default());
        out["by"] = json!(d.get_str("checked_by").unwrap_or(""));
    }
    out
}

pub struct PassService {
    db: AppDatabase,
}

impl PassService {
    pub fn new(db: AppDatabase) -> Self {
        Self { db }
    }

    async fn today(&self) -> AppResult<Option<String>> {
        Ok(ist_day(now()))
    }

    async fn check_ins(&self, user_id: &ObjectId) -> AppResult<Vec<Document>> {
        let options = mongodb::options::FindOptions::builder().sort(doc! { "created_at": 1 }).build();
        let mut cursor = self.db.check_ins.find(doc! { "user_id": user_id }, options).await.map_err(internal)?;
        let mut out = Vec::new();
        while cursor.advance().await.map_err(internal)? {
            out.push(cursor.deserialize_current().map_err(internal)?);
        }
        Ok(out)
    }

    fn item_json(d: &Document, check_ins: &[Document], for_staff: bool) -> Value {
        let id = d.get_object_id("_id").unwrap_or_default();
        let text = |key: &str| d.get_str(key).unwrap_or("").to_string();
        let kind = text("kind");
        let used: Vec<Value> = check_ins
            .iter()
            .filter(|c| {
                if kind == "mess" { c.get_str("meal").is_ok() } else { c.get_object_id("registration_id") == Ok(id) }
            })
            .map(|c| check_in_json(c, for_staff))
            .collect();
        let members: Vec<&str> = d
            .get_array("team_members")
            .map(|list| list.iter().filter_map(|m| m.as_document()?.get_str("name").ok()).collect())
            .unwrap_or_default();
        let mut out = json!({
            "id": id.to_hex(),
            "kind": kind,
            "name": item_name(d),
            "status": text("status"),
            // Lets the campus map find where the event, workshop, pronite or mess is.
            "targetId": d.get_object_id("target_id").map(|t| t.to_hex()).ok(),
            "messOption": d.get_str("mess_option").ok(),
            "teamName": text("team_name"),
            "teamMembers": members,
            "visitDays": d.get_i64("visit_days").unwrap_or(0),
            "checkIns": used,
        });
        if for_staff {
            out["transactionId"] = json!(text("transaction_id"));
            out["amount"] = json!(d.get_i64("amount").unwrap_or(0));
            out["rejectionReason"] = json!(text("rejection_reason"));
        }
        out
    }

    /// The signed-in user's registrations and what they have checked in to.
    pub async fn my_check_ins(&self, user_id: &ObjectId) -> AppResult<Value> {
        let check_ins = self.check_ins(user_id).await?;
        let items: Vec<Value> = RegistrationService::new(self.db.clone())
            .active_for_user(user_id)
            .await?
            .iter()
            .map(|d| Self::item_json(d, &check_ins, false))
            .collect();
        Ok(json!({ "items": items, "today": self.today().await? }))
    }

    /// What organisers see: the QR to print and who has checked in so far.
    pub async fn station(&self, kind: &str, target: &str, meal: Option<&str>, secret: &str) -> AppResult<Value> {
        let station = Station::parse(kind, target, meal)
            .ok_or_else(|| AppError::Validation("Choose what people are checking in to.".into()))?;
        let name = self.station_name(&station).await?;
        let today = self.today().await?;

        let mut filter = doc! { "station": station.key() };
        if let Some(meal) = &station.meal {
            filter.insert("meal", meal);
            filter.insert("day", today.clone());
        }
        let count = self.db.check_ins.count_documents(filter.clone(), None).await.map_err(internal)?;
        let options = mongodb::options::FindOptions::builder().sort(doc! { "created_at": -1 }).limit(10).build();
        let mut cursor = self.db.check_ins.find(filter, options).await.map_err(internal)?;
        let mut recent = Vec::new();
        while cursor.advance().await.map_err(internal)? {
            recent.push(cursor.deserialize_current().map_err(internal)?);
        }
        let ids: Vec<ObjectId> = recent.iter().filter_map(|c| c.get_object_id("user_id").ok()).collect();
        let mut names = HashMap::new();
        let mut users = self.db.users.find(doc! { "_id": { "$in": ids } }, None).await.map_err(internal)?;
        while users.advance().await.map_err(internal)? {
            let user = users.deserialize_current().map_err(internal)?;
            names.insert(user.get_object_id("_id").map_err(internal)?, user.get_str("name").unwrap_or("").to_string());
        }
        let recent: Vec<Value> = recent.iter().map(|c| {
            let mut out = check_in_json(c, true);
            out["name"] = json!(c.get_object_id("user_id").ok().and_then(|id| names.get(&id)));
            out
        }).collect();

        let code = station.code(secret)?;
        let query = url::form_urlencoded::Serializer::new(String::new()).append_pair("code", &code).finish();
        Ok(json!({
            "name": name,
            "site": site_url(),
            "qrUrl": generate_qr_url(&format!("/qrs?{query}")),
            "today": today,
            "count": count,
            "recent": recent,
        }))
    }

    async fn station_name(&self, station: &Station) -> AppResult<String> {
        let (collection, filter, field) = match station.kind.as_str() {
            "accommodation" => return Ok("Accommodation".into()),
            "mess" => (&self.db.mess_options, mess_id_filter(&station.target), "name"),
            kind => {
                let filter = doc! { "_id": ObjectId::parse_str(&station.target).map_err(internal)? };
                match kind {
                    "event" => (&self.db.events, filter, "name"),
                    "workshop" => (&self.db.workshops, filter, "title"),
                    _ => (&self.db.pronites, filter, "title"),
                }
            }
        };
        let found = collection.find_one(filter, None).await.map_err(internal)?
            .ok_or_else(|| AppError::NotFound("This item no longer exists.".into()))?;
        Ok(found.get_str(field).unwrap_or("").to_string())
    }

    /// Checks the signed-in user in to whatever the scanned QR is for.
    pub async fn scan(&self, user_id: &ObjectId, code: &str, secret: &str) -> AppResult<Value> {
        let station = Station::from_code(code, secret)
            .ok_or_else(|| AppError::Validation("This is not an XPECTO check-in QR.".into()))?;
        let matching: Vec<Document> = RegistrationService::new(self.db.clone()).active_for_user(user_id).await?
            .into_iter().filter(|d| station_key(d) == station.key()).collect();
        let registration = match matching.iter().find(|d| d.get_str("status") == Ok("approved")) {
            Some(d) => d,
            None => {
                let name = self.station_name(&station).await?;
                return Err(AppError::Validation(if matching.is_empty() {
                    format!("You are not registered for {name}.")
                } else {
                    format!("Your registration for {name} is still awaiting approval.")
                }));
            }
        };
        let mut result = self.record(registration, station.meal.as_deref(), "participant scan", false).await?;
        result["name"] = json!(item_name(registration));
        result["kind"] = json!(station.kind);
        Ok(result)
    }

    /// Desk lookup by registration ID, or by account email for everything the person has.
    pub async fn verify(&self, raw: &str) -> AppResult<Value> {
        let not_found = || AppError::NotFound("No registration or account found.".into());
        let registrations = RegistrationService::new(self.db.clone());
        let raw = raw.trim().trim_start_matches('#').trim();
        let (user, docs) = if raw.contains('@') {
            // Emails are stored as typed at sign-up, so ignore case here.
            let any_case = mongodb::options::Collation::builder().locale("en").strength(mongodb::options::CollationStrength::Secondary).build();
            let options = mongodb::options::FindOneOptions::builder().collation(any_case).build();
            let user = self.db.users.find_one(doc! { "email": raw }, options).await.map_err(internal)?
                .ok_or_else(not_found)?;
            let docs = registrations.active_for_user(&user.get_object_id("_id").map_err(internal)?).await?;
            (Some(user), docs)
        } else {
            let id = ObjectId::parse_str(raw).map_err(|_| not_found())?;
            let found = registrations.find_registration(&id).await?.ok_or_else(not_found)?;
            let owner = found.get_object_id("user_id").map_err(internal)?;
            (self.db.users.find_one(doc! { "_id": owner }, None).await.map_err(internal)?, vec![found])
        };
        let check_ins = match user.as_ref().and_then(|u| u.get_object_id("_id").ok()) {
            Some(id) => self.check_ins(&id).await?,
            None => Vec::new(),
        };
        let items: Vec<Value> = docs.iter().map(|d| Self::item_json(d, &check_ins, true)).collect();
        Ok(json!({
            "user": user.map(|u| json!({
                "name": u.get_str("name").unwrap_or(""),
                "email": u.get_str("email").unwrap_or(""),
                "phone": u.get_str("phone").unwrap_or(""),
                "college": u.get_str("college").unwrap_or(""),
            })),
            "items": items,
            "today": self.today().await?,
        }))
    }

    /// Desk check-in by staff.
    pub async fn check_in(&self, registration_id: &str, meal: Option<&str>, staff_email: &str) -> AppResult<Value> {
        let missing = || AppError::NotFound("Registration not found.".into());
        let id = ObjectId::parse_str(registration_id).map_err(|_| missing())?;
        let registration = RegistrationService::new(self.db.clone()).find_registration(&id).await?.ok_or_else(missing)?;
        self.record(&registration, meal, staff_email, true).await
    }

    /// Marks an approved registration (or one meal of a mess registration) as used, now.
    async fn record(&self, registration: &Document, meal: Option<&str>, checked_by: &str, for_staff: bool) -> AppResult<Value> {
        if registration.get_str("status") != Ok("approved") {
            return Err(AppError::Validation("Only an approved registration can be checked in.".into()));
        }
        let id = registration.get_object_id("_id").map_err(internal)?;
        let user_id = registration.get_object_id("user_id").map_err(internal)?;
        let kind = registration.get_str("kind").unwrap_or("");

        let mut record = doc! {
            "user_id": user_id,
            "registration_id": id,
            "kind": kind,
            "station": station_key(registration),
            "checked_by": checked_by,
            "created_at": now(),
        };
        let key = if kind == "mess" {
            let meal = meal.filter(|m| MEALS.contains(m))
                .ok_or_else(|| AppError::Validation("Choose breakfast, lunch or dinner.".into()))?;
            let day = self.today().await?
                .ok_or_else(|| internal("could not work out today's date"))?;
            record.insert("meal", meal);
            record.insert("day", &day);
            check_in_key(&id, &user_id, Some((&day, meal)))
        } else {
            check_in_key(&id, &user_id, None)
        };
        record.insert("key", &key);

        // The unique index on `key` decides the winner when two desks scan at once.
        let already_used = match self.db.check_ins.insert_one(&record, None).await {
            Ok(_) => false,
            Err(e) if is_duplicate_key(&e) => true,
            Err(e) => return Err(internal(e)),
        };
        let saved = self.db.check_ins.find_one(doc! { "key": &key }, None).await.map_err(internal)?
            .ok_or_else(|| AppError::Conflict("This check-in was just undone. Try again.".into()))?;
        Ok(json!({ "alreadyUsed": already_used, "checkIn": check_in_json(&saved, for_staff) }))
    }

    pub async fn undo_check_in(&self, id: &str) -> AppResult<()> {
        let missing = || AppError::NotFound("Check-in not found.".into());
        let id = ObjectId::parse_str(id).map_err(|_| missing())?;
        let result = self.db.check_ins.delete_one(doc! { "_id": id }, None).await.map_err(internal)?;
        if result.deleted_count == 0 { return Err(missing()); }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(iso: &str) -> DateTime {
        DateTime::parse_rfc3339_str(iso).unwrap()
    }

    #[test]
    fn station_codes_are_permanent_and_cannot_be_forged() {
        let id = "65f0c0ffee65f0c0ffee65f0";
        for station in [
            Station::parse("event", id, None).unwrap(),
            Station::parse("accommodation", "", None).unwrap(),
            Station::parse("mess", "veg.1", Some("lunch")).unwrap(),
        ] {
            let code = station.code("secret").unwrap();
            assert_eq!(station.code("secret").unwrap(), code);
            assert_eq!(Station::from_code(&code, "secret"), Some(station.clone()));
            assert_eq!(Station::from_code(&code, "other"), None);
        }
        let lunch = Station::parse("mess", "veg", Some("lunch")).unwrap().code("secret").unwrap();
        assert_eq!(Station::from_code(&lunch.replace("lunch", "dinner"), "secret"), None);
        for bad in ["", "hello", "a.b.c.d.e", "https://example.com/"] {
            assert_eq!(Station::from_code(bad, "secret"), None, "{bad}");
        }
    }

    #[test]
    fn stations_need_a_valid_target_and_meal() {
        assert!(Station::parse("mess", "veg", None).is_none());
        assert!(Station::parse("mess", "veg", Some("brunch")).is_none());
        assert!(Station::parse("event", "nope", None).is_none());
        assert!(Station::parse("party", "", None).is_none());
    }

    #[test]
    fn registrations_match_their_station() {
        let id = ObjectId::new();
        let event = doc! { "kind": "event", "target_id": id };
        assert_eq!(station_key(&event), Station::parse("event", &id.to_hex(), None).unwrap().key());
        let mess = doc! { "kind": "mess", "mess_option": "veg" };
        assert_eq!(station_key(&mess), Station::parse("mess", "veg", Some("dinner")).unwrap().key());
        let stay = doc! { "kind": "accommodation" };
        assert_eq!(station_key(&stay), Station::parse("accommodation", "", None).unwrap().key());
    }

    #[test]
    fn meal_days_follow_indian_time() {
        // 23:59 IST, then midnight IST the next day.
        assert_eq!(ist_day(at("2027-02-19T18:29:00Z")).as_deref(), Some("2027-02-19"));
        assert_eq!(ist_day(at("2027-02-19T18:30:00Z")).as_deref(), Some("2027-02-20"));
    }

    #[test]
    fn meals_are_unique_per_person_and_other_items_per_registration() {
        let (a, b, user) = (ObjectId::new(), ObjectId::new(), ObjectId::new());
        let lunch = Some(("2027-02-20", "lunch"));
        assert_eq!(check_in_key(&a, &user, lunch), check_in_key(&b, &user, lunch));
        assert_ne!(check_in_key(&a, &user, lunch), check_in_key(&a, &user, Some(("2027-02-20", "dinner"))));
        assert_ne!(check_in_key(&a, &user, lunch), check_in_key(&a, &user, Some(("2027-02-21", "lunch"))));
        assert_ne!(check_in_key(&a, &user, None), check_in_key(&b, &user, None));
    }
}
