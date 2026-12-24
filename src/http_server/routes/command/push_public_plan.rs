use axum::{Extension, Json};
use time::{Duration, OffsetDateTime};
use tracing::instrument;

use crate::{
    http_server::{ClientError, HttpError, extractor::rack::RackPush},
    live::{LiveBus, Topic},
    rack::{self, PublicPush, PushOutcome, PushPublicPlanResponse, to_millis},
    reloadable_sqlite::{ReloadableSqlite, begin_write},
};

/// The largest plan taken; some hundred starts need a tenth of it.
pub const MAX_PLAN_SIZE: usize = 4 * 1024 * 1024;

/// How far the rack's clock may run ahead. A plan from the future would keep
/// out all later ones once the clock is right again.
const CLOCK_TOLERANCE: Duration = Duration::minutes(5);

/// Takes the public plan of the rack in the hall (ADR 0044), with the rack
/// token as bearer token instead of a login. Refused while the rack is not in
/// charge.
#[utoipa::path(
    post,
    tags=["command", "rack"],
    path="/push_public_plan",
    request_body=PublicPush,
    responses(
        (status=200, content_type="application/json", body=PushPublicPlanResponse),
        (status=400, content_type="application/json", body=ClientError),
        (status=401, content_type="application/json", body=ClientError),
        (status=409, content_type="application/json", body=ClientError),
        (status=413, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip_all)]
pub async fn push_public_plan(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(live): Extension<LiveBus>,
    _: RackPush,
    Json(body): Json<PublicPush>,
) -> Result<Json<PushPublicPlanResponse>, HttpError> {
    let now = OffsetDateTime::now_utc();
    if body.made_at > now + CLOCK_TOLERANCE {
        return Err(HttpError::BadRequestMessage(
            "Der Stand liegt in der Zukunft.".into(),
        ));
    }
    let made_at = to_millis(body.made_at);
    let plan = serde_json::to_string(&body.plan).map_err(|_| HttpError::InternalServerError)?;

    let db = db.get().await.clone();
    let mut tx = begin_write(&db).await?;
    let stored: Option<(Option<String>, Option<i64>, Option<i64>)> =
        sqlx::query_as("SELECT plan, made_at, received_at FROM rack_takeover")
            .fetch_optional(&mut *tx)
            .await?;
    let Some((stored_plan, stored_made_at, stored_received_at)) = stored else {
        return Err(HttpError::Conflict(
            "Der Rack-Betrieb ist ausgeschaltet.".into(),
        ));
    };
    if stored_made_at.is_some_and(|stored| stored > made_at) {
        return Ok(Json(PushPublicPlanResponse {
            outcome: PushOutcome::Outdated,
        }));
    }
    sqlx::query("UPDATE rack_takeover SET plan = ?, made_at = ?, received_at = ?")
        .bind(&plan)
        .bind(made_at)
        .bind(to_millis(now))
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    // Not with every repeat, so open pages don't refetch for nothing: only a
    // different plan, or the first one after an outage, which ends their note.
    let was_outdated = stored_received_at
        .is_none_or(|at| to_millis(now) - at > rack::OUTDATED_AFTER.as_millis() as i64);
    if was_outdated || stored_plan.as_ref() != Some(&plan) {
        live.publish(Topic::Timeplan);
        live.publish(Topic::Startlist);
    }
    Ok(Json(PushPublicPlanResponse {
        outcome: PushOutcome::Stored,
    }))
}
