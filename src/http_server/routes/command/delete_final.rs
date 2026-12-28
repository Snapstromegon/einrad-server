use crate::ids::FinalId;
use crate::live::{LiveBus, Topic};
use axum::{Extension, Json, http::StatusCode};
use serde::{Deserialize, Serialize};
use tracing::{info, instrument};
use utoipa::ToSchema;

use crate::{
    finals,
    http_server::{ClientError, HttpError, extractor::auth::Granted},
    jury::{self, JuryUnitKind},
    reloadable_sqlite::{ReloadableSqlite, begin_write},
    roles::permit,
    timeplan::load,
};

#[derive(Debug, Serialize, ToSchema)]
pub struct DeleteFinalResponse {}

#[derive(Debug, Deserialize, ToSchema)]
pub struct DeleteFinalBody {
    id: FinalId,
}

/// Delete a final, with its slots and its timeplan block.
///
/// Not possible once the final has started.
#[utoipa::path(
    post,
    tags=["command", "final"],
    path="/delete_final",
    request_body=DeleteFinalBody,
    responses(
        (status=200, content_type="application/json", body=DeleteFinalResponse),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=409, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, live))]
#[axum::debug_handler]
pub async fn delete_final(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(live): Extension<LiveBus>,
    _: Granted<permit::PlanCompetition>,
    Json(body): Json<DeleteFinalBody>,
) -> Result<Json<DeleteFinalResponse>, HttpError> {
    let db = db.get().await.clone();
    let mut tx = begin_write(&db).await?;

    if finals::has_started(&mut tx, body.id).await? {
        return Err(HttpError::Conflict(
            "Das Finale hat schon begonnen und kann nicht mehr gelöscht werden.".to_string(),
        ));
    }
    jury::ensure_unit_unused(&mut tx, JuryUnitKind::Final, body.id.into()).await?;
    // What else runs in its block goes back to its home blocks, which mustn't
    // be over.
    let timeplan = load(&mut tx).await?;
    if let Some(block) = timeplan
        .entries
        .iter()
        .find(|e| e.final_id == Some(body.id))
    {
        timeplan
            .check_way_home(&block.slots, Some(block.id))
            .map_err(HttpError::ErrorMessages)?;
    }
    info!("Deleting final {}", body.id);
    sqlx::query!("DELETE FROM timeplan WHERE final_id = ?", body.id)
        .execute(&mut *tx)
        .await?;
    // Its slots go with it (foreign key).
    let result = sqlx::query!("DELETE FROM finals WHERE id = ?", body.id)
        .execute(&mut *tx)
        .await?;
    if result.rows_affected() == 0 {
        return Err(HttpError::StatusCode(StatusCode::NOT_FOUND));
    }

    tx.commit().await?;
    live.publish(Topic::Timeplan);
    Ok(Json(DeleteFinalResponse {}))
}
