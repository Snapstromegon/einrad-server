//! Settings of the server itself that live in the database (ADR 0028): the
//! single row of the `system_settings` table, one typed column per setting.
//! The JWT secret is the first one. A new setting is a migration adding a
//! column plus a typed field on [`SystemSettings`], so every setting is type
//! checked and tied to the migrations and with that to the server version.
//!
//! A value set by the CLI, the environment or the config file updates the
//! database, so the database always holds the value in use. Without such a
//! value, the stored one is used.

use sqlx::SqlitePool;

use crate::{
    config::{CliArgs, ConfigFile, non_blank},
    redacted::Redacted,
};

/// The stored system settings; `None` means a setting is not set yet.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct SystemSettings {
    /// The secret that signs the login cookies.
    pub jwt_secret: Option<String>,
    /// The SMTP server; set together with the user and the password, or not
    /// at all (a CHECK in the database).
    pub smtp_server: Option<String>,
    pub smtp_user: Option<String>,
    /// Write-only: no response may carry it.
    pub smtp_password: Option<String>,
    /// The federation's official video qualification form; unset means
    /// [`DEFAULT_OFFICIAL_VIDEO_FORM_URL`].
    pub official_video_form_url: Option<String>,
    /// Whether the server downloads the videos of video qualification
    /// applications.
    pub video_downloads: bool,
    /// The largest video in GiB; unset means [`DEFAULT_VIDEO_MAX_SIZE_GIB`].
    pub video_max_size_gib: Option<i64>,
    /// The total storage of all downloaded videos in GiB; unset means no cap.
    pub video_storage_cap_gib: Option<i64>,
    /// How many ffmpeg jobs run at once; unset means
    /// [`DEFAULT_FFMPEG_MAX_JOBS`].
    pub ffmpeg_max_jobs: Option<i64>,
}

/// The built-in official form URL, in use while the setting is unset.
pub const DEFAULT_OFFICIAL_VIDEO_FORM_URL: &str = "https://einradverband.de/wp-content/uploads/2026/06/Antrag-auf-eine-Videoqualifikation-im-Einrad-Freestyle_2026.pdf";

/// The built-in size limit of one video, in use while the setting is unset.
pub const DEFAULT_VIDEO_MAX_SIZE_GIB: i64 = 10;

/// The built-in limit of ffmpeg jobs, in use while the setting is unset:
/// ffmpeg is CPU-heavy, one job at a time keeps the server responsive.
pub const DEFAULT_FFMPEG_MAX_JOBS: i64 = 1;

// No derive: the secrets must never be printed.
impl std::fmt::Debug for SystemSettings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SystemSettings")
            .field("jwt_secret", &Redacted(&self.jwt_secret))
            .field("smtp_server", &self.smtp_server)
            .field("smtp_user", &self.smtp_user)
            .field("smtp_password", &Redacted(&self.smtp_password))
            .field("official_video_form_url", &self.official_video_form_url)
            .field("video_downloads", &self.video_downloads)
            .field("video_max_size_gib", &self.video_max_size_gib)
            .field("video_storage_cap_gib", &self.video_storage_cap_gib)
            .field("ffmpeg_max_jobs", &self.ffmpeg_max_jobs)
            .finish()
    }
}

/// A complete set of SMTP settings. The user is also the sender address.
#[derive(Clone, PartialEq, Eq)]
pub struct SmtpSettings {
    pub server: String,
    pub user: String,
    pub password: String,
}

impl std::fmt::Debug for SmtpSettings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SmtpSettings")
            .field("server", &self.server)
            .field("user", &self.user)
            .field("password", &Redacted(&self.password))
            .finish()
    }
}

impl SystemSettings {
    /// The official form URL in use: the stored one, else the built-in default.
    pub fn official_video_form_url(&self) -> &str {
        self.official_video_form_url
            .as_deref()
            .unwrap_or(DEFAULT_OFFICIAL_VIDEO_FORM_URL)
    }

