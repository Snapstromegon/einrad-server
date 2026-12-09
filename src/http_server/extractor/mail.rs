use std::sync::Arc;

use axum::{
    extract::{FromRequestParts, OptionalFromRequestParts},
    http::request::Parts,
};

use crate::{
    http_server::HttpError,
    mailer::{MailHandle, MailUnavailable, Mailer},
};

// A missing handle is a wiring bug, not an unset SMTP.
fn handle(parts: &Parts) -> Result<&Arc<MailHandle>, MailUnavailable> {
    parts
        .extensions
        .get::<Arc<MailHandle>>()
        .ok_or_else(|| MailUnavailable::Broken("no mail handle in the router".into()))
}

async fn resolve(parts: &Parts) -> Result<Mailer, MailUnavailable> {
    handle(parts)?.mailer().await
}

/// Whether SMTP is set, without building a mailer or exposing the settings.
#[derive(Debug, Clone, Copy)]
pub struct MailConfigured(pub bool);

impl<S: Send + Sync> FromRequestParts<S> for MailConfigured {
    type Rejection = HttpError;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        let smtp = handle(parts)?
            .effective()
            .await
            .map_err(|e| MailUnavailable::Broken(e.to_string()))?;
        Ok(Self(smtp.is_some()))
    }
}

/// A mailer for the SMTP settings in use right now, resolved per request
/// (config/env, then the database), so saved settings apply without a
/// restart. Without SMTP the request is answered with the mail error before
/// the handler runs, so put it after the auth extractor and before the body.
/// Handlers that can do without mail take `Option<Mailer>`.
impl<S: Send + Sync> FromRequestParts<S> for Mailer {
    type Rejection = HttpError;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        Ok(resolve(parts).await?)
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
        match resolve(parts).await {
            Ok(mailer) => Ok(Some(mailer)),
            Err(MailUnavailable::NotConfigured) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }
}
