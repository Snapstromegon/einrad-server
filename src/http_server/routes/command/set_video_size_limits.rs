use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use tracing::{info, instrument};
use utoipa::ToSchema;

use crate::{
    http_server::{ClientError, HttpError, extractor::auth::Granted},
    reloadable_sqlite::ReloadableSqlite,
    roles::permit,
};

#[derive(Debug, Deserialize, ToSchema)]
pub struct SetVideoSizeLimitsBody {
    /// The largest video in GiB; `None` is the built-in default.
    max_video_gib: Option<i64>,
    /// The total storage of all downloaded videos in GiB; `None` is no cap.
    storage_cap_gib: Option<i64>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SetVideoSizeLimitsResponse {}

/// Sets the size limits of the video downloads: the largest single video and
/// the total of all downloaded videos, both in GiB and both positive. The
/// worker reads them for every download, so no restart is needed.
/// Systemadmin only.
#[utoipa::path(
    post,
    tags=["command", "admin"],
    path="/set_video_size_limits",
    request_body=SetVideoSizeLimitsBody,
    responses(
        (status=200, content_type="application/json", body=SetVideoSizeLimitsResponse),
        (status=400, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db))]
pub async fn set_video_size_limits(
    Extension(db): Extension<ReloadableSqlite>,
    _: Granted<permit::ManageSystem>,
    Json(body): Json<SetVideoSizeLimitsBody>,
) -> Result<Json<SetVideoSizeLimitsResponse>, HttpError> {
    if [body.max_video_gib, body.storage_cap_gib]
        .into_iter()
        .flatten()
        .any(|gib| gib <= 0)
    {
        return Err(HttpError::BadRequestMessage(
            "Die Grenzen müssen größer als 0 sein.".into(),
        ));
    }
    let db = db.get().await.clone();
    sqlx::query!(
        "UPDATE system_settings SET video_max_size_gib = ?, video_storage_cap_gib = ? WHERE id = 1",
        body.max_video_gib,
        body.storage_cap_gib
    )
    .execute(&db)
    .await?;
    info!("Video size limits are now {body:?}");
    Ok(Json(SetVideoSizeLimitsResponse {}))
}
