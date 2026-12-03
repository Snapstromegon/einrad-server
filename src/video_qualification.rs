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
