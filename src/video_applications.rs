//! Per-act video qualification applications (#416): the loaders, the club's
//! view and the mails shared by the endpoints. The endpoints own the writes.
//!
//! "Representatives" here are the freestyle representatives of the settings
//! (`representative_recipients`), not a club's representative (`club_mails`).

use serde::Serialize;
use sqlx::SqliteConnection;
use time::OffsetDateTime;
use tracing::warn;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    act_type::ActType,
    http_server::HttpError,
    ids::ActId,
    mailer::{Mailer, TextMail},
    templates::{VideoApplicationMail, VideoApplicationReceipt, VideoApplicationStatus},
    video_qualification::{
        ApplicationStatus, DownloadState, FormSource, Mode, Settings, VideoUrlKind,
        application_recipients, classify_video_url, shown_download_state,
    },
};
use askama::Template;

/// Data folder of the uploaded application PDFs (ADR 0026). Served only
/// through authenticated endpoints.
pub const APPLICATIONS_DIR: &str = "video_applications";
/// The largest application PDF.
pub const MAX_PDF_SIZE: usize = 10 * 1024 * 1024;

/// The settings with the file name of the uploaded form.
pub struct LoadedSettings {
    pub settings: Settings,
    pub form_pdf: Option<String>,
}

fn parse_list<T: serde::de::DeserializeOwned>(json: &str) -> Result<Vec<T>, HttpError> {
    // The column's CHECK guarantees an array; entries come from this server.
    serde_json::from_str(json).map_err(|_| HttpError::InternalServerError)
}

/// The event's video qualification settings (ADR 0030).
pub async fn load_settings(conn: &mut SqliteConnection) -> Result<LoadedSettings, HttpError> {
    let row = sqlx::query!(
        r#"SELECT
            mode as "mode: Mode",
            form_source as "form_source: FormSource",
            form_url,
            form_pdf,
            instructions,
            public_event_contact,
            public_representative_contact,
            event_recipients,
            representative_recipients,
            eligible_act_types,
            deadline as "deadline: OffsetDateTime"
        FROM video_qualification_settings WHERE id = 1"#
    )
    .fetch_one(&mut *conn)
    .await?;
    Ok(LoadedSettings {
        settings: Settings {
            mode: row.mode,
            form_source: row.form_source,
            form_url: row.form_url,
            instructions: row.instructions,
            public_event_contact: row.public_event_contact,
            public_representative_contact: row.public_representative_contact,
            event_recipients: parse_list(&row.event_recipients)?,
            representative_recipients: parse_list(&row.representative_recipients)?,
            eligible_act_types: parse_list(&row.eligible_act_types)?,
            deadline: row.deadline,
        },
        form_pdf: row.form_pdf,
    })
}

/// How the event's Nextcloud profiles and share roots see a video URL.
pub async fn classify_url(
    conn: &mut SqliteConnection,
    url: &str,
) -> Result<VideoUrlKind, HttpError> {
    let profiles: Vec<String> = sqlx::query_scalar("SELECT instance_url FROM nextcloud_profiles")
        .fetch_all(&mut *conn)
        .await?;
    let roots: Vec<(String, String)> =
        sqlx::query_as("SELECT instance_url, share_token FROM video_share_roots")
            .fetch_all(&mut *conn)
            .await?;
    Ok(classify_video_url(url, &profiles, &roots))
}

/// Whether the club deadline has passed.
pub fn deadline_passed(settings: &Settings, now: OffsetDateTime) -> bool {
    settings.deadline.is_some_and(|deadline| now >= deadline)
}

/// An act as the application sees it.
pub struct ActInfo {
    pub name: String,
    pub act_type: ActType,
    /// The clubs of the act's riders and its owner club.
    pub clubs: String,
}

