use std::sync::Arc;

use axum::{Extension, Json};
use serde::Serialize;
use time::OffsetDateTime;
use tracing::instrument;
use utoipa::ToSchema;

use crate::{
    http_server::{ClientError, HttpError, HttpServerOptions},
    rack,
    reloadable_sqlite::ReloadableSqlite,
};

#[derive(Debug, Serialize, ToSchema)]
pub struct RackStatus {
    /// The rack in the hall is in charge: this server refuses changes.
    pub in_charge: bool,
    /// The plan of the rack this server shows, once one arrived.
    pub plan: Option<ShownPlanStatus>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ShownPlanStatus {
    /// When the rack made it.
    #[serde(with = "time::serde::iso8601")]
    pub made_at: OffsetDateTime,
    /// Nothing arrived for a while, e.g. the hall's internet is down.
    pub outdated: bool,
}

/// Whether the rack in the hall is in charge and how current its plan is
/// (ADR 0044). Public: the start list and the notices show it.
#[utoipa::path(
    get,
    tags=["query", "rack"],
    path="/get_rack_status",
    responses(
        (status=200, content_type="application/json", body=RackStatus),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip_all)]
pub async fn get_rack_status(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(options): Extension<Arc<HttpServerOptions>>,
) -> Result<Json<RackStatus>, HttpError> {
    let db = db.get().await.clone();
    let now = OffsetDateTime::now_utc();
    Ok(Json(RackStatus {
        in_charge: rack::in_charge(&db, &options.rack).await?,
        plan: rack::shown(&db, &options.rack)
            .await?
            .map(|shown| ShownPlanStatus {
                made_at: shown.made_at,
                outdated: now - shown.received_at > rack::OUTDATED_AFTER,
            }),
    }))
}
