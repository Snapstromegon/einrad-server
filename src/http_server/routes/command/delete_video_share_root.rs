use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use tracing::{info, instrument};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    http_server::{ClientError, HttpError, extractor::auth::Granted},
    reloadable_sqlite::ReloadableSqlite,
    roles::permit,
};

#[derive(Debug, Deserialize, ToSchema)]
pub struct DeleteVideoShareRootBody {
    id: Uuid,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DeleteVideoShareRootResponse {}

/// Deletes a public share root entry. Admin.
#[utoipa::path(
    post,
    tags=["command", "video-qualification"],
    path="/delete_video_share_root",
    request_body=DeleteVideoShareRootBody,
    responses(
        (status=200, content_type="application/json", body=DeleteVideoShareRootResponse),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db))]
#[axum::debug_handler]
pub async fn delete_video_share_root(
    Extension(db): Extension<ReloadableSqlite>,
    _: Granted<permit::ManageCompetition>,
    Json(body): Json<DeleteVideoShareRootBody>,
) -> Result<Json<DeleteVideoShareRootResponse>, HttpError> {
    let db = db.get().await.clone();
    let deleted = sqlx::query!("DELETE FROM video_share_roots WHERE id = ?", body.id)
        .execute(&db)
        .await?;
    if deleted.rows_affected() == 0 {
        return Err(HttpError::NotFound);
    }
    info!("Deleted video share root {}", body.id);
    Ok(Json(DeleteVideoShareRootResponse {}))
}
