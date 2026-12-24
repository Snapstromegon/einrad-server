use crate::live::{LiveBus, Topic};
use std::sync::Arc;

use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use tracing::instrument;
use utoipa::ToSchema;

use crate::{
    awards::{self, AwardStep, SHOWN_PLACES},
    http_server::{ClientError, HttpError, extractor::auth::Granted},
    player::PlayerHub,
    reloadable_sqlite::{ReloadableSqlite, begin_write},
    roles::permit,
};

#[derive(Debug, Deserialize, ToSchema)]
pub struct ShowAwardBody {
    /// What the sender saw on the screen; `None` is "Siegerehrung".
    from: Option<AwardStep>,
    /// What to show.
    to: Option<AwardStep>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ShowAwardResponse {}

/// Changes what the info board's ceremony screen shows: "Weiter" and picking a
/// step. Nothing changes if the screen no longer shows `from`, so two people
/// pressing "Weiter" at once, or a repeated request, advance one step.
#[utoipa::path(
    post,
    tags=["command", "awards"],
    path="/show_award",
    request_body=ShowAwardBody,
    responses(
        (status=200, content_type="application/json", body=ShowAwardResponse),
        (status=403, content_type="application/json", body=ClientError),
        (status=409, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, player_hub, body, live))]
pub async fn show_award(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(live): Extension<LiveBus>,
    Extension(player_hub): Extension<Arc<PlayerHub>>,
    _: Granted<permit::ControlMusic>,
    Json(body): Json<ShowAwardBody>,
) -> Result<Json<ShowAwardResponse>, HttpError> {
    let db = db.get().await.clone();
    let mut tx = begin_write(&db).await?;
    let Some((timeplan_id, slot_id)) = awards::running_ceremony(&mut tx).await? else {
        return Err(HttpError::Conflict(
            "Anzeigen geht nur, während das Info-Board die Siegerehrung vorsieht.".to_string(),
        ));
    };
    if awards::screen(&mut tx).await? == body.from {
        sqlx::query!("DELETE FROM award_display")
            .execute(&mut *tx)
            .await?;
        if let Some(step) = body.to {
            let valid = match step.entry_id {
                Some(entry_id) => {
                    sqlx::query_scalar!(
                        r#"SELECT COUNT(*) as "count!: i64" FROM award_queue_entries
                    WHERE id = ? AND group_id = ? AND place <= ?"#,
                        entry_id,
                        step.group_id,
                        SHOWN_PLACES
                    )
                    .fetch_one(&mut *tx)
                    .await?
                }
                None => {
                    sqlx::query_scalar!(
                        r#"SELECT COUNT(*) as "count!: i64" FROM award_groups WHERE id = ?"#,
                        step.group_id
                    )
                    .fetch_one(&mut *tx)
                    .await?
                }
            };
            if valid == 0 {
                // `change_queue` takes the hub's lock before the database's.
                tx.rollback().await?;
                player_hub.load_queue().await?;
                return Err(HttpError::Conflict(
                    "Diesen Schritt gibt es nicht mehr.".to_string(),
                ));
            }
            sqlx::query!(
                "INSERT INTO award_display (timeplan_id, slot_id, group_id, entry_id)
                VALUES (?, ?, ?, ?)",
                timeplan_id,
                slot_id,
                step.group_id,
                step.entry_id
            )
            .execute(&mut *tx)
            .await?;
            // Done with its last place; showing an earlier step opens it again.
            let last = awards::load(&mut tx).await?.next.is_none();
            let done = last && step.entry_id.is_some();
            sqlx::query!(
                "UPDATE award_groups SET done = ? WHERE id = ?",
                done,
                step.group_id
            )
            .execute(&mut *tx)
            .await?;
        }
    }
    tx.commit().await?;
    live.publish(Topic::Timeplan);
    player_hub.load_queue().await?;
    Ok(Json(ShowAwardResponse {}))
}
