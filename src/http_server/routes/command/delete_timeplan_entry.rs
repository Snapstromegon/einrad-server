use axum::{Extension, Json, http::StatusCode};
use serde::{Deserialize, Serialize};
use tracing::instrument;
use utoipa::ToSchema;

use crate::{
    http_server::{ClientError, HttpError, extractor::auth::Granted},
    reloadable_sqlite::{ReloadableSqlite, begin_write},
    roles::permit,
    timeplan::{edit, load, undo},
};

#[derive(Debug, Serialize, ToSchema)]
pub struct DeleteTimeplanEntryResponse {
    /// Whether it changed something, so there is something new to undo.
    changed: bool,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct DeleteTimeplanEntryBody {
    id: i64, // Primary key of the timeplan entry to delete
}

/// Delete a timeplan entry.
///
/// This endpoint is used to delete an existing timeplan entry. The acts of a
/// start block go back to their home blocks; it is refused if one of those
/// has ended already. If its day began with it, the next entry without an
/// own earliest start takes its earliest start over.
#[utoipa::path(
    post,
    tags=["command", "timeplan"],
    path="/delete_timeplan_entry",
    request_body=DeleteTimeplanEntryBody,
    responses(
        (status=200, content_type="application/json", body=DeleteTimeplanEntryResponse),
        (status=400, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, auth))]
#[axum::debug_handler]
pub async fn delete_timeplan_entry(
    Extension(db): Extension<ReloadableSqlite>,
    auth: Granted<permit::PlanCompetition>,
    Json(body): Json<DeleteTimeplanEntryBody>,
) -> Result<Json<DeleteTimeplanEntryResponse>, HttpError> {
    let db = db.get().await.clone();
    let mut tx = begin_write(&db).await?;
    let before = undo::snapshot(&mut tx).await?;

    // Its starts go back to their home blocks, which mustn't be over.
    let timeplan = load(&mut tx).await?;
    if let Some(block) = timeplan.entries.iter().find(|e| e.id == body.id) {
        timeplan
            .check_final_can_leave(block)
            .and_then(|()| timeplan.check_way_home(&block.slots, Some(block.id)))
            .map_err(HttpError::ErrorMessages)?;
    }
    let rows: Vec<edit::Row> = timeplan.entries.iter().map(Into::into).collect();
    if let Some(heir) = edit::heir_of_start(&rows, body.id) {
        sqlx::query!(
            "UPDATE timeplan SET earliest_start_time =
                (SELECT earliest_start_time FROM timeplan WHERE id = ?)
            WHERE id = ?",
            body.id,
            heir
        )
        .execute(&mut *tx)
        .await?;
    }

    let result = sqlx::query!(
        r#"
        DELETE FROM timeplan
        WHERE id = $1
        "#,
        body.id,
    )
    .execute(&mut *tx)
    .await?;

    if result.rows_affected() == 0 {
        return Err(HttpError::StatusCode(StatusCode::NOT_FOUND));
    }
    let changed = undo::record(&mut tx, auth.user_id, &before).await?;
    tx.commit().await?;

    Ok(Json(DeleteTimeplanEntryResponse { changed }))
}
