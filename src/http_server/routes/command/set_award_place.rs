use crate::live::{LiveBus, Topic};
use std::sync::Arc;

use axum::{Extension, Json, http::StatusCode};
use serde::{Deserialize, Serialize};
use tracing::instrument;
use utoipa::ToSchema;

use crate::{
    awards::SHOWN_PLACES,
    http_server::{ClientError, HttpError, extractor::auth::Auth},
    ids::QueueEntryId,
    player::PlayerHub,
    reloadable_sqlite::{ReloadableSqlite, begin_write},
    roles::Permission,
};

#[derive(Debug, Deserialize, ToSchema)]
pub struct SetAwardPlaceBody {
    /// An act of a group.
    entry_id: QueueEntryId,
    /// `None` removes the place. Ties share one.
    place: Option<i64>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SetAwardPlaceResponse {}

/// Enters an act's place in its award group. Also for the jury lead, who
/// controls neither the screen nor the music.
#[utoipa::path(
    post,
    tags=["command", "awards"],
    path="/set_award_place",
    request_body=SetAwardPlaceBody,
    responses(
        (status=200, content_type="application/json", body=SetAwardPlaceResponse),
        (status=400, content_type="application/json", body=ClientError),
        (status=401, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
// The place stays out of the log: results are announced at the ceremony.
#[instrument(skip(db, player_hub, auth, body, live))]
pub async fn set_award_place(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(live): Extension<LiveBus>,
    Extension(player_hub): Extension<Arc<PlayerHub>>,
    auth: Auth,
    Json(body): Json<SetAwardPlaceBody>,
) -> Result<Json<SetAwardPlaceResponse>, HttpError> {
    if !auth.can(Permission::ControlMusic) && !auth.can(Permission::ManageResults) {
        return Err(HttpError::StatusCode(StatusCode::FORBIDDEN));
    }
    if body.place.is_some_and(|place| place < 1) {
        return Err(HttpError::BadRequestMessage(
            "Plätze beginnen bei 1.".to_string(),
        ));
    }
    let db = db.get().await.clone();
    let mut tx = begin_write(&db).await?;
    let updated = sqlx::query!(
        "UPDATE award_queue_entries SET place = ? WHERE id = ? AND group_id IS NOT NULL",
        body.place,
        body.entry_id
    )
    .execute(&mut *tx)
    .await?;
    // An act that loses its shown place doesn't come back by itself: the
    // group's title stays.
    if body.place.is_none_or(|place| place > SHOWN_PLACES) {
        sqlx::query!(
            "UPDATE award_display SET entry_id = NULL WHERE entry_id = ?",
            body.entry_id
        )
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    live.publish(Topic::Timeplan);
    player_hub.load_queue().await?;
    if updated.rows_affected() == 0 {
        return Err(HttpError::NotFound);
    }
    Ok(Json(SetAwardPlaceResponse {}))
}
