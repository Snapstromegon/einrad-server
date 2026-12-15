use axum::{Extension, Json};
use serde::Serialize;
use time::OffsetDateTime;
use tracing::instrument;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    federation_representatives::Representative,
    http_server::{
        ClientError, HttpError,
        extractor::auth::Granted,
        routes::command::edit_video_qualification_settings::{
            FormSource, Mode, Settings, VideoContact, default_deadline,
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
    let contacts = sqlx::query!("SELECT role, name, email, label FROM video_contacts ORDER BY id")
        .fetch_all(&mut *tx)
        .await?;
    let event_contacts = contacts
        .iter()
        .filter(|c| c.role == "event")
        .map(|c| VideoContact {
            name: c.name.clone(),
            email: c.email.clone(),
        })
        .collect();
    let federation_representatives = contacts
        .iter()
        .filter(|c| c.role == "federation_representative")
        .map(|c| Representative {
            name: c.name.clone(),
            email: c.email.clone(),
            label: c.label.clone(),
        })
        .collect();
    let federation_representative_groups = sqlx::query_scalar!(
        r#"SELECT group_id as "group_id!: Uuid" FROM video_federation_representative_groups"#
    )
    .fetch_all(&mut *tx)
    .await?;
    let competition = sqlx::query!(
        r#"SELECT name, contact_email, start_date as "start_date: time::Date" FROM competition"#
    )
    .fetch_optional(&mut *tx)
    .await?;
    let first_entry_start = sqlx::query_scalar!(
        r#"SELECT earliest_start_time as "start: OffsetDateTime"
        FROM timeplan ORDER BY position, id LIMIT 1"#
    )
    .fetch_optional(&mut *tx)
    .await?
    .flatten();
    let default_deadline = competition
        .as_ref()
        .map(|c| default_deadline(first_entry_start, c.start_date));
    let default_event_contact = competition.and_then(|c| {
        Some(VideoContact {
            name: format!("Veranstalter: {}", c.name),
            email: c.contact_email.filter(|e| !e.is_empty())?,
        })
    });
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
            event_contacts,
            federation_representatives,
            federation_representative_groups,
            eligible_act_types: parse_list(&row.eligible_act_types)?,
            deadline: row.deadline,
        },
        default_event_contact,
        default_deadline,
        uploaded_form_present: row.uploaded,
        official_form_url: official_form_url.to_string(),
        nextcloud_profiles,
        share_roots,
    }))
}