pub async fn load_act(conn: &mut SqliteConnection, act_id: ActId) -> Result<ActInfo, HttpError> {
    let (name, act_type, clubs): (String, ActType, Option<String>) = sqlx::query_as(
        r#"SELECT acts.name, acts.act_type, (
            SELECT group_concat(name, ', ') FROM (
                SELECT DISTINCT clubs.name FROM clubs
                WHERE clubs.id = acts.owner_club_id OR clubs.id IN (
                    SELECT rider.club_id FROM act_participants
                    JOIN rider ON rider.id = act_participants.rider_id
                    WHERE act_participants.act_id = acts.id)
                ORDER BY clubs.name)
        ) FROM acts WHERE acts.id = ?"#,
    )
    .bind(act_id)
    .fetch_optional(&mut *conn)
    .await?
    .ok_or(HttpError::NotFound)?;
    Ok(ActInfo {
        name,
        act_type,
        clubs: clubs.unwrap_or_default(),
    })
}

/// An entry of an application's history.
#[derive(Debug, Serialize, ToSchema)]
pub struct HistoryEntry {
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub at: OffsetDateTime,
    /// `submitted`, `resubmitted`, `password_updated` or `decided`.
    pub kind: String,
    pub status: ApplicationStatus,
    pub public_note: String,
    pub video_url: String,
    pub has_pdf: bool,
}

pub async fn load_history(
    conn: &mut SqliteConnection,
    application_id: Uuid,
) -> Result<Vec<HistoryEntry>, HttpError> {
    let rows: Vec<(
        OffsetDateTime,
        String,
        ApplicationStatus,
        String,
        String,
        bool,
    )> = sqlx::query_as(
        "SELECT at, kind, status, public_note, video_url, has_pdf
            FROM video_application_history WHERE application_id = ? ORDER BY at, id",
    )
    .bind(application_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows
        .into_iter()
        .map(
            |(at, kind, status, public_note, video_url, has_pdf)| HistoryEntry {
                at,
                kind,
                status,
                public_note,
                video_url,
                has_pdf,
            },
        )
        .collect())
}

/// Where an application's video download stands (#414). The error never
/// holds a URL or a secret.
#[derive(Debug, Serialize, ToSchema)]
pub struct DownloadInfo {
    pub state: DownloadState,
    /// Why the last attempt failed.
    pub error: Option<String>,
    /// Bytes of the downloaded copy.
    pub size: Option<i64>,
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub downloaded_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub media_deleted_at: Option<OffsetDateTime>,
}

/// The download columns of a row: state, error, size, download and deletion time.
pub type DownloadRow = (
    DownloadState,
    Option<String>,
    Option<i64>,
    Option<OffsetDateTime>,
    Option<OffsetDateTime>,
);

/// What the club and the review show of the download; `None` outside the full
/// modes (see [`shown_download_state`]).
pub fn download_info(
    row: DownloadRow,
    mode: Mode,
    deployment_enabled: bool,
) -> Option<DownloadInfo> {
    let (stored, error, size, downloaded_at, media_deleted_at) = row;
    let state = shown_download_state(stored, mode, deployment_enabled)?;
    Some(DownloadInfo {
        state,
        error: if state == DownloadState::Failed {
            error
        } else {
            None
        },
        size,
        downloaded_at,
        media_deleted_at,
    })
}

/// The application as the club sees it. The share password is never in it.
#[derive(Debug, Serialize, ToSchema)]
pub struct ApplicationView {
    pub video_url: String,
    /// Whether the club saved a share password (write-only).
    pub has_password: bool,
    /// Whether the club may give a password for this URL.
    pub asks_for_password: bool,
    /// Only when the mode tracks applications.
    pub status: Option<ApplicationStatus>,
    pub public_note: String,
    pub has_pdf: bool,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub submitted_at: OffsetDateTime,
    /// Only when the mode tracks applications.
    pub history: Vec<HistoryEntry>,
    /// The video download; only in the full modes (or for an existing copy).
    pub download: Option<DownloadInfo>,
}

/// How the club gets the selected form: a file from this server or a link.
#[derive(Debug, Serialize, ToSchema)]
pub struct FormLink {
    /// `file`: `/api/query/get_video_application_form`; `link`: `url`.
    pub kind: String,
    pub url: String,
}

