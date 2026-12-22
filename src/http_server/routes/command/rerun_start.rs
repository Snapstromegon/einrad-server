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
    timeplan::{
        EntryKind, RerunCandidate, RerunStart, Slot, insert_start, load, now, reopen_slot,
        rerun_block, unstart_slot,
    },
};

#[derive(Debug, Serialize, ToSchema)]
pub struct RerunStartResponse {}

/// Lets an interrupted start (an act or a finalist) run again.
///
/// It goes back to planned and comes right after the started slots of the
/// running block; if its block ended and nothing ran since, that block opens
/// again. "Weiter" then starts it like any other. The times of the first run
/// are kept. If the start was running, the active player stops and gets its
/// song anew.
#[utoipa::path(
    post,
    tags=["command", "timeplan"],
    path="/rerun_start",
    request_body=RerunStart,
    responses(
        (status=200, content_type="application/json", body=RerunStartResponse),
        (status=400, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, player_hub))]
#[axum::debug_handler]
pub async fn rerun_start(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(player_hub): Extension<Arc<PlayerHub>>,
    user: Granted<permit::ControlMusic>,
    Json(start): Json<RerunStart>,
) -> Result<Json<RerunStartResponse>, HttpError> {
    let db = db.get().await.clone();
    let mut tx = begin_write(&db).await?;

    let timeplan = load(&mut tx).await?;
    let (own, slot) = timeplan
        .entries
        .iter()
        .enumerate()
        .find_map(|(index, entry)| Some((index, entry.slots.iter().find(|s| start.is(s))?)))
        .ok_or(HttpError::StatusCode(StatusCode::NOT_FOUND))?;
    if !slot.is_started() {
        return Err(HttpError::ErrorMessages(
            "Dieser Start hat noch nicht begonnen.".to_string(),
        ));
    }
    let candidates: Vec<RerunCandidate> = timeplan
        .entries
        .iter()
        .map(|entry| RerunCandidate {
            acts: entry.kind == EntryKind::Acts,
            started: entry.started_at.is_some(),
            ended: entry.ended_at.is_some(),
            empty: entry.is_empty(),
        })
        .collect();
    let target = rerun_block(&candidates, own).ok_or_else(|| {
        HttpError::ErrorMessages(
            "Es gibt keinen laufenden oder folgenden Startblock für die Wiederholung.".to_string(),
        )
    })?;
    let own_id = timeplan.entries[own].id;
    let target_id = timeplan.entries[target].id;
    let reopen = target == own && timeplan.entries[own].ended_at.is_some();
    let was_running = slot.is_running();
    info!("Rerun in timeplan block {target_id}");

    // The first run, before it is reset.
    let id = ActRerunId::new();
    let requested_at = now(&mut tx).await?;
    match start {
        RerunStart::Act { act_id } => {
            sqlx::query!(
                r#"
                INSERT INTO act_reruns (
                    id, act_id, started_at, ended_at, music_started_at,
                    from_timeplan_id, from_block_ended_at, requested_at, requested_by
                )
                SELECT ?1, id, started_at, ended_at, music_started_at, ?2,
                    (SELECT ended_at FROM timeplan WHERE id = ?2 AND ?3), ?4, ?5
                FROM acts WHERE id = ?6
                "#,
                id,
                own_id,
                reopen,
                requested_at,
                user.user_id,
                act_id
            )
            .execute(&mut *tx)
            .await?;
        }
        RerunStart::Finalist { final_slot_id } => {
            sqlx::query!(
                r#"
                INSERT INTO act_reruns (
                    id, final_slot_id, started_at, ended_at, music_started_at,
                    from_timeplan_id, from_block_ended_at, requested_at, requested_by
                )
                SELECT ?1, id, started_at, ended_at, music_started_at, ?2,
                    (SELECT ended_at FROM timeplan WHERE id = ?2 AND ?3), ?4, ?5
                FROM final_slots WHERE id = ?6
                "#,
                id,
                own_id,
                reopen,
                requested_at,
                user.user_id,
                final_slot_id
            )
            .execute(&mut *tx)
            .await?;
        }
    }
    // Its video starts from the beginning again.
    if let Some(act) = slot.act() {
        sqlx::query!("DELETE FROM video_playback WHERE act_id = ?", act.id)
            .execute(&mut *tx)
            .await?;
    }
    unstart_slot(&mut tx, slot).await?;
    reopen_slot(&mut tx, slot).await?;
    if reopen {
        sqlx::query!("UPDATE timeplan SET ended_at = NULL WHERE id = ?", own_id)
            .execute(&mut *tx)
            .await?;
    }

    // Store the whole block: `load` sorts started slots first but keeps the
    // planned order, so only the stored order puts the rerun next.
    let timeplan = load(&mut tx).await?;
    let planned = timeplan
        .entries
        .iter()
        .flat_map(|e| &e.slots)
        .find(|s| start.is(s));
    let block = timeplan.entries.iter().find(|e| e.id == target_id);
    let (Some(planned), Some(block)) = (planned, block) else {
        return Err(HttpError::StatusCode(StatusCode::NOT_FOUND));
    };
    for (position, slot) in (0_i64..).zip(insert_start(&block.slots, planned)) {
        match slot {
            Slot::Act(act) => {
                let in_final = timeplan.direct_acts.contains_key(&act.id);
                sqlx::query!("DELETE FROM timeplan_slots WHERE act_id = ?", act.id)
                    .execute(&mut *tx)
                    .await?;
                sqlx::query!(
                    "INSERT INTO timeplan_slots (timeplan_id, position, act_id, in_final) VALUES (?, ?, ?, ?)",
                    target_id,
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
                    target_id,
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
    tx.commit().await?;

    // Only an interrupted run has music to stop; anything else, e.g. award
    // ceremony music, plays on.
    let cued = if was_running {
        player_hub.recue_from_timeplan().await
    } else {
        player_hub.cue_from_timeplan().await
    };
    if let Err(e) = cued {
        warn!("Couldn't cue the next song: {e}");
    }
    Ok(Json(RerunStartResponse {}))
}
