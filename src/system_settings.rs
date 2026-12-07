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

use crate::config::{CliArgs, ConfigFile, non_blank};

/// The stored system settings; `None` means a setting is not set yet.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SystemSettings {
    /// The secret that signs the login cookies.
    pub jwt_secret: Option<String>,
    /// The federation's official video qualification form; unset means
    /// [`DEFAULT_OFFICIAL_VIDEO_FORM_URL`].
    pub official_video_form_url: Option<String>,
}

/// The built-in official form URL, in use while the setting is unset.
pub const DEFAULT_OFFICIAL_VIDEO_FORM_URL: &str = "https://einradverband.de/wp-content/uploads/2026/06/Antrag-auf-eine-Videoqualifikation-im-Einrad-Freestyle_2026.pdf";

impl SystemSettings {
    /// The official form URL in use: the stored one, else the built-in default.
    pub fn official_video_form_url(&self) -> &str {
        self.official_video_form_url
            .as_deref()
            .unwrap_or(DEFAULT_OFFICIAL_VIDEO_FORM_URL)
    }
}

/// Reads the system settings.
///
/// # Errors
/// If the database can't be read.
pub async fn get(db: &SqlitePool) -> sqlx::Result<SystemSettings> {
    sqlx::query_as!(
        SystemSettings,
        r#"SELECT jwt_secret, official_video_form_url FROM system_settings WHERE id = 1"#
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
