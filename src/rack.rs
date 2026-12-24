//! The rack in the hall pushes its public plan to production, which shows it
//! to visitors while the rack is in charge (ADR 0044).
//!
//! A server with a push URL is the rack. One with only the token receives the
//! push. Both come from the system config, never from the database, which is
//! copied between the two.

use std::{
    sync::{Arc, Mutex, OnceLock},
    time::Duration,
};

use reqwest::{StatusCode, header::CONTENT_TYPE, redirect};
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use time::OffsetDateTime;
use tokio::sync::broadcast::{self, error::RecvError};
use tracing::{info, warn};
use url::Url;
use utoipa::ToSchema;

use crate::{
    competition::Competition,
    config::RackConfig,
    http_server::routes::query::{
        list_categories::{self, Category},
        predict_timeplan::{Timeplan, predict_from},
        startlist::{self, StartlistAct},
    },
    live::{Event, LiveBus, Topic},
    metrics::constant_time_eq,
    reloadable_sqlite::ReloadableSqlite,
    timeplan::{self, Audience},
};

/// How often the plan is pushed without a change: for lost pushes and for the
/// predicted times, which move with the clock.
const REPEAT: Duration = Duration::from_secs(20);
/// How soon a failed push is tried again, so the plan arrives soon after the
/// connection is back.
const RETRY: Duration = Duration::from_secs(5);
/// Changes that follow each other closely go into one push.
const SETTLE: Duration = Duration::from_millis(500);
const TIMEOUT: Duration = Duration::from_secs(10);
/// A shown plan that arrived longer ago than this is outdated: three repeats
/// are missing.
pub const OUTDATED_AFTER: Duration = Duration::from_secs(70);

/// Everything the public start list shows of the event's plan.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct PublicPlan {
    pub categories: Vec<Category>,
    pub startlist: Vec<StartlistAct>,
    pub timeplan: Timeplan,
    pub start_numbers_sealed: bool,
}

/// The body of `push_public_plan`.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct PublicPush {
    /// When the rack read the plan; an older one never replaces a newer one.
    #[serde(with = "time::serde::iso8601")]
    pub made_at: OffsetDateTime,
    /// `null` while the rack's start list is unpublished.
    pub plan: Option<PublicPlan>,
}

/// What became of a push that was accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum PushOutcome {
    Stored,
    /// A newer plan is stored already.
    Outdated,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct PushPublicPlanResponse {
    pub outcome: PushOutcome,
}

/// How the rack's pushing goes.
#[derive(Debug, Clone, Default)]
pub struct PushStatus {
    pub last_success: Option<OffsetDateTime>,
    /// Why the latest push failed; `None` if it worked.
    pub last_error: Option<String>,
}

/// This server's side of the push, from the system config.
#[derive(Debug, Default)]
pub struct Rack {
    config: RackConfig,
    status: Mutex<PushStatus>,
    client: OnceLock<reqwest::Client>,
}

impl Rack {
    #[must_use]
    pub fn new(config: RackConfig) -> Self {
        Self {
            config,
            ..Self::default()
        }
    }

    /// Where the rack pushes to; `None` on every other server.
    pub fn push_url(&self) -> Option<&Url> {
        self.config.push_url.as_ref()
    }

    /// Whether this server receives a rack's plan. The rack itself never does,
    /// so a copied switch can't lock it.
    pub fn accepts_pushes(&self) -> bool {
        self.push_url().is_none() && self.config.token.is_some()
    }

    pub fn accepts_token(&self, given: &str) -> bool {
        self.accepts_pushes()
            && self
                .config
                .token
                .as_ref()
                .is_some_and(|token| constant_time_eq(given.as_bytes(), token.as_bytes()))
    }

