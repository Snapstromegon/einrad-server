use axum::{Extension, Json};
use serde::Serialize;
use time::OffsetDateTime;
use tracing::instrument;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    http_server::{ClientError, HttpError, extractor::auth::Granted},
    ids::ActId,
    reloadable_sqlite::ReloadableSqlite,
    roles::permit,
    system_settings,
    video_applications::{
        ApplicationStatus, DownloadInfo, DownloadState, HistoryEntry, download_info, load_history,
        load_settings,
    },
};

/// id, act, act name, clubs, URL, has password, status, note, has PDF, submitted.
type Row = (
    Uuid,
    ActId,
    String,
    Option<String>,
    String,
    bool,
    ApplicationStatus,
    String,
    bool,
    OffsetDateTime,
    DownloadState,
    Option<String>,
    Option<i64>,
    Option<OffsetDateTime>,
    Option<OffsetDateTime>,
    Option<OffsetDateTime>,
);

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
    let rows: Vec<Row> = sqlx::query_as(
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
            a.video_deleted_at, a.pdf_deleted_at
        FROM video_applications a JOIN acts ON acts.id = a.act_id
        ORDER BY a.submitted_at, a.id"#,
    )
    .fetch_all(&mut *conn)
    .await?;
    let mut applications = Vec::with_capacity(rows.len());
    for (
        id,
        act_id,
        act_name,
        clubs,
        video_url,
        has_password,
        status,
        public_note,
        has_pdf,
        submitted_at,
        state,
        error,
        size,
        downloaded_at,
        video_deleted_at,
        pdf_deleted_at,
    ) in rows
    {
        applications.push(VideoApplicationSummary {
            act_id,
            act_name,
            clubs: clubs.unwrap_or_default(),
            video_url,
            has_password,
            status,
            public_note,
            has_pdf,
            submitted_at,
            history: load_history(&mut conn, id).await?,
            download: download_info(
                (
                    state,
                    error,
                    size,
                    downloaded_at,
                    video_deleted_at,
                    pdf_deleted_at,
                ),
                active,
            ),
        });
    }
    Ok(Json(VideoApplicationList { applications }))
}
