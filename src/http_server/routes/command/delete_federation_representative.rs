use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use tracing::{info, instrument};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    http_server::{ClientError, HttpError, extractor::auth::Granted},
    reloadable_sqlite::{ReloadableSqlite, begin_write},
    roles::permit,
};

#[derive(Debug, Deserialize, ToSchema)]
pub struct DeleteFederationRepresentativeBody {
    id: Uuid,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DeleteFederationRepresentativeResponse {}

/// Deletes a federation representative and takes them out of every group.
/// System.
#[utoipa::path(
    post,
    tags=["command", "video-qualification"],
    path="/delete_federation_representative",
    request_body=DeleteFederationRepresentativeBody,
    responses(
        (status=200, content_type="application/json", body=DeleteFederationRepresentativeResponse),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db))]
#[axum::debug_handler]
pub async fn delete_federation_representative(
    Extension(db): Extension<ReloadableSqlite>,
    _: Granted<permit::ManageSystem>,
    Json(body): Json<DeleteFederationRepresentativeBody>,
) -> Result<Json<DeleteFederationRepresentativeResponse>, HttpError> {
    let db = db.get().await.clone();
    let mut tx = begin_write(&db).await?;
    // The memberships go with the person (ON DELETE CASCADE).
    let deleted = sqlx::query!(
        "DELETE FROM federation_representatives WHERE id = ?",
        body.id
    )
    .execute(&mut *tx)
    .await?;
    if deleted.rows_affected() == 0 {
        return Err(HttpError::NotFound);
    }
    tx.commit().await?;
    info!("Deleted federation representative {}", body.id);
    Ok(Json(DeleteFederationRepresentativeResponse {}))
}
