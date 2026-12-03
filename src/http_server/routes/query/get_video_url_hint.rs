use axum::{Extension, Json, extract::Query};
use serde::{Deserialize, Serialize};
use tracing::instrument;
use utoipa::{IntoParams, ToSchema};

use crate::{
    http_server::{ClientError, HttpError, extractor::auth::Auth},
    reloadable_sqlite::ReloadableSqlite,
    video_applications::classify_url,
};

#[derive(Deserialize, IntoParams)]
pub struct GetVideoUrlHintQuery {
    url: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct VideoUrlHint {
    /// Whether the club frontend shows the optional share password field:
    /// only for a Nextcloud public share the event has no entry for. Which
    /// entry matches is never said (share tokens are secret).
    pub asks_for_password: bool,
}

/// Whether to ask for a share password for a video URL the club types.
#[utoipa::path(
    get,
    tags=["query", "video-qualification"],
    path="/get_video_url_hint",
    params(GetVideoUrlHintQuery),
    responses(
        (status=200, content_type="application/json", body=VideoUrlHint),
        (status=401, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
// The URL may carry a secret (a share link); keep it out of the span.
#[instrument(skip_all)]
pub async fn get_video_url_hint(
    Extension(db): Extension<ReloadableSqlite>,
    _auth: Auth,
    Query(query): Query<GetVideoUrlHintQuery>,
) -> Result<Json<VideoUrlHint>, HttpError> {
    let db = db.get().await.clone();
    let kind = classify_url(&mut *db.acquire().await?, &query.url).await?;
    Ok(Json(VideoUrlHint {
        asks_for_password: kind.asks_for_password(),
    }))
}
