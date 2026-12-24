use crate::live::{LiveBus, Topic};
use axum::{Extension, Json, http::StatusCode};
use serde::{Deserialize, Serialize};
use tracing::{info, instrument};
use utoipa::ToSchema;

use crate::{
    http_server::{ClientError, HttpError, extractor::auth::Granted},
    ids::InfoBoardStateId,
    info_board::is_default_state,
    reloadable_sqlite::{ReloadableSqlite, begin_write},
    roles::permit,
};

#[derive(Debug, Deserialize, ToSchema)]
pub struct DeleteInfoBoardStateBody {
    id: InfoBoardStateId,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DeleteInfoBoardStateResponse {}

/// Deletes an info board state that no entry or break uses. The default
/// states stay.
#[utoipa::path(
    post,
    tags=["command", "info-board"],
    path="/delete_info_board_state",
    request_body=DeleteInfoBoardStateBody,
    responses(
        (status=200, content_type="application/json", body=DeleteInfoBoardStateResponse),
        (status=400, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, live))]
#[axum::debug_handler]
pub async fn delete_info_board_state(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(live): Extension<LiveBus>,
    _: Granted<permit::ManageCompetition>,
    Json(body): Json<DeleteInfoBoardStateBody>,
) -> Result<Json<DeleteInfoBoardStateResponse>, HttpError> {
    let db = db.get().await.clone();
    let mut tx = begin_write(&db).await?;
    let name = sqlx::query_scalar!("SELECT name FROM info_board_states WHERE id = ?", body.id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(HttpError::StatusCode(StatusCode::NOT_FOUND))?;
    if is_default_state(&name) {
        return Err(HttpError::BadRequestMessage(format!(
            "„{name}“ ist ein Standardzustand und bleibt."
        )));
    }
    // The foreign keys refuse it too; this says where it is used.
    let used = sqlx::query_scalar!(
        r#"
        SELECT place as "place!: String" FROM (
            SELECT label as place, position, 0 as slot FROM timeplan
            WHERE info_board_state_id = ?1
            UNION ALL
            SELECT s.label || ' (' || COALESCE(t.label, c.name, f.name, '') || ')',
                t.position, s.position
            FROM timeplan_slots s
            JOIN timeplan t ON t.id = s.timeplan_id
            LEFT JOIN categories c ON c.id = t.category_id
            LEFT JOIN finals f ON f.id = t.final_id
            WHERE s.info_board_state_id = ?1
        )
        ORDER BY position, slot
        "#,
        body.id
    )
    .fetch_all(&mut *tx)
    .await?;
    if !used.is_empty() {
        return Err(HttpError::BadRequestMessage(format!(
            "„{name}“ wird noch verwendet: {}.",
            used.join(", ")
        )));
    }
    sqlx::query!("DELETE FROM info_board_states WHERE id = ?", body.id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    live.publish(Topic::Timeplan);
    info!("Deleted info board state {name}");
    Ok(Json(DeleteInfoBoardStateResponse {}))
}