/// What a club sees of an act's video qualification: no recipients, no
/// Nextcloud profiles or share roots, no passwords.
#[derive(Debug, Serialize, ToSchema)]
pub struct VideoApplicationView {
    pub mode: Mode,
    /// The act's type may apply.
    pub eligible: bool,
    /// The club can save now: the mode takes applications, the act is
    /// eligible and the deadline hasn't passed.
    pub can_edit: bool,
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub deadline: Option<OffsetDateTime>,
    pub instructions: String,
    pub public_event_contact: String,
    pub public_representative_contact: String,
    pub form: Option<FormLink>,
    pub application: Option<ApplicationView>,
}

/// The form the clubs get, in every mode but `off`; never replaced by another.
fn form_link(loaded: &LoadedSettings) -> Option<FormLink> {
    let settings = &loaded.settings;
    if settings.mode == Mode::Off {
        return None;
    }
    let (kind, url) = match settings.form_source? {
        FormSource::Bundled => ("file", "/api/query/get_video_application_form".to_string()),
        FormSource::Uploaded => ("file", "/api/query/get_video_application_form".to_string()),
        FormSource::Official => (
            "link",
            crate::video_qualification::OFFICIAL_FORM_URL.to_string(),
        ),
        FormSource::Custom => ("link", settings.form_url.clone()?),
    };
    Some(FormLink {
        kind: kind.into(),
        url,
    })
}

/// The club's view of `act_id` (access is checked by the caller).
pub async fn build_view(
    conn: &mut SqliteConnection,
    act_id: ActId,
    now: OffsetDateTime,
    downloads_enabled: bool,
) -> Result<VideoApplicationView, HttpError> {
    let loaded = load_settings(conn).await?;
    let settings = &loaded.settings;
    let act = load_act(conn, act_id).await?;
    let eligible = settings.eligible_act_types.contains(&act.act_type);
    type Row = (
        Uuid,
        Option<String>,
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
    );
    let row: Option<Row> = sqlx::query_as(
        "SELECT id, video_url, share_password IS NOT NULL, status, public_note,
                pdf_file IS NOT NULL, submitted_at,
                download_state, download_error, video_size, downloaded_at, media_deleted_at
            FROM video_applications WHERE act_id = ?",
    )
    .bind(act_id)
    .fetch_optional(&mut *conn)
    .await?;
    let application = match row {
        None => None,
        Some((
            id,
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
            media_deleted_at,
        )) => {
            let download = (state, error, size, downloaded_at, media_deleted_at);
            let tracks = settings.mode.tracks();
            let video_url = video_url.unwrap_or_default();
            Some(ApplicationView {
                asks_for_password: classify_url(conn, &video_url).await?.asks_for_password(),
                download: download_info(download, settings.mode, downloads_enabled),
                video_url,
                has_password,
                status: tracks.then_some(status),
                public_note: if tracks { public_note } else { String::new() },
                has_pdf: tracks && has_pdf,
                submitted_at,
                history: if tracks {
                    load_history(conn, id).await?
                } else {
                    vec![]
                },
            })
        }
    };
    Ok(VideoApplicationView {
        mode: settings.mode,
        eligible,
        can_edit: settings.mode != Mode::Off && eligible && !deadline_passed(settings, now),
        deadline: settings.deadline,
        instructions: settings.instructions.clone(),
        public_event_contact: settings.public_event_contact.clone(),
        public_representative_contact: settings.public_representative_contact.clone(),
        form: form_link(&loaded),
        application,
    })
}

/// A stored PDF name is `<uuid>.pdf`, written by the upload; never a path.
pub fn is_pdf_name(name: &str) -> bool {
    name.strip_suffix(".pdf")
        .is_some_and(|id| id.len() == 36 && Uuid::parse_str(id).is_ok())
}

/// `31.12.2027 18:30 UTC`.
pub fn german_time(at: OffsetDateTime) -> String {
    let format = time::macros::format_description!("[day].[month].[year] [hour]:[minute]");
    at.to_offset(time::UtcOffset::UTC)
        .format(&format)
        .map(|text| format!("{text} UTC"))
        .unwrap_or_default()
}

