//! Settings of the server itself that live in the database (ADR 0028), as
//! key/value pairs in the `system_settings` table. The JWT secret is the
//! first one.
//!
//! A value set by the CLI, the environment or the config file updates the
//! database, so the database always holds the value in use. Without such a
//! value, the stored one is used.

use sqlx::SqlitePool;

use crate::config::{CliArgs, ConfigFile, non_blank};

/// The key of the secret that signs the login cookies.
pub const JWT_SECRET: &str = "jwt_secret";

/// # Errors
/// If the database can't be read.
pub async fn get(db: &SqlitePool, key: &str) -> sqlx::Result<Option<String>> {
    sqlx::query_scalar!(r#"SELECT value FROM system_settings WHERE key = ?"#, key)
        .fetch_optional(db)
        .await
}

/// Stores `value` under `key`, replacing an earlier one.
///
/// # Errors
/// If the database can't be written.
pub async fn set(db: &SqlitePool, key: &str, value: &str) -> sqlx::Result<()> {
    sqlx::query!(
        "INSERT INTO system_settings (key, value) VALUES (?, ?)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        key,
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
    let stored = get(db, JWT_SECRET).await?;
    cli.jwt_secret = match configured {
        Some(value) => {
            if stored.as_deref() != Some(value.as_str()) {
                set(db, JWT_SECRET, &value).await?;
            }
            Some(value)
        }
        None => non_blank(stored),
    };
    Ok(cli)
}
