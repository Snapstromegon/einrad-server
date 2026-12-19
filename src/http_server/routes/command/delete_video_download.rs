use std::sync::Arc;

use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use tracing::{info, instrument};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    http_server::{ClientError, HttpError, HttpServerOptions, extractor::auth::Granted},
    ids::ActId,
    reloadable_sqlite::{ReloadableSqlite, begin_write},
    roles::permit,
    video_download::remove_video_file,
};

#[derive(Debug, Deserialize, ToSchema)]
pub struct DeleteVideoDownloadBody {
    act_id: ActId,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DeleteVideoDownloadResponse {}

/// Removes the downloaded copy of an application's video from the disk. The
/// link, the share password, the PDF, the decision and the history stay. The
/// copy is not fetched again until an admin retries the download; a changed
/// link is queued as usual. Idempotent; nothing happens without a copy. Admin.
#[utoipa::path(
    post,
    tags=["command", "video-qualification"],
    path="/delete_video_download",
    request_body=DeleteVideoDownloadBody,
    responses(
        (status=200, content_type="application/json", body=DeleteVideoDownloadResponse),
        (status=401, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip_all)]
pub async fn delete_video_download(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(options): Extension<Arc<HttpServerOptions>>,
    _: Granted<permit::ManageCompetition>,
    Json(body): Json<DeleteVideoDownloadBody>,
) -> Result<Json<DeleteVideoDownloadResponse>, HttpError> {
    let db = db.get().await.clone();
    let mut tx = begin_write(&db).await?;
    let row: Option<(Uuid, Option<String>)> =
        sqlx::query_as("SELECT id, video_file FROM video_applications WHERE act_id = ?")
            .bind(body.act_id)
            .fetch_optional(&mut *tx)
            .await?;
    let (id, video) = row.ok_or(HttpError::NotFound)?;
    if let Some(video) = video {
        sqlx::query(
            "UPDATE video_applications SET download_state = 'deleted', video_file = NULL,
                video_size = NULL, video_content_type = NULL, downloaded_at = NULL,
                video_deleted_at = ?, download_generation = download_generation + 1
            WHERE id = ?",
        )
        .bind(OffsetDateTime::now_utc())
        .bind(id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        remove_video_file(&options.data_path, &video).await;
        info!(
            "Deleted the downloaded video of the application of act {:?}",
            body.act_id
        );
    }
    Ok(Json(DeleteVideoDownloadResponse {}))
}
