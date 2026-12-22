//! Per-act video qualification applications (#416): the loaders, the club's
//! view, the pure rules and the mails shared by the endpoints. The endpoints
//! own the writes.
//!
//! "Representatives" here are the federation representatives
//! (Verbandsvertreter) of the settings (#415), not a club's representative
//! (`club_mails`).

use std::collections::HashSet;

use askama::Template;
use serde::{Deserialize, Serialize};
use sqlx::{SqliteConnection, SqlitePool};
use time::OffsetDateTime;
use tracing::warn;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    act_type::ActType,
    federation_representatives::Representative,
    http_server::{
        HttpError,
        routes::command::edit_video_qualification_settings::{
            FormSource, Settings, Submission, VideoContact, default_deadline,
        },
    },
    ids::ActId,
    mailer::{Mailer, TextMail},
    system_settings,
    templates::{VideoApplicationMail, VideoApplicationReceipt, VideoApplicationStatus},
};

/// The external decision of the freestyle representatives.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type, ToSchema, Default,
)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "TEXT", rename_all = "snake_case")]
pub enum ApplicationStatus {
    #[default]
    Pending,
    Confirmed,
    Denied,
}

impl ApplicationStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Pending => "in Prüfung",
            Self::Confirmed => "bestätigt",
            Self::Denied => "abgelehnt",
        }
    }
}

/// Where an application's video download stands. `Disabled` is never stored:
/// it is what a download that has not happened is shown as while downloads
/// are off (ADR 0035).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type, ToSchema, Default,
)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "TEXT", rename_all = "snake_case")]
pub enum DownloadState {
    #[default]
    Queued,
    Downloading,
    Ready,
    Failed,
    NeedsPassword,
    /// An admin deleted the downloaded copy; the link stays.
    Deleted,
    Disabled,
}

/// The state shown for a stored one: an existing copy or a deletion always
/// shows, anything else is `disabled` while downloads are not `active` (the
/// system setting is on and the event's video qualification is enabled).
pub fn shown_download_state(stored: DownloadState, active: bool) -> DownloadState {
    match stored {
        DownloadState::Ready | DownloadState::Deleted => stored,
        _ if !active => DownloadState::Disabled,
        _ => stored,
    }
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
    pub video_deleted_at: Option<OffsetDateTime>,
    /// When an admin deleted the uploaded PDF; cleared by a new PDF.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub pdf_deleted_at: Option<OffsetDateTime>,
}

/// The download columns of a row: state, error, size, download time, video
/// and PDF deletion time.
pub type DownloadRow = (
    DownloadState,
    Option<String>,
    Option<i64>,
    Option<OffsetDateTime>,
    Option<OffsetDateTime>,
    Option<OffsetDateTime>,
);

/// What the club and the review show of the download; `active` as in
/// [`shown_download_state`].
pub fn download_info(row: DownloadRow, active: bool) -> DownloadInfo {
    let (stored, error, size, downloaded_at, video_deleted_at, pdf_deleted_at) = row;
    let state = shown_download_state(stored, active);
    DownloadInfo {
        state,
        error: if state == DownloadState::Failed {
            error
        } else {
            None
        },
        size,
        downloaded_at,
        video_deleted_at,
        pdf_deleted_at,
    }
}

/// What a club's save does to its application.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// No application yet.
    New,
    /// The URL or the PDF changed: back to pending, a new application mail.
    Resubmit,
    /// Only a new share password: no reset, an update mail.
    PasswordOnly,
    /// Nothing changed: no history entry, no mail.
    Unchanged,
}

/// How a save changes an existing application. `existing` is the stored URL;
/// a password counts only when the club supplied a new one.
pub fn classify_change(
    existing: Option<&str>,
    new_url: &str,
    new_pdf: bool,
    new_password: bool,
) -> Change {
    match existing {
        None => Change::New,
        Some(url) if url != new_url || new_pdf => Change::Resubmit,
        Some(_) if new_password => Change::PasswordOnly,
        Some(_) => Change::Unchanged,
    }
}

