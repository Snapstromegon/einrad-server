use crate::ids::{ActId, HeatId, InfoBoardStateId};
use std::{collections::HashSet, sync::Arc};

use axum::{Extension, Json, http::StatusCode};
use serde::{Deserialize, Serialize};
use tracing::{info, instrument, warn};
use utoipa::ToSchema;

use crate::{
    http_server::{ClientError, HttpError, extractor::auth::Granted},
    info_board::DEFAULT_BREAK_STATE,
    player::PlayerHub,
    reloadable_sqlite::{ReloadableSqlite, begin_write},
    roles::permit,
    timeplan::{EntryKind, Slot, load, undo},
};

#[derive(Debug, Serialize, ToSchema)]
pub struct SetBlockOrderResponse {
    /// Whether it changed something, so there is something new to undo.
    changed: bool,
}

/// One slot of a start block.
#[derive(Debug, Deserialize, ToSchema)]
pub enum BlockSlotInput {
    /// An act, from this block or any other (if it hasn't started).
    Act { act_id: ActId },
    /// A finalist slot of a planned final, by heat and number ("2. Finalist
    /// (E EM 1)"), from this block or any other (if it hasn't started).
    Finalist { heat_id: HeatId, number: i64 },
    /// A planned rerun, from this block or any other. `id` is its slot's.
    Rerun { id: i64 },
    /// A break. With `id`: an existing break of this block, whose label,
    /// duration and state change, also while it runs. Without: a new break.
    Break {
        id: Option<i64>,
        label: String,
        duration_seconds: i64,
        /// What the info board shows. Without one an existing break keeps its
        /// state, a new one gets "Countdown".
        #[serde(default)]
        info_board_state_id: Option<InfoBoardStateId>,
    },
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SetBlockOrderBody {
    timeplan_id: i64,
    /// The complete order of the block. Its started and ended slots must
    /// come first, as they are.
    slots: Vec<BlockSlotInput>,
}

fn invalid(message: &str) -> HttpError {
    HttpError::ErrorMessages(message.to_string())
}

/// Sets the order of a start block: which starts (acts of any category,
/// finalist slots of any final) and breaks run in it, and in which order.
///
/// Starts from other blocks leave them. Starts of this block that the list
/// leaves out go back to their home block, to its end: the first block of
/// their category, or their final's block for finalist slots and for acts
/// whose Vorlauf is skipped. Breaks it leaves out are deleted; the block's
/// reruns can't be left out (see `remove_rerun`). Only slots that
/// haven't started can be moved, also in the running block. Ended blocks can't
/// be changed.
#[utoipa::path(
    post,
    tags=["command", "timeplan"],
    path="/set_block_order",
    request_body=SetBlockOrderBody,
    responses(
        (status=200, content_type="application/json", body=SetBlockOrderResponse),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, auth, player_hub))]
