use mongodb::{
    bson::{doc, Document},
    options::{FindOptions, IndexOptions},
    Client, Collection, IndexModel,
};
use serde::de::DeserializeOwned;
use tracing::{error, info};

use crate::config::Config;
use crate::errors::AppResult;

#[derive(Clone)]
pub struct AppDatabase {
    pub client: Client,
    pub users: Collection<Document>,
    pub events: Collection<Document>,
    pub workshops: Collection<Document>,
    pub pronites: Collection<Document>,
    pub team_members: Collection<Document>,
    pub sponsors: Collection<Document>,
    pub gallery: Collection<Document>,
    pub merchandise: Collection<Document>,
    pub mess_options: Collection<Document>,
    pub fest_info: Collection<Document>,
    pub payment_info: Collection<Document>,
    pub admins: Collection<Document>,
    pub ambassadors: Collection<Document>,
    pub registrations: Collection<Document>,
    pub event_registrations: Collection<Document>,
    pub workshop_registrations: Collection<Document>,
    pub pronite_registrations: Collection<Document>,
    pub accommodation_registrations: Collection<Document>,
    pub transactions: Collection<Document>, // global transaction-ID guard
    pub check_ins: Collection<Document>, // one document per used event, stay or meal
    pub page_sections: Collection<Document>,
    pub notices: Collection<Document>,
    pub places: Collection<Document>, // campus buildings shown on the map
}

impl AppDatabase {
    pub async fn connect(config: &Config) -> anyhow::Result<Self> {
        let client = Client::with_uri_str(&config.mongodb_uri).await?;
        // Ping to verify connectivity.
        client.database(&config.db_name).run_command(doc! {"ping": 1}, None).await?;
        info!("MongoDB connected to database {}", config.db_name);

        let db = client.database(&config.db_name);
        let db = Self {
            client,
            users: db.collection("users"),
            events: db.collection("events"),
            workshops: db.collection("workshops"),
            pronites: db.collection("pronites"),
            team_members: db.collection("team_members"),
            sponsors: db.collection("sponsors"),
            gallery: db.collection("gallery"),
            merchandise: db.collection("merchandise"),
            mess_options: db.collection("mess_options"),
            fest_info: db.collection("fest_info"),
            payment_info: db.collection("payment_info"),
            admins: db.collection("admins"),
            ambassadors: db.collection("ambassadors"),
            registrations: db.collection("registrations"),
            event_registrations: db.collection("event_registrations"),
            workshop_registrations: db.collection("workshop_registrations"),
            pronite_registrations: db.collection("pronite_registrations"),
            accommodation_registrations: db.collection("accommodation_registrations"),
            transactions: db.collection("transactions"),
            check_ins: db.collection("check_ins"),
            page_sections: db.collection("page_sections"),
            notices: db.collection("notices"),
            places: db.collection("places"),
        };
        db.ensure_indexes().await?;
        Ok(db)
    }

