use std::sync::Arc;

use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use tracing::{instrument, warn};
use utoipa::ToSchema;

use crate::{
    http_server::{ClientError, HttpError, extractor::auth::Granted},
    player::PlayerHub,
    reloadable_sqlite::{ReloadableSqlite, begin_write},
    roles::permit,
    timeplan::{edit, load, set_entry_order, undo},
};

#[derive(Debug, Serialize, ToSchema)]
pub struct MoveTimeplanEntryResponse {
    /// Whether it changed something, so there is something new to undo.
    changed: bool,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct MoveTimeplanEntryBody {
    id: i64,
    /// The entry it goes in front of; without one to the end.
    #[serde(default)]
    before_id: Option<i64>,
    /// In front of a day's first entry: whether it opens that day, rather than
    /// ending the day before.
    opens_day: bool,
}

/// Move a timeplan entry to another place.
///
/// A day's earliest start stays with the day: the entry that opens it takes it
/// over, and the one that opened it before leaves it to the next. What has
/// begun stays where it is, and nothing passes it. Blocks combined into
/// another one move with it.
#[utoipa::path(
    post,
    tags=["command", "timeplan"],
    path="/move_timeplan_entry",
    request_body=MoveTimeplanEntryBody,
    responses(
        (status=200, content_type="application/json", body=MoveTimeplanEntryResponse),
        (status=403, content_type="application/json", body=ClientError),
        (status=409, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, auth, player_hub))]
#[axum::debug_handler]
pub async fn move_timeplan_entry(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(player_hub): Extension<Arc<PlayerHub>>,
    auth: Granted<permit::PlanCompetition>,
    Json(body): Json<MoveTimeplanEntryBody>,
) -> Result<Json<MoveTimeplanEntryResponse>, HttpError> {
    let db = db.get().await.clone();
    let mut tx = begin_write(&db).await?;
    let before = undo::snapshot(&mut tx).await?;
    let timeplan = load(&mut tx).await?;
    let rows: Vec<edit::Row> = timeplan.entries.iter().map(Into::into).collect();
    let Some(planned) = edit::move_entry(&rows, body.id, body.before_id, body.opens_day)
        .map_err(|e| HttpError::Conflict(e.to_string()))?
    else {
        return Ok(Json(MoveTimeplanEntryResponse { changed: false }));
    };
    for (id, start) in planned.starts {
        sqlx::query!(
            "UPDATE timeplan SET earliest_start_time = ? WHERE id = ?",
            start,
            id
        )
        .execute(&mut *tx)
        .await?;
    }
    set_entry_order(&mut tx, &planned.order).await?;
    let changed = undo::record(&mut tx, auth.user_id, &before).await?;
    tx.commit().await?;

    // The next act may be another one now.
    if let Err(e) = player_hub.cue_from_timeplan().await {
        warn!("Couldn't cue the next song: {e}");
    }
    Ok(Json(MoveTimeplanEntryResponse { changed }))
}
