use axum::{Extension, Json};
use serde::Serialize;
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
};

/// An act's video application as the Küren page shows it.
#[derive(Debug, Serialize, ToSchema)]
pub struct ActVideo {
    pub act_id: ActId,
    pub status: ApplicationStatus,
    pub download: DownloadInfo,
    /// The submitted URL, to play when there is no downloaded copy. Only for
    /// who can play videos; `null` for everyone else.
    pub video_url: Option<String>,
}

/// The video applications of all acts with their review status and download
/// state, for the chip on the Küren page, and the submitted URL for who may
/// play it (`ControlMusic` or `ManageCompetition`). For everyone who sees the
/// Küren page: `PlanCompetition` or `CheckSongs`.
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
    Ok(Json(
        rows.into_iter()
            .map(|(act_id, status, url, download)| ActVideo {
                act_id,
                status,
                download: download_info(download, active),
                video_url: may_play.then_some(url),
            })
            .collect(),
    ))
}
