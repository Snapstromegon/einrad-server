use std::sync::Arc;

use axum::{Extension, Json};
use axum_extra::extract::CookieJar;
use serde::Serialize;
use time::OffsetDateTime;
use tracing::instrument;
use utoipa::ToSchema;

use crate::{
    displays::{self, PAIRING_COOKIE},
    http_server::{ClientError, HttpError},
    ids::PairingCodeId,
    jwt::JWTConfig,
    reloadable_sqlite::ReloadableSqlite,
};

/// How often a taken PIN is replaced by another before giving up.
const PIN_ATTEMPTS: usize = 10;

#[derive(Debug, Serialize, ToSchema)]
pub struct PairingCode {
    /// Six digits, for the user who confirms the pairing.
    pin: String,
    #[serde(with = "time::serde::rfc3339")]
    expires_at: OffsetDateTime,
}

/// A board that is not paired asks for a pairing code (#591). Public.
///
/// The pairing secret goes to the board only as an HttpOnly cookie; the
/// database keeps its hash. Codes that ran out are deleted here.
#[utoipa::path(
    post,
    tags=["command", "display"],
    path="/request_pairing_code",
    responses(
        (status=200, content_type="application/json", body=PairingCode),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip_all)]
#[axum::debug_handler]
pub async fn request_pairing_code(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(jwt_config): Extension<Arc<JWTConfig>>,
    cookies: CookieJar,
) -> Result<(CookieJar, Json<PairingCode>), HttpError> {
    let db = db.get().await.clone();
    let now = displays::now();
    let expires_at = now + displays::CODE_VALIDITY;
    sqlx::query!(
        "DELETE FROM display_pairing_codes WHERE expires_at <= ?",
        now
    )
    .execute(&db)
    .await?;

    let secret = displays::random_secret();
    let claim_hash = displays::hash_secret(&secret);
    for _ in 0..PIN_ATTEMPTS {
        let id = PairingCodeId::new();
        let pin = displays::random_pin();
        let inserted = sqlx::query!(
            "INSERT INTO display_pairing_codes (id, pin, claim_hash, expires_at) VALUES (?, ?, ?, ?)",
            id,
            pin,
            claim_hash,
            expires_at,
        )
        .execute(&db)
        .await;
        match inserted {
            Ok(_) => {
                let mut cookie = jwt_config.cookie(PAIRING_COOKIE, secret);
                cookie.set_expires(expires_at);
                return Ok((cookies.add(cookie), Json(PairingCode { pin, expires_at })));
            }
            Err(sqlx::Error::Database(e)) if e.is_unique_violation() => {}
            Err(e) => return Err(e.into()),
        }
    }
    tracing::error!("No free pairing PIN after {PIN_ATTEMPTS} attempts");
    Err(HttpError::InternalServerError)
}
