use std::sync::Arc;

use crate::ids::{CategoryId, FinalId, InfoBoardStateId};
use axum::{Extension, Json, http::StatusCode};
use serde::{Deserialize, Serialize};
use tracing::instrument;
use utoipa::ToSchema;

use crate::{
    finals,
    http_server::{ClientError, HttpError, extractor::auth::Granted},
    info_board::DEFAULT_ENTRY_STATE,
    player::PlayerHub,
    reloadable_sqlite::{ReloadableSqlite, begin_write},
    roles::permit,
    timeplan::{EntryFields, EntryKind, load, undo},
};

#[derive(Debug, Serialize, ToSchema)]
pub struct EditTimeplanEntryResponse {
    /// Whether it changed something, so there is something new to undo.
    changed: bool,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct EditTimeplanEntryBody {
    id: i64,                             // Primary key - timeplan entry to edit
    earliest_start_time: Option<String>, // ISO datetime string
    duration_seconds: Option<i64>,
    label: Option<String>,
    /// The start block's home category.
    #[serde(default)]
    category_id: Option<CategoryId>,
    /// A start block running this final instead of a category.
    #[serde(default)]
    final_id: Option<FinalId>,
    /// Without one: a start block if a category (or final) is set, otherwise
    /// a custom entry. Turning a start block into a custom entry or a final's
    /// block drops its order.
    #[serde(default)]
    kind: Option<EntryKind>,
    /// Start blocks only: overrides the home category's (or final's)
    /// Einfahrzeit.
    #[serde(default)]
    einfahrzeit_seconds: Option<i64>,
    /// Custom entries only: what the info board shows. Without one the entry
    /// keeps its state (a new custom entry gets "Siegerehrung").
    #[serde(default)]
    info_board_state_id: Option<InfoBoardStateId>,
    /// Custom entries only: an internal timeplan entry, only for the
    /// organizer team.
    #[serde(default)]
    internal: bool,
}

/// Edit an existing timeplan entry.
///
/// This endpoint is used to update a timeplan entry's properties. Every field
/// is overwritten.
#[utoipa::path(
    post,
    tags=["command", "timeplan"],
    path="/edit_timeplan_entry",
    request_body=EditTimeplanEntryBody,
    responses(
        (status=200, content_type="application/json", body=EditTimeplanEntryResponse),
        (status=400, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, auth, player_hub))]
#[axum::debug_handler]
pub async fn edit_timeplan_entry(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(player_hub): Extension<Arc<PlayerHub>>,
    auth: Granted<permit::PlanCompetition>,
    Json(body): Json<EditTimeplanEntryBody>,
) -> Result<Json<EditTimeplanEntryResponse>, HttpError> {
    let fields = EntryFields::new(
        body.kind,
        body.category_id,
        body.final_id,
        body.label,
        body.duration_seconds,
        body.einfahrzeit_seconds,
    )
    .and_then(|fields| fields.with_internal(body.internal))
    .map_err(|e| HttpError::ErrorMessages(e.to_string()))?;
    let db = db.get().await.clone();
    let mut tx = begin_write(&db).await?;
    let before = undo::snapshot(&mut tx).await?;
    if let Some(state) = body.info_board_state_id {
        let known = sqlx::query_scalar!(
            r#"SELECT EXISTS (SELECT 1 FROM info_board_states WHERE id = ?) as "known!: bool""#,
            state
        )
        .fetch_one(&mut *tx)
        .await?;
        if !known {
            return Err(HttpError::BadRequestMessage(
                "Diesen Info-Board-Zustand gibt es nicht.".into(),
            ));
        }
    }
    if let Some(final_id) = fields.final_id {
        finals::check_plannable(&mut tx, final_id, Some(body.id))
            .await
            .map_err(HttpError::ErrorMessages)?;
    }
    let drops_slots = fields.kind == EntryKind::Custom;

    // Starts that leave the block go back to their home blocks, which mustn't
    // be over: all of them when it becomes a custom entry, the acts of its old
    // category when that changes.
    let timeplan = load(&mut tx).await?;
    if let Some(block) = timeplan.entries.iter().find(|e| e.id == body.id) {
        if fields.final_id != block.final_id {
            timeplan
                .check_final_can_leave(block)
                .map_err(HttpError::ErrorMessages)?;
        }
        let leaving = block.slots.iter().filter(|slot| {
            drops_slots
                || (fields.category_id != block.category_id
                    && slot.act().is_some_and(|act| !act.stored))
        });
        timeplan
            .check_way_home(leaving, Some(block.id))
            .map_err(HttpError::ErrorMessages)?;
    }

    let updated = sqlx::query!(
        r#"
        UPDATE timeplan
        SET
            earliest_start_time = $1,
            duration_seconds = $2,
            label = $3,
            category_id = $4,
            final_id = $5,
            kind = $6,
            einfahrzeit_seconds = $7,
            info_board_state_id = CASE WHEN $6 = 'custom' THEN COALESCE(
                $8,
                info_board_state_id,
                (SELECT id FROM info_board_states WHERE name = $11)
            ) END,
            internal = $9
        WHERE id = $10
        "#,
        body.earliest_start_time,
        fields.duration_seconds,
        fields.label,
        fields.category_id,
        fields.final_id,
        fields.kind,
        fields.einfahrzeit_seconds,
        body.info_board_state_id,
        fields.internal,
        body.id,
        DEFAULT_ENTRY_STATE,
    )
    .execute(&mut *tx)
    .await?;
    if updated.rows_affected() == 0 {
        return Err(HttpError::StatusCode(StatusCode::NOT_FOUND));
    }
    if drops_slots {
        // Its starts go back to their home blocks.
        sqlx::query!("DELETE FROM timeplan_slots WHERE timeplan_id = ?", body.id)
            .execute(&mut *tx)
            .await?;
    }
    let changed = undo::record(&mut tx, auth.user_id, &before).await?;
    tx.commit().await?;
    // The new state may not show Kürfotos.
    player_hub.drop_stale_kuerfotos().await?;

    Ok(Json(EditTimeplanEntryResponse { changed }))
}
