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
pub struct SetFfmpegMaxJobsBody {
    /// How many ffmpeg jobs run at once; `None` is the built-in default.
    max_jobs: Option<i64>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SetFfmpegMaxJobsResponse {}

/// Sets how many ffmpeg jobs run at once. Read before every job, so no
/// restart is needed: running jobs go on, and a higher limit counts as soon
/// as the next one ends. Systemadmin only.
#[utoipa::path(
    post,
    tags=["command", "admin"],
    path="/set_ffmpeg_max_jobs",
    request_body=SetFfmpegMaxJobsBody,
    responses(
        (status=200, content_type="application/json", body=SetFfmpegMaxJobsResponse),
        (status=400, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db))]
pub async fn set_ffmpeg_max_jobs(
    Extension(db): Extension<ReloadableSqlite>,
    _: Granted<permit::ManageSystem>,
    Json(body): Json<SetFfmpegMaxJobsBody>,
) -> Result<Json<SetFfmpegMaxJobsResponse>, HttpError> {
    if body.max_jobs.is_some_and(|jobs| jobs <= 0) {
        return Err(HttpError::BadRequestMessage(
            "Die Anzahl muss größer als 0 sein.".into(),
        ));
    }
    let db = db.get().await.clone();
    sqlx::query!(
        "UPDATE system_settings SET ffmpeg_max_jobs = ? WHERE id = 1",
        body.max_jobs
    )
    .execute(&db)
    .await?;
    info!("The ffmpeg limit is now {body:?}");
    Ok(Json(SetFfmpegMaxJobsResponse {}))
}
