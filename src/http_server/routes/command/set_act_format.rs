use crate::live::{LiveBus, Topic};
use std::sync::Arc;

use axum::{Extension, Json, http::StatusCode};
use serde::{Deserialize, Serialize};
use tracing::{info, instrument, warn};
use utoipa::ToSchema;

use crate::{
    act_format::ActFormat,
    http_server::{ClientError, HttpError, extractor::auth::Auth},
    ids::ActId,
    player::PlayerHub,
    reloadable_sqlite::{ReloadableSqlite, begin_write},
    roles::Permission,
};

#[derive(Debug, Serialize, ToSchema)]
pub struct SetActFormatResponse {}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SetActFormatBody {
    act_id: ActId,
    act_format: ActFormat,
}

/// Sets an act's format, live or video, by hand. Deciding a video application
/// sets it too (`decide_video_application`), and moves the act to the end of
/// its category. This command leaves the order alone. Also for the music
/// control, e.g. when a rider with a confirmed video rides after all. The
/// act's video stops, and the player gets the song now due.
#[utoipa::path(
    post,
    tags=["command", "admin"],
    path="/set_act_format",
    request_body=SetActFormatBody,
    responses(
        (status=200, content_type="application/json", body=SetActFormatResponse),
        (status=401, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, player_hub, auth, live))]
pub async fn set_act_format(
    Extension(live): Extension<LiveBus>,
    Extension(db): Extension<ReloadableSqlite>,
    Extension(player_hub): Extension<Arc<PlayerHub>>,
    auth: Auth,
    Json(body): Json<SetActFormatBody>,
) -> Result<Json<SetActFormatResponse>, HttpError> {
    if !auth.can(Permission::ControlMusic) && !auth.can(Permission::ManageCompetition) {
        return Err(HttpError::StatusCode(StatusCode::FORBIDDEN));
    }
    let db = db.get().await.clone();
    info!("Setting act {} to {:?}", body.act_id, body.act_format);
    let mut tx = begin_write(&db).await?;
    let updated = sqlx::query("UPDATE acts SET act_format = ? WHERE id = ?")
        .bind(body.act_format)
        .bind(body.act_id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    if updated == 0 {
        return Err(HttpError::NotFound);
    }
    sqlx::query!("DELETE FROM video_playback WHERE act_id = ?", body.act_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    live.publish(Topic::Timeplan);
    live.publish(Topic::Startlist);
    if let Err(e) = player_hub.cue_from_timeplan().await {
        warn!("Couldn't cue the song after the format change: {e}");
    }
    Ok(Json(SetActFormatResponse {}))
}
