use crate::ids::{ActId, HeatId};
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
    timeplan::{EntryKind, Start, load},
};

#[derive(Debug, Serialize, ToSchema)]
pub struct ScheduleRerunResponse {}

/// The start to run again.
#[derive(Debug, Deserialize, ToSchema)]
pub enum RerunStart {
    /// An act's own run (its Vorlauf, or the final it starts in directly).
    Act { act_id: ActId },
    /// A finalist slot, by heat and number.
    Finalist { heat_id: HeatId, number: i64 },
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ScheduleRerunBody {
    /// The start block the rerun runs in.
    timeplan_id: i64,
    start: RerunStart,
}

/// Plans a rerun (Wiederholung) of a start that has begun: a second slot for
/// it at the end of a start block that hasn't ended. The first run stays as it
/// is. `set_block_order` moves the rerun, `remove_rerun` removes it.
#[utoipa::path(
    post,
    tags=["command", "timeplan"],
    path="/schedule_rerun",
    request_body=ScheduleRerunBody,
    responses(
        (status=200, content_type="application/json", body=ScheduleRerunResponse),
        (status=400, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, player_hub, live))]
#[axum::debug_handler]
pub async fn schedule_rerun(
    Extension(live): Extension<LiveBus>,
    Extension(db): Extension<ReloadableSqlite>,
    Extension(player_hub): Extension<Arc<PlayerHub>>,
    _: Granted<permit::PlanCompetition>,
    Json(body): Json<ScheduleRerunBody>,
) -> Result<Json<ScheduleRerunResponse>, HttpError> {
    let db = db.get().await.clone();
    let mut tx = begin_write(&db).await?;
    let timeplan = load(&mut tx).await?;
    let block = timeplan
        .entries
        .iter()
        .find(|e| e.id == body.timeplan_id)
        .ok_or(HttpError::StatusCode(StatusCode::NOT_FOUND))?;
    if block.kind != EntryKind::Acts {
        return Err(HttpError::ErrorMessages(
            "Eine Wiederholung läuft in einem Startblock.".to_string(),
        ));
    }
    if block.ended_at.is_some() {
        return Err(HttpError::ErrorMessages(
            "Der Block ist schon beendet.".to_string(),
        ));
    }
    let (start, act_id, heat_id, number) = match body.start {
        RerunStart::Act { act_id } => (Start::Act(act_id), Some(act_id), None, None),
        RerunStart::Finalist { heat_id, number } => (
            Start::Finalist(heat_id, number),
            None,
            Some(heat_id),
            Some(number),
        ),
    };
    let slots = || timeplan.entries.iter().flat_map(|e| &e.slots);
    if !slots().any(|slot| slot.start() == Some(start) && slot.is_started()) {
        return Err(HttpError::ErrorMessages(
            "Nur ein Start, der schon begonnen hat, lässt sich wiederholen.".to_string(),
        ));
    }
    if slots().any(|slot| {
        let (run, rerun) = slot.run();
        rerun.is_some() && run.start() == Some(start) && !slot.is_started()
    }) {
        return Err(HttpError::ErrorMessages(
            "Für diesen Start ist schon eine Wiederholung eingeplant.".to_string(),
        ));
    }

    info!(
        "Scheduling a rerun of {start:?} in timeplan block {}",
        block.id
    );
    sqlx::query!(
        r#"
        INSERT INTO timeplan_slots (timeplan_id, position, act_id, heat_id, number, rerun)
        VALUES (
            ?1,
            (SELECT COALESCE(MAX(position) + 1, 0) FROM timeplan_slots WHERE timeplan_id = ?1),
            ?2, ?3, ?4, TRUE
        )
        "#,
        block.id,
        act_id,
        heat_id,
        number
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    live.publish(Topic::Timeplan);

    // The next act may be another one now.
    if let Err(e) = player_hub.cue_from_timeplan().await {
        warn!("Couldn't cue the next song: {e}");
    }
    Ok(Json(ScheduleRerunResponse {}))
}
