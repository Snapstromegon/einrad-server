use axum::{Extension, Json, http::StatusCode};
use serde::{Deserialize, Serialize};
use tracing::instrument;
use utoipa::ToSchema;

use crate::{
    http_server::{ClientError, HttpError, extractor::auth::Granted},
    reloadable_sqlite::{ReloadableSqlite, begin_write},
    roles::permit,
    timeplan::{EntryKind, load},
};

#[derive(Debug, Serialize, ToSchema)]
pub struct SetBlockWarmupResponse {}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SetBlockWarmupBody {
    timeplan_id: i64,
    einfahrzeit_seconds: i32,
}

/// Sets the Einfahrzeit of a start block where it comes from: the home
/// category's or the final's, dropping the block's own override. A block
/// without either gets its own. 0 shares the warm-up of the category before;
/// a block without either then has none. Ended blocks can't be changed.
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
#[instrument(skip(db))]
#[axum::debug_handler]
pub async fn set_block_warmup(
    Extension(db): Extension<ReloadableSqlite>,
    _: Granted<permit::PlanCompetition>,
    Json(body): Json<SetBlockWarmupBody>,
) -> Result<Json<SetBlockWarmupResponse>, HttpError> {
    let seconds = body.einfahrzeit_seconds;
    if seconds < 0 {
        return Err(HttpError::ErrorMessages(
            "Die Einfahrzeit kann nicht negativ sein.".to_string(),
        ));
    }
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
            "Nur Startblöcke haben eine Einfahrzeit.".to_string(),
        ));
    }
    if block.ended_at.is_some() {
        return Err(HttpError::ErrorMessages(
            "Der Block ist schon beendet.".to_string(),
        ));
    }

    let mut own = None;
    if let Some(category_id) = block.category_id {
        sqlx::query!(
            "UPDATE categories SET einfahrzeit_seconds = ? WHERE id = ?",
            seconds,
            category_id
        )
        .execute(&mut *tx)
        .await?;
    } else if let Some(final_id) = block.final_id {
        sqlx::query!(
            "UPDATE finals SET einfahrzeit_seconds = ? WHERE id = ?",
            seconds,
            final_id
        )
        .execute(&mut *tx)
        .await?;
    } else {
        // A stored 0 would take the warm-up an empty category left for sharing.
        own = (seconds > 0).then_some(seconds);
    }
    sqlx::query!(
        "UPDATE timeplan SET einfahrzeit_seconds = ? WHERE id = ?",
        own,
        block.id
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    Ok(Json(SetBlockWarmupResponse {}))
}
