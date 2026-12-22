use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use tracing::{info, instrument};
use utoipa::ToSchema;

use crate::{
    competition::Competition,
    displays,
    http_server::{ClientError, HttpError, extractor::auth::Granted},
    reloadable_sqlite::ReloadableSqlite,
    roles::permit,
};

#[derive(Debug, Serialize, ToSchema)]
pub struct PairDisplayResponse {}

#[derive(Debug, Deserialize, ToSchema)]
pub struct PairDisplayBody {
    /// The six digits the board shows.
    pin: String,
    /// What the display is called in the list, e.g. "Eingang".
    name: String,
}

/// Confirms the pairing code a board shows and names the display (#591). The
/// board becomes a paired display with its next poll.
///
/// 404 for an unknown, expired or already confirmed code, 409 without a
/// competition (a display is only valid with one).
#[utoipa::path(
    post,
    tags=["command", "display"],
    path="/pair_display",
    request_body=PairDisplayBody,
    responses(
        (status=200, content_type="application/json", body=PairDisplayResponse),
        (status=400, content_type="application/json", body=ClientError),
        (status=401, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=409, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db))]
#[axum::debug_handler]
pub async fn pair_display(
    Extension(db): Extension<ReloadableSqlite>,
    user: Granted<permit::ControlMusic>,
    Json(body): Json<PairDisplayBody>,
) -> Result<Json<PairDisplayResponse>, HttpError> {
    let db = db.get().await.clone();
    let name = body.name.trim();
    if name.is_empty() {
        return Err(HttpError::BadRequestMessage(
            "Der Bildschirm braucht einen Namen.".into(),
        ));
    }
    if Competition::latest_end_date(&db).await?.is_none() {
        return Err(HttpError::Conflict(
            "Ohne Wettkampf kann kein Bildschirm gekoppelt werden.".into(),
        ));
    }
    let now = displays::now();
    let confirmed = sqlx::query!(
        r#"
        UPDATE display_pairing_codes SET name = ?, confirmed_by = ?, confirmed_at = ?
        WHERE pin = ? AND confirmed_at IS NULL AND expires_at > ?
        "#,
        name,
        user.user_id,
        now,
        body.pin,
        now,
    )
    .execute(&db)
    .await?;
    if confirmed.rows_affected() == 0 {
        return Err(HttpError::NotFoundMessage(
            "Der Kopplungscode ist unbekannt, abgelaufen oder schon bestätigt.".into(),
        ));
    }
    info!("Display {name} confirmed by {}", user.user_id);
    Ok(Json(PairDisplayResponse {}))
}
