use axum::{Extension, Json};
use serde::Serialize;
use tracing::instrument;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    http_server::{ClientError, HttpError, extractor::auth::Granted},
    reloadable_sqlite::ReloadableSqlite,
    roles::permit,
    video_applications::load_settings,
    video_qualification::{OFFICIAL_FORM_URL, Settings},
};

/// A named Nextcloud WebDAV account. The app password is never returned.
#[derive(Debug, Serialize, ToSchema)]
pub struct NextcloudProfile {
    pub id: Uuid,
    pub name: String,
    pub instance_url: String,
    pub username: String,
}

/// A public share root. The share password is never returned.
#[derive(Debug, Serialize, ToSchema)]
pub struct VideoShareRoot {
    pub id: Uuid,
    pub instance_url: String,
    pub share_token: String,
    pub has_password: bool,
    /// With `folder_path`: the profile's user folder the share maps to, for
    /// shares that disallow downloads.
    pub profile_id: Option<Uuid>,
    pub folder_path: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct VideoQualificationSettings {
    pub settings: Settings,
    /// Whether an uploaded form PDF exists (selectable as the source).
    pub uploaded_form_present: bool,
    /// The predefined official form URL.
    pub official_form_url: &'static str,
    pub nextcloud_profiles: Vec<NextcloudProfile>,
    pub share_roots: Vec<VideoShareRoot>,
}

/// The video qualification settings of the competition to edit, with the
/// Nextcloud profiles and share roots (their secrets are write-only). Admin.
#[utoipa::path(
    get,
    tags=["query", "video-qualification"],
    path="/get_video_qualification_settings",
    responses(
        (status=200, content_type="application/json", body=VideoQualificationSettings),
        (status=403, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db))]
pub async fn get_video_qualification_settings(
    Extension(db): Extension<ReloadableSqlite>,
    _: Granted<permit::ManageCompetition>,
) -> Result<Json<VideoQualificationSettings>, HttpError> {
    let db = db.get().await.clone();
    let mut tx = db.begin().await?;
    let loaded = load_settings(&mut tx).await?;
    let nextcloud_profiles = sqlx::query_as!(
        NextcloudProfile,
        r#"SELECT id as "id: Uuid", name, instance_url, username
        FROM nextcloud_profiles ORDER BY name"#
    )
    .fetch_all(&mut *tx)
    .await?;
    let share_roots = sqlx::query_as!(
        VideoShareRoot,
        r#"SELECT
            id as "id: Uuid", instance_url, share_token,
            password IS NOT NULL as "has_password!: bool",
            profile_id as "profile_id: Uuid", folder_path
        FROM video_share_roots ORDER BY instance_url, share_token"#
    )
    .fetch_all(&mut *tx)
    .await?;
    Ok(Json(VideoQualificationSettings {
        settings: loaded.settings,
        uploaded_form_present: loaded.form_pdf.is_some(),
        official_form_url: OFFICIAL_FORM_URL,
        nextcloud_profiles,
        share_roots,
    }))
}
