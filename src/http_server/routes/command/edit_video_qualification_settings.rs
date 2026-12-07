use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use tracing::{info, instrument};
use utoipa::ToSchema;

use crate::{
    act_type::ActType,
    http_server::{ClientError, HttpError, extractor::auth::Granted},
    reloadable_sqlite::{ReloadableSqlite, begin_write},
    roles::permit,
    utils::{is_http_url, is_plausible_email},
};

/// What clubs can do; each mode adds to the one before (`on_without_rep_mail`
/// is `on` minus mail to the representatives).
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

/// The editable settings, as the admin UI sends and gets them.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct Settings {
    pub mode: Mode,
    pub form_source: Option<FormSource>,
    /// Used with the source `custom`.
    pub form_url: Option<String>,
    pub instructions: String,
    pub public_event_contact: String,
    pub public_representative_contact: String,
    /// Private recipients of the event contact's mails.
    pub event_recipients: Vec<String>,
    /// Private recipients of the representatives' mails.
    pub representative_recipients: Vec<String>,
    pub eligible_act_types: Vec<ActType>,
    /// Submissions close at or after it; RFC 3339.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub deadline: Option<time::OffsetDateTime>,
}

/// Trims texts, drops blank and repeated entries.
fn normalize(s: &mut Settings) {
    for text in [
        &mut s.instructions,
        &mut s.public_event_contact,
        &mut s.public_representative_contact,
    ] {
        *text = text.trim().to_string();
    }
    s.form_url = s
        .form_url
        .take()
        .map(|url| url.trim().to_string())
        .filter(|url| !url.is_empty());
    for list in [&mut s.event_recipients, &mut s.representative_recipients] {
        let mut seen = std::collections::HashSet::new();
        *list = list
            .iter()
            .map(|mail| mail.trim().to_string())
            .filter(|mail| !mail.is_empty() && seen.insert(mail.to_lowercase()))
            .collect();
    }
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
    for mail in s
        .event_recipients
        .iter()
        .chain(&s.representative_recipients)
    {
        if !is_plausible_email(mail) {
            errors.push(format!("{mail} ist keine gültige E-Mail-Adresse."));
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
/// instructions, contacts, recipients, eligible act types and deadline.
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
    let event_recipients = serde_json::to_string(&settings.event_recipients)
        .map_err(|_| HttpError::InternalServerError)?;
    let representative_recipients = serde_json::to_string(&settings.representative_recipients)
        .map_err(|_| HttpError::InternalServerError)?;
    let act_types = serde_json::to_string(&settings.eligible_act_types)
        .map_err(|_| HttpError::InternalServerError)?;
    sqlx::query!(
        "UPDATE video_qualification_settings SET
            mode = ?, form_source = ?, form_url = ?, instructions = ?,
            public_event_contact = ?, public_representative_contact = ?,
            event_recipients = ?, representative_recipients = ?,
            eligible_act_types = ?, deadline = ?
        WHERE id = 1",
        settings.mode,
        settings.form_source,
        settings.form_url,
        settings.instructions,
        settings.public_event_contact,
        settings.public_representative_contact,
        event_recipients,
        representative_recipients,
        act_types,
        settings.deadline,
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    info!("Video qualification mode is now {:?}", settings.mode);
    Ok(Json(EditVideoQualificationSettingsResponse {}))
}
