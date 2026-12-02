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
}
