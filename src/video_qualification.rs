//! Video qualification settings of the competition (#415, ADR 0030): the
//! mode, where the form comes from, instructions, contacts, eligible act
//! types and the deadline. The pure rules live here; the endpoints own the SQL.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::{act_type::ActType, utils::is_plausible_email};

/// The 2026 application form, built into the binary (a source an admin may choose).
pub const BUNDLED_FORM: &[u8] = include_bytes!(
    "../docs/sources/Antrag-auf-eine-Videoqualifikation-im-Einrad-Freestyle_2026.pdf"
);

/// The predefined official form URL of the federation.
pub const OFFICIAL_FORM_URL: &str = "https://einradverband.de/wp-content/uploads/2026/06/Antrag-auf-eine-Videoqualifikation-im-Einrad-Freestyle_2026.pdf";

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
    /// [`OFFICIAL_FORM_URL`].
    Official,
    /// `form_url`.
    Custom,
    /// The PDF an admin uploaded (`form_pdf`).
    Uploaded,
}

/// The editable settings, as the admin UI sends and gets them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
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

impl Settings {
    /// Trims texts, drops blank and repeated entries.
    pub fn normalize(&mut self) {
        let trim = |text: &mut String| *text = text.trim().to_string();
        trim(&mut self.instructions);
        trim(&mut self.public_event_contact);
        trim(&mut self.public_representative_contact);
        self.form_url = self
            .form_url
            .take()
            .map(|url| url.trim().to_string())
            .filter(|url| !url.is_empty());
        for list in [
            &mut self.event_recipients,
            &mut self.representative_recipients,
        ] {
            let mut seen = std::collections::HashSet::new();
            *list = list
                .iter()
                .map(|mail| mail.trim().to_string())
                .filter(|mail| !mail.is_empty() && seen.insert(mail.to_lowercase()))
                .collect();
        }
        let mut seen = std::collections::HashSet::new();
        self.eligible_act_types.retain(|t| seen.insert(*t));
    }

    /// The problems that stop a save. `has_pdf`: an uploaded form exists.
    /// Never falls back to another source: a mode that shows the form needs
    /// one that is usable as chosen.
    pub fn validate(&self, has_pdf: bool) -> Vec<String> {
        let mut errors = vec![];
        match self.form_source {
            None if self.mode != Mode::Off => errors.push(
                "Wähle eine Quelle für das Antragsformular, bevor du die Videoqualifikation einschaltest."
                    .into(),
            ),
            Some(FormSource::Custom) => match &self.form_url {
                Some(url) if is_http_url(url) => {}
                _ => errors.push("Die eigene Formular-URL muss eine http(s)-URL sein.".into()),
            },
            Some(FormSource::Uploaded) if !has_pdf => {
                errors.push("Lade zuerst ein PDF hoch, um es als Formular zu verwenden.".into());
            }
            _ => {}
        }
        for mail in self
            .event_recipients
            .iter()
            .chain(&self.representative_recipients)
        {
            if !is_plausible_email(mail) {
                errors.push(format!("{mail} ist keine gültige E-Mail-Adresse."));
            }
        }
        errors
    }
}

/// A `http(s)` URL with a host; also used for Nextcloud instance URLs.
pub fn is_http_url(value: &str) -> bool {
    url::Url::parse(value)
        .is_ok_and(|url| matches!(url.scheme(), "http" | "https") && url.host().is_some())
}

impl Mode {
    /// Whether clubs get a status, an optional PDF and a history (everything
    /// above `link_to_form`).
    pub fn tracks(self) -> bool {
        matches!(self, Self::LinkTracking | Self::On | Self::OnWithoutRepMail)
    }

    /// Whether the event contacts get a mail per submission.
    pub fn mails_event(self) -> bool {
        self.tracks()
    }

    /// Whether the representatives get the application mail: only in `on`.
    pub fn mails_representatives(self) -> bool {
        self == Self::On
    }
}

impl Mode {
    /// Whether videos are downloaded (the full modes; ADR 0032).
    pub fn downloads(self) -> bool {
        matches!(self, Self::On | Self::OnWithoutRepMail)
    }
}

