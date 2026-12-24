//! Who may load the info board's own endpoints: a paired display (#591) or a
//! logged-in user. A paired display is checked against the database on every
//! request, never trusted from its cookie.

use axum::{
    extract::{FromRequestParts, OptionalFromRequestParts},
    http::request::Parts,
};
use axum_extra::extract::CookieJar;
use time::Date;
use tracing::error;

use super::auth::{Auth, Error};
use crate::{
    db_backup::local_offset,
    displays::{self, DEVICE_COOKIE},
    ids::DisplayId,
    reloadable_sqlite::ReloadableSqlite,
};

/// A display whose device cookie is valid: not revoked, and the current
/// competition is not over for more than a day. Without the cookie, or with
/// an invalid one, the optional form is `None` and the required one 401.
#[derive(Debug)]
pub struct PairedDisplay {
    pub id: DisplayId,
}

impl PairedDisplay {
    /// The display of the device cookie as the database knows it now, for
    /// long-lived connections to ask again.
    pub async fn lookup(cookies: &CookieJar, db: &ReloadableSqlite) -> Result<Option<Self>, Error> {
        let Some(token) = cookies.get(DEVICE_COOKIE) else {
            return Ok(None);
        };
        let token = token.value_trimmed();
        let row = sqlx::query!(
            r#"
            SELECT
                id as "id!: DisplayId",
                (SELECT end_date FROM competition ORDER BY start_date DESC LIMIT 1)
                    as "end_date?: Date"
            FROM displays
            WHERE token = ? AND revoked_at IS NULL
            "#,
            token,
        )
        .fetch_optional(&db.get().await.clone())
        .await
        .map_err(|e| {
            error!("Couldn't load the display: {e}");
            Error::Database
        })?;
        Ok(row
            .filter(|row| {
                row.end_date
                    .is_some_and(|end| displays::now() < displays::valid_until(end, local_offset()))
            })
            .map(|row| Self { id: row.id }))
    }
}

impl<S: Send + Sync> OptionalFromRequestParts<S> for PairedDisplay {
    type Rejection = Error;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &S,
    ) -> Result<Option<Self>, Self::Rejection> {
        let cookies = CookieJar::from_request_parts(parts, state)
            .await
            .or(Err(Error::CookiesMissing))?;
        let db = parts.extensions.get::<ReloadableSqlite>().unwrap();
        PairedDisplay::lookup(&cookies, db).await
    }
}

impl<S: Send + Sync> FromRequestParts<S> for PairedDisplay {
    type Rejection = Error;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        <Self as OptionalFromRequestParts<S>>::from_request_parts(parts, state)
            .await?
            .ok_or(Error::NotPaired)
    }
}

/// Whoever may see the info board: a paired display, or a logged-in user with
/// their own rights. Anyone else is rejected with 401. The display goes first,
/// so a board with an old login cookie still counts as paired.
#[derive(Debug)]
pub enum InfoBoardViewer {
    User(Auth),
    Display(PairedDisplay),
}

impl<S: Send + Sync> FromRequestParts<S> for InfoBoardViewer {
    type Rejection = Error;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        if let Some(display) =
            <PairedDisplay as OptionalFromRequestParts<S>>::from_request_parts(parts, state).await?
        {
            return Ok(Self::Display(display));
        }
        <Auth as OptionalFromRequestParts<S>>::from_request_parts(parts, state)
            .await?
            .map(Self::User)
            .ok_or(Error::NotPaired)
    }
}