/// How a submitted video URL is fetched; decides whether the club is asked
/// for a share password.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VideoUrlKind {
    /// An authenticated WebDAV URL of a Nextcloud profile (system or event).
    MatchedProfile,
    /// A public share of a configured share root, system or event (its password is used).
    MatchedShareRoot,
    /// A Nextcloud public share without a share root: the club may
    /// give the password.
    UnmatchedNextcloudShare,
    /// Any other link: nothing to ask.
    Other,
}

impl VideoUrlKind {
    /// Only an unmatched Nextcloud public share shows the password field.
    pub fn asks_for_password(self) -> bool {
        self == Self::UnmatchedNextcloudShare
    }
}

/// Instance root without trailing slash and with a lower-case host; `None`
/// if it isn't an http(s) URL.
pub fn instance_key(value: &str) -> Option<String> {
    let url = url::Url::parse(value.trim()).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let port = url.port().map(|p| format!(":{p}")).unwrap_or_default();
    Some(format!(
        "{}://{}{port}{}",
        url.scheme(),
        url.host_str()?.to_lowercase(),
        url.path().trim_end_matches('/')
    ))
}

/// Where a Nextcloud share's token sits in a link: the web link
/// `<instance>/s/<token>` (also `/index.php/s/<token>`) and the direct
/// WebDAV link `<instance>/public.php/dav/files/<token>/<file>`.
const SHARE_PREFIXES: [&str; 2] = ["/public.php/dav/files/", "/s/"];

/// The share in `url`: where its token starts and the instance's path.
fn share_parts(url: &url::Url) -> Option<(&str, &str)> {
    let path = url.path();
    SHARE_PREFIXES.iter().find_map(|prefix| {
        let at = path.find(prefix)?;
        Some((
            path[..at].trim_end_matches("/index.php"),
            &path[at + prefix.len()..],
        ))
    })
}

/// Splits a Nextcloud share link (see [`SHARE_PREFIXES`]) into instance key
/// and token.
fn nextcloud_share(url: &url::Url) -> Option<(String, String)> {
    let (base, rest) = share_parts(url)?;
    let token = rest.split('/').next().filter(|t| !t.is_empty())?;
    let port = url.port().map(|p| format!(":{p}")).unwrap_or_default();
    instance_key(&format!(
        "{}://{}{port}{base}",
        url.scheme(),
        url.host_str()?
    ))
    .map(|instance| (instance, token.to_string()))
}

/// The file inside a folder share, as decoded path parts: the path after the
/// token of a direct WebDAV link, or the `path` and `files` parameters of a
/// web link.
pub fn share_file_path(url: &url::Url) -> Vec<String> {
    if let Some((_, rest)) = share_parts(url).filter(|_| url.path().contains(SHARE_PREFIXES[0])) {
        return rest
            .split('/')
            .skip(1)
            .map(|part| {
                percent_encoding::percent_decode_str(part)
                    .decode_utf8_lossy()
                    .into_owned()
            })
            .collect();
    }
    let param = |name: &str| {
        url.query_pairs()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.into_owned())
    };
    [param("path"), param("files")]
        .into_iter()
        .flatten()
        .collect()
}

/// Splits a pasted share link as [`nextcloud_share`] does; `None` if it is not
/// an http(s) Nextcloud share link.
pub fn parse_share_link(link: &str) -> Option<(String, String)> {
    nextcloud_share(&url::Url::parse(link.trim()).ok()?)
}

/// What a video URL matches among the Nextcloud profiles and share roots,
/// given by their position in the lists that were searched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UrlMatch {
    /// An authenticated WebDAV URL of the profile at this position.
    Profile(usize),
    /// A public share of the share root at this position.
    ShareRoot {
        root: usize,
        instance: String,
        token: String,
    },
    /// A Nextcloud public share without a share root.
    UnmatchedShare { instance: String, token: String },
    /// Any other link.
    Other,
}

