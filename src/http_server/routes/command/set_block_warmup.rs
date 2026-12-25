use axum::{Extension, Json, http::StatusCode};
use serde::{Deserialize, Serialize};
use tracing::instrument;
use utoipa::ToSchema;

use crate::{
    http_server::{ClientError, HttpError, extractor::auth::Granted},
    reloadable_sqlite::{ReloadableSqlite, begin_write},
    roles::permit,
    timeplan::{EntryKind, load, undo},
};

#[derive(Debug, Serialize, ToSchema)]
pub struct SetBlockWarmupResponse {
    /// Whether it changed something, so there is something new to undo.
    changed: bool,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SetBlockWarmupBody {
    timeplan_id: i64,
    /// Without one the block takes its home category's or final's.
    #[serde(default)]
    einfahrzeit_seconds: Option<i64>,
}

/// Sets a start block's own Einfahrzeit, or drops it so the block takes its
/// home category's or final's again. The category and final stay as they
/// are. 0 shares the warm-up of the category before; a block without
/// category or final then has none. Ended blocks can't be changed.
#[utoipa::path(
    post,
    tags=["command", "timeplan"],
    path="/set_block_warmup",
    request_body=SetBlockWarmupBody,
    responses(
        (status=200, content_type="application/json", body=SetBlockWarmupResponse),
        (status=400, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, auth))]
#[axum::debug_handler]
pub async fn set_block_warmup(
    Extension(db): Extension<ReloadableSqlite>,
    auth: Granted<permit::PlanCompetition>,
    Json(body): Json<SetBlockWarmupBody>,
) -> Result<Json<SetBlockWarmupResponse>, HttpError> {
    if body.einfahrzeit_seconds.is_some_and(|s| s < 0) {
        return Err(HttpError::ErrorMessages(
            "Die Einfahrzeit kann nicht negativ sein.".to_string(),
        ));
    }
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
        return Err(HttpError::ErrorMessages(
            "Nur Startblöcke haben eine Einfahrzeit.".to_string(),
        ));
    }
    if block.ended_at.is_some() {
        return Err(HttpError::ErrorMessages(
            "Der Block ist schon beendet.".to_string(),
        ));
    }
    // Without category or final, a stored 0 would take the warm-up an empty
    // category left for sharing; none means no warm-up there.
    let inherits = block.category_id.is_some() || block.final_id.is_some();
    let own = body.einfahrzeit_seconds.filter(|&s| s > 0 || inherits);
    sqlx::query!(
        "UPDATE timeplan SET einfahrzeit_seconds = ? WHERE id = ?",
        own,
        block.id
    )
    .execute(&mut *tx)
    .await?;
    let changed = undo::record(&mut tx, auth.user_id, &before).await?;
    tx.commit().await?;

    Ok(Json(SetBlockWarmupResponse { changed }))
}
