use std::sync::Arc;

use axum::{Extension, Json};
use serde::Serialize;
use tracing::{info, instrument, warn};
use utoipa::ToSchema;

use crate::{
    http_server::{ClientError, HttpError, extractor::auth::Granted},
    ids::UserId,
    player::PlayerHub,
    reloadable_sqlite::{ReloadableSqlite, begin_write},
    roles::permit,
    timeplan::undo,
};

#[derive(Debug, Serialize, ToSchema)]
pub struct UndoTimeplanChangeResponse {}

fn refuse(reason: &str) -> HttpError {
    HttpError::Conflict(format!("Rückgängig geht nicht: {reason}"))
}

/// Takes the last change of the timeplan back.
///
/// Only the last change made by adding, editing, deleting or moving (to a
/// place) an entry, or by setting a block's order or warm-up, and only the
/// own one. Refused if the timeplan or the progress of its starts has changed
/// since.
#[utoipa::path(
    post,
    tags=["command", "timeplan"],
    path="/undo_timeplan_change",
    responses(
        (status=200, content_type="application/json", body=UndoTimeplanChangeResponse),
        (status=403, content_type="application/json", body=ClientError),
        (status=409, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, auth, player_hub))]
#[axum::debug_handler]
pub async fn undo_timeplan_change(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(player_hub): Extension<Arc<PlayerHub>>,
    auth: Granted<permit::PlanCompetition>,
) -> Result<Json<UndoTimeplanChangeResponse>, HttpError> {
    let db = db.get().await.clone();
    let mut tx = begin_write(&db).await?;
    let change = sqlx::query!(
        r#"SELECT user_id as "user_id!: UserId", "before", "after" FROM timeplan_undo"#
    )
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| refuse("Es gibt keine Änderung zum Zurücknehmen."))?;
    if change.user_id != auth.user_id {
        return Err(refuse("Die letzte Änderung hat jemand anderes gemacht."));
    }
    if undo::snapshot(&mut tx).await? != change.after {
        return Err(refuse("Der Zeitplan hat sich seitdem geändert."));
    }
    undo::restore(&mut tx, &change.before)
        .await
        .map_err(|e| match &e {
            sqlx::Error::Database(db) if db.is_foreign_key_violation() => {
                refuse("Etwas aus dem früheren Zeitplan wurde inzwischen gelöscht.")
            }
            _ => e.into(),
        })?;
    sqlx::query!("DELETE FROM timeplan_undo")
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    info!("{} took the last timeplan change back", auth.name);

    // The next act may be another one now.
    if let Err(e) = player_hub.cue_from_timeplan().await {
        warn!("Couldn't cue the next song: {e}");
    }
    Ok(Json(UndoTimeplanChangeResponse {}))
}
