use crate::live::{LiveBus, Topic};
use std::sync::Arc;

use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use tracing::instrument;
use utoipa::ToSchema;

use crate::{
    http_server::{ClientError, HttpError, extractor::auth::Granted},
    ids::AwardGroupId,
    player::PlayerHub,
    reloadable_sqlite::ReloadableSqlite,
    roles::permit,
};

#[derive(Debug, Deserialize, ToSchema)]
pub struct SaveAwardGroupBody {
    /// `None` adds a group at the end.
    id: Option<AwardGroupId>,
    name: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SaveAwardGroupResponse {
    id: AwardGroupId,
}

/// Adds or renames an award group.
#[utoipa::path(
    post,
    tags=["command", "awards"],
    path="/save_award_group",
    request_body=SaveAwardGroupBody,
    responses(
        (status=200, content_type="application/json", body=SaveAwardGroupResponse),
        (status=400, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, player_hub, live))]
pub async fn save_award_group(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(live): Extension<LiveBus>,
    Extension(player_hub): Extension<Arc<PlayerHub>>,
    _: Granted<permit::ControlMusic>,
    Json(body): Json<SaveAwardGroupBody>,
) -> Result<Json<SaveAwardGroupResponse>, HttpError> {
    let name = body.name.trim();
    if name.is_empty() {
        return Err(HttpError::BadRequestMessage(
            "Die Gruppe braucht einen Namen.".to_string(),
        ));
    }
    let db = db.get().await.clone();
    let id = match body.id {
        Some(id) => {
            let renamed = sqlx::query!("UPDATE award_groups SET name = ? WHERE id = ?", name, id)
                .execute(&db)
                .await?;
            if renamed.rows_affected() == 0 {
                return Err(HttpError::NotFound);
            }
            id
        }
        None => {
            let id = AwardGroupId::new();
            sqlx::query!(
                "INSERT INTO award_groups (id, name, position)
                VALUES (?, ?, (SELECT COALESCE(MAX(position) + 1, 0) FROM award_groups))",
                id,
                name
            )
            .execute(&db)
            .await?;
            id
        }
    };
    live.publish(Topic::Timeplan);
    player_hub.load_queue().await?;
    Ok(Json(SaveAwardGroupResponse { id }))
}
