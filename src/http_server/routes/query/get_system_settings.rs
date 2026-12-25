use axum::{Extension, Json};
use serde::Serialize;
use tracing::instrument;
use utoipa::ToSchema;

use crate::{
    http_server::{
        ClientError, HttpError,
        extractor::auth::Granted,
        routes::command::edit_video_qualification_settings::Scope,
        routes::query::get_video_qualification_settings::{
            NextcloudProfile, VideoShareRoot, load_nextcloud,
        },
    },
    reloadable_sqlite::ReloadableSqlite,
    roles::permit,
    system_settings,
};

/// The system settings (ADR 0028) as the System view shows them. Secrets are
/// masked here: only whether they are set leaves the server. A new setting
/// is one more field, built from the same `SystemSettings` field.
#[derive(Debug, Serialize, ToSchema)]
pub struct SystemSettingsView {
    /// Whether the secret that signs the login cookies is set.
    pub jwt_secret_set: bool,
    /// The stored official video form URL; `None` while the default is in use.
    pub official_video_form_url: Option<String>,
    /// The built-in default of the official video form URL.
    pub official_video_form_url_default: &'static str,
    /// Whether the server downloads the videos of video qualification
    /// applications.
    pub video_downloads: bool,
    /// The size limit of one video in GiB; `None` while the default is in use.
    pub video_max_size_gib: Option<i64>,
    /// The built-in default of the size limit of one video, in GiB.
    pub video_max_size_gib_default: i64,
    /// The limit of all downloaded videos together in GiB; `None` is no cap.
    pub video_storage_cap_gib: Option<i64>,
    /// How many ffmpeg jobs run at once; `None` while the default is in use.
    pub ffmpeg_max_jobs: Option<i64>,
    /// The built-in default of how many ffmpeg jobs run at once.
    pub ffmpeg_max_jobs_default: i64,
    /// How many downloaded copies are stored now, and their bytes.
    pub stored_videos: i64,
    pub stored_video_bytes: i64,
    /// How many uploaded videos are stored, and their bytes. The storage cap
    /// counts them together with the downloaded copies.
    pub uploaded_videos: i64,
    pub uploaded_video_bytes: i64,
    /// The Nextcloud profiles of all events, without secrets.
    pub nextcloud_profiles: Vec<NextcloudProfile>,
    /// The share roots of all events, without secrets.
    pub share_roots: Vec<VideoShareRoot>,
}

/// Read the system settings, secrets masked. Systemadmin only.
#[utoipa::path(
    get,
    tags=["query", "admin"],
    path="/get_system_settings",
    responses(
        (status=200, content_type="application/json", body=SystemSettingsView),
        (status=401, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db))]
pub async fn get_system_settings(
    Extension(db): Extension<ReloadableSqlite>,
    _: Granted<permit::ManageSystem>,
) -> Result<Json<SystemSettingsView>, HttpError> {
    let db = db.get().await.clone();
    let settings = system_settings::get(&db).await?;
    let (mut nextcloud_profiles, mut share_roots) =
        load_nextcloud(&mut *db.acquire().await?).await?;
    nextcloud_profiles.retain(|p| p.scope == Scope::System);
    share_roots.retain(|r| r.scope == Scope::System);
    let (stored_videos, stored_video_bytes): (i64, i64) = sqlx::query_as(
        "SELECT COUNT(video_file), COALESCE(SUM(video_size), 0) FROM video_applications",
    )
    .fetch_one(&db)
    .await?;
    let (uploaded_videos, uploaded_video_bytes): (i64, i64) =
        sqlx::query_as("SELECT COUNT(*), COALESCE(SUM(size), 0) FROM act_video_uploads")
            .fetch_one(&db)
            .await?;
    Ok(Json(SystemSettingsView {
        jwt_secret_set: settings.jwt_secret.is_some(),
        official_video_form_url: settings.official_video_form_url,
        official_video_form_url_default: system_settings::DEFAULT_OFFICIAL_VIDEO_FORM_URL,
        video_downloads: settings.video_downloads,
        video_max_size_gib: settings.video_max_size_gib,
        video_max_size_gib_default: system_settings::DEFAULT_VIDEO_MAX_SIZE_GIB,
        video_storage_cap_gib: settings.video_storage_cap_gib,
        ffmpeg_max_jobs: settings.ffmpeg_max_jobs,
        ffmpeg_max_jobs_default: system_settings::DEFAULT_FFMPEG_MAX_JOBS,
        stored_videos,
        stored_video_bytes,
        uploaded_videos,
        uploaded_video_bytes,
        nextcloud_profiles,
        share_roots,
    }))
}