#[axum::debug_handler]
pub async fn set_block_order(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(player_hub): Extension<Arc<PlayerHub>>,
    auth: Granted<permit::PlanCompetition>,
    Json(body): Json<SetBlockOrderBody>,
) -> Result<Json<SetBlockOrderResponse>, HttpError> {
    let db = db.get().await.clone();
    let mut tx = begin_write(&db).await?;
    let before = undo::snapshot(&mut tx).await?;
    let timeplan = load(&mut tx).await?;
    let block = timeplan
        .entries
        .iter()
        .find(|e| e.id == body.timeplan_id)
        .ok_or(HttpError::StatusCode(StatusCode::NOT_FOUND))?;
    if block.kind != EntryKind::Acts {
        return Err(invalid("Nur Startblöcke haben eine Reihenfolge."));
    }
    if block.ended_at.is_some() {
        return Err(invalid("Der Block ist schon beendet."));
    }

    // The started slots come first (see `timeplan::load`) and stay.
    let started = block.slots.iter().take_while(|s| s.is_started()).count();
    let kept = body.slots.len() >= started
        && block.slots[..started]
            .iter()
            .zip(&body.slots)
            .all(|(slot, input)| match (slot, input) {
                (Slot::Act(act), BlockSlotInput::Act { act_id }) => act.id == *act_id,
                (Slot::Break(pause), BlockSlotInput::Break { id, .. }) => Some(pause.id) == *id,
                (Slot::Finalist(finalist), BlockSlotInput::Finalist { heat_id, number }) => {
                    finalist.heat_id == *heat_id && finalist.number == *number
                }
                (Slot::Rerun { id, .. }, BlockSlotInput::Rerun { id: input }) => id == input,
                _ => false,
            });
    if !kept {
        return Err(invalid(
            "Gestartete und beendete Einträge bleiben am Anfang des Blocks, wie sie sind.",
        ));
    }

    let own_breaks: HashSet<i64> = block
        .slots
        .iter()
        .filter_map(|slot| match slot {
            Slot::Break(pause) => Some(pause.id),
            Slot::Act(_) | Slot::Finalist(_) | Slot::Rerun { .. } => None,
        })
        .collect();
    let mut reruns = HashSet::new();
    let mut acts = HashSet::new();
    // The started breaks can't come again later.
    let mut breaks: HashSet<i64> = body.slots[..started]
        .iter()
        .filter_map(|input| match input {
            BlockSlotInput::Break { id, .. } => *id,
            BlockSlotInput::Act { .. }
            | BlockSlotInput::Finalist { .. }
            | BlockSlotInput::Rerun { .. } => None,
        })
        .collect();
    let mut finalists = HashSet::new();
    for input in &body.slots[started..] {
        match input {
            BlockSlotInput::Act { act_id } => {
                let act = timeplan
                    .acts
                    .get(act_id)
                    .ok_or_else(|| invalid("Unbekannte Kür oder Kür ohne Kategorie."))?;
                if act.started_at.is_some() {
                    return Err(invalid(&format!(
                        "„{}“ hat schon begonnen und bleibt, wo sie ist.",
                        act.name
                    )));
                }
                if !acts.insert(*act_id) {
                    return Err(invalid("Eine Kür kann nur einmal im Block stehen."));
                }
            }
            BlockSlotInput::Finalist { heat_id, number } => {
                let mut slots = timeplan.entries.iter().flat_map(|e| &e.slots);
                let heat = slots.find_map(|slot| match slot {
                    Slot::Finalist(f)
                        if f.heat_id == *heat_id
                            && f.number == *number
                            && f.started_at.is_none() =>
                    {
                        Some(f.group_label.as_str())
                    }
                    _ => None,
                });
                let open = heat.is_some();
                // For the message: the heat's code, also if the slot isn't
                // open.
                let heat_name = match heat {
                    Some(code) => code.to_string(),
                    None => crate::heats::code_of(&mut tx, *heat_id)
                        .await?
                        .unwrap_or_default(),
                };
                let label = crate::finals::finalist_label(*number, &heat_name);
                if !open {
                    return Err(invalid(&format!(
                        "„{label}“ gibt es in keinem geplanten Finale, er hat schon begonnen oder der Vorlauf seiner Vorlaufklasse entfällt."
                    )));
                }
                if !finalists.insert((heat_id, *number)) {
                    return Err(invalid(&format!(
                        "„{label}“ kann nur einmal im Block stehen."
                    )));
                }
            }
            BlockSlotInput::Rerun { id } => {
                let planned = timeplan
                    .entries
                    .iter()
                    .flat_map(|e| &e.slots)
                    .any(|slot| slot.run().1 == Some(*id) && !slot.is_started());
                if !planned || !reruns.insert(*id) {
                    return Err(invalid("Unbekannte Wiederholung."));
                }
            }
            BlockSlotInput::Break { id: Some(id), .. } => {
                if !own_breaks.contains(id) || !breaks.insert(*id) {
                    return Err(invalid("Unbekannte Pause."));
                }
            }
            BlockSlotInput::Break { id: None, .. } => {}
        }
    }
    for input in &body.slots {
        if let BlockSlotInput::Break {
            label,
            duration_seconds,
            info_board_state_id,
            ..
        } = input
        {
            if let Some(state) = info_board_state_id {
                let known = sqlx::query_scalar!(
                    r#"SELECT EXISTS (SELECT 1 FROM info_board_states WHERE id = ?) as "known!: bool""#,
                    state
                )
                .fetch_one(&mut *tx)
                .await?;
                if !known {
                    return Err(HttpError::BadRequestMessage(
                        "Diesen Info-Board-Zustand gibt es nicht.".into(),
                    ));
                }
            }
            if label.trim().is_empty() {
                return Err(invalid("Eine Pause braucht eine Bezeichnung."));
            }
            if *duration_seconds <= 0 {
                return Err(invalid("Eine Pause braucht eine Dauer."));
            }
        }
    }

    // Starts left out go back to their home block, which mustn't be over.
    let left_out = block.slots.iter().filter(|slot| match slot {
        Slot::Act(act) => !acts.contains(&act.id),
        Slot::Finalist(f) => !finalists.contains(&(&f.heat_id, f.number)),
        Slot::Break(_) | Slot::Rerun { .. } => false,
    });
    if block.slots[started..]
        .iter()
        .any(|slot| slot.run().1.is_some_and(|id| !reruns.contains(&id)))
    {
        return Err(invalid(
            "Eine Wiederholung fehlt in der Reihenfolge. Bitte die Seite neu laden.",
        ));
    }
    timeplan
        .check_way_home(left_out, None)
        .map_err(HttpError::ErrorMessages)?;

    info!(
        "Setting the order of timeplan block {} to {} slots",
        block.id,
        body.slots.len()
    );
    // Breaks left out are deleted; starts left out go home, since they no
    // longer sit in any block's slots.
    for id in own_breaks.iter().filter(|id| {
        !body.slots.iter().any(
            |input| matches!(input, BlockSlotInput::Break { id: Some(kept), .. } if kept == *id),
        )
    }) {
        sqlx::query!("DELETE FROM timeplan_slots WHERE id = ?", id)
            .execute(&mut *tx)
            .await?;
    }
    // Acts without a category at the moment (withdrawn, incomplete groups)
    // aren't shown, so they aren't sent either: they keep their place.
    for slot in &block.slots {
        match slot {
            Slot::Act(act) => {
                sqlx::query!(
                    "DELETE FROM timeplan_slots WHERE timeplan_id = ? AND act_id = ? AND NOT rerun",
                    block.id,
                    act.id
                )
                .execute(&mut *tx)
                .await?;
            }
            Slot::Finalist(finalist) => {
                sqlx::query!(
                    "DELETE FROM timeplan_slots WHERE timeplan_id = ? AND heat_id = ? AND number = ? AND NOT rerun",
                    block.id,
                    finalist.heat_id,
                    finalist.number
                )
                .execute(&mut *tx)
                .await?;
            }
            Slot::Break(_) | Slot::Rerun { .. } => {}
        }
    }
    for (position, input) in body.slots.iter().enumerate() {
        let position = position as i64;
        match input {
            BlockSlotInput::Act { act_id } => {
                // From any other block.
                sqlx::query!(
                    "DELETE FROM timeplan_slots WHERE act_id = ? AND NOT rerun",
                    act_id
                )
                .execute(&mut *tx)
                .await?;
                let in_final = timeplan.direct_acts.contains_key(act_id);
                sqlx::query!(
                    "INSERT INTO timeplan_slots (timeplan_id, position, act_id, in_final) VALUES (?, ?, ?, ?)",
                    block.id,
                    position,
                    act_id,
                    in_final
                )
                .execute(&mut *tx)
                .await?;
            }
            BlockSlotInput::Finalist { heat_id, number } => {
                // From any other block.
                sqlx::query!(
                    "DELETE FROM timeplan_slots WHERE heat_id = ? AND number = ? AND NOT rerun",
                    heat_id,
                    number
                )
                .execute(&mut *tx)
                .await?;
                sqlx::query!(
                    "INSERT INTO timeplan_slots (timeplan_id, position, heat_id, number) VALUES (?, ?, ?, ?)",
                    block.id,
                    position,
                    heat_id,
                    number
                )
                .execute(&mut *tx)
                .await?;
            }
            BlockSlotInput::Rerun { id } => {
                sqlx::query!(
                    "UPDATE timeplan_slots SET timeplan_id = ?, position = ? WHERE id = ?",
                    block.id,
                    position,
                    id
                )
                .execute(&mut *tx)
                .await?;
            }
            BlockSlotInput::Break {
                id: Some(id),
                label,
                duration_seconds,
                info_board_state_id,
            } => {
                let label = label.trim();
                sqlx::query!(
                    "UPDATE timeplan_slots SET position = ?, label = ?, duration_seconds = ?,
                        info_board_state_id = COALESCE(?, info_board_state_id)
                    WHERE id = ?",
                    position,
                    label,
                    duration_seconds,
                    info_board_state_id,
                    id
                )
                .execute(&mut *tx)
                .await?;
            }
            BlockSlotInput::Break {
                id: None,
                label,
                duration_seconds,
                info_board_state_id,
            } => {
                let label = label.trim();
                sqlx::query!(
                    "INSERT INTO timeplan_slots (timeplan_id, position, label, duration_seconds, info_board_state_id)
                    VALUES (?, ?, ?, ?, COALESCE(?, (SELECT id FROM info_board_states WHERE name = ?)))",
                    block.id,
                    position,
                    label,
                    duration_seconds,
                    info_board_state_id,
                    DEFAULT_BREAK_STATE
                )
                .execute(&mut *tx)
                .await?;
            }
        }
    }
    let changed = undo::record(&mut tx, auth.user_id, &before).await?;
    tx.commit().await?;

    // The next act may be another one now.
    if let Err(e) = player_hub.cue_from_timeplan().await {
        warn!("Couldn't cue the next song: {e}");
    }
    Ok(Json(SetBlockOrderResponse { changed }))
}
