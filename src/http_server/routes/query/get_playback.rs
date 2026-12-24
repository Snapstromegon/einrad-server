use std::sync::Arc;

use axum::{Extension, Json};
use tracing::instrument;

use crate::{
    http_server::{ClientError, extractor::auth::Granted},
    player::{Playback, PlayerHub},
    roles::permit,
};

/// What plays now: the song on the active player, or in the music control's
/// own browser, with its act and position. The volume is `null` for viewers
/// who don't control the music.
#[utoipa::path(
    get,
    tags=["query", "player"],
    path="/get_playback",
    responses(
        (status=200, content_type="application/json", body=Playback),
        (status=401, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(hub, viewer))]
pub async fn get_playback(
    viewer: Granted<permit::ViewPlayback>,
    Extension(hub): Extension<Arc<PlayerHub>>,
) -> Json<Playback> {
    Json(hub.playback().seen_by(&viewer))
}
