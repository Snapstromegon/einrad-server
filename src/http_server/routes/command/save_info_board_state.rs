use crate::live::{LiveBus, Topic};
use std::sync::Arc;

use axum::{Extension, Json, http::StatusCode};
use serde::{Deserialize, Serialize};
use tracing::{info, instrument};
use utoipa::ToSchema;

use crate::{
    http_server::{ClientError, HttpError, extractor::auth::Granted},
    ids::InfoBoardStateId,
    info_board::{BoardBlock, BoardMode, check_state, is_default_state},
    player::PlayerHub,
    reloadable_sqlite::{ReloadableSqlite, begin_write},
    roles::permit,
};

#[derive(Debug, Deserialize, ToSchema)]
pub struct SaveInfoBoardStateBody {
    /// The state to change; without one a new state is created.
    id: Option<InfoBoardStateId>,
    name: String,
    mode: BoardMode,
    /// Only, and always, for a rotation.
    #[serde(default)]
    rotation_seconds: Option<i64>,
    /// In order, each once.
    blocks: Vec<BoardBlock>,
    /// Whether the entry's or break's name shows.
    #[serde(default = "crate::utils::default_true")]
    show_name: bool,
    #[serde(default = "crate::utils::default_true")]
    show_sidebar: bool,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SaveInfoBoardStateResponse {
    id: InfoBoardStateId,
}

/// Creates or changes an info board state. A change shows on the board at its
/// next poll. The default states keep their name.
#[utoipa::path(
    post,
    tags=["command", "info-board"],
    path="/save_info_board_state",
    request_body=SaveInfoBoardStateBody,
    responses(
        (status=200, content_type="application/json", body=SaveInfoBoardStateResponse),
        (status=400, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, player_hub, live))]
#[axum::debug_handler]
pub async fn save_info_board_state(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(live): Extension<LiveBus>,
    Extension(player_hub): Extension<Arc<PlayerHub>>,
    _: Granted<permit::ManageCompetition>,
    Json(body): Json<SaveInfoBoardStateBody>,
) -> Result<Json<SaveInfoBoardStateResponse>, HttpError> {
    check_state(&body.name, body.mode, body.rotation_seconds, &body.blocks)
        .map_err(|e| HttpError::BadRequestMessage(e.into()))?;
    let name = body.name.trim();
    let db = db.get().await.clone();
    let mut tx = begin_write(&db).await?;

    let taken = sqlx::query_scalar!(
        r#"SELECT EXISTS (
            SELECT 1 FROM info_board_states WHERE name = ?1 AND (?2 IS NULL OR id != ?2)
        ) as "taken!: bool""#,
        name,
        body.id
    )
    .fetch_one(&mut *tx)
    .await?;
    if taken {
        return Err(HttpError::BadRequestMessage(
            "Diesen Namen hat schon ein anderer Zustand.".into(),
        ));
    }

    let id = match body.id {
        Some(id) => {
            let old = sqlx::query_scalar!("SELECT name FROM info_board_states WHERE id = ?", id)
                .fetch_optional(&mut *tx)
                .await?
                .ok_or(HttpError::StatusCode(StatusCode::NOT_FOUND))?;
            if old != name && is_default_state(&old) {
                return Err(HttpError::BadRequestMessage(format!(
                    "„{old}“ ist ein Standardzustand und behält seinen Namen."
                )));
            }
            sqlx::query!(
                "UPDATE info_board_states SET name = ?, mode = ?, rotation_seconds = ?,
                    show_name = ?, show_sidebar = ? WHERE id = ?",
                name,
                body.mode,
                body.rotation_seconds,
                body.show_name,
                body.show_sidebar,
                id
            )
            .execute(&mut *tx)
            .await?;
            sqlx::query!("DELETE FROM info_board_state_blocks WHERE state_id = ?", id)
                .execute(&mut *tx)
                .await?;
            id
        }
        None => {
            let id = InfoBoardStateId::new();
            sqlx::query!(
                "INSERT INTO info_board_states
                    (id, name, mode, rotation_seconds, show_name, show_sidebar)
                    VALUES (?, ?, ?, ?, ?, ?)",
                id,
                name,
                body.mode,
                body.rotation_seconds,
                body.show_name,
                body.show_sidebar
            )
            .execute(&mut *tx)
            .await?;
            id
        }
    };
    for (position, block) in (0_i64..).zip(&body.blocks) {
        sqlx::query!(
            "INSERT INTO info_board_state_blocks (state_id, position, block) VALUES (?, ?, ?)",
            id,
            position,
            block
        )
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    live.publish(Topic::Timeplan);
    info!("Saved info board state {name}");
    // It may not show Kürfotos any more.
    player_hub.drop_stale_award_screen().await?;

    Ok(Json(SaveInfoBoardStateResponse { id }))
}
