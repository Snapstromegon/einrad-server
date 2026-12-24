use std::sync::Arc;

use crate::ids::ActId;
use axum::{Extension, Json, http::StatusCode};
use serde::{Deserialize, Serialize};
use tracing::{info, instrument, warn};
use utoipa::ToSchema;

use crate::{
    http_server::{ClientError, HttpError, extractor::auth::Auth},
    player::PlayerHub,
    reloadable_sqlite::ReloadableSqlite,
    roles::Permission,
};

#[derive(Debug, Serialize, ToSchema)]
pub struct SetOriginalSongResponse {}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SetOriginalSongBody {
    act_id: ActId,
    use_original_song: bool,
}

/// Choose whether an act should play its uploaded song or normalized copy.
/// Its cued song is loaded in the new version, after it ends if it plays.
#[utoipa::path(
    post,
    tags=["command", "admin"],
    path="/set_original_song",
    request_body=SetOriginalSongBody,
    responses(
        (status=200, content_type="application/json", body=SetOriginalSongResponse),
        (status=401, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, player_hub, auth))]
pub async fn set_original_song(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(player_hub): Extension<Arc<PlayerHub>>,
    auth: Auth,
    Json(body): Json<SetOriginalSongBody>,
) -> Result<Json<SetOriginalSongResponse>, HttpError> {
    if !auth.can(Permission::CheckSongs) && !auth.can(Permission::ControlMusic) {
        return Err(HttpError::StatusCode(StatusCode::FORBIDDEN));
    }
    let db = db.get().await.clone();
    let updated = sqlx::query!(
        "UPDATE acts SET use_original_song = ? WHERE id = ?",
        body.use_original_song,
        body.act_id,
    )
    .execute(&db)
    .await?;
    if updated.rows_affected() == 0 {
        return Err(HttpError::NotFound);
    }
    info!(
        "{} set act {} to play the {} song",
        auth.name,
        body.act_id,
        if body.use_original_song {
            "original"
        } else {
            "normalized"
        }
    );
    if let Err(e) = player_hub.original_choice_changed(body.act_id).await {
        warn!("Couldn't load the chosen song version: {e}");
    }
    Ok(Json(SetOriginalSongResponse {}))
}
