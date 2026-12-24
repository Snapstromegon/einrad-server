use std::sync::Arc;

use axum::{Extension, Json};
use tracing::instrument;

use crate::{
    competition::{Competition, Features},
    http_server::{HttpError, HttpServerOptions},
    rack,
    reloadable_sqlite::ReloadableSqlite,
    system_settings,
    system_status::Capabilities,
};

#[derive(Debug, serde::Serialize, utoipa::ToSchema)]
pub struct SystemStatus {
    #[serde(flatten)]
    capabilities: Capabilities,
    /// The current competition; `None` until one is configured.
    competition: Option<Competition>,
    /// Whether the jury registration is on (the competition's feature, else
    /// the build default); everything about judges is hidden without it.
    jury_registration: bool,
    /// Whether the act description field is enabled for the current competition.
    moderation_input: bool,
    /// Whether an admin published the start list and the timeplan; before,
    /// only the organizer team sees them.
    startlist_published: bool,
    /// Whether the start numbers are sealed; before, they follow the plan.
    start_numbers_sealed: bool,
    /// Whether mails can be sent (SMTP is set); mail features are hidden
    /// without it. Never carries the settings themselves.
    smtp_configured: bool,
}

/// Get information about the status of the system and the current competition.
#[utoipa::path(
    get,
    tags=["query"],
    path="/get_system_status",
    responses(
        (status=200, content_type="application/json", body=SystemStatus),
    ),
)]
#[instrument(skip(db, options))]
pub async fn get_system_status(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(options): Extension<Arc<HttpServerOptions>>,
    capabilities: Capabilities,
) -> Result<Json<SystemStatus>, HttpError> {
    let db = db.get().await.clone();
    let competition = Competition::current(&db).await?;
    let features = Features::of(competition.as_ref());
    // What the public start list shows goes with the plan it shows.
    let (startlist_published, start_numbers_sealed) = match rack::shown(&db, &options.rack).await? {
        Some(shown) => (
            shown.plan.is_some(),
            shown.plan.is_some_and(|plan| plan.start_numbers_sealed),
        ),
        None => (
            Competition::startlist_published(&db).await?,
            Competition::start_numbers_sealed(&db).await?,
        ),
    };
    Ok(Json(SystemStatus {
        capabilities,
        competition,
        jury_registration: features.jury_registration,
        moderation_input: features.moderation_input,
        startlist_published,
        start_numbers_sealed,
        smtp_configured: system_settings::get(&db).await?.smtp().is_some(),
    }))
}