    async fn ensure_indexes(&self) -> anyhow::Result<()> {
        self.normalize_timestamp_fields().await?;

        let idx = |keys: Document| IndexModel::builder().keys(keys).build();
        let unique_idx = |keys: Document| {
            IndexModel::builder()
                .keys(keys)
                .options(IndexOptions::builder().unique(true).build())
                .build()
        };

        self.users
            .create_index(unique_idx(doc! { "email": 1 }), None)
            .await?;

        self.events
            .create_index(unique_idx(doc! { "slug": 1 }), None)
            .await?;
        self.events.create_index(idx(doc! { "category": 1 }), None).await?;

        self.team_members
            .create_index(idx(doc! { "order": 1 }), None)
            .await?;

        self.sponsors.create_index(idx(doc! { "tier": 1 }), None).await?;

        self.admins
            .create_index(unique_idx(doc! { "email": 1 }), None)
            .await?;
        self.check_ins.create_index(unique_idx(doc! { "key": 1 }), None).await?;
        self.check_ins.create_index(idx(doc! { "user_id": 1 }), None).await?;
        self.check_ins.create_index(idx(doc! { "station": 1, "created_at": -1 }), None).await?;
        self.notices.create_index(idx(doc! { "priority": -1, "created_at": -1 }), None).await?;
        self.ambassadors
            .create_index(unique_idx(doc! { "email": 1 }), None)
            .await?;

        // One registration per user per target (event/workshop).
        self.registrations
            .create_index(
                IndexModel::builder()
                    .keys(doc! { "user_id": 1, "kind": 1, "target_id": 1 })
                    .options(
                        IndexOptions::builder()
                            .unique(true)
                            .partial_filter_expression(doc! {
                                "kind": { "$in": ["event", "workshop"] }
                            })
                            .build(),
                    )
                    .build(),
                None,
            )
            .await?;

        // One active (pending/approved) mess registration per user; a rejected one can be redone.
        // The two older indexes covered every status, so they blocked a second attempt.
        // Transaction IDs are guarded by the `transactions` collection below.
        // Errors (index/collection missing) are fine.
        let _ = self.registrations.drop_index("user_id_1_mess_option_1", None).await;
        let _ = self.registrations.drop_index("transaction_id_1", None).await;
        // Not fatal: older data may hold two active registrations for one user, and the
        // service checks for an active one as well.
        if let Err(e) = self
            .registrations
            .create_index(
                IndexModel::builder()
                    .keys(doc! { "user_id": 1, "kind": 1 })
                    .options(
                        IndexOptions::builder()
                            .name("user_mess_active_unique".to_string())
                            .unique(true)
                            .partial_filter_expression(doc! {
                                "kind": "mess",
                                "status": { "$in": ["pending", "approved"] }
                            })
                            .build(),
                    )
                    .build(),
                None,
            )
            .await
        {
            error!("one-active-mess-registration index not created: {e}");
        }

        self.registrations
            .create_index(idx(doc! { "status": 1 }), None)
            .await?;
        self.registrations
            .create_index(idx(doc! { "user_id": 1 }), None)
            .await?;
        self.registrations
            .create_index(idx(doc! { "created_at": 1 }), None)
            .await?;

        // Global transaction-ID guard (shared by every registration type).
        self.transactions
            .create_index(unique_idx(doc! { "transaction_id": 1 }), None)
            .await?;

        // One active (pending/approved) registration per user per event/workshop/pronite;
        // a rejected one can be redone, same as accommodation.
        for c in [&self.event_registrations, &self.workshop_registrations, &self.pronite_registrations] {
            // Migration: the old index was unique on (user_id, target_id) for ALL statuses,
            // which blocked re-submitting after a rejection. Same keys with different options
            // can't coexist, so drop it first. Errors (index/collection missing) are fine.
            let _ = c.drop_index("user_id_1_target_id_1", None).await;

            c.create_index(
                IndexModel::builder()
                    .keys(doc! { "user_id": 1, "target_id": 1 })
                    .options(
                        IndexOptions::builder()
                            .name("user_target_active_unique".to_string())
                            .unique(true)
                            .partial_filter_expression(doc! {
                                "status": { "$in": ["pending", "approved"] }
                            })
                            .build(),
                    )
                    .build(),
                None,
            )
            .await?;
        }

        // One active (pending/approved) stay per user; a rejected one can be rebooked.
        self.accommodation_registrations
            .create_index(
                IndexModel::builder()
                    .keys(doc! { "user_id": 1 })
                    .options(
                        IndexOptions::builder()
                            .unique(true)
                            .partial_filter_expression(doc! {
                                "status": { "$in": ["pending", "approved"] }
                            })
                            .build(),
                    )
                    .build(),
                None,
            )
            .await?;

        for c in [
            &self.event_registrations,
            &self.workshop_registrations,
            &self.pronite_registrations,
            &self.accommodation_registrations,
        ] {
            c.create_index(idx(doc! { "status": 1 }), None).await?;
            // Plain lookup index. It needs an explicit, distinct name: on accommodation the
            // unique partial index above already owns the auto-generated name "user_id_1"
            // (same key), which caused IndexKeySpecsConflict (code 86) at startup.
            // Non-fatal: it's only a performance index.
            if let Err(e) = c
                .create_index(
                    IndexModel::builder()
                        .keys(doc! { "user_id": 1 })
                        .options(
                            IndexOptions::builder()
                                .name("user_id_lookup".to_string())
                                .build(),
                        )
                        .build(),
                    None,
                )
                .await
            {
                tracing::warn!("user_id lookup index skipped: {e}");
            }
        }

        info!("MongoDB indexes ensured");
        Ok(())
    }

