use axum::{Extension, Json};
use serde::Serialize;
use tracing::instrument;
use utoipa::ToSchema;

use crate::{
    competition::Features,
    http_server::{ClientError, HttpError, extractor::display::InfoBoardViewer},
    ids::ActId,
    reloadable_sqlite::ReloadableSqlite,
};

#[derive(Debug, Serialize, ToSchema)]
pub struct VideoPlayback {
    act_id: ActId,
    /// Seconds into the video, now.
    position: f64,
    /// Plays, else it is paused.
    playing: bool,
    /// Changes with the video, e.g. when the organizer replaces the upload.
    version: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct GetVideoPlaybackResponse {
    /// `null` while no video plays, or if the competition plays none.
    playback: Option<VideoPlayback>,
}

/// The video the hall shows now, for the info boards.
#[utoipa::path(
    get,
    tags=["query", "player"],
    path="/get_video_playback",
    responses(
        (status=200, content_type="application/json", body=GetVideoPlaybackResponse),
        (status=401, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip_all)]
pub async fn get_video_playback(
    Extension(db): Extension<ReloadableSqlite>,
    _: InfoBoardViewer,
) -> Result<Json<GetVideoPlaybackResponse>, HttpError> {
    let db = db.get().await.clone();
    if !Features::current(&db).await?.hall_video {
        return Ok(Json(GetVideoPlaybackResponse { playback: None }));
    }
    let playback = sqlx::query!(
        r#"
        SELECT
            act_id as "act_id!: ActId",
            position as "position!: f64",
            playing as "playing!: bool",
            version as "version!: String"
        FROM view_video_playback
        "#
    )
    .fetch_optional(&db)
    .await?
    .map(|row| VideoPlayback {
        act_id: row.act_id,
        position: row.position,
        playing: row.playing,
        version: row.version,
    });
    Ok(Json(GetVideoPlaybackResponse { playback }))
}
