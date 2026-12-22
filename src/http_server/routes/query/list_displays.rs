use axum::{Extension, Json};
use serde::Serialize;
use time::{Date, OffsetDateTime};
use tracing::instrument;
use utoipa::ToSchema;

use crate::{
    competition::Competition,
    db_backup::local_offset,
    displays,
    http_server::{ClientError, HttpError, extractor::auth::Granted},
    ids::DisplayId,
    reloadable_sqlite::ReloadableSqlite,
    roles::permit,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum DisplayValidity {
    /// Boards may show the info board.
    Valid,
    /// The current competition is over for more than a day, or there is none.
    Expired,
    /// Unpaired by a user (Entkoppelt).
    Revoked,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Display {
    pub id: DisplayId,
    pub name: String,
    /// Seen in the last 20 seconds.
    pub online: bool,
    #[serde(with = "time::serde::rfc3339::option")]
    pub last_seen_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    pub paired_at: OffsetDateTime,
    /// Who confirmed the pairing; `None` if that user is deleted.
    pub paired_by: Option<String>,
    pub validity: DisplayValidity,
    /// The last day it is valid, `None` without a competition.
    #[serde(with = "crate::competition::iso_date::option")]
    pub valid_until: Option<Date>,
}

/// Every paired display, oldest first (#591): whether it is online, when it
/// was paired and by whom, and how long it stays valid.
#[utoipa::path(
    get,
    tags=["query", "display"],
    path="/list_displays",
    responses(
        (status=200, content_type="application/json", body=Vec<Display>),
        (status=401, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db))]
pub async fn list_displays(
    Extension(db): Extension<ReloadableSqlite>,
    _: Granted<permit::ControlMusic>,
) -> Result<Json<Vec<Display>>, HttpError> {
    let db = db.get().await.clone();
    let end_date = Competition::latest_end_date(&db).await?;
    let now = displays::now();
    let rows = sqlx::query!(
        r#"
        SELECT
            d.id as "id!: DisplayId",
            d.name,
            d.last_seen_at as "last_seen_at: OffsetDateTime",
            d.paired_at as "paired_at: OffsetDateTime",
            d.revoked_at IS NOT NULL as "revoked!: bool",
            u.name as paired_by
        FROM displays d LEFT JOIN users u ON u.id = d.paired_by
        ORDER BY d.paired_at, d.id
        "#
    )
    .fetch_all(&db)
    .await?;
    Ok(Json(
        rows.into_iter()
            .map(|row| {
                let valid =
                    end_date.is_some_and(|end| now < displays::valid_until(end, local_offset()));
                Display {
                    id: row.id,
                    name: row.name,
                    online: row
                        .last_seen_at
                        .is_some_and(|seen| now - seen <= displays::ONLINE_WITHIN),
                    last_seen_at: row.last_seen_at,
                    paired_at: row.paired_at,
                    paired_by: row.paired_by,
                    validity: match (row.revoked, valid) {
                        (true, _) => DisplayValidity::Revoked,
                        (false, true) => DisplayValidity::Valid,
                        (false, false) => DisplayValidity::Expired,
                    },
                    valid_until: end_date.map(displays::last_valid_day),
                }
            })
            .collect(),
    ))
}
