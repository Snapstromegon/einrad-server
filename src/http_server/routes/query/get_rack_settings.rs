use std::sync::Arc;

use axum::{Extension, Json};
use serde::Serialize;
use time::OffsetDateTime;
use tracing::instrument;
use utoipa::ToSchema;

use crate::{
    http_server::{ClientError, HttpError, HttpServerOptions, extractor::auth::Granted},
    rack,
    reloadable_sqlite::ReloadableSqlite,
    roles::permit,
};

/// This server's side of the rack's push (ADR 0044), without the token.
#[derive(Debug, Serialize, ToSchema)]
pub struct RackSettings {
    /// On the rack: how pushing goes.
    pub push: Option<RackPushStatus>,
    /// This server receives a rack's plan, so it can hand over to it.
    pub accepts_pushes: bool,
    pub in_charge: bool,
    /// The last plan that arrived.
    pub plan: Option<ReceivedPlan>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RackPushStatus {
    /// Where the plan goes.
    pub server: String,
    #[serde(with = "time::serde::iso8601::option")]
    pub last_success: Option<OffsetDateTime>,
    /// Why the latest push failed; `null` if it worked.
    pub last_error: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ReceivedPlan {
    #[serde(with = "time::serde::iso8601")]
    pub made_at: OffsetDateTime,
    #[serde(with = "time::serde::iso8601")]
    pub received_at: OffsetDateTime,
}

/// The state of the rack's push. Systemadmin only.
#[utoipa::path(
    get,
    tags=["query", "rack"],
    path="/get_rack_settings",
    responses(
        (status=200, content_type="application/json", body=RackSettings),
        (status=401, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip_all)]
pub async fn get_rack_settings(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(options): Extension<Arc<HttpServerOptions>>,
    _: Granted<permit::ManageSystem>,
) -> Result<Json<RackSettings>, HttpError> {
    let db = db.get().await.clone();
    Ok(Json(RackSettings {
        push: options.rack.push_url().map(|url| {
            let status = options.rack.status();
            RackPushStatus {
                // The origin only: the URL could hold credentials.
                server: url.origin().ascii_serialization(),
                last_success: status.last_success,
                last_error: status.last_error,
            }
        }),
        accepts_pushes: options.rack.accepts_pushes(),
        in_charge: rack::in_charge(&db, &options.rack).await?,
        plan: rack::shown(&db, &options.rack)
            .await?
            .map(|shown| ReceivedPlan {
                made_at: shown.made_at,
                received_at: shown.received_at,
            }),
    }))
}
