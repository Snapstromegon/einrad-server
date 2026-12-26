use axum::{Extension, Json};
use serde::Serialize;
use time::OffsetDateTime;
use tracing::instrument;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    act_format::ActFormat,
    http_server::{ClientError, HttpError, extractor::auth::Granted},
    ids::ActId,
    reloadable_sqlite::ReloadableSqlite,
    roles::permit,
    system_settings,
    video_applications::{
        ApplicationStatus, DownloadInfo, HistoryEntry, download_info, load_history, load_settings,
    },
    video_uploads::UploadInfo,
};

/// One application for the review. The share password is never returned.
#[derive(Debug, Serialize, ToSchema)]
pub struct VideoApplicationSummary {
    pub act_id: ActId,
    pub act_name: String,
    pub clubs: String,
    pub video_url: String,
    pub has_password: bool,
    pub status: ApplicationStatus,
    pub public_note: String,
    pub has_pdf: bool,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub submitted_at: OffsetDateTime,
    pub history: Vec<HistoryEntry>,
    pub download: DownloadInfo,
    pub act_format: ActFormat,
    /// The uploaded video, which wins over the downloaded copy.
    pub upload: Option<UploadInfo>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct VideoApplicationList {
    pub applications: Vec<VideoApplicationSummary>,
}

/// Every video qualification application, oldest first, for the review.
/// Available whether the video qualification is enabled or not, and after the deadline. Admin.
#[utoipa::path(
    get,
    tags=["query", "video-qualification"],
    path="/list_video_applications",
    responses(
        (status=200, content_type="application/json", body=VideoApplicationList),
        (status=401, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db))]
pub async fn list_video_applications(
    Extension(db): Extension<ReloadableSqlite>,
    _: Granted<permit::ManageCompetition>,
) -> Result<Json<VideoApplicationList>, HttpError> {
    let db = db.get().await.clone();
    let active = system_settings::get(&db).await?.video_downloads;
    let mut conn = db.acquire().await?;
    let active = active && load_settings(&mut conn).await?.settings.enabled;
    let rows: Vec<(Uuid, VideoApplicationSummary)> = sqlx::query(
        r#"SELECT a.id, a.act_id, acts.name, (
            SELECT group_concat(name, ', ') FROM (
                SELECT DISTINCT clubs.name FROM clubs
                WHERE clubs.id = acts.owner_club_id OR clubs.id IN (
                    SELECT rider.club_id FROM act_participants
                    JOIN rider ON rider.id = act_participants.rider_id
                    WHERE act_participants.act_id = acts.id)
                ORDER BY clubs.name)
            ), a.video_url, a.share_password IS NOT NULL, a.status, a.public_note,
            a.pdf_file IS NOT NULL, a.submitted_at,
            a.download_state, a.download_error, a.video_size, a.downloaded_at,
            a.video_deleted_at, a.pdf_deleted_at, acts.act_format, u.size, u.uploaded_at
        FROM video_applications a JOIN acts ON acts.id = a.act_id
        LEFT JOIN act_video_uploads u ON u.act_id = a.act_id
        ORDER BY a.submitted_at, a.id"#,
    )
    .try_map(|row: sqlx::sqlite::SqliteRow| {
        use sqlx::Row;
        let download = (
            row.try_get(10)?,
            row.try_get(11)?,
            row.try_get(12)?,
            row.try_get(13)?,
            row.try_get(14)?,
            row.try_get(15)?,
        );
        let size: Option<i64> = row.try_get(17)?;
        let uploaded_at: Option<OffsetDateTime> = row.try_get(18)?;
        let application = VideoApplicationSummary {
            act_id: row.try_get(1)?,
            act_name: row.try_get(2)?,
            clubs: row.try_get::<Option<String>, _>(3)?.unwrap_or_default(),
            video_url: row.try_get(4)?,
            has_password: row.try_get(5)?,
            status: row.try_get(6)?,
            public_note: row.try_get(7)?,
            has_pdf: row.try_get(8)?,
            submitted_at: row.try_get(9)?,
            history: vec![],
            download: download_info(download, active),
            act_format: row.try_get(16)?,
            upload: size
                .zip(uploaded_at)
                .map(|(size, uploaded_at)| UploadInfo { size, uploaded_at }),
        };
        Ok((row.try_get(0)?, application))
    })
    .fetch_all(&mut *conn)
    .await?;
    let mut applications = Vec::with_capacity(rows.len());
    for (id, mut application) in rows {
        application.history = load_history(&mut conn, id).await?;
        applications.push(application);
    }
    Ok(Json(VideoApplicationList { applications }))
}
