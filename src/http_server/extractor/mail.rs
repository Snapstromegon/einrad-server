use axum::{
    extract::{FromRequestParts, OptionalFromRequestParts},
    http::request::Parts,
};
use sqlx::SqlitePool;

use crate::{
    http_server::HttpError,
    mailer::{MailUnavailable, Mailer, mailer_from_db},
    reloadable_sqlite::ReloadableSqlite,
    system_settings,
};

// A missing database in the router is a wiring bug, not an unset SMTP.
async fn db(parts: &Parts) -> Result<SqlitePool, MailUnavailable> {
    let db = parts
        .extensions
        .get::<ReloadableSqlite>()
        .ok_or_else(|| MailUnavailable::Broken("no database in the router".into()))?;
    Ok(db.get().await.clone())
}

/// A mailer for the SMTP settings in the database, read per request, so saved
/// settings apply without a restart. Settings from the CLI, environment or
/// config file are in the database too: they are written there at startup.
/// Without SMTP the request is answered with the mail error before the
/// handler runs, so put it after the auth extractor and before the body.
/// Handlers that can do without mail take `Option<Mailer>`.
impl<S: Send + Sync> FromRequestParts<S> for Mailer {
    type Rejection = HttpError;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        Ok(mailer_from_db(&db(parts).await?).await?)
    }
}

/// `None` when SMTP is not set. Settings that are set but can't be used
/// still reject, so a broken setup is not mistaken for "no mail wanted".
impl<S: Send + Sync> OptionalFromRequestParts<S> for Mailer {
    type Rejection = HttpError;

    async fn from_request_parts(
        parts: &mut Parts,
        _state: &S,
    ) -> Result<Option<Self>, Self::Rejection> {
        match mailer_from_db(&db(parts).await?).await {
            Ok(mailer) => Ok(Some(mailer)),
            Err(MailUnavailable::NotConfigured) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }
}

/// Whether SMTP is set, without building a mailer or exposing the settings.
#[derive(Debug, Clone, Copy)]
pub struct MailConfigured(pub bool);

impl<S: Send + Sync> FromRequestParts<S> for MailConfigured {
    type Rejection = HttpError;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        let smtp = system_settings::get(&db(parts).await?)
            .await
            .map_err(|e| MailUnavailable::Broken(e.to_string()))?
            .smtp();
        Ok(Self(smtp.is_some()))
    }
}
