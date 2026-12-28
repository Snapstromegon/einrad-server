use crate::live::{LiveBus, Topic};
use std::sync::Arc;

use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use tracing::{instrument, warn};
use utoipa::ToSchema;

use crate::{
    competition::Features,
    http_server::{ClientError, HttpError, extractor::auth::Granted},
    ids::ActId,
    player::PlayerHub,
    reloadable_sqlite::{ReloadableSqlite, begin_write},
    roles::permit,
    timeplan::mark_music_started,
};

#[derive(Debug, Serialize, ToSchema)]
pub struct SetVideoPlaybackResponse {}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SetVideoPlaybackBody {
    act_id: ActId,
    /// Where the video is; `null` stops it.
    playback: Option<VideoState>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct VideoState {
    /// Seconds into the video.
    position: f64,
    /// Plays, else it is paused.
    playing: bool,
}

/// What the music control's video of the running video act does, for the
/// paired info boards. Playing it records the act's music start and silences
/// the player. Stopping an act that doesn't play changes nothing.
#[utoipa::path(
    post,
    tags=["command", "player"],
    path="/set_video_playback",
    request_body=SetVideoPlaybackBody,
    responses(
        (status=200, content_type="application/json", body=SetVideoPlaybackResponse),
        (status=400, content_type="application/json", body=ClientError),
        (status=401, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, player_hub, live))]
pub async fn set_video_playback(
    Extension(live): Extension<LiveBus>,
    Extension(db): Extension<ReloadableSqlite>,
    Extension(player_hub): Extension<Arc<PlayerHub>>,
    _: Granted<permit::ControlMusic>,
    Json(body): Json<SetVideoPlaybackBody>,
) -> Result<Json<SetVideoPlaybackResponse>, HttpError> {
    let db = db.get().await.clone();
    let Some(state) = body.playback else {
        sqlx::query!("DELETE FROM video_playback WHERE act_id = ?", body.act_id)
            .execute(&db)
            .await?;
        return Ok(Json(SetVideoPlaybackResponse {}));
    };
    if !(state.position >= 0.0 && state.position.is_finite()) {
        return Err(HttpError::BadRequestMessage(
            "Ungültige Position.".to_string(),
        ));
    }
    if !Features::current(&db).await?.hall_video {
        return Err(HttpError::BadRequestMessage(
            "Bei diesem Wettkampf laufen keine Videos in der Halle.".to_string(),
        ));
    }
    let mut tx = begin_write(&db).await?;
    sqlx::query!(
        r#"
        INSERT OR REPLACE INTO video_playback (id, act_id, started_at, paused_position)
        VALUES (
            1, ?1,
            CASE WHEN ?2 THEN strftime('%Y-%m-%d %H:%M:%f', 'now', printf('-%f seconds', ?3)) END,
            CASE WHEN ?2 THEN NULL ELSE ?3 END
        )
        "#,
        body.act_id,
        state.playing,
        state.position,
    )
    .execute(&mut *tx)
    .await?;
    // The view holds the rule: a running video act with a video on the server.
    let applies = sqlx::query_scalar!("SELECT COUNT(*) FROM view_video_playback")
        .fetch_one(&mut *tx)
        .await?;
    if applies == 0 {
        // Dropped without commit, so nothing changed.
        return Err(HttpError::BadRequestMessage(
            "Diese Videokür läuft nicht oder hat kein Video auf dem Server.".to_string(),
        ));
    }
    tx.commit().await?;

    if state.playing {
        if mark_music_started(&db, body.act_id, 0.0).await? {
            live.publish(Topic::Timeplan);
        }
        if let Err(e) = player_hub.cue_from_timeplan().await {
            warn!("Couldn't silence the player: {e}");
        }
    }
    Ok(Json(SetVideoPlaybackResponse {}))
}