/// Where an application's video download stands. `Disabled` is never stored:
/// it is what a queued download is shown as while the deployment has
/// downloads off.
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
    /// An admin deleted the media and the source URL.
    Deleted,
    Disabled,
}

/// The state shown for a stored one. An existing copy or a deletion always
/// shows; otherwise nothing is shown outside the full modes, and `disabled`
/// while the deployment doesn't download.
pub fn shown_download_state(
    stored: DownloadState,
    mode: Mode,
    deployment_enabled: bool,
) -> Option<DownloadState> {
    match stored {
        DownloadState::Ready | DownloadState::Deleted => Some(stored),
        _ if !mode.downloads() => None,
        _ if !deployment_enabled => Some(DownloadState::Disabled),
        _ => Some(stored),
    }
}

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
    /// An authenticated WebDAV URL of an event Nextcloud profile.
    MatchedProfile,
    /// A public share of an event-configured share root (its password is used).
    MatchedShareRoot,
    /// A Nextcloud public share the event knows nothing about: the club may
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
fn instance_key(value: &str) -> Option<String> {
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

/// Splits a Nextcloud public share link `<instance>/s/<token>` (also
/// `<instance>/index.php/s/<token>`) into instance key and token.
fn nextcloud_share(url: &url::Url) -> Option<(String, String)> {
    let path = url.path();
    let at = path.find("/s/")?;
    let token = path[at + 3..].split('/').next().filter(|t| !t.is_empty())?;
    let base = path[..at].trim_end_matches("/index.php");
    let port = url.port().map(|p| format!(":{p}")).unwrap_or_default();
    instance_key(&format!(
        "{}://{}{port}{base}",
        url.scheme(),
        url.host_str()?
    ))
    .map(|instance| (instance, token.to_string()))
}

/// Classifies a video URL against the event's Nextcloud profiles (instance
/// URLs) and share roots (instance URL, token).
pub fn classify_video_url(
    video_url: &str,
    profile_instances: &[String],
    share_roots: &[(String, String)],
) -> VideoUrlKind {
    let Ok(url) = url::Url::parse(video_url.trim()) else {
        return VideoUrlKind::Other;
    };
    if !matches!(url.scheme(), "http" | "https") {
        return VideoUrlKind::Other;
    }
    if let Some(key) = instance_key(video_url) {
        let dav = profile_instances
            .iter()
            .filter_map(|i| instance_key(i))
            .any(|instance| {
                ["/remote.php/dav/", "/remote.php/webdav/"]
                    .iter()
                    .any(|dir| format!("{key}/").starts_with(&format!("{instance}{dir}")))
            });
        if dav {
            return VideoUrlKind::MatchedProfile;
        }
    }
    let Some((instance, token)) = nextcloud_share(&url) else {
        return VideoUrlKind::Other;
    };
    let matched = share_roots
        .iter()
        .any(|(i, t)| instance_key(i).as_deref() == Some(&instance) && *t == token);
    if matched {
        VideoUrlKind::MatchedShareRoot
    } else {
        VideoUrlKind::UnmatchedNextcloudShare
    }
}

/// A Nextcloud WebDAV profile (ADR 0030) as the download needs it.
#[derive(Clone)]
pub struct Profile {
    pub instance_url: String,
    pub username: String,
    pub app_password: String,
}

/// A configured public share root; `mapped` is its profile and the folder of
/// that account the share maps to (for shares that disallow downloads).
#[derive(Clone)]
pub struct ShareRoot {
    pub instance_url: String,
    pub token: String,
    pub password: Option<String>,
    pub mapped: Option<(Profile, String)>,
}

/// HTTP basic credentials; never printed.
#[derive(Clone, PartialEq, Eq)]
pub struct Credentials {
    pub username: String,
    pub password: String,
}

impl std::fmt::Debug for Credentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Credentials(***)")
    }
}

