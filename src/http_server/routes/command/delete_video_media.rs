use std::sync::Arc;

use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use tracing::{info, instrument, warn};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    http_server::{ClientError, HttpError, HttpServerOptions, extractor::auth::Granted},
    ids::ActId,
    reloadable_sqlite::{ReloadableSqlite, begin_write},
    roles::permit,
    video_applications::{APPLICATIONS_DIR, is_pdf_name},
    video_download::remove_video_file,
};

#[derive(Debug, Deserialize, ToSchema)]
pub struct DeleteVideoMediaBody {
    act_id: ActId,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DeleteVideoMediaResponse {}

/// Physically removes an application's downloaded video and uploaded PDF and
/// clears the video URL and share password (also in the history). The
/// decision, status, note and history stay; the club may submit a new video
/// afterwards. Idempotent. Admin.
#[utoipa::path(
    post,
    tags=["command", "video-qualification"],
    path="/delete_video_media",
    request_body=DeleteVideoMediaBody,
    responses(
        (status=200, content_type="application/json", body=DeleteVideoMediaResponse),
        (status=401, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip_all)]
pub async fn delete_video_media(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(options): Extension<Arc<HttpServerOptions>>,
    _: Granted<permit::ManageCompetition>,
    Json(body): Json<DeleteVideoMediaBody>,
) -> Result<Json<DeleteVideoMediaResponse>, HttpError> {
    let db = db.get().await.clone();
    let mut tx = begin_write(&db).await?;
    let row: Option<(Uuid, Option<String>, Option<String>)> =
        sqlx::query_as("SELECT id, pdf_file, video_file FROM video_applications WHERE act_id = ?")
            .bind(body.act_id)
            .fetch_optional(&mut *tx)
            .await?;
    let (id, pdf, video) = row.ok_or(HttpError::NotFound)?;
    // Files first: a failure leaves the row as it was.
    if let Some(video) = &video {
        remove_video_file(&options.data_path, video).await;
    }
    if let Some(pdf) = pdf.filter(|name| is_pdf_name(name)) {
        let path = options.data_path.join(APPLICATIONS_DIR).join(pdf);
        if let Err(e) = tokio::fs::remove_file(path).await
            && e.kind() != std::io::ErrorKind::NotFound
        {
            warn!("Cannot remove an application PDF: {e}");
            return Err(HttpError::InternalServerError);
        }
    }
    let now = OffsetDateTime::now_utc();
    sqlx::query(
        "UPDATE video_applications SET video_url = NULL, share_password = NULL, pdf_file = NULL,
            download_state = 'deleted', download_error = NULL, video_file = NULL,
            video_size = NULL, video_content_type = NULL, downloaded_at = NULL,
            media_deleted_at = COALESCE(media_deleted_at, ?), updated_at = ?,
            download_generation = download_generation + 1
        WHERE id = ?",
    )
    .bind(now)
    .bind(now)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    sqlx::query("UPDATE video_application_history SET video_url = '' WHERE application_id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    info!(
        "Deleted the media of the video application of act {:?}",
        body.act_id
    );
    Ok(Json(DeleteVideoMediaResponse {}))
}