impl UrlMatch {
    pub fn kind(&self) -> VideoUrlKind {
        match self {
            Self::Profile(_) => VideoUrlKind::MatchedProfile,
            Self::ShareRoot { .. } => VideoUrlKind::MatchedShareRoot,
            Self::UnmatchedShare { .. } => VideoUrlKind::UnmatchedNextcloudShare,
            Self::Other => VideoUrlKind::Other,
        }
    }
}

/// Matches a video URL against the Nextcloud profiles (instance URLs) and
/// share roots (instance URL, token); the first match wins.
pub fn match_video_url<'a>(
    video_url: &str,
    profile_instances: impl IntoIterator<Item = &'a str>,
    share_roots: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> UrlMatch {
    let Ok(url) = url::Url::parse(video_url.trim()) else {
        return UrlMatch::Other;
    };
    if !matches!(url.scheme(), "http" | "https") {
        return UrlMatch::Other;
    }
    if let Some(key) = instance_key(video_url) {
        let dav = profile_instances.into_iter().position(|i| {
            instance_key(i).is_some_and(|instance| {
                ["/remote.php/dav/", "/remote.php/webdav/"]
                    .iter()
                    .any(|dir| format!("{key}/").starts_with(&format!("{instance}{dir}")))
            })
        });
        if let Some(profile) = dav {
            return UrlMatch::Profile(profile);
        }
    }
    let Some((instance, token)) = nextcloud_share(&url) else {
        return UrlMatch::Other;
    };
    match share_roots
        .into_iter()
        .position(|(i, t)| instance_key(i).as_deref() == Some(&instance) && t == token)
    {
        Some(root) => UrlMatch::ShareRoot {
            root,
            instance,
            token,
        },
        None => UrlMatch::UnmatchedShare { instance, token },
    }
}

/// Classifies a video URL against the Nextcloud profiles (instance
/// URLs) and share roots (instance URL, token).
pub fn classify_video_url(
    video_url: &str,
    profile_instances: &[String],
    share_roots: &[(String, String)],
) -> VideoUrlKind {
    match_video_url(
        video_url,
        profile_instances.iter().map(String::as_str),
        share_roots.iter().map(|(i, t)| (i.as_str(), t.as_str())),
    )
    .kind()
}

/// The addresses that get the application mail of a submission, each in a
/// message of its own: the event contacts and the representatives, but only
/// where the app sends the mail (else the club does). Repeats across the
/// lists are dropped.
pub fn application_recipients(
    submission: Submission,
    event: &[String],
    representatives: &[String],
) -> Vec<String> {
    if !submission.app_sends_mail() {
        return vec![];
    }
    let mut seen = std::collections::HashSet::new();
    event
        .iter()
        .chain(representatives)
        .filter(|mail| seen.insert(mail.to_lowercase()))
        .cloned()
        .collect()
}

/// Data folder of the uploaded application PDFs (ADR 0026). Served only
/// through authenticated endpoints.
pub const APPLICATIONS_DIR: &str = "video_applications";
/// The largest application PDF.
pub const MAX_PDF_SIZE: usize = 10 * 1024 * 1024;

/// The settings with what stands in for what an admin left empty, and the
/// file name of the uploaded form.
pub struct LoadedSettings {
    pub settings: Settings,
    pub form_pdf: Option<String>,
    /// Stands in while `settings.event_contacts` is empty: "Veranstalter:
    /// {competition}" with the competition's contact email, if it has one.
    pub default_event_contact: Option<VideoContact>,
    /// Stands in while `settings.deadline` is empty.
    pub default_deadline: Option<OffsetDateTime>,
    /// The members of the used groups, as the groups stand.
    group_representatives: Vec<Representative>,
}

impl LoadedSettings {
    /// Who the event's contacts are: the set ones, else the default.
    pub fn event_contacts(&self) -> Vec<VideoContact> {
        if self.settings.event_contacts.is_empty() {
            self.default_event_contact.iter().cloned().collect()
        } else {
            self.settings.event_contacts.clone()
        }
    }

