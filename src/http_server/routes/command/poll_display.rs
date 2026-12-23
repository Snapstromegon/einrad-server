use std::sync::Arc;

use axum::{Extension, Json};
use axum_extra::extract::CookieJar;
use serde::Serialize;
use time::OffsetDateTime;
use tracing::{info, instrument};
use utoipa::ToSchema;

use crate::{
    competition::Competition,
    db_backup::local_offset,
    displays::{self, DEVICE_COOKIE, PAIRING_COOKIE},
    http_server::{ClientError, HttpError, extractor::display::PairedDisplay},
    ids::{DisplayId, UserId},
    jwt::JWTConfig,
    live::{LiveBus, Topic},
    reloadable_sqlite::ReloadableSqlite,
};

#[derive(Debug, Serialize, ToSchema)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum DisplayStatus {
    /// The board has a valid device cookie.
    Paired,
    /// The board waits for a user to confirm its code.
    Pairing {
        pin: String,
        #[serde(with = "time::serde::rfc3339")]
        expires_at: OffsetDateTime,
    },
    /// Neither: the board asks for a pairing code.
    Unpaired,
}

/// The info board's poll while it isn't opened by a logged-in user (#591).
/// Public.
///
/// A paired display is marked as seen (at most every 10 s). A board with a
/// confirmed pairing code becomes a display: it gets its device cookie, and
/// the code is used up. Revocation and the end of the event show here as
/// `unpaired` at the next poll.
#[utoipa::path(
    post,
    tags=["command", "display"],
    path="/poll_display",
    responses(
        (status=200, content_type="application/json", body=DisplayStatus),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip_all)]
#[axum::debug_handler]
pub async fn poll_display(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(live): Extension<LiveBus>,
    Extension(jwt_config): Extension<Arc<JWTConfig>>,
    display: Option<PairedDisplay>,
    cookies: CookieJar,
) -> Result<(CookieJar, Json<DisplayStatus>), HttpError> {
    let db = db.get().await.clone();
    let now = displays::now();

    if let Some(display) = display {
        let seen_before = now - displays::LAST_SEEN_EVERY;
        sqlx::query!(
            "UPDATE displays SET last_seen_at = ? WHERE id = ? AND (last_seen_at IS NULL OR last_seen_at < ?)",
            now,
            display.id,
            seen_before,
        )
        .execute(&db)
        .await?;
        return Ok((cookies, Json(DisplayStatus::Paired)));
    }

    let Some(secret) = cookies.get(PAIRING_COOKIE) else {
        return Ok((cookies, Json(DisplayStatus::Unpaired)));
    };
    let secret = secret.value_trimmed();

    // One transaction: the confirmed code becomes a display exactly once,
    // even if several instances or polls claim it at the same time.
    let mut tx = db.begin().await?;
    let claimed = sqlx::query!(
        r#"
        DELETE FROM display_pairing_codes
        WHERE pairing_secret = ? AND confirmed_at IS NOT NULL AND expires_at > ?
        RETURNING
            name as "name!",
            confirmed_by as "confirmed_by: UserId",
            confirmed_at as "confirmed_at!: OffsetDateTime"
        "#,
        secret,
        now,
    )
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(code) = claimed {
        let Some(end_date) = Competition::latest_end_date(&mut *tx).await? else {
            // The competition was removed since the confirmation; the code
            // stays unclaimed.
            return Ok((cookies, Json(DisplayStatus::Unpaired)));
        };
        let id = DisplayId::new();
        let token = displays::random_secret();
        sqlx::query!(
            "INSERT INTO displays (id, name, token, paired_at, paired_by) VALUES (?, ?, ?, ?, ?)",
            id,
            code.name,
            token,
            code.confirmed_at,
            code.confirmed_by,
        )
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        live.publish(Topic::Displays);
        info!("Paired display {id} ({})", code.name);
        let mut device = jwt_config.cookie(DEVICE_COOKIE, token);
        device.set_expires(displays::valid_until(end_date, local_offset()));
        let cookies = jwt_config.remove_cookie(cookies.add(device), PAIRING_COOKIE);
        return Ok((cookies, Json(DisplayStatus::Paired)));
    }
    drop(tx);

    let pending = sqlx::query!(
        r#"
        SELECT pin, expires_at as "expires_at: OffsetDateTime"
        FROM display_pairing_codes WHERE pairing_secret = ? AND expires_at > ?
        "#,
        secret,
        now,
    )
    .fetch_optional(&db)
    .await?;
    Ok((
        cookies,
        Json(match pending {
            Some(code) => DisplayStatus::Pairing {
                pin: code.pin,
                expires_at: code.expires_at,
            },
            None => DisplayStatus::Unpaired,
        }),
    ))
}
