use std::sync::Arc;

use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use tracing::{info, instrument};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    act_type::ActType,
    federation_representatives::{self, Representative, contact_errors},
    http_server::{
        ClientError, HttpError, HttpServerOptions,
        extractor::auth::{Auth, Granted},
    },
    reloadable_sqlite::{ReloadableSqlite, begin_write},
    roles::{Permission, permit},
    utils::is_http_url,
};

/// How clubs submit their application (ADR 0031).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type, ToSchema, Default,
)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "TEXT", rename_all = "snake_case")]
pub enum Submission {
    /// The club enters the video URL and sends the application mail itself.
    ClubMail,
    /// The club also uploads the completed PDF, and still sends the mail itself.
    UploadClubMail,
    /// The club uploads the PDF; the app mails the representatives and the
    /// event contacts.
    #[default]
    UploadAutoMail,
}

impl Submission {
    /// Whether the club uploads the completed PDF in the app.
    pub fn uploads(self) -> bool {
        self != Self::ClubMail
    }

    /// Whether the app sends the application mail (and the receipt), else
    /// the club does.
    pub fn app_sends_mail(self) -> bool {
        self == Self::UploadAutoMail
    }
}

/// Whose entries a Nextcloud profile or share root is: the system admins keep
/// the system ones for all events, an event keeps its own (ADR 0030).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type, ToSchema)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "TEXT", rename_all = "snake_case")]
pub enum Scope {
    System,
    Event,
}

impl Scope {
    /// The system's entries need the system admin, the event's the organizer.
    pub fn ensure_may_edit(self, auth: &Auth) -> Result<(), HttpError> {
        if self == Self::System && !auth.can(Permission::ManageSystem) {
            return Err(HttpError::ForbiddenMessage(
                "Das darf nur der Systemadmin.".into(),
            ));
        }
        Ok(())
    }
}

/// Where the application form shown to the clubs comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type, ToSchema)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "TEXT", rename_all = "snake_case")]
pub enum FormSource {
    /// The PDF built into the server.
    Bundled,
    /// The system setting `official_video_form_url`.
    Official,
    /// `form_url`.
    Custom,
    /// The PDF an admin uploaded (`form_pdf`).
    Uploaded,
}

/// A contact of the event: clubs see it, and the workflow's mails go to the
/// address.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct VideoContact {
    pub name: String,
    pub email: String,
}

/// The editable settings, as the admin UI sends and gets them.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct Settings {
    /// Switched off, clubs can't apply (existing applications stay).
    pub enabled: bool,
    pub submission: Submission,
    /// Whether clubs see the status and history and get decision mails.
    pub club_tracking: bool,
    pub form_source: Option<FormSource>,
    /// Used with the source `custom`.
    pub form_url: Option<String>,
    pub instructions: String,
    /// Empty: the event's own contact (see `default_event_contact` of the
    /// query) stands in.
    pub event_contacts: Vec<VideoContact>,
    /// The event's own federation representatives (Verbandsvertreter).
    pub federation_representatives: Vec<Representative>,
    /// Groups whose members are representatives too, as the groups stand.
    #[schema(value_type = Vec<String>, format = Uuid)]
    pub federation_representative_groups: Vec<Uuid>,
    pub eligible_act_types: Vec<ActType>,
    /// Submissions close at or after it; RFC 3339.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub deadline: Option<time::OffsetDateTime>,
}

/// The deadline while none is set: 12 hours before the event starts. That's
/// the first timeplan entry's start, or without one midnight of the first
/// day in German time (the system only targets Germany for now).
pub fn default_deadline(
    first_entry_start: Option<time::OffsetDateTime>,
    start_date: time::Date,
) -> time::OffsetDateTime {
    let start = first_entry_start.unwrap_or_else(|| german_midnight(start_date));
    (start - time::Duration::hours(12)).to_offset(time::UtcOffset::UTC)
}

fn german_midnight(date: time::Date) -> time::OffsetDateTime {
    let midnight = jiff::civil::date(date.year() as i16, date.month() as i8, date.day() as i8)
        .in_tz("Europe/Berlin")
        .expect("bundled time zone; midnight exists in German time");
    time::OffsetDateTime::from_unix_timestamp(midnight.timestamp().as_second())
        .expect("a date the time crate can hold")
}

/// Trims texts, drops contact rows left empty and repeated act types.
fn normalize(s: &mut Settings) {
    s.instructions = s.instructions.trim().to_string();
    for contact in &mut s.event_contacts {
        contact.name = contact.name.trim().to_string();
        contact.email = contact.email.trim().to_string();
    }
    s.event_contacts
        .retain(|c| !c.name.is_empty() || !c.email.is_empty());
    federation_representatives::normalize(&mut s.federation_representatives);
    let mut groups = std::collections::HashSet::new();
    s.federation_representative_groups
        .retain(|id| groups.insert(*id));
    s.form_url = s
        .form_url
        .take()
        .map(|url| url.trim().to_string())
        .filter(|url| !url.is_empty());
    let mut seen = std::collections::HashSet::new();
    s.eligible_act_types.retain(|t| seen.insert(*t));
}

