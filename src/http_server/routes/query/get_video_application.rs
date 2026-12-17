use axum::{Extension, Json, extract::Query};
use serde::Deserialize;
use tracing::instrument;
use utoipa::IntoParams;

use crate::{
    groups::ensure_act_access,
    http_server::{ClientError, HttpError, extractor::auth::Auth},
    ids::ActId,
    reloadable_sqlite::ReloadableSqlite,
    video_applications::{VideoApplicationView, build_view},
};

#[derive(Debug, Deserialize, IntoParams)]
pub struct GetVideoApplicationQuery {
    act_id: ActId,
}

/// The video qualification of an act as its club sees it: the settings
/// it needs, the selected form and instructions, the act, and the application
/// with its status and history (only with club tracking). Clubs see only their
/// own acts; passwords are never returned.
#[utoipa::path(
    get,
    tags=["query", "video-qualification"],
    path="/get_video_application",
    params(GetVideoApplicationQuery),
    responses(
        (status=200, content_type="application/json", body=VideoApplicationView),
        (status=401, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db))]
pub async fn get_video_application(
    Extension(db): Extension<ReloadableSqlite>,
    auth: Auth,
    Query(query): Query<GetVideoApplicationQuery>,
) -> Result<Json<VideoApplicationView>, HttpError> {
    let db = db.get().await.clone();
    let mut conn = db.acquire().await?;
    ensure_act_access(&mut conn, &auth, query.act_id).await?;
    drop(conn);
    Ok(Json(
        build_view(&db, query.act_id, time::OffsetDateTime::now_utc()).await?,
    ))
}