/// How to fetch a submitted video URL. Credentials are only for `url`'s own
/// origin; the fetcher drops them on a redirect to another origin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadPlan {
    pub url: String,
    pub credentials: Option<Credentials>,
    /// The password is the club's: a 401 then means `needs_password`.
    pub club_password: bool,
}

const ANONYMOUS: &str = "anonymous";

/// The URL below `base` (an instance URL) with `segments` appended, encoded.
/// `None` if a segment is `..`: a path must stay inside its share or folder.
fn join_segments(base: &str, segments: &[&str]) -> Option<String> {
    let mut url = url::Url::parse(base).ok()?;
    let mut parts = vec![];
    for segment in segments.iter().flat_map(|s| s.split('/')) {
        match segment {
            "" | "." => {}
            ".." => return None,
            s => parts.push(s),
        }
    }
    url.path_segments_mut().ok()?.pop_if_empty().extend(parts);
    url.set_query(None);
    url.set_fragment(None);
    Some(url.to_string())
}

/// The file inside a folder share: the `path` and `files` parameters of the
/// share's web link.
fn share_file_path(url: &url::Url) -> Vec<String> {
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

/// Decides how a submitted video URL is fetched (ADR 0032): a profile's
/// WebDAV URL with the profile's credentials, a share of a configured root
/// with the root's password (through the mapped account folder when it has
/// one), any other Nextcloud share with the club's password for this act only,
/// and every other link as it is. `Err` if the URL can't be fetched.
pub fn plan_download(
    video_url: &str,
    profiles: &[Profile],
    roots: &[ShareRoot],
    club_password: Option<&str>,
) -> Result<DownloadPlan, &'static str> {
    const UNSUPPORTED: &str = "Die URL wird nicht unterstützt.";
    let url = url::Url::parse(video_url.trim()).map_err(|_| UNSUPPORTED)?;
    if !matches!(url.scheme(), "http" | "https") || url.host().is_none() {
        return Err(UNSUPPORTED);
    }
    let key = instance_key(video_url).ok_or(UNSUPPORTED)?;
    if let Some(profile) = profiles.iter().find(|p| {
        instance_key(&p.instance_url).is_some_and(|instance| {
            ["/remote.php/dav/", "/remote.php/webdav/"]
                .iter()
                .any(|dir| format!("{key}/").starts_with(&format!("{instance}{dir}")))
        })
    }) {
        return Ok(DownloadPlan {
            url: url.to_string(),
            credentials: Some(Credentials {
                username: profile.username.clone(),
                password: profile.app_password.clone(),
            }),
            club_password: false,
        });
    }
    let Some((instance, token)) = nextcloud_share(&url) else {
        return Ok(DownloadPlan {
            url: url.to_string(),
            credentials: None,
            club_password: false,
        });
    };
    let file = share_file_path(&url);
    let file: Vec<&str> = file.iter().map(String::as_str).collect();
    let root = roots
        .iter()
        .find(|r| instance_key(&r.instance_url).as_deref() == Some(&instance) && r.token == token);
    if let Some((profile, folder)) = root.and_then(|r| r.mapped.as_ref()) {
        let base = instance_key(&profile.instance_url).ok_or(UNSUPPORTED)?;
        let mut segments = vec![
            "remote.php",
            "dav",
            "files",
            profile.username.as_str(),
            folder,
        ];
        segments.extend(&file);
        return Ok(DownloadPlan {
            url: join_segments(&base, &segments).ok_or(UNSUPPORTED)?,
            credentials: Some(Credentials {
                username: profile.username.clone(),
                password: profile.app_password.clone(),
            }),
            club_password: false,
        });
    }
    // Nextcloud 29+: a share's files are at /public.php/dav/files/<token>; the
    // password is the basic-auth password of the user `anonymous`.
    let mut segments = vec!["public.php", "dav", "files", token.as_str()];
    segments.extend(&file);
    let (password, club) = match root {
        Some(root) => (root.password.clone(), false),
        None => (club_password.map(str::to_string), true),
    };
    Ok(DownloadPlan {
        url: join_segments(&instance, &segments).ok_or(UNSUPPORTED)?,
        credentials: password.map(|password| Credentials {
            username: ANONYMOUS.into(),
            password,
        }),
        club_password: club,
    })
}

