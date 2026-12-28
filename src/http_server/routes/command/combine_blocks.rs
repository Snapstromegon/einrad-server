use crate::live::{LiveBus, Topic};
use std::sync::Arc;

use axum::{Extension, Json, http::StatusCode};
use serde::{Deserialize, Serialize};
use tracing::{info, instrument, warn};
use utoipa::ToSchema;

use crate::{
    http_server::{ClientError, HttpError, extractor::auth::Granted},
    player::PlayerHub,
    reloadable_sqlite::{ReloadableSqlite, begin_write},
    roles::permit,
    timeplan::{BreakSlot, Entry, EntryKind, Slot, load, set_entry_order},
};

#[derive(Debug, Serialize, ToSchema)]
pub struct CombineBlocksResponse {}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CombineBlocksBody {
    /// The start block that receives everything ("Erster Block").
    first_id: i64,
    /// The start block whose planned starts and breaks move to the first
    /// ("Zweiter Block"). It is merged into the first.
    second_id: i64,
}

fn invalid(message: &str) -> HttpError {
    HttpError::ErrorMessages(message.to_string())
}

fn find_start_block(entries: &[Entry], id: i64) -> Result<&Entry, HttpError> {
    let block = entries
        .iter()
        .find(|e| e.id == id)
        .ok_or(HttpError::StatusCode(StatusCode::NOT_FOUND))?;
    if block.kind != EntryKind::Acts {
        return Err(invalid("Nur Startblöcke lassen sich kombinieren."));
    }
    Ok(block)
}

/// Combines two start blocks in one, whatever their homes are (categories or
/// finals): the first receives the planned starts of both, alternating A1, B1,
/// A2, B2, … beginning with the block that has more of them (with as many: the
/// first), whose remaining starts follow. The planned breaks of both blocks
/// follow at the end, the first block's before the second's. The first block's
/// started and ended slots stay first, as they are.
///
/// The second block no longer shows; the first carries both names. A second
/// block's own earliest start goes to the entry that showed after it. It
/// mustn't have started, and the first mustn't have ended. All or nothing.
#[utoipa::path(
    post,
    tags=["command", "timeplan"],
    path="/combine_blocks",
    request_body=CombineBlocksBody,
    responses(
        (status=200, content_type="application/json", body=CombineBlocksResponse),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, player_hub, live))]
#[axum::debug_handler]
pub async fn combine_blocks(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(live): Extension<LiveBus>,
    Extension(player_hub): Extension<Arc<PlayerHub>>,
    _: Granted<permit::PlanCompetition>,
    Json(body): Json<CombineBlocksBody>,
) -> Result<Json<CombineBlocksResponse>, HttpError> {
    if body.first_id == body.second_id {
        return Err(invalid("Bitte zwei verschiedene Blöcke wählen."));
    }
    let db = db.get().await.clone();
    let mut tx = begin_write(&db).await?;
    let timeplan = load(&mut tx).await?;
    let first = find_start_block(&timeplan.entries, body.first_id)?;
    let second = find_start_block(&timeplan.entries, body.second_id)?;
    if first.ended_at.is_some() {
        return Err(invalid("Der erste Block ist schon beendet."));
    }
    if second.started_at.is_some() {
        return Err(invalid(
            "Der zweite Block hat schon begonnen, nur geplante Starts lassen sich kombinieren.",
        ));
    }

    // The started slots come first (see `timeplan::load`) and stay.
    let started = first.slots.iter().take_while(|s| s.is_started()).count();
    let (kept, planned_first) = first.slots.split_at(started);
    let split = |slots| -> (Vec<&Slot>, Vec<&Slot>) {
        <[Slot]>::iter(slots).partition(|slot| slot.is_start())
    };
    let (starts_first, breaks_first) = split(planned_first);
    let (starts_second, breaks_second) = split(&second.slots);
    let mut order: Vec<&Slot> = kept.iter().collect();
    let (bigger, smaller) = if starts_second.len() > starts_first.len() {
        (starts_second, starts_first)
    } else {
        (starts_first, starts_second)
    };
    let mut bigger = bigger.into_iter();
    let mut smaller = smaller.into_iter();
    loop {
        let (a, b) = (bigger.next(), smaller.next());
        if a.is_none() && b.is_none() {
            break;
        }
        order.extend(a.into_iter().chain(b));
    }
    order.extend(breaks_first.into_iter().chain(breaks_second));

    info!(
        "Combining timeplan block {} with {} ({} slots)",
        first.id,
        second.id,
        order.len()
    );
    // The starts get fresh stored slots in the first block; the breaks move.
    for (position, slot) in order.into_iter().enumerate() {
        let position = position as i64;
        match slot {
            Slot::Act(act) => {
                let in_final = timeplan.direct_acts.contains_key(&act.id);
                sqlx::query!(
                    "DELETE FROM timeplan_slots WHERE act_id = ? AND NOT rerun",
                    act.id
                )
                .execute(&mut *tx)
                .await?;
                sqlx::query!(
                    "INSERT INTO timeplan_slots (timeplan_id, position, act_id, in_final) VALUES (?, ?, ?, ?)",
                    first.id,
                    position,
                    act.id,
                    in_final
                )
                .execute(&mut *tx)
                .await?;
            }
            Slot::Finalist(finalist) => {
                sqlx::query!(
                    "DELETE FROM timeplan_slots WHERE heat_id = ? AND number = ? AND NOT rerun",
                    finalist.heat_id,
                    finalist.number
                )
                .execute(&mut *tx)
                .await?;
                sqlx::query!(
                    "INSERT INTO timeplan_slots (timeplan_id, position, heat_id, number) VALUES (?, ?, ?, ?)",
                    first.id,
                    position,
                    finalist.heat_id,
                    finalist.number
                )
                .execute(&mut *tx)
                .await?;
            }
            Slot::Break(BreakSlot { id, .. }) | Slot::Rerun { id, .. } => {
                sqlx::query!(
                    "UPDATE timeplan_slots SET timeplan_id = ?, position = ? WHERE id = ?",
                    first.id,
                    position,
                    id
                )
                .execute(&mut *tx)
                .await?;
            }
        }
    }
    if let Some(start) = second.earliest_start_time {
        // An own start would keep the second block visible. It goes on to the
        // next entry, and the block behind the first: it may have been the
        // timeplan's first entry, which needs a start.
        let mut ids: Vec<i64> = timeplan.entries.iter().map(|e| e.id).collect();
        ids.retain(|&id| id != second.id);
        if let Some(index) = ids.iter().position(|&id| id == first.id) {
            ids.insert(index + 1, second.id);
        }
        set_entry_order(&mut tx, &ids).await?;
        let next = timeplan
            .entries
            .iter()
            .skip_while(|e| e.id != second.id)
            .skip(1)
            .find(|e| e.merged_into.is_none());
        if let Some(next) = next
            && next.earliest_start_time.is_none_or(|own| own < start)
        {
            sqlx::query!(
                "UPDATE timeplan SET earliest_start_time =
                    (SELECT earliest_start_time FROM timeplan WHERE id = ?)
                WHERE id = ?",
                second.id,
                next.id
            )
            .execute(&mut *tx)
            .await?;
        }
        sqlx::query!(
            "UPDATE timeplan SET earliest_start_time = NULL WHERE id = ?",
            second.id
        )
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    live.publish(Topic::Timeplan);

    // The next act may be another one now.
    if let Err(e) = player_hub.cue_from_timeplan().await {
        warn!("Couldn't cue the next song: {e}");
    }
    Ok(Json(CombineBlocksResponse {}))
}
