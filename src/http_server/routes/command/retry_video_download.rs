use std::sync::Arc;

use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use tracing::{info, instrument};
use utoipa::ToSchema;

use crate::{
    http_server::{ClientError, HttpError, HttpServerOptions, extractor::auth::Granted},
    ids::ActId,
    reloadable_sqlite::{ReloadableSqlite, begin_write},
    roles::permit,
};

#[derive(Debug, Deserialize, ToSchema)]
pub struct RetryVideoDownloadBody {
    act_id: ActId,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RetryVideoDownloadResponse {}

/// Queues the video download of an application again, e.g. after it failed or
/// after an admin deleted the copy. The submitted URL, the application and its decision stay as they are. Only
/// while the system downloads videos and the video qualification is enabled is
/// anything fetched; otherwise the application keeps showing `disabled`. Admin.
#[utoipa::path(
    post,
    tags=["command", "video-qualification"],
    path="/retry_video_download",
    request_body=RetryVideoDownloadBody,
    responses(
        (status=200, content_type="application/json", body=RetryVideoDownloadResponse),
        (status=401, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=409, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip_all)]
pub async fn retry_video_download(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(options): Extension<Arc<HttpServerOptions>>,
    _: Granted<permit::ManageCompetition>,
    Json(body): Json<RetryVideoDownloadBody>,
) -> Result<Json<RetryVideoDownloadResponse>, HttpError> {
    let db = db.get().await.clone();
    let mut tx = begin_write(&db).await?;
    let state: Option<String> =
        sqlx::query_scalar("SELECT download_state FROM video_applications WHERE act_id = ?")
            .bind(body.act_id)
            .fetch_optional(&mut *tx)
            .await?;
    if state.ok_or(HttpError::NotFound)? == "ready" {
        return Err(HttpError::Conflict("Das Video ist bereits geladen.".into()));
    }
    sqlx::query(
        "UPDATE video_applications SET download_state = 'queued', download_error = NULL,
            video_deleted_at = NULL, download_generation = download_generation + 1
        WHERE act_id = ?",
    )
    .bind(body.act_id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    info!("Queued the video download of act {:?} again", body.act_id);
    options.video_downloads.trigger();
    Ok(Json(RetryVideoDownloadResponse {}))
}