    /// The event's own federation representatives plus the members of the
    /// used groups, each address once.
    pub fn representatives(&self) -> Vec<Representative> {
        let mut seen = HashSet::new();
        self.settings
            .federation_representatives
            .iter()
            .chain(&self.group_representatives)
            .filter(|r| seen.insert(r.email.to_lowercase()))
            .cloned()
            .collect()
    }

    /// Submissions close at or after it: the set deadline, else the default.
    pub fn deadline(&self) -> Option<OffsetDateTime> {
        self.settings.deadline.or(self.default_deadline)
    }

    /// Whether the club deadline has passed.
    pub fn deadline_passed(&self, now: OffsetDateTime) -> bool {
        self.deadline().is_some_and(|deadline| now >= deadline)
    }
}

fn parse_list<T: serde::de::DeserializeOwned>(json: &str) -> Result<Vec<T>, HttpError> {
    // The column's CHECK guarantees an array; entries come from this server.
    serde_json::from_str(json).map_err(|_| HttpError::InternalServerError)
}

/// The event's video qualification settings (ADR 0030) with the stand-ins for
/// empty contacts and deadline.
pub async fn load_settings(conn: &mut SqliteConnection) -> Result<LoadedSettings, HttpError> {
    let row = sqlx::query!(
        r#"SELECT
            enabled as "enabled: bool",
            submission as "submission: Submission",
            club_tracking as "club_tracking: bool",
            form_source as "form_source: FormSource",
            form_url,
            form_pdf,
            instructions,
            eligible_act_types,
            deadline as "deadline: OffsetDateTime"
        FROM video_qualification_settings WHERE id = 1"#
    )
    .fetch_one(&mut *conn)
    .await?;
    let contacts = sqlx::query!("SELECT role, name, email, label FROM video_contacts ORDER BY id")
        .fetch_all(&mut *conn)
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
    .fetch_all(&mut *conn)
    .await?;
    let group_representatives = sqlx::query_as!(
        Representative,
        r#"SELECT DISTINCT r.name as "name!", r.email as "email!", r.label as "label!"
        FROM video_federation_representative_groups used
        JOIN federation_representative_group_members m ON m.group_id = used.group_id
        JOIN federation_representatives r ON r.id = m.representative_id
        ORDER BY r.name, r.email"#
    )
    .fetch_all(&mut *conn)
    .await?;
    let competition = sqlx::query!(
        r#"SELECT name, contact_email, start_date as "start_date: time::Date" FROM competition"#
    )
    .fetch_optional(&mut *conn)
    .await?;
    let first_entry_start = sqlx::query_scalar!(
        r#"SELECT earliest_start_time as "start: OffsetDateTime"
        FROM timeplan WHERE earliest_start_time IS NOT NULL
        ORDER BY position, id LIMIT 1"#
    )
    .fetch_optional(&mut *conn)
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
    Ok(LoadedSettings {
        settings: Settings {
            enabled: row.enabled,
            submission: row.submission,
            club_tracking: row.club_tracking,
            form_source: row.form_source,
            form_url: row.form_url,
            instructions: row.instructions,
            event_contacts,
            federation_representatives,
            federation_representative_groups,
            eligible_act_types: parse_list(&row.eligible_act_types)?,
            deadline: row.deadline,
        },
        form_pdf: row.form_pdf,
        default_event_contact,
        default_deadline,
        group_representatives,
    })
}

/// How the Nextcloud profiles and share roots, system and event, see a video URL.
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

