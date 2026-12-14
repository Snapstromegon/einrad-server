use axum::{Extension, Json};
use serde::Serialize;
use time::OffsetDateTime;
use tracing::instrument;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    http_server::{
        ClientError, HttpError,
        extractor::auth::Granted,
        routes::command::edit_video_qualification_settings::{
            FormSource, Mode, Settings, VideoContact,
        },
    },
    reloadable_sqlite::ReloadableSqlite,
    roles::permit,
    system_settings,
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
    /// The official form URL, a system setting.
    pub official_form_url: String,
    pub nextcloud_profiles: Vec<NextcloudProfile>,
    pub share_roots: Vec<VideoShareRoot>,
}

fn parse_list<T: serde::de::DeserializeOwned>(json: &str) -> Result<Vec<T>, HttpError> {
    // The column's CHECK guarantees an array; entries come from this server.
    serde_json::from_str(json).map_err(|_| HttpError::InternalServerError)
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
    let row = sqlx::query!(
        r#"SELECT
            mode as "mode: Mode",
            form_source as "form_source: FormSource",
            form_url,
            form_pdf IS NOT NULL as "uploaded!: bool",
            instructions,
            eligible_act_types,
            deadline as "deadline: OffsetDateTime"
        FROM video_qualification_settings WHERE id = 1"#
    )
    .fetch_one(&mut *tx)
    .await?;
    let contacts = sqlx::query!("SELECT role, name, email FROM video_contacts ORDER BY id")
        .fetch_all(&mut *tx)
        .await?;
    let contacts_of = |role: &str| {
        contacts
            .iter()
            .filter(|c| c.role == role)
            .map(|c| VideoContact {
                name: c.name.clone(),
                email: c.email.clone(),
            })
            .collect()
    };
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
    let official_form_url = system_settings::get(&db).await?;
    let official_form_url = official_form_url.official_video_form_url();
    Ok(Json(VideoQualificationSettings {
        settings: Settings {
            mode: row.mode,
            form_source: row.form_source,
            form_url: row.form_url,
            instructions: row.instructions,
            event_contacts: contacts_of("event"),
            state_representatives: contacts_of("state_representative"),
            eligible_act_types: parse_list(&row.eligible_act_types)?,
            deadline: row.deadline,
        },
        uploaded_form_present: row.uploaded,
        official_form_url: official_form_url.to_string(),
        nextcloud_profiles,
        share_roots,
    }))
}
