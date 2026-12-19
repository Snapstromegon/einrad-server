use std::sync::Arc;

use axum::{Extension, Json};
use serde::Serialize;
use time::OffsetDateTime;
use tracing::{info, instrument};
use utoipa::ToSchema;

use crate::{
    http_server::{ClientError, HttpError, HttpServerOptions, extractor::auth::Granted},
    reloadable_sqlite::{ReloadableSqlite, begin_write},
    roles::permit,
    system_settings,
    video_download::remove_video_file,
};

#[derive(Debug, Serialize, ToSchema)]
pub struct DeleteAllVideoDownloadsResponse {
    /// How many copies were deleted.
    pub deleted: u64,
}

/// Removes every downloaded video copy, like `delete_video_download` for each
/// application: links, PDFs, decisions and history stay. Only while the system
/// doesn't download videos, so nothing is fetched again behind it. Systemadmin.
#[utoipa::path(
    post,
    tags=["command", "admin"],
    path="/delete_all_video_downloads",
    responses(
        (status=200, content_type="application/json", body=DeleteAllVideoDownloadsResponse),
        (status=401, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=409, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip_all)]
pub async fn delete_all_video_downloads(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(options): Extension<Arc<HttpServerOptions>>,
    _: Granted<permit::ManageSystem>,
) -> Result<Json<DeleteAllVideoDownloadsResponse>, HttpError> {
    let db = db.get().await.clone();
    if system_settings::get(&db).await?.video_downloads {
        return Err(HttpError::Conflict(
            "Erst das Herunterladen der Videos ausschalten.".into(),
        ));
    }
    let mut tx = begin_write(&db).await?;
    let files: Vec<String> = sqlx::query_scalar(
        "SELECT video_file FROM video_applications WHERE video_file IS NOT NULL",
    )
    .fetch_all(&mut *tx)
    .await?;
    sqlx::query(
        "UPDATE video_applications SET download_state = 'deleted', video_file = NULL,
            video_size = NULL, video_content_type = NULL, downloaded_at = NULL,
            video_deleted_at = ?, download_generation = download_generation + 1
        WHERE video_file IS NOT NULL",
    )
    .bind(OffsetDateTime::now_utc())
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    for file in &files {
        remove_video_file(&options.data_path, file).await;
    }
    info!("Deleted all {} downloaded videos", files.len());
    Ok(Json(DeleteAllVideoDownloadsResponse {
        deleted: files.len() as u64,
    }))
}
