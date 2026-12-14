use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use tracing::{info, instrument};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    act_type::ActType,
    http_server::{ClientError, HttpError, extractor::auth::Granted},
    reloadable_sqlite::{ReloadableSqlite, begin_write},
    roles::permit,
    utils::{is_http_url, is_plausible_email},
};

/// What clubs can do; each mode adds to the one before (`on_without_rep_mail`
/// is `on` minus mail to the state representatives).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type, ToSchema, Default,
)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "TEXT", rename_all = "snake_case")]
pub enum Mode {
    #[default]
    Off,
    LinkToForm,
    LinkTracking,
    On,
    OnWithoutRepMail,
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

/// A contact of the event or a state representative (Landesvertreter): clubs see
/// both, and the workflow's mails go to the address.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct VideoContact {
    pub name: String,
    pub email: String,
}

/// The editable settings, as the admin UI sends and gets them.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct Settings {
    pub mode: Mode,
    pub form_source: Option<FormSource>,
    /// Used with the source `custom`.
    pub form_url: Option<String>,
    pub instructions: String,
    pub event_contacts: Vec<VideoContact>,
    pub state_representatives: Vec<VideoContact>,
    pub eligible_act_types: Vec<ActType>,
    /// Submissions close at or after it; RFC 3339.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub deadline: Option<time::OffsetDateTime>,
}

/// Trims texts, drops contact rows left empty and repeated act types.
fn normalize(s: &mut Settings) {
    s.instructions = s.instructions.trim().to_string();
    for list in [&mut s.event_contacts, &mut s.state_representatives] {
        for contact in list.iter_mut() {
            contact.name = contact.name.trim().to_string();
            contact.email = contact.email.trim().to_string();
        }
        list.retain(|c| !c.name.is_empty() || !c.email.is_empty());
    }
    s.form_url = s
        .form_url
        .take()
        .map(|url| url.trim().to_string())
        .filter(|url| !url.is_empty());
    let mut seen = std::collections::HashSet::new();
    s.eligible_act_types.retain(|t| seen.insert(*t));
}

/// The problems that stop a save. Never falls back to another source: a mode
/// that shows the form needs one that is usable as chosen.
fn validate(s: &Settings, has_pdf: bool) -> Vec<String> {
    let mut errors = vec![];
    match s.form_source {
        None if s.mode != Mode::Off => errors.push(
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
    for list in [&s.event_contacts, &s.state_representatives] {
        let mut seen = std::collections::HashSet::new();
        for VideoContact { name, email } in list {
            if name.is_empty() {
                errors.push(format!("Für {email} fehlt der Name."));
            }
            if !is_plausible_email(email) {
                errors.push(format!("{email} ist keine gültige E-Mail-Adresse."));
            } else if !seen.insert(email.to_lowercase()) {
                errors.push(format!("{email} steht doppelt in der Liste."));
            }
        }
    }
    errors
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct EditVideoQualificationSettingsBody {
    settings: Settings,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct EditVideoQualificationSettingsResponse {}

/// Saves the competition's video qualification settings: mode, form source,
/// instructions, event contacts, state representatives, eligible act types and
/// deadline.
/// Every mode but `off` needs a usable form source; nothing falls back to
/// another one. A mode change keeps existing applications and media. Admin.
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
#[instrument(skip(db))]
#[axum::debug_handler]
pub async fn edit_video_qualification_settings(
    Extension(db): Extension<ReloadableSqlite>,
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
    let errors = validate(&settings, has_pdf);
    if !errors.is_empty() {
        return Err(HttpError::BadRequestMessage(errors.join(" ")));
    }
    let act_types = serde_json::to_string(&settings.eligible_act_types)
        .map_err(|_| HttpError::InternalServerError)?;
    sqlx::query!(
        "UPDATE video_qualification_settings SET
            mode = ?, form_source = ?, form_url = ?, instructions = ?,
            eligible_act_types = ?, deadline = ?
        WHERE id = 1",
        settings.mode,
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
    for (role, list) in [
        ("event", &settings.event_contacts),
        ("state_representative", &settings.state_representatives),
    ] {
        for contact in list {
            let id = Uuid::now_v7();
            sqlx::query!(
                "INSERT INTO video_contacts (id, role, name, email) VALUES (?, ?, ?, ?)",
                id,
                role,
                contact.name,
                contact.email,
            )
            .execute(&mut *tx)
            .await?;
        }
    }
    tx.commit().await?;
    info!("Video qualification mode is now {:?}", settings.mode);
    Ok(Json(EditVideoQualificationSettingsResponse {}))
}
