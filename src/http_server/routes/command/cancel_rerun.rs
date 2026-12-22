use std::sync::Arc;

use axum::{Extension, Json, http::StatusCode};
use serde::Serialize;
use tracing::{info, instrument, warn};
use utoipa::ToSchema;

use crate::{
    http_server::{ClientError, HttpError, extractor::auth::Granted},
    ids::ActRerunId,
    player::PlayerHub,
    reloadable_sqlite::{ReloadableSqlite, begin_write},
    roles::permit,
    timeplan::{RerunStart, Slot, insert_start, load},
};

#[derive(Debug, Serialize, ToSchema)]
pub struct CancelRerunResponse {}

fn invalid(message: &str) -> HttpError {
    HttpError::ErrorMessages(message.to_string())
}

/// Takes a rerun back while it hasn't started: the start gets the times of
/// its first run again and returns to its place in the block it ran in.
///
/// An interrupted run is running again, unless something else ran or runs
/// since; then it ends at the time the rerun was requested.
#[utoipa::path(
    post,
    tags=["command", "timeplan"],
    path="/cancel_rerun",
    request_body=RerunStart,
    responses(
        (status=200, content_type="application/json", body=CancelRerunResponse),
        (status=400, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, player_hub))]
#[axum::debug_handler]
pub async fn cancel_rerun(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(player_hub): Extension<Arc<PlayerHub>>,
    _: Granted<permit::ControlMusic>,
    Json(start): Json<RerunStart>,
) -> Result<Json<CancelRerunResponse>, HttpError> {
    let db = db.get().await.clone();
    let mut tx = begin_write(&db).await?;

    let timeplan = load(&mut tx).await?;
    let slot = timeplan
        .entries
        .iter()
        .flat_map(|e| &e.slots)
        .find(|s| start.is(s))
        .ok_or(HttpError::StatusCode(StatusCode::NOT_FOUND))?;
    if slot.is_started() {
        return Err(invalid("Die Wiederholung hat schon begonnen."));
    }
    let (act_id, final_slot_id) = match start {
        RerunStart::Act { act_id } => (Some(act_id), None),
        RerunStart::Finalist { final_slot_id } => (None, Some(final_slot_id)),
    };
    let rerun = sqlx::query!(
        r#"
        SELECT
            id as "id!: ActRerunId",
            started_at as "started_at!: time::OffsetDateTime",
            from_timeplan_id,
            from_block_ended_at IS NOT NULL as "reopened!: bool"
        FROM act_reruns
        WHERE act_id = ? OR final_slot_id = ?
        ORDER BY julianday(requested_at) DESC, id DESC
        LIMIT 1
        "#,
        act_id,
        final_slot_id
    )
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| invalid("Für diesen Start ist keine Wiederholung angefragt."))?;
    let from = timeplan
        .entries
        .iter()
        .find(|e| Some(e.id) == rerun.from_timeplan_id && e.started_at.is_some())
        .ok_or_else(|| {
            invalid("Der Startblock des ersten Durchgangs ist nicht mehr gestartet. Bitte erst mit „Weiter“ wieder starten.")
        })?;
    // Never two running slots, and nothing running behind a later start.
    let still_latest = from.is_running()
        && !timeplan
            .entries
            .iter()
            .flat_map(|e| &e.slots)
            .any(|s| s.is_running() || s.started_at().is_some_and(|t| t > rerun.started_at));
    info!("Taking back a rerun in timeplan block {}", from.id);

    match start {
        RerunStart::Act { act_id } => {
            sqlx::query!(
                r#"
                UPDATE acts SET (started_at, ended_at, music_started_at) = (
                    SELECT started_at,
                        CASE WHEN ?2 THEN ended_at ELSE COALESCE(ended_at, requested_at) END,
                        music_started_at
                    FROM act_reruns WHERE id = ?1
                )
                WHERE id = ?3
                "#,
                rerun.id,
                still_latest,
                act_id
            )
            .execute(&mut *tx)
            .await?;
        }
        RerunStart::Finalist { final_slot_id } => {
            sqlx::query!(
                r#"
                UPDATE final_slots SET (started_at, ended_at, music_started_at) = (
                    SELECT started_at,
                        CASE WHEN ?2 THEN ended_at ELSE COALESCE(ended_at, requested_at) END,
                        music_started_at
                    FROM act_reruns WHERE id = ?1
                )
                WHERE id = ?3
                "#,
                rerun.id,
                still_latest,
                final_slot_id
            )
            .execute(&mut *tx)
            .await?;
        }
    }

    // Back into the block it ran in, at the place of its start time.
    let from_id = from.id;
    let timeplan = load(&mut tx).await?;
    let restored = timeplan
        .entries
        .iter()
        .flat_map(|e| &e.slots)
        .find(|s| start.is(s));
    let block = timeplan.entries.iter().find(|e| e.id == from_id);
    let (Some(restored), Some(block)) = (restored, block) else {
        return Err(HttpError::StatusCode(StatusCode::NOT_FOUND));
    };
    let order = insert_start(&block.slots, restored);
    // A block the rerun opened again ends as before, if nothing is left in it.
    if rerun.reopened && block.ended_at.is_none() && order.iter().all(|s| s.is_ended()) {
        sqlx::query!(
            "UPDATE timeplan SET ended_at = (SELECT from_block_ended_at FROM act_reruns WHERE id = ?) WHERE id = ?",
            rerun.id,
            from_id
        )
        .execute(&mut *tx)
        .await?;
    }
    for (position, slot) in (0_i64..).zip(order) {
        match slot {
            Slot::Act(act) => {
                let in_final = timeplan.direct_acts.contains_key(&act.id);
                sqlx::query!("DELETE FROM timeplan_slots WHERE act_id = ?", act.id)
                    .execute(&mut *tx)
                    .await?;
                sqlx::query!(
                    "INSERT INTO timeplan_slots (timeplan_id, position, act_id, in_final) VALUES (?, ?, ?, ?)",
                    from_id,
                    position,
                    act.id,
                    in_final
                )
                .execute(&mut *tx)
                .await?;
            }
            Slot::Finalist(finalist) => {
                sqlx::query!(
                    "DELETE FROM timeplan_slots WHERE heat_id = ? AND number = ?",
                    finalist.heat_id,
                    finalist.number
                )
                .execute(&mut *tx)
                .await?;
                sqlx::query!(
                    "INSERT INTO timeplan_slots (timeplan_id, position, heat_id, number) VALUES (?, ?, ?, ?)",
                    from_id,
                    position,
                    finalist.heat_id,
                    finalist.number
                )
                .execute(&mut *tx)
                .await?;
            }
            Slot::Break(pause) => {
                sqlx::query!(
                    "UPDATE timeplan_slots SET position = ? WHERE id = ?",
                    position,
                    pause.id
                )
                .execute(&mut *tx)
                .await?;
            }
        }
    }
    sqlx::query!("DELETE FROM act_reruns WHERE id = ?", rerun.id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;

    if let Err(e) = player_hub.cue_from_timeplan().await {
        warn!("Couldn't cue the next song: {e}");
    }
    Ok(Json(CancelRerunResponse {}))
}