    async fn normalize_timestamp_fields(&self) -> anyhow::Result<()> {
        let collections = [
            &self.users,
            &self.events,
            &self.workshops,
            &self.team_members,
            &self.sponsors,
            &self.fest_info,
            &self.admins,
            &self.ambassadors,
            &self.registrations,
            &self.event_registrations,
            &self.workshop_registrations,
            &self.accommodation_registrations,
        ];
        let fields = [
            ("createdAt", "created_at"),
            ("updatedAt", "updated_at"),
            ("startDate", "start_date"),
            ("endDate", "end_date"),
            ("startTime", "start_time"),
            ("endTime", "end_time"),
        ];

        for collection in collections {
            let mut duplicate_aliases = Vec::new();
            let mut unset = Document::new();
            let mut legacy_aliases = Vec::new();
            let mut rename = Document::new();
            for &(camel_case, snake_case) in &fields {
                let mut duplicate_filter = Document::new();
                duplicate_filter.insert(camel_case, doc! { "$exists": true });
                duplicate_filter.insert(snake_case, doc! { "$exists": true });
                duplicate_aliases.push(duplicate_filter);
                unset.insert(camel_case, "");
                let mut legacy_filter = Document::new();
                legacy_filter.insert(camel_case, doc! { "$exists": true });
                legacy_filter.insert(snake_case, doc! { "$exists": false });
                legacy_aliases.push(legacy_filter);
                rename.insert(camel_case, snake_case);
            }
            // Serde treats camelCase and snake_case aliases as the same field.
            collection
                .update_many(
                    doc! { "$or": duplicate_aliases },
                    doc! { "$unset": unset },
                    None,
                )
                .await?;
            collection
                .update_many(
                    doc! { "$or": legacy_aliases },
                    doc! { "$rename": rename },
                    None,
                )
                .await?;
        }

        Ok(())
    }
}

/// Every document that matches the filter.
pub async fn find_all(
    collection: &Collection<Document>,
    filter: Document,
    options: impl Into<Option<FindOptions>>,
) -> AppResult<Vec<Document>> {
    let mut cursor = collection.find(filter, options).await?;
    let mut found = Vec::new();
    while cursor.advance().await? {
        found.push(cursor.deserialize_current()?);
    }
    Ok(found)
}

/// Like `find_all`, with each document read into a model.
pub async fn find_all_as<T: DeserializeOwned>(
    collection: &Collection<Document>,
    filter: Document,
    options: impl Into<Option<FindOptions>>,
) -> AppResult<Vec<T>> {
    let found = find_all(collection, filter, options).await?;
    found.into_iter().map(|d| Ok(bson::from_document(d)?)).collect()
}

pub fn oid_from_hex(s: &str) -> Result<bson::oid::ObjectId, bson::oid::Error> {
    bson::oid::ObjectId::parse_str(s)
}

pub fn now() -> bson::DateTime {
    bson::DateTime::now()
}

impl AppDatabase {
    /// Pick the registration collection for a kind ("mess" stays in `registrations`).
    pub fn reg_coll(&self, kind: &str) -> &Collection<Document> {
        match kind {
            "event" => &self.event_registrations,
            "accommodation" => &self.accommodation_registrations,
            "pronite" => &self.pronite_registrations,
            "mess" => &self.registrations,
            _ => &self.workshop_registrations,
        }
    }

    /// Where the items with a limited number of seats live: pronites or workshops.
    pub fn seated_coll(&self, kind: &str) -> &Collection<Document> {
        match kind {
            "pronite" => &self.pronites,
            _ => &self.workshops,
        }
    }
}
