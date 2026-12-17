use axum::{Extension, Json};
use serde::Serialize;
use sqlx::SqliteConnection;
use time::OffsetDateTime;
use tracing::instrument;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    http_server::{
        ClientError, HttpError,
        extractor::auth::Granted,
        routes::command::edit_video_qualification_settings::{Scope, Settings, VideoContact},
    },
    reloadable_sqlite::ReloadableSqlite,
    roles::permit,
    system_settings,
    video_applications::load_settings,
};

/// A named Nextcloud WebDAV account. The app password is never returned.
#[derive(Debug, Serialize, ToSchema)]
pub struct NextcloudProfile {
    pub id: Uuid,
    pub scope: Scope,
    pub name: String,
    pub instance_url: String,
    pub username: String,
}

/// A public share root. The share password is never returned.
#[derive(Debug, Serialize, ToSchema)]
pub struct VideoShareRoot {
    pub id: Uuid,
    pub scope: Scope,
    pub instance_url: String,
    /// None in the event's view of a system share: the token opens the share
    /// like a password.
    pub share_token: Option<String>,
    pub has_password: bool,
    /// With `folder_path`: the profile's user folder the share maps to, for
    /// shares that disallow downloads.
    pub profile_id: Option<Uuid>,
    pub folder_path: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct VideoQualificationSettings {
    pub settings: Settings,
    /// Stands in while `settings.event_contacts` is empty: "Veranstalter:
    /// {competition}" with the competition's contact email, as it is now.
    /// None without a contact email.
    pub default_event_contact: Option<VideoContact>,
    /// Stands in while `settings.deadline` is empty: 12 hours before the
    /// event starts (its first timeplan entry, else midnight of its first
    /// day in German time), as it is now; RFC 3339, UTC.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub default_deadline: Option<OffsetDateTime>,
    /// Whether an uploaded form PDF exists (selectable as the source).
    pub uploaded_form_present: bool,
    /// The official form URL, a system setting.
    pub official_form_url: String,
    pub nextcloud_profiles: Vec<NextcloudProfile>,
    pub share_roots: Vec<VideoShareRoot>,
}

/// The Nextcloud profiles and share roots of both scopes, without secrets
/// (they are write-only), the system's after the event's.
pub async fn load_nextcloud(
    conn: &mut SqliteConnection,
) -> sqlx::Result<(Vec<NextcloudProfile>, Vec<VideoShareRoot>)> {
    let profiles = sqlx::query_as!(
        NextcloudProfile,
        r#"SELECT id as "id: Uuid", scope as "scope: Scope", name, instance_url, username
        FROM nextcloud_profiles ORDER BY scope, name"#
    )
    .fetch_all(&mut *conn)
    .await?;
    let roots = sqlx::query_as!(
        VideoShareRoot,
        r#"SELECT
            id as "id: Uuid", scope as "scope: Scope", instance_url,
            share_token as "share_token?",
            password IS NOT NULL as "has_password!: bool",
            profile_id as "profile_id: Uuid", folder_path
        FROM video_share_roots ORDER BY scope, instance_url, share_token"#
    )
    .fetch_all(&mut *conn)
    .await?;
    Ok((profiles, roots))
}

/// The video qualification settings of the competition to edit, with the
/// Nextcloud profiles and share roots of the event and, read-only, of the
/// system (their secrets are write-only). Admin.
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
    let (nextcloud_profiles, mut share_roots) = load_nextcloud(&mut tx).await?;
    for root in &mut share_roots {
        if root.scope == Scope::System {
            root.share_token = None;
        }
    }
    let official_form_url = system_settings::get(&db).await?;
    let official_form_url = official_form_url.official_video_form_url();
    Ok(Json(VideoQualificationSettings {
        settings: loaded.settings,
        default_event_contact: loaded.default_event_contact,
        default_deadline: loaded.default_deadline,
        uploaded_form_present: loaded.form_pdf.is_some(),
        official_form_url: official_form_url.to_string(),
        nextcloud_profiles,
        share_roots,
    }))
}