    /// The largest video in bytes: the stored limit, else the built-in default.
    pub fn video_max_size(&self) -> u64 {
        gib_to_bytes(
            self.video_max_size_gib
                .unwrap_or(DEFAULT_VIDEO_MAX_SIZE_GIB),
        )
    }

    /// The total storage of all downloaded videos in bytes; `None` is no cap.
    pub fn video_storage_cap(&self) -> Option<u64> {
        self.video_storage_cap_gib.map(gib_to_bytes)
    }

    /// The stored SMTP settings, if there are any.
    #[must_use]
    pub fn smtp(&self) -> Option<SmtpSettings> {
        Some(SmtpSettings {
            server: self.smtp_server.clone()?,
            user: self.smtp_user.clone()?,
            password: self.smtp_password.clone()?,
        })
    }
}

fn gib_to_bytes(gib: i64) -> u64 {
    u64::try_from(gib).unwrap_or(0).saturating_mul(1 << 30)
}

/// Reads the system settings.
///
/// # Errors
/// If the database can't be read.
pub async fn get(db: &SqlitePool) -> sqlx::Result<SystemSettings> {
    sqlx::query_as!(
        SystemSettings,
        r#"SELECT jwt_secret, smtp_server, smtp_user, smtp_password, official_video_form_url,
            video_downloads as "video_downloads: bool", video_max_size_gib, video_storage_cap_gib,
            ffmpeg_max_jobs
        FROM system_settings WHERE id = 1"#
    )
    .fetch_one(db)
    .await
}

/// Stores the JWT secret, replacing an earlier one.
///
/// # Errors
/// If the database can't be written.
pub async fn set_jwt_secret(db: &SqlitePool, value: &str) -> sqlx::Result<()> {
    sqlx::query!(
        "UPDATE system_settings SET jwt_secret = ? WHERE id = 1",
        value
    )
    .execute(db)
    .await?;
    Ok(())
}

/// Stores the SMTP settings, replacing earlier ones; `None` clears them.
///
/// # Errors
/// If the database can't be written.
pub async fn set_smtp(db: &SqlitePool, value: Option<&SmtpSettings>) -> sqlx::Result<()> {
    let (server, user, password) = match value {
        Some(v) => (Some(&v.server), Some(&v.user), Some(&v.password)),
        None => (None, None, None),
    };
    sqlx::query!(
        "UPDATE system_settings SET smtp_server = ?, smtp_user = ?, smtp_password = ? WHERE id = 1",
        server,
        user,
        password
    )
    .execute(db)
    .await?;
    Ok(())
}

/// Writes SMTP settings from the CLI, environment or config file to the
/// database when they differ from the stored ones, so the database holds the
/// value in use (ADR 0028). Without configured settings nothing changes and
/// the stored ones stay.
///
/// # Errors
/// If the database can't be read or written.
pub async fn apply_configured_smtp(
    db: &SqlitePool,
    configured: Option<&SmtpSettings>,
) -> sqlx::Result<()> {
    if let Some(configured) = configured
        && get(db).await?.smtp().as_ref() != Some(configured)
    {
        set_smtp(db, Some(configured)).await?;
    }
    Ok(())
}

/// Returns `cli` with the JWT secret in use: the CLI/environment value, else
/// the config file's, else the stored one, and still unset if there is none.
/// A configured value is written to the database when it differs from the
/// stored one.
///
/// # Errors
/// If the database can't be read or written.
pub async fn resolve_jwt_secret(
    db: &SqlitePool,
    mut cli: CliArgs,
    file: &ConfigFile,
) -> sqlx::Result<CliArgs> {
    let configured =
        non_blank(cli.jwt_secret.clone()).or_else(|| non_blank(file.auth.jwt_secret.clone()));
    let stored = get(db).await?.jwt_secret;
    cli.jwt_secret = match configured {
        Some(value) => {
            if stored.as_deref() != Some(value.as_str()) {
                set_jwt_secret(db, &value).await?;
            }
            Some(value)
        }
        None => non_blank(stored),
    };
    Ok(cli)
}