    pub fn status(&self) -> PushStatus {
        self.status
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// On the rack, pushes in the background after every change of the plan
    /// and regularly; elsewhere it does nothing.
    pub fn start(self: &Arc<Self>, db: ReloadableSqlite, live: &LiveBus) {
        let Some(url) = self.push_url() else { return };
        if url.scheme() != "https" {
            warn!("RACK_PUSH_URL is not HTTPS: the token and the plan are sent unencrypted");
        }
        let rack = self.clone();
        let mut events = live.subscribe();
        tokio::spawn(async move {
            loop {
                // From here on, so a change during the push causes another one.
                events = events.resubscribe();
                let wait = if rack.push(&db).await { REPEAT } else { RETRY };
                let _ = tokio::time::timeout(wait, plan_change(&mut events)).await;
                tokio::time::sleep(SETTLE).await;
            }
        });
    }

    /// Pushes the current public plan once and records how it went; false if
    /// it failed. Does nothing but on the rack.
    pub async fn push(&self, db: &ReloadableSqlite) -> bool {
        let Some(url) = self.push_url() else {
            return true;
        };
        let pool = db.get().await.clone();
        let result = self.try_push(url, &pool).await;
        let ok = result.is_ok();
        let mut status = self.status.lock().unwrap_or_else(|e| e.into_inner());
        match result {
            Ok(()) => {
                if status.last_error.take().is_some() {
                    info!("Pushing the public plan works again");
                }
                status.last_success = Some(OffsetDateTime::now_utc());
            }
            Err(error) => {
                if status.last_error.as_ref() != Some(&error) {
                    warn!("Couldn't push the public plan: {error}");
                }
                status.last_error = Some(error);
            }
        }
        ok
    }

    /// One push; the error is shown to the Systemadmin.
    async fn try_push(&self, url: &Url, db: &SqlitePool) -> Result<(), String> {
        let unreadable = |e: &dyn std::fmt::Display| {
            warn!("Couldn't read the public plan: {e}");
            "Der Zeitplan konnte nicht gelesen werden.".to_string()
        };
        // A rack is never taken over. A copy of the production database may
        // say so, and would carry that back.
        sqlx::query("DELETE FROM rack_takeover")
            .execute(db)
            .await
            .map_err(|e| unreadable(&e))?;
        let push = PublicPush {
            plan: public_plan(db).await.map_err(|e| unreadable(&e))?,
            made_at: OffsetDateTime::now_utc(),
        };
        let target = url
            .join("/api/command/push_public_plan")
            .map_err(|_| "Die Adresse des Servers ist ungültig.")?;
        let client = match self.client.get() {
            Some(client) => client,
            None => {
                // A redirect would take the token elsewhere.
                let client = reqwest::Client::builder()
                    .redirect(redirect::Policy::none())
                    .timeout(TIMEOUT)
                    .build()
                    .map_err(|_| "Die Verbindung kann nicht aufgebaut werden.")?;
                self.client.get_or_init(|| client)
            }
        };
        let mut request = client
            .post(target)
            .header(CONTENT_TYPE, "application/json")
            .body(serde_json::to_vec(&push).map_err(|e| unreadable(&e))?);
        if let Some(token) = &self.config.token {
            request = request.bearer_auth(token);
        }
        let unreachable = |_| "Der Server ist nicht erreichbar.".to_string();
        let response = request.send().await.map_err(unreachable)?;
        match response.status() {
            StatusCode::OK => {
                let body = response.bytes().await.map_err(unreachable)?;
                match serde_json::from_slice::<PushPublicPlanResponse>(&body) {
                    Ok(PushPublicPlanResponse {
                        outcome: PushOutcome::Stored,
                    }) => Ok(()),
                    Ok(_) => Err("Der Server hat schon einen neueren Stand. \
                                  Bitte die Uhr des Racks prüfen."
                        .to_string()),
                    Err(_) => Err("Die Adresse führt nicht zu einem passenden Server.".into()),
                }
            }
            StatusCode::UNAUTHORIZED => Err("Der Server lehnt das Token ab.".into()),
            StatusCode::CONFLICT => {
                Err("Auf dem Server ist der Rack-Betrieb ausgeschaltet.".into())
            }
            StatusCode::PAYLOAD_TOO_LARGE => Err("Der Zeitplan ist zu groß für den Server.".into()),
            status => Err(format!(
                "Der Server antwortet mit Fehler {}.",
                status.as_u16()
            )),
        }
    }
}

/// Returns at the next change of the start list or the timeplan.
async fn plan_change(events: &mut broadcast::Receiver<Event>) {
    loop {
        match events.recv().await {
            Ok(Event::Changed(Topic::Timeplan | Topic::Startlist) | Event::Resync)
            | Err(RecvError::Lagged(_)) => return,
            Ok(_) => {}
            Err(RecvError::Closed) => std::future::pending().await,
        }
    }
}

/// What an anonymous visitor gets of the plan now: nothing while the start
/// list is unpublished.
async fn public_plan(
    db: &SqlitePool,
) -> Result<Option<PublicPlan>, Box<dyn std::error::Error + Send + Sync>> {
    // One read transaction, so an unpublish can't overtake what is read.
    let mut tx = db.begin().await?;
    if !Competition::startlist_published(&mut *tx).await? {
        return Ok(None);
    }
    let loaded = timeplan::load_for(&mut tx, Audience::Public).await?;
    Ok(Some(PublicPlan {
        categories: list_categories::load(&mut tx).await?,
        startlist: startlist::load(&mut tx).await?,
        timeplan: predict_from(loaded, OffsetDateTime::now_utc())?,
        start_numbers_sealed: Competition::start_numbers_sealed(&mut *tx).await?,
    }))
}

/// The rack's plan as this server shows it instead of its own.
pub struct Shown {
    pub made_at: OffsetDateTime,
    pub received_at: OffsetDateTime,
    /// `None` while the rack's start list is unpublished, or if this release
    /// can't read the plan.
    pub plan: Option<PublicPlan>,
}

/// The rack's plan, once one arrived while the rack is in charge.
pub async fn shown(db: &SqlitePool, rack: &Rack) -> sqlx::Result<Option<Shown>> {
    if !rack.accepts_pushes() {
        return Ok(None);
    }
    let row: Option<(String, i64, i64)> = sqlx::query_as(
        "SELECT plan, made_at, received_at FROM rack_takeover WHERE plan IS NOT NULL",
    )
    .fetch_optional(db)
    .await?;
    row.map(|(plan, made_at, received_at)| {
        Ok(Shown {
            made_at: from_millis(made_at)?,
            received_at: from_millis(received_at)?,
            // Stored by another release, it may not fit: nothing is shown
            // then, not this server's older plan, and no page fails.
            plan: serde_json::from_str(&plan).unwrap_or_else(|e| {
                warn!("Couldn't read the rack's stored plan: {e}");
                None
            }),
        })
    })
    .transpose()
}

/// Whether this server shows a plan of the rack with a published start list:
/// [`shown`] without reading the plan.
pub async fn publishes_plan(db: &SqlitePool, rack: &Rack) -> sqlx::Result<bool> {
    if !rack.accepts_pushes() {
        return Ok(false);
    }
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM rack_takeover WHERE plan <> 'null')")
        .fetch_one(db)
        .await
}

/// Whether the rack in the hall is in charge, so this server refuses changes.
pub async fn in_charge(db: &SqlitePool, rack: &Rack) -> sqlx::Result<bool> {
    if !rack.accepts_pushes() {
        return Ok(false);
    }
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM rack_takeover)")
        .fetch_one(db)
        .await
}

pub fn to_millis(time: OffsetDateTime) -> i64 {
    (time.unix_timestamp_nanos() / 1_000_000) as i64
}

fn from_millis(millis: i64) -> sqlx::Result<OffsetDateTime> {
    OffsetDateTime::from_unix_timestamp_nanos(i128::from(millis) * 1_000_000)
        .map_err(|e| sqlx::Error::Decode(e.into()))
}
