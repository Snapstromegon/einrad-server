use std::sync::Arc;

use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use tracing::instrument;
use utoipa::ToSchema;

use crate::{
    http_server::{ClientError, HttpError, extractor::auth::Granted},
    ids::AwardGroupId,
    player::PlayerHub,
    reloadable_sqlite::{ReloadableSqlite, begin_write},
    roles::permit,
};

#[derive(Debug, Deserialize, ToSchema)]
pub struct MoveAwardGroupBody {
    id: AwardGroupId,
    /// The new position, 0 is the first.
    to: usize,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct MoveAwardGroupResponse {}

/// Moves an award group in the ceremony's order.
#[utoipa::path(
    post,
    tags=["command", "awards"],
    path="/move_award_group",
    request_body=MoveAwardGroupBody,
    responses(
        (status=200, content_type="application/json", body=MoveAwardGroupResponse),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, player_hub))]
pub async fn move_award_group(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(player_hub): Extension<Arc<PlayerHub>>,
    _: Granted<permit::ControlMusic>,
    Json(body): Json<MoveAwardGroupBody>,
) -> Result<Json<MoveAwardGroupResponse>, HttpError> {
    let db = db.get().await.clone();
    let mut tx = begin_write(&db).await?;
    let mut ids = sqlx::query_scalar!(
        r#"SELECT id as "id!: AwardGroupId" FROM award_groups ORDER BY position"#
    )
    .fetch_all(&mut *tx)
    .await?;
    let from = ids
        .iter()
        .position(|id| *id == body.id)
        .ok_or(HttpError::NotFound)?;
    ids.remove(from);
    ids.insert(body.to.min(ids.len()), body.id);
    // Out of the way first: the positions are UNIQUE.
    sqlx::query!("UPDATE award_groups SET position = -position - 1")
        .execute(&mut *tx)
        .await?;
    for (position, id) in ids.iter().enumerate() {
        let position = position as i64;
        sqlx::query!(
            "UPDATE award_groups SET position = ? WHERE id = ?",
            position,
            id
        )
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    player_hub.load_queue().await?;
    Ok(Json(MoveAwardGroupResponse {}))
}