/// What the application mails say about an application.
pub struct MailContext<'a> {
    pub event_name: &'a str,
    pub act: &'a ActInfo,
    pub video_url: &'a str,
    /// Only a password the club supplied.
    pub share_password: Option<&'a str>,
    pub submitted_at: OffsetDateTime,
    /// The decision before a password update.
    pub status: ApplicationStatus,
    pub pdf: Option<Vec<u8>>,
}

/// Sends the application mail (or with `is_update` the marked password
/// update) to the event contacts, and in mode `on` the representatives, each
/// recipient in a message of its own. A failing mail is logged and doesn't
/// fail the request: the application is saved.
pub async fn send_application_mails(
    mailer: &Mailer,
    settings: &Settings,
    context: &MailContext<'_>,
    is_update: bool,
) {
    let submitted_at = german_time(context.submitted_at);
    let body = VideoApplicationMail {
        event_name: context.event_name,
        is_update,
        submitted_at: &submitted_at,
        status: context.status.label(),
        club: &context.act.clubs,
        act: &context.act.name,
        act_type: context.act.act_type.german_name(),
        video_url: context.video_url,
        share_password: context.share_password,
        has_pdf: context.pdf.is_some(),
    }
    .render();
    let Ok(body) = body else {
        warn!("Cannot render the video application mail");
        return;
    };
    let subject = format!(
        "{}{} - Antrag auf Videoqualifikation: {}",
        if is_update { "Aktualisierung: " } else { "" },
        context.event_name,
        context.act.name
    );
    for to in application_recipients(
        settings.mode,
        &settings.event_recipients,
        &settings.representative_recipients,
    ) {
        let mail = TextMail {
            to: &[&to],
            reply_to: None,
            subject: &subject,
            body: &body,
        };
        let result = match &context.pdf {
            Some(pdf) => {
                mailer
                    .send_with_pdf(&mail, "Antrag-Videoqualifikation.pdf", pdf.clone())
                    .await
            }
            None => mailer.send(&mail).await,
        };
        if let Err(error) = result {
            warn!("Cannot send the video application mail: {error}");
        }
    }
}

/// The verified address of a user, with the name.
pub async fn verified_contact(
    conn: &mut SqliteConnection,
    user_id: Uuid,
) -> Result<Option<(String, String)>, HttpError> {
    Ok(
        sqlx::query_as("SELECT email, name FROM users WHERE id = ? AND email_verified")
            .bind(user_id)
            .fetch_optional(&mut *conn)
            .await?,
    )
}

/// The receipt for a submission, to the submitter's verified address only:
/// no PDF, no password.
pub async fn send_receipt(
    mailer: &Mailer,
    to: &str,
    name: &str,
    event_name: &str,
    act: &ActInfo,
    video_url: &str,
) {
    let body = VideoApplicationReceipt {
        event_name,
        name,
        club: &act.clubs,
        act: &act.name,
        video_url,
    }
    .render();
    send_plain(
        mailer,
        to,
        &format!("{event_name} - Antrag auf Videoqualifikation erhalten"),
        body,
    )
    .await;
}

/// The decision on an application, to the submitter's verified address only.
pub async fn send_status(
    mailer: &Mailer,
    to: &str,
    name: &str,
    event_name: &str,
    act: &ActInfo,
    status: ApplicationStatus,
    note: &str,
) {
    let body = VideoApplicationStatus {
        event_name,
        name,
        club: &act.clubs,
        act: &act.name,
        status: status.label(),
        note,
    }
    .render();
    send_plain(
        mailer,
        to,
        &format!(
            "{event_name} - Antrag auf Videoqualifikation {}",
            status.label()
        ),
        body,
    )
    .await;
}

async fn send_plain(mailer: &Mailer, to: &str, subject: &str, body: askama::Result<String>) {
    let Ok(body) = body else {
        warn!("Cannot render a video application mail");
        return;
    };
    if let Err(error) = mailer.send_text(to, subject, &body).await {
        warn!("Cannot send a video application mail: {error}");
    }
}
