use std::collections::HashMap;

use axum::{Extension, Json};
use serde::Serialize;
use time::OffsetDateTime;
use tracing::instrument;
use utoipa::ToSchema;

use crate::{
    http_server::{ClientError, HttpError, extractor::auth::Auth},
    ids::ActId,
    reloadable_sqlite::ReloadableSqlite,
    roles::Permission,
    system_settings,
    video_applications::{
        ApplicationStatus, DownloadInfo, DownloadRow, download_info, load_settings,
    },
    video_uploads::UploadInfo,
};

/// An act's video as the Küren page shows it: its application, its uploaded
/// file, or both.
#[derive(Debug, Serialize, ToSchema)]
pub struct ActVideo {
    pub act_id: ActId,
    pub application: Option<ActVideoApplication>,
    /// Wins over the downloaded copy.
    pub upload: Option<UploadInfo>,
    /// Changes with the video on the server; `null` without one.
    pub version: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ActVideoApplication {
    pub status: ApplicationStatus,
    pub download: DownloadInfo,
    /// The submitted URL, to play when the server has no video. Only for who
    /// can play videos; `null` for everyone else.
    pub video_url: Option<String>,
}

/// The videos of all acts: the applications with their review status and
/// download state, for the status icon on the Küren page, and the submitted URL for
/// who may play it (`ControlMusic` or `ManageCompetition`), and the uploaded
/// files. For everyone who sees the Küren page: `PlanCompetition` or
/// `CheckSongs`.
#[utoipa::path(
    get,
    tags=["query", "video-qualification"],
    path="/list_act_videos",
    responses(
        (status=200, content_type="application/json", body=Vec<ActVideo>),
        (status=401, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db))]
pub async fn list_act_videos(
    Extension(db): Extension<ReloadableSqlite>,
    auth: Auth,
) -> Result<Json<Vec<ActVideo>>, HttpError> {
    if !auth.can(Permission::PlanCompetition) && !auth.can(Permission::CheckSongs) {
        return Err(HttpError::StatusCode(axum::http::StatusCode::FORBIDDEN));
    }
    let may_play = auth.can(Permission::ControlMusic) || auth.can(Permission::ManageCompetition);
    let db = db.get().await.clone();
    let mut conn = db.acquire().await?;
    let active = system_settings::get(&db).await?.video_downloads
        && load_settings(&mut conn).await?.settings.enabled;
    let rows: Vec<(ActId, ApplicationStatus, String, DownloadRow)> = sqlx::query(
        "SELECT act_id, status, video_url, download_state, download_error, video_size,
            downloaded_at, video_deleted_at, pdf_deleted_at
        FROM video_applications",
    )
    .try_map(|row: sqlx::sqlite::SqliteRow| {
        use sqlx::Row;
        Ok((
            row.try_get(0)?,
            row.try_get(1)?,
            row.try_get(2)?,
            (
                row.try_get(3)?,
                row.try_get(4)?,
                row.try_get(5)?,
                row.try_get(6)?,
                row.try_get(7)?,
                row.try_get(8)?,
            ),
        ))
    })
    .fetch_all(&mut *conn)
    .await?;
    let uploads: Vec<(ActId, i64, OffsetDateTime)> =
        sqlx::query_as("SELECT act_id, size, uploaded_at FROM act_video_uploads")
            .fetch_all(&mut *conn)
            .await?;
    let mut uploads: HashMap<ActId, UploadInfo> = uploads
        .into_iter()
        .map(|(act_id, size, uploaded_at)| (act_id, UploadInfo { size, uploaded_at }))
        .collect();
    let mut versions: HashMap<ActId, String> =
        sqlx::query_as("SELECT act_id, file FROM view_act_video")
            .fetch_all(&mut *conn)
            .await?
            .into_iter()
            .collect();
    let mut videos: Vec<ActVideo> = rows
        .into_iter()
        .map(|(act_id, status, url, download)| ActVideo {
            act_id,
            application: Some(ActVideoApplication {
                status,
                download: download_info(download, active),
                video_url: may_play.then_some(url),
            }),
            upload: uploads.remove(&act_id),
            version: versions.remove(&act_id),
        })
        .collect();
    videos.extend(uploads.into_iter().map(|(act_id, upload)| ActVideo {
        act_id,
        application: None,
        upload: Some(upload),
        version: versions.remove(&act_id),
    }));
    Ok(Json(videos))
}
