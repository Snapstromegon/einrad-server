use std::sync::Arc;

use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use tracing::{info, instrument, warn};
use utoipa::ToSchema;

use crate::{
    http_server::{ClientError, HttpError, HttpServerOptions, extractor::auth::Granted},
    ids::ActId,
    reloadable_sqlite::ReloadableSqlite,
    roles::permit,
    video_uploads::remove_trashed_files,
};

#[derive(Debug, Deserialize, ToSchema)]
pub struct DeleteActVideoUploadBody {
    act_id: ActId,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DeleteActVideoUploadResponse {}

/// Deletes an act's uploaded video; a downloaded copy counts again. Also for
/// an act that is live by now. Idempotent. Organizer.
#[utoipa::path(
    post,
    tags=["command", "video-qualification"],
    path="/delete_act_video_upload",
    request_body=DeleteActVideoUploadBody,
    responses(
        (status=200, content_type="application/json", body=DeleteActVideoUploadResponse),
        (status=401, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, options, _granted))]
pub async fn delete_act_video_upload(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(options): Extension<Arc<HttpServerOptions>>,
    _granted: Granted<permit::ManageCompetition>,
    Json(body): Json<DeleteActVideoUploadBody>,
) -> Result<Json<DeleteActVideoUploadResponse>, HttpError> {
    let db = db.get().await.clone();
    let deleted = sqlx::query("DELETE FROM act_video_uploads WHERE act_id = ?")
        .bind(body.act_id)
        .execute(&db)
        .await?
        .rows_affected();
    if deleted > 0 {
        info!("Deleted the uploaded video of act {}", body.act_id);
        if let Err(e) = remove_trashed_files(&db, &options.data_path).await {
            warn!("Cannot remove the deleted video yet: {e}");
        }
    }
    Ok(Json(DeleteActVideoUploadResponse {}))
}
