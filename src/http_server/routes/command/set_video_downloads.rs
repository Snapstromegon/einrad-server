use std::sync::Arc;

use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use tracing::{info, instrument};
use utoipa::ToSchema;

use crate::{
    http_server::{ClientError, HttpError, HttpServerOptions, extractor::auth::Granted},
    reloadable_sqlite::ReloadableSqlite,
    roles::permit,
};

#[derive(Debug, Deserialize, ToSchema)]
pub struct SetVideoDownloadsBody {
    enabled: bool,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SetVideoDownloadsResponse {}

/// Switches whether the server downloads the videos of video qualification
/// applications, for all events; the worker notices without a restart.
/// Systemadmin only.
#[utoipa::path(
    post,
    tags=["command", "admin"],
    path="/set_video_downloads",
    request_body=SetVideoDownloadsBody,
    responses(
        (status=200, content_type="application/json", body=SetVideoDownloadsResponse),
        (status=403, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, options))]
pub async fn set_video_downloads(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(options): Extension<Arc<HttpServerOptions>>,
    _: Granted<permit::ManageSystem>,
    Json(body): Json<SetVideoDownloadsBody>,
) -> Result<Json<SetVideoDownloadsResponse>, HttpError> {
    let db = db.get().await.clone();
    sqlx::query!(
        "UPDATE system_settings SET video_downloads = ? WHERE id = 1",
        body.enabled
    )
    .execute(&db)
    .await?;
    // Switched on, there may be queued applications waiting.
    options.video_downloads.trigger();
    info!("Video downloads are now {}", body.enabled);
    Ok(Json(SetVideoDownloadsResponse {}))
}
