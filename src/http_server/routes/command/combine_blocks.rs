use crate::ids::ActId;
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
    timeplan::{Entry, EntryKind, Slot, load},
};

#[derive(Debug, Serialize, ToSchema)]
pub struct CombineBlocksResponse {}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CombineBlocksBody {
    /// The start block that receives everything ("Erste Gruppe"); its acts
    /// start the alternation.
    first_id: i64,
    /// The start block whose planned acts and breaks move to the first
    /// ("Zweite Gruppe"). It stays as an empty entry.
    second_id: i64,
}

fn invalid(message: &str) -> HttpError {
    HttpError::ErrorMessages(message.to_string())
}

/// What a block's slots hold, by id.
#[derive(Clone, Copy)]
enum Placed {
    Act(ActId),
    Break(i64),
}

fn placed(slots: &[Slot]) -> impl Iterator<Item = Placed> {
    slots.iter().filter_map(|slot| match slot {
        Slot::Act(act) => Some(Placed::Act(act.id)),
        Slot::Break(pause) => Some(Placed::Break(pause.id)),
        // Only a final's block has finalists, and those are refused.
        Slot::Finalist(_) => None,
    })
}

fn find_start_block(entries: &[Entry], id: i64) -> Result<&Entry, HttpError> {
    let block = entries
        .iter()
        .find(|e| e.id == id)
        .ok_or(HttpError::StatusCode(StatusCode::NOT_FOUND))?;
    if block.kind != EntryKind::Acts {
        return Err(invalid("Nur Startblöcke lassen sich kombinieren."));
    }
    if let Some(name) = &block.final_name {
        return Err(invalid(&format!(
            "Der Block des Finales „{name}“ nimmt keine anderen Küren auf und lässt sich nicht kombinieren."
        )));
    }
    Ok(block)
}

/// Combines two age groups in one start block: the first block receives the
/// planned acts of both, alternating A1, B1, A2, B2, … starting with the
/// first block's; the longer group's remaining acts follow. The planned
/// breaks of both blocks follow at the end, the first block's before the
/// second's. The first block's started and ended slots stay first, as they
/// are.
///
/// The second block stays as an empty entry. It mustn't have started, and
/// the first mustn't have ended. All or nothing.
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
#[instrument(skip(db, player_hub))]
#[axum::debug_handler]
pub async fn combine_blocks(
    Extension(db): Extension<ReloadableSqlite>,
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
            "Der zweite Block hat schon begonnen, nur geplante Küren lassen sich kombinieren.",
        ));
    }

    // The started slots come first (see `timeplan::load`) and stay.
    let started = first.slots.iter().take_while(|s| s.is_started()).count();
    let (kept, planned_first) = first.slots.split_at(started);
    let (acts_first, breaks_first): (Vec<_>, Vec<_>) =
        placed(planned_first).partition(|p| matches!(p, Placed::Act(_)));
    let (acts_second, breaks_second): (Vec<_>, Vec<_>) =
        placed(&second.slots).partition(|p| matches!(p, Placed::Act(_)));
    let mut order: Vec<Placed> = placed(kept).collect();
    let mut acts_first = acts_first.into_iter();
    let mut acts_second = acts_second.into_iter();
    loop {
        let (a, b) = (acts_first.next(), acts_second.next());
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
    // The acts get fresh stored slots in the first block; the breaks move.
    for slot in first.slots.iter().chain(&second.slots) {
        if let Slot::Act(act) = slot {
            sqlx::query!("DELETE FROM timeplan_slots WHERE act_id = ?", act.id)
                .execute(&mut *tx)
                .await?;
        }
    }
    for (position, item) in order.iter().enumerate() {
        let position = position as i64;
        match item {
            Placed::Act(act_id) => {
                sqlx::query!(
                    "INSERT INTO timeplan_slots (timeplan_id, position, act_id) VALUES (?, ?, ?)",
                    first.id,
                    position,
                    act_id
                )
                .execute(&mut *tx)
                .await?;
            }
            Placed::Break(id) => {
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
    tx.commit().await?;

    // The next act may be another one now.
    if let Err(e) = player_hub.cue_from_timeplan().await {
        warn!("Couldn't cue the next song: {e}");
    }
    Ok(Json(CombineBlocksResponse {}))
}