/// The addresses that get the application mail of a submission, each in a
/// message of its own: the event contacts, and in `on` the representatives
/// too. Repeats across the lists are dropped.
pub fn application_recipients(
    mode: Mode,
    event: &[String],
    representatives: &[String],
) -> Vec<String> {
    if !mode.mails_event() {
        return vec![];
    }
    let reps = if mode.mails_representatives() {
        representatives
    } else {
        &[]
    };
    let mut seen = std::collections::HashSet::new();
    event
        .iter()
        .chain(reps)
        .filter(|mail| seen.insert(mail.to_lowercase()))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> Settings {
        Settings {
            mode: Mode::Off,
            form_source: None,
            form_url: None,
            instructions: String::new(),
            public_event_contact: String::new(),
            public_representative_contact: String::new(),
            event_recipients: vec![],
            representative_recipients: vec![],
            eligible_act_types: vec![],
            deadline: None,
        }
    }

    #[test]
    fn off_needs_no_source_but_every_other_mode_does() {
        assert!(settings().validate(false).is_empty());
        for mode in [
            Mode::LinkToForm,
            Mode::LinkTracking,
            Mode::On,
            Mode::OnWithoutRepMail,
        ] {
            let s = Settings { mode, ..settings() };
            assert_eq!(s.validate(false).len(), 1, "{mode:?}");
        }
    }

    #[test]
    fn a_chosen_source_must_be_usable() {
        let custom = |url: Option<&str>| Settings {
            mode: Mode::On,
            form_source: Some(FormSource::Custom),
            form_url: url.map(Into::into),
            ..settings()
        };
        assert!(
            custom(Some("https://example.org/form.pdf"))
                .validate(false)
                .is_empty()
        );
        assert_eq!(
            custom(Some("ftp://example.org/form.pdf"))
                .validate(false)
                .len(),
            1
        );
        assert_eq!(custom(None).validate(false).len(), 1);
        let uploaded = Settings {
            mode: Mode::On,
            form_source: Some(FormSource::Uploaded),
            ..settings()
        };
        assert_eq!(uploaded.validate(false).len(), 1);
        assert!(uploaded.validate(true).is_empty());
    }

    #[test]
    fn normalize_cleans_recipients_and_act_types() {
        let mut s = Settings {
            event_recipients: vec![" a@example.org ".into(), "A@example.org".into(), " ".into()],
            eligible_act_types: vec![ActType::Pair, ActType::Single, ActType::Pair],
            ..settings()
        };
        s.normalize();
        assert_eq!(s.event_recipients, ["a@example.org"]);
        assert_eq!(s.eligible_act_types, [ActType::Pair, ActType::Single]);
        s.event_recipients.push("nope".into());
        assert_eq!(s.validate(false).len(), 1);
    }

    #[test]
    fn the_bundled_form_is_a_pdf() {
        assert!(BUNDLED_FORM.starts_with(b"%PDF"));
    }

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

    fn profile() -> Profile {
        Profile {
            instance_url: "https://cloud.example.org/".into(),
            username: "reader".into(),
            app_password: "app-pw".into(),
        }
    }

    fn root(mapped: bool) -> ShareRoot {
        ShareRoot {
            instance_url: "https://share.example.org/nc".into(),
            token: "abc".into(),
            password: Some("root-pw".into()),
            mapped: mapped.then(|| (profile(), "Videos 2027".to_string())),
        }
    }

    fn plan(url: &str, club: Option<&str>) -> Result<DownloadPlan, &'static str> {
        plan_download(url, &[profile()], &[root(false)], club)
    }

    fn creds(user: &str, password: &str) -> Option<Credentials> {
        Some(Credentials {
            username: user.into(),
            password: password.into(),
        })
    }

    #[test]
    fn plain_links_are_fetched_as_they_are_without_credentials() {
        let p = plan("https://example.org/v.mp4", Some("x")).unwrap();
        assert_eq!(p.url, "https://example.org/v.mp4");
        assert_eq!(p.credentials, None);
        assert!(!p.club_password);
        assert!(plan("ftp://example.org/v.mp4", None).is_err());
        assert!(plan("nope", None).is_err());
    }

    #[test]
    fn a_profiles_dav_url_gets_that_profiles_credentials() {
        let url = "https://cloud.example.org/remote.php/dav/files/reader/v.mp4";
        let p = plan(url, None).unwrap();
        assert_eq!(p.credentials, creds("reader", "app-pw"));
        assert!(!p.club_password);
        // Another instance's DAV URL is a plain link: no credentials.
        let other = plan(&url.replace("cloud", "evil"), None).unwrap();
        assert_eq!(other.credentials, None);
    }

    #[test]
    fn a_configured_share_uses_its_root_password_never_the_clubs() {
        let p = plan("https://share.example.org/nc/s/abc", Some("club-pw")).unwrap();
        assert_eq!(
            p.url,
            "https://share.example.org/nc/public.php/dav/files/abc"
        );
        assert_eq!(p.credentials, creds("anonymous", "root-pw"));
        assert!(!p.club_password);
    }

    #[test]
    fn a_mapped_share_is_read_through_the_profiles_folder() {
        let p = plan_download(
            "https://share.example.org/nc/s/abc?path=/Kuer&files=v%C3%AD.mp4",
            &[],
            &[root(true)],
            None,
        )
        .unwrap();
        assert_eq!(
            p.url,
            "https://cloud.example.org/remote.php/dav/files/reader/Videos%202027/Kuer/v%C3%AD.mp4"
        );
        assert_eq!(p.credentials, creds("reader", "app-pw"));
    }

    #[test]
    fn an_unknown_share_gets_the_clubs_password_for_that_url_only() {
        let p = plan("https://other.example.org/index.php/s/xyz", Some("club-pw")).unwrap();
        assert_eq!(p.url, "https://other.example.org/public.php/dav/files/xyz");
        assert_eq!(p.credentials, creds("anonymous", "club-pw"));
        assert!(p.club_password);
        let none = plan("https://other.example.org/s/xyz", None).unwrap();
        assert_eq!(none.credentials, None);
        assert!(none.club_password);
    }

    #[test]
    fn a_share_path_cannot_leave_the_share_or_folder() {
        for url in [
            "https://share.example.org/nc/s/abc?path=/../../secret",
            "https://share.example.org/nc/s/abc?files=..%2Fx",
            "https://share.example.org/nc/s/abc?path=a/../..",
        ] {
            assert!(plan(url, None).is_err(), "{url}");
            assert!(
                plan_download(url, &[], &[root(true)], None).is_err(),
                "{url}"
            );
        }
    }

    #[test]
    fn download_state_is_shown_by_mode_and_deployment() {
        use DownloadState::*;
        assert_eq!(shown_download_state(Queued, Mode::On, true), Some(Queued));
        assert_eq!(
            shown_download_state(Failed, Mode::On, false),
            Some(Disabled)
        );
        assert_eq!(shown_download_state(Queued, Mode::LinkTracking, true), None);
        // A copy stays visible after a downgrade or with downloads off.
        assert_eq!(shown_download_state(Ready, Mode::Off, false), Some(Ready));
        assert_eq!(
            shown_download_state(Deleted, Mode::Off, false),
            Some(Deleted)
        );
        assert!(Mode::OnWithoutRepMail.downloads() && !Mode::LinkTracking.downloads());
    }

    #[test]
    fn representatives_get_mail_only_in_on() {
        let event = vec!["e@example.org".to_string()];
        let reps = vec!["r@example.org".to_string(), "E@example.org".to_string()];
        let to = |mode| application_recipients(mode, &event, &reps);
        assert_eq!(to(Mode::On), ["e@example.org", "r@example.org"]);
        assert_eq!(to(Mode::OnWithoutRepMail), ["e@example.org"]);
        assert_eq!(to(Mode::LinkTracking), ["e@example.org"]);
        assert!(to(Mode::LinkToForm).is_empty());
        assert!(to(Mode::Off).is_empty());
    }
}
