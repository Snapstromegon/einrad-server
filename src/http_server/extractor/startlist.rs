use std::sync::Arc;

use axum::{
    extract::{FromRequestParts, OptionalFromRequestParts},
    http::{StatusCode, request::Parts},
};
use axum_extra::extract::CookieJar;

use crate::{
    competition::Competition,
    http_server::{
        HttpError,
        extractor::auth::{Auth, Error},
    },
    jwt::JWTConfig,
    reloadable_sqlite::ReloadableSqlite,
    roles::Permission,
};

/// Guard for everything that shows the start list or the timeplan: until an
/// admin published them, only the organizer team (permission
/// `ViewUnpublishedStartlist`) passes; everyone else gets a 403. Handlers
/// that can answer less instead of nothing take `Option<StartlistAccess>`.
/// Read per request, so publishing and revoking apply immediately.
#[derive(Debug)]
pub struct StartlistAccess;

/// Whether the viewer behind `cookies` may see the start list and the
/// timeplan now: the rule of [`StartlistAccess`].
pub async fn startlist_visible(
    cookies: &CookieJar,
    jwt: &JWTConfig,
    db: &ReloadableSqlite,
) -> Result<bool, HttpError> {
    let pool = db.get().await.clone();
    if Competition::startlist_published(&pool).await? {
        return Ok(true);
    }
    match Auth::lookup(cookies, jwt, db).await {
        Ok(auth) => Ok(auth.is_some_and(|auth| auth.can(Permission::ViewUnpublishedStartlist))),
        Err(Error::Database) => Err(HttpError::InternalServerError),
        // An expired or invalid login is no reason to turn a visitor away:
        // they are just not staff.
        Err(_) => Ok(false),
    }
}

async fn visible<S: Send + Sync>(parts: &mut Parts, state: &S) -> Result<bool, HttpError> {
    let Ok(cookies) = CookieJar::from_request_parts(parts, state).await;
    let (Some(jwt), Some(db)) = (
        parts.extensions.get::<Arc<JWTConfig>>(),
        parts.extensions.get::<ReloadableSqlite>(),
    ) else {
        return Err(HttpError::InternalServerError);
    };
    startlist_visible(&cookies, jwt, db).await
}

impl<S: Send + Sync> FromRequestParts<S> for StartlistAccess {
    type Rejection = HttpError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        if visible(parts, state).await? {
            Ok(StartlistAccess)
        } else {
            // The same body as other 403s of the API.
            Err(HttpError::StatusCode(StatusCode::FORBIDDEN))
        }
    }
}

impl<S: Send + Sync> OptionalFromRequestParts<S> for StartlistAccess {
    type Rejection = HttpError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &S,
    ) -> Result<Option<Self>, Self::Rejection> {
        Ok(visible(parts, state).await?.then_some(StartlistAccess))
    }
}

/// Guard for the list of all acts: until an admin published the start list
/// it is for logged-in users only (clubs register and manage their acts),
/// so visitors can't read who starts. Staff and a published list pass as in
/// [`StartlistAccess`].
#[derive(Debug)]
pub struct ActListAccess;

impl<S: Send + Sync> FromRequestParts<S> for ActListAccess {
    type Rejection = HttpError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        if visible(parts, state).await? {
            return Ok(ActListAccess);
        }
        match <Auth as OptionalFromRequestParts<S>>::from_request_parts(parts, state).await {
            Ok(Some(_)) => Ok(ActListAccess),
            Err(Error::Database) => Err(HttpError::InternalServerError),
            // No or an invalid login: a visitor.
            Ok(None) | Err(_) => Err(HttpError::StatusCode(StatusCode::FORBIDDEN)),
        }
    }
}