/// An act as the application sees it, and the mail the club prepares.
#[derive(Debug, Serialize, ToSchema)]
pub struct ActInfo {
    /// Empty while the act has no title.
    pub name: String,
    pub act_type: ActType,
    /// The clubs of the act's riders and its owner club.
    pub clubs: String,
    /// The act's riders, "Firstname Lastname".
    pub riders: Vec<String>,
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
    let riders = sqlx::query_scalar(
        "SELECT rider.firstname || ' ' || rider.lastname FROM act_participants
        JOIN rider ON rider.id = act_participants.rider_id
        WHERE act_participants.act_id = ? ORDER BY rider.lastname, rider.firstname",
    )
    .bind(act_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(ActInfo {
        name,
        act_type,
        clubs: clubs.unwrap_or_default(),
        riders,
    })
}

/// An entry of an application's history.
#[derive(Debug, Serialize, ToSchema)]
pub struct HistoryEntry {
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub at: OffsetDateTime,
    /// `submitted`, `resubmitted`, `password_updated`, `url_corrected` or
    /// `decided`.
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

/// The application as the club sees it. The share password is never in it.
#[derive(Debug, Serialize, ToSchema)]
pub struct ApplicationView {
    pub video_url: String,
    /// Whether the club saved a share password (write-only).
    pub has_password: bool,
    /// Whether the club may give a password for this URL.
    pub asks_for_password: bool,
    /// Only with club tracking.
    pub status: Option<ApplicationStatus>,
    pub public_note: String,
    /// Only where the club uploads PDFs.
    pub has_pdf: bool,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub submitted_at: OffsetDateTime,
    /// Only with club tracking.
    pub history: Vec<HistoryEntry>,
    /// The video download.
    pub download: DownloadInfo,
}

/// How the club gets the selected form: a file from this server or a link.
#[derive(Debug, Serialize, ToSchema)]
pub struct FormLink {
    /// `file`: a public PDF of this server at `url`; `link`: the external `url`.
    pub kind: String,
    pub url: String,
}

/// What a club sees of an act's video qualification: no recipients, no
/// Nextcloud profiles or share roots, no passwords.
#[derive(Debug, Serialize, ToSchema)]
pub struct VideoApplicationView {
    pub enabled: bool,
    pub submission: Submission,
    pub club_tracking: bool,
    /// The act's type may apply.
    pub eligible: bool,
    /// The club can save now: the video qualification is enabled, the act is
    /// eligible and the deadline hasn't passed.
    pub can_edit: bool,
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub deadline: Option<OffsetDateTime>,
    pub instructions: String,
    /// The event's contacts, the default one while none are set.
    pub event_contacts: Vec<VideoContact>,
    /// The event's own representatives and the members of its groups.
    pub federation_representatives: Vec<Representative>,
    pub form: Option<FormLink>,
    /// The act, for the mail a club sends itself.
    pub act: ActInfo,
    pub application: Option<ApplicationView>,
}

/// The form the clubs get while enabled; never replaced by another.
fn form_link(loaded: &LoadedSettings, official_form_url: &str) -> Option<FormLink> {
    let settings = &loaded.settings;
    if !settings.enabled {
        return None;
    }
    let (kind, url) = match settings.form_source? {
        FormSource::Bundled => ("file", "/api/video-form/bundled".to_string()),
        FormSource::Uploaded => ("file", "/api/video-form/uploaded".to_string()),
        FormSource::Official => ("link", official_form_url.to_string()),
        FormSource::Custom => ("link", settings.form_url.clone()?),
    };
    Some(FormLink {
        kind: kind.into(),
        url,
    })
}

/// The club's view of `act_id` (access is checked by the caller).
pub async fn build_view(
    db: &SqlitePool,
    act_id: ActId,
    now: OffsetDateTime,
) -> Result<VideoApplicationView, HttpError> {
    let system = system_settings::get(db).await?;
    let conn = &mut *db.acquire().await?;
    let loaded = load_settings(conn).await?;
    let settings = &loaded.settings;
    let act = load_act(conn, act_id).await?;
    let eligible = settings.eligible_act_types.contains(&act.act_type);
    type Row = (
        Uuid,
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
    let row: Option<Row> = sqlx::query_as(
        "SELECT id, video_url, share_password IS NOT NULL, status, public_note,
                pdf_file IS NOT NULL, submitted_at,
                download_state, download_error, video_size, downloaded_at, video_deleted_at,
                pdf_deleted_at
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
            video_deleted_at,
            pdf_deleted_at,
        )) => {
            let tracks = settings.club_tracking;
            Some(ApplicationView {
                asks_for_password: classify_url(conn, &video_url).await?.asks_for_password(),
                download: download_info(
                    (
                        state,
                        error,
                        size,
                        downloaded_at,
                        video_deleted_at,
                        pdf_deleted_at,
                    ),
                    system.video_downloads && settings.enabled,
                ),
                video_url,
                has_password,
                status: tracks.then_some(status),
                public_note: if tracks { public_note } else { String::new() },
                has_pdf: settings.submission.uploads() && has_pdf,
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
        enabled: settings.enabled,
        submission: settings.submission,
        club_tracking: settings.club_tracking,
        eligible,
        can_edit: settings.enabled && eligible && !loaded.deadline_passed(now),
        deadline: loaded.deadline(),
        instructions: settings.instructions.clone(),
        event_contacts: loaded.event_contacts(),
        federation_representatives: loaded.representatives(),
        form: form_link(&loaded, system.official_video_form_url()),
        act,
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
/// update) to the event contacts and the representatives where the app sends
/// it, each recipient in a message of its own. A failing mail is logged and doesn't
/// fail the request: the application is saved.
pub async fn send_application_mails(
    mailer: &Mailer,
    loaded: &LoadedSettings,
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
        loaded.settings.submission,
        &loaded
            .event_contacts()
            .into_iter()
            .map(|c| c.email)
            .collect::<Vec<_>>(),
        &loaded
            .representatives()
            .into_iter()
            .map(|r| r.email)
            .collect::<Vec<_>>(),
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
    Ok(sqlx::query_as(
        "SELECT email, name FROM users WHERE id = ? AND email_verification = 'verified'",
    )
    .bind(user_id)
    .fetch_optional(&mut *conn)
    .await?)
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

#[cfg(test)]
mod tests {
    use super::*;

    fn kind(url: &str) -> VideoUrlKind {
        classify_video_url(
            url,
            &["https://cloud.example.org/".to_string()],
            &[(
                "https://Share.example.org/nc".to_string(),
                "abc".to_string(),
            )],
        )
    }

    #[test]
    fn a_share_link_splits_into_instance_and_token() {
        let split = |link| parse_share_link(link);
        let expected = Some((
            "https://cloud.example.org".to_string(),
            "AbC123".to_string(),
        ));
        assert_eq!(split("https://cloud.example.org/s/AbC123"), expected);
        assert_eq!(
            split(" https://Cloud.example.org/index.php/s/AbC123/ "),
            expected
        );
        assert_eq!(
            split("https://example.org/nc/s/AbC123"),
            Some(("https://example.org/nc".to_string(), "AbC123".to_string()))
        );
        // A direct file link of the share names the same share.
        assert_eq!(
            split("https://cloud.example.org/public.php/dav/files/AbC123/Kuer/v.mp4"),
            expected
        );
        assert_eq!(
            split("https://cloud.example.org/public.php/dav/files/"),
            None
        );
        assert_eq!(split("https://cloud.example.org"), None);
        assert_eq!(split("https://cloud.example.org/s/"), None);
        assert_eq!(split("ftp://cloud.example.org/s/AbC123"), None);
        assert_eq!(split("AbC123"), None);
    }

    #[test]
    fn only_an_unmatched_nextcloud_share_asks_for_a_password() {
        use VideoUrlKind::*;
        assert_eq!(
            kind("https://other.example.org/s/xyz"),
            UnmatchedNextcloudShare
        );
        assert_eq!(
            kind("https://other.example.org/index.php/s/xyz/download"),
            UnmatchedNextcloudShare
        );
        assert_eq!(kind("https://share.example.org/nc/s/abc"), MatchedShareRoot);
        assert_eq!(
            kind("https://share.example.org/nc/public.php/dav/files/abc/Kuer/v.mp4"),
            MatchedShareRoot
        );
        assert_eq!(
            kind("https://other.example.org/public.php/dav/files/xyz/v.mp4"),
            UnmatchedNextcloudShare
        );
        assert_eq!(
            kind("https://SHARE.example.org/nc/index.php/s/abc"),
            MatchedShareRoot
        );
        assert_eq!(
            kind("https://share.example.org/nc/s/other"),
            UnmatchedNextcloudShare
        );
        assert_eq!(
            kind("https://share.example.org/s/abc"),
            UnmatchedNextcloudShare
        );
        assert_eq!(
            kind("https://cloud.example.org/remote.php/dav/files/me/v.mp4"),
            MatchedProfile
        );
        assert_eq!(
            kind("https://cloud.example.org/remote.php/webdav/v.mp4"),
            MatchedProfile
        );
        // A WebDAV URL of an unknown instance, plain links and non-URLs: no prompt.
        assert_eq!(
            kind("https://other.example.org/remote.php/dav/files/me/v.mp4"),
            Other
        );
        assert_eq!(kind("https://example.org/video.mp4"), Other);
        assert_eq!(kind("https://youtu.be/abc"), Other);
        assert_eq!(kind("ftp://x.example.org/s/abc"), Other);
        assert_eq!(kind("nope"), Other);
        assert!(UnmatchedNextcloudShare.asks_for_password());
        assert!(!MatchedShareRoot.asks_for_password());
    }

    #[test]
    fn a_match_names_the_profile_or_share_root_it_found() {
        let profiles = ["https://a.example.org", "https://cloud.example.org/"];
        let roots = [("https://share.example.org/nc", "abc")];
        let found = |url: &str| match_video_url(url, profiles, roots);
        assert_eq!(
            found("https://cloud.example.org/remote.php/dav/files/me/v.mp4"),
            UrlMatch::Profile(1)
        );
        assert_eq!(
            found("https://share.example.org/nc/s/abc"),
            UrlMatch::ShareRoot {
                root: 0,
                instance: "https://share.example.org/nc".into(),
                token: "abc".into()
            }
        );
        assert_eq!(
            found("https://other.example.org/s/xyz"),
            UrlMatch::UnmatchedShare {
                instance: "https://other.example.org".into(),
                token: "xyz".into()
            }
        );
        assert_eq!(found("https://example.org/v.mp4"), UrlMatch::Other);
    }

    #[test]
    fn a_stored_download_is_shown_as_disabled_unless_downloads_are_active() {
        use DownloadState::*;
        assert_eq!(shown_download_state(Queued, true), Queued);
        assert_eq!(shown_download_state(Failed, false), Disabled);
        assert_eq!(shown_download_state(Queued, false), Disabled);
        // A copy and a deletion stay visible while downloads are off.
        assert_eq!(shown_download_state(Ready, false), Ready);
        assert_eq!(shown_download_state(Deleted, false), Deleted);
    }

    #[test]
    fn changes_reset_only_for_url_or_pdf() {
        assert_eq!(classify_change(None, "u", false, false), Change::New);
        assert_eq!(
            classify_change(Some("u"), "v", false, false),
            Change::Resubmit
        );
        assert_eq!(
            classify_change(Some("u"), "u", true, true),
            Change::Resubmit
        );
        assert_eq!(
            classify_change(Some("u"), "u", false, true),
            Change::PasswordOnly
        );
        assert_eq!(
            classify_change(Some("u"), "u", false, false),
            Change::Unchanged
        );
    }

    #[test]
    fn only_the_automatic_submission_mails_event_and_representatives() {
        let event = vec!["e@example.org".to_string()];
        let reps = vec!["r@example.org".to_string(), "E@example.org".to_string()];
        let to = |submission| application_recipients(submission, &event, &reps);
        assert_eq!(
            to(Submission::UploadAutoMail),
            ["e@example.org", "r@example.org"]
        );
        assert!(to(Submission::UploadClubMail).is_empty());
        assert!(to(Submission::ClubMail).is_empty());
    }
}
