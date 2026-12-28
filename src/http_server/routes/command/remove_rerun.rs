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
};

#[derive(Debug, Serialize, ToSchema)]
pub struct RemoveRerunResponse {}

#[derive(Debug, Deserialize, ToSchema)]
pub struct RemoveRerunBody {
    /// The rerun's slot id.
    id: i64,
}

/// Removes a planned rerun (Wiederholung). One that has started stays.
#[utoipa::path(
    post,
    tags=["command", "timeplan"],
    path="/remove_rerun",
    request_body=RemoveRerunBody,
    responses(
        (status=200, content_type="application/json", body=RemoveRerunResponse),
        (status=400, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, player_hub, live))]
#[axum::debug_handler]
pub async fn remove_rerun(
    Extension(live): Extension<LiveBus>,
    Extension(db): Extension<ReloadableSqlite>,
    Extension(player_hub): Extension<Arc<PlayerHub>>,
    _: Granted<permit::PlanCompetition>,
    Json(body): Json<RemoveRerunBody>,
) -> Result<Json<RemoveRerunResponse>, HttpError> {
    let db = db.get().await.clone();
    let mut tx = begin_write(&db).await?;
    let started = sqlx::query_scalar!(
        r#"SELECT started_at IS NOT NULL as "started!: bool" FROM timeplan_slots WHERE id = ? AND rerun"#,
        body.id
    )
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(HttpError::StatusCode(StatusCode::NOT_FOUND))?;
    if started {
        return Err(HttpError::ErrorMessages(
            "Die Wiederholung hat schon begonnen.".to_string(),
        ));
    }

    info!("Removing rerun {}", body.id);
    sqlx::query!("DELETE FROM timeplan_slots WHERE id = ?", body.id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    live.publish(Topic::Timeplan);

    if let Err(e) = player_hub.cue_from_timeplan().await {
        warn!("Couldn't cue the next song: {e}");
    }
    Ok(Json(RemoveRerunResponse {}))
}
