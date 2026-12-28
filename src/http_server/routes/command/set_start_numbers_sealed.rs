use crate::live::{LiveBus, Topic};
use axum::{Extension, Json, http::StatusCode};
use serde::{Deserialize, Serialize};
use tracing::{info, instrument};
use utoipa::ToSchema;

use crate::{
    http_server::{ClientError, HttpError, extractor::auth::Granted},
    ids::{ActId, HeatId},
    reloadable_sqlite::{ReloadableSqlite, begin_write},
    roles::permit,
    timeplan::{self, Start},
};

#[derive(Debug, Serialize, ToSchema)]
pub struct SetStartNumbersSealedResponse {}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SetStartNumbersSealedBody {
    sealed: bool,
}

/// Seal the start numbers of the current competition, or take the seal back.
/// Unsealed numbers follow the planned order. Sealing stores them: planned
/// starts first, then every other one; none changes afterwards. Taking the
/// seal back forgets them. Admin only.
#[utoipa::path(
    post,
    tags=["command", "timeplan"],
    path="/set_start_numbers_sealed",
    request_body=SetStartNumbersSealedBody,
    responses(
        (status=200, content_type="application/json", body=SetStartNumbersSealedResponse),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, live))]
pub async fn set_start_numbers_sealed(
    Extension(live): Extension<LiveBus>,
    Extension(db): Extension<ReloadableSqlite>,
    _: Granted<permit::PlanCompetition>,
    Json(body): Json<SetStartNumbersSealedBody>,
) -> Result<Json<SetStartNumbersSealedResponse>, HttpError> {
    let db = db.get().await.clone();
    let mut tx = begin_write(&db).await?;
    // Loaded before the seal is set, so it derives the planned order.
    let planned = timeplan::load(&mut tx).await?;
    let sealed_at = body.sealed.then(time::OffsetDateTime::now_utc);
    info!("Start numbers sealed: {}", body.sealed);
    let result = sqlx::query!(
        "UPDATE competition SET start_numbers_sealed_at = ?",
        sealed_at
    )
    .execute(&mut *tx)
    .await?;
    if result.rows_affected() == 0 {
        return Err(HttpError::StatusCode(StatusCode::NOT_FOUND));
    }
    if body.sealed {
        let acts =
            sqlx::query_scalar!(r#"SELECT id as "id!: ActId" FROM acts ORDER BY created_at, id"#)
                .fetch_all(&mut *tx)
                .await?;
        let finalists = sqlx::query!(
            r#"
            SELECT heat_id as "heat_id!: HeatId", number
            FROM final_slots JOIN finals ON finals.id = final_slots.final_id
            WHERE heat_id IS NOT NULL
            ORDER BY finals."order", finals.name, position
            "#
        )
        .fetch_all(&mut *tx)
        .await?;
        let others = acts.into_iter().map(Start::Act).chain(
            finalists
                .iter()
                .map(|f| Start::Finalist(f.heat_id, f.number)),
        );
        // Numbered starts keep theirs, so sealing again changes nothing.
        for start in timeplan::planned_starts(&planned.entries).chain(others) {
            match start {
                Start::Act(act_id) => {
                    sqlx::query!(
                        "INSERT INTO start_numbers (act_id) SELECT ?1
                         WHERE NOT EXISTS (SELECT 1 FROM start_numbers WHERE act_id = ?1)",
                        act_id
                    )
                    .execute(&mut *tx)
                    .await?;
                }
                Start::Finalist(heat_id, number) => {
                    sqlx::query!(
                        "INSERT INTO start_numbers (heat_id, finalist_number) SELECT ?1, ?2
                         WHERE NOT EXISTS (
                             SELECT 1 FROM start_numbers
                             WHERE heat_id = ?1 AND finalist_number = ?2
                         )",
                        heat_id,
                        number
                    )
                    .execute(&mut *tx)
                    .await?;
                }
            }
        }
    } else {
        sqlx::query!("DELETE FROM start_numbers")
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    live.publish(Topic::Timeplan);
    live.publish(Topic::Startlist);
    Ok(Json(SetStartNumbersSealedResponse {}))
}
