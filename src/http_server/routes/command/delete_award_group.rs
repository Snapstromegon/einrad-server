use crate::live::{LiveBus, Topic};
use std::sync::Arc;

use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use tracing::{info, instrument};
use utoipa::ToSchema;

use crate::{
    http_server::{ClientError, HttpError, extractor::auth::Granted},
    ids::AwardGroupId,
    player::PlayerHub,
    reloadable_sqlite::ReloadableSqlite,
    roles::permit,
};

#[derive(Debug, Deserialize, ToSchema)]
pub struct DeleteAwardGroupBody {
    id: AwardGroupId,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DeleteAwardGroupResponse {}

/// Deletes an award group with its entries and places; the screen goes back to
/// "Siegerehrung" if it showed the group.
#[utoipa::path(
    post,
    tags=["command", "awards"],
    path="/delete_award_group",
    request_body=DeleteAwardGroupBody,
    responses(
        (status=200, content_type="application/json", body=DeleteAwardGroupResponse),
        (status=403, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, player_hub, live))]
pub async fn delete_award_group(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(live): Extension<LiveBus>,
    Extension(player_hub): Extension<Arc<PlayerHub>>,
    _: Granted<permit::ControlMusic>,
    Json(body): Json<DeleteAwardGroupBody>,
) -> Result<Json<DeleteAwardGroupResponse>, HttpError> {
    let db = db.get().await.clone();
    info!("Deleting award group {}", body.id);
    sqlx::query!("DELETE FROM award_groups WHERE id = ?", body.id)
        .execute(&db)
        .await?;
    live.publish(Topic::Timeplan);
    player_hub.load_queue().await?;
    Ok(Json(DeleteAwardGroupResponse {}))
}
