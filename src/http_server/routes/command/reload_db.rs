use crate::live::{Event, LiveBus};
use std::sync::Arc;

use axum::{Extension, Json, extract::Query, http::StatusCode};
use serde::{Deserialize, Serialize};
use tracing::instrument;
use utoipa::{IntoParams, ToSchema};

use crate::{
    http_server::{
        ClientError, HttpError, HttpServerOptions,
        extractor::auth::{Auth, Granted},
    },
    metrics::constant_time_eq,
    player::PlayerHub,
    reloadable_sqlite::ReloadableSqlite,
    roles::permit,
};

#[derive(Debug, Serialize, ToSchema)]
pub struct ReloadDBResponse {}

#[derive(Deserialize, ToSchema, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ReloadDBQuery {
    pub token: Option<String>,
}

impl std::fmt::Debug for ReloadDBQuery {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReloadDBQuery")
            .field("token", &crate::redacted::Redacted(&self.token))
            .finish()
    }
}

/// Reload the database from disk, e.g. after `seed_demo` replaced it.
///
/// Needs a login and the system permission (Systemadmin), or a login and the
/// reload token.
#[utoipa::path(
    post,
    tags=["command", "admin"],
    path="/reload_db",
    params(ReloadDBQuery),
    responses(
        (status=200, content_type="application/json", body=ReloadDBResponse),
        (status=400, content_type="application/json", body=ClientError),
        (status=401, content_type="text/plain", body=String),
        (status=403, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, player_hub, live))]
#[axum::debug_handler]
pub async fn reload_db(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(live): Extension<LiveBus>,
    Extension(player_hub): Extension<Arc<PlayerHub>>,
    // A login is needed even with the token.
    _: Auth,
    system_admin: Option<Granted<permit::ManageSystem>>,
    Query(query): Query<ReloadDBQuery>,
    Extension(http_options): Extension<Arc<HttpServerOptions>>,
) -> Result<Json<ReloadDBResponse>, HttpError> {
    // Without a configured token, only the Systemadmin can reload.
    let token_matches = http_options.reload_db_token.as_ref().is_some_and(|token| {
        query
            .token
            .as_deref()
            .is_some_and(|given| constant_time_eq(given.as_bytes(), token.as_bytes()))
    });
    if system_admin.is_none() && !token_matches {
        return Err(HttpError::StatusCode(StatusCode::FORBIDDEN));
    }

    db.reload().await?;
    live.publish(Event::Resync);
    // First: whatever else fails, the file gets this server's players.
    player_hub.database_replaced().await;
    player_hub.load_queue().await?;

    Ok(Json(ReloadDBResponse {}))
}