/// The problems that stop a save. Never falls back to another source: an
/// enabled video qualification shows the form and needs one that is usable as
/// chosen.
fn validate(s: &Settings, has_pdf: bool) -> Vec<String> {
    let mut errors = vec![];
    match s.form_source {
        None if s.enabled => errors.push(
            "Wähle eine Quelle für das Antragsformular, bevor du die Videoqualifikation einschaltest."
                .into(),
        ),
        Some(FormSource::Custom) if !s.form_url.as_deref().is_some_and(is_http_url) => {
            errors.push("Die eigene Formular-URL muss eine http(s)-URL sein.".into());
        }
        Some(FormSource::Uploaded) if !has_pdf => {
            errors.push("Lade zuerst ein PDF hoch, um es als Formular zu verwenden.".into());
        }
        _ => {}
    }
    errors.extend(contact_errors(
        s.event_contacts
            .iter()
            .map(|c| (c.name.as_str(), c.email.as_str())),
    ));
    errors.extend(contact_errors(
        s.federation_representatives
            .iter()
            .map(|r| (r.name.as_str(), r.email.as_str())),
    ));
    errors
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct EditVideoQualificationSettingsBody {
    settings: Settings,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct EditVideoQualificationSettingsResponse {}

/// Saves the competition's video qualification settings: enabled, submission,
/// club tracking, form source, instructions, event contacts, federation representatives and the groups
/// used, eligible act types and deadline.
/// Enabled needs a usable form source; nothing falls back to another one.
/// Disabling keeps existing applications and media. Admin.
#[utoipa::path(
    post,
    tags=["command", "video-qualification"],
    path="/edit_video_qualification_settings",
    request_body=EditVideoQualificationSettingsBody,
    responses(
        (status=200, content_type="application/json", body=EditVideoQualificationSettingsResponse),
        (status=400, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, options))]
#[axum::debug_handler]
pub async fn edit_video_qualification_settings(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(options): Extension<Arc<HttpServerOptions>>,
    _: Granted<permit::ManageCompetition>,
    Json(body): Json<EditVideoQualificationSettingsBody>,
) -> Result<Json<EditVideoQualificationSettingsResponse>, HttpError> {
    let mut settings = body.settings;
    normalize(&mut settings);
    let db = db.get().await.clone();
    let mut tx = begin_write(&db).await?;
    let has_pdf = sqlx::query_scalar!(
        r#"SELECT form_pdf IS NOT NULL as "present!: bool" FROM video_qualification_settings WHERE id = 1"#
    )
    .fetch_one(&mut *tx)
    .await?;
    let mut errors = validate(&settings, has_pdf);
    for id in &settings.federation_representative_groups {
        let known = sqlx::query_scalar!(
            r#"SELECT EXISTS (SELECT 1 FROM federation_representative_groups WHERE id = ?) as "known!: bool""#,
            id
        )
        .fetch_one(&mut *tx)
        .await?;
        if !known {
            errors.push("Eine gewählte Gruppe von Verbandsvertretern gibt es nicht mehr.".into());
        }
    }
    if !errors.is_empty() {
        return Err(HttpError::BadRequestMessage(errors.join(" ")));
    }
    let act_types = serde_json::to_string(&settings.eligible_act_types)
        .map_err(|_| HttpError::InternalServerError)?;
    sqlx::query!(
        "UPDATE video_qualification_settings SET
            enabled = ?, submission = ?, club_tracking = ?, form_source = ?, form_url = ?,
            instructions = ?, eligible_act_types = ?, deadline = ?
        WHERE id = 1",
        settings.enabled,
        settings.submission,
        settings.club_tracking,
        settings.form_source,
        settings.form_url,
        settings.instructions,
        act_types,
        settings.deadline,
    )
    .execute(&mut *tx)
    .await?;
    // The lists are replaced as a whole; ids are minted in list order.
    sqlx::query!("DELETE FROM video_contacts")
        .execute(&mut *tx)
        .await?;
    for contact in &settings.event_contacts {
        let id = Uuid::now_v7();
        sqlx::query!(
            "INSERT INTO video_contacts (id, role, name, email) VALUES (?, 'event', ?, ?)",
            id,
            contact.name,
            contact.email,
        )
        .execute(&mut *tx)
        .await?;
    }
    for r in &settings.federation_representatives {
        let id = Uuid::now_v7();
        sqlx::query!(
            "INSERT INTO video_contacts (id, role, name, email, label)
            VALUES (?, 'federation_representative', ?, ?, ?)",
            id,
            r.name,
            r.email,
            r.label,
        )
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query!("DELETE FROM video_federation_representative_groups")
        .execute(&mut *tx)
        .await?;
    for id in &settings.federation_representative_groups {
        sqlx::query!(
            "INSERT INTO video_federation_representative_groups (group_id) VALUES (?)",
            id
        )
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    // Enabled, there may be queued applications waiting.
    options.video_downloads.trigger();
    info!(
        "Video qualification is now {} ({:?}, club tracking {})",
        if settings.enabled {
            "enabled"
        } else {
            "disabled"
        },
        settings.submission,
        settings.club_tracking
    );
    Ok(Json(EditVideoQualificationSettingsResponse {}))
}
