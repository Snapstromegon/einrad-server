use axum::{Extension, Json};
use serde::Serialize;
use tracing::instrument;
use utoipa::ToSchema;

use crate::{
    http_server::{ClientError, HttpError, extractor::auth::Granted},
    ids::InfoBoardStateId,
    info_board::{BoardBlock, BoardMode, is_default_state},
    reloadable_sqlite::ReloadableSqlite,
    roles::permit,
};

#[derive(Debug, Serialize, ToSchema)]
pub struct InfoBoardStateListEntry {
    id: InfoBoardStateId,
    name: String,
    mode: BoardMode,
    /// Only for a rotation.
    rotation_seconds: Option<i64>,
    blocks: Vec<BoardBlock>,
    /// Whether the entry's or break's name shows.
    show_name: bool,
    show_sidebar: bool,
    /// A default state: its name stays and it can't be deleted.
    is_default: bool,
}

/// The info board states, by name.
#[utoipa::path(
    get,
    tags=["query", "info-board"],
    path="/list_info_board_states",
    responses(
        (status=200, content_type="application/json", body=Vec<InfoBoardStateListEntry>),
        (status=403, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db))]
pub async fn list_info_board_states(
    _: Granted<permit::PlanCompetition>,
    Extension(db): Extension<ReloadableSqlite>,
) -> Result<Json<Vec<InfoBoardStateListEntry>>, HttpError> {
    let db = db.get().await.clone();
    let rows = sqlx::query!(
        r#"
        SELECT
            s.id as "id!: InfoBoardStateId",
            s.name,
            s.mode as "mode!: BoardMode",
            s.rotation_seconds,
            s.show_name as "show_name!: bool",
            s.show_sidebar as "show_sidebar!: bool",
            b.block as "block?: BoardBlock"
        FROM info_board_states s
        LEFT JOIN info_board_state_blocks b ON b.state_id = s.id
        ORDER BY s.name, b.position
        "#
    )
    .fetch_all(&db)
    .await?;
    let mut states: Vec<InfoBoardStateListEntry> = Vec::new();
    for row in rows {
        if states.last().is_none_or(|state| state.id != row.id) {
            states.push(InfoBoardStateListEntry {
                id: row.id,
                is_default: is_default_state(&row.name),
                name: row.name,
                mode: row.mode,
                rotation_seconds: row.rotation_seconds,
                blocks: Vec::new(),
                show_name: row.show_name,
                show_sidebar: row.show_sidebar,
            });
        }
        if let Some(state) = states.last_mut() {
            state.blocks.extend(row.block);
        }
    }
    Ok(Json(states))
}
