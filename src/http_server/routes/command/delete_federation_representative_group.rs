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
pub struct DeleteFederationRepresentativeGroupBody {
    id: Uuid,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DeleteFederationRepresentativeGroupResponse {}

/// Deletes a group of federation representatives with its members. Refused
/// while the video qualification uses it. System.
#[utoipa::path(
    post,
    tags=["command", "video-qualification"],
    path="/delete_federation_representative_group",
    request_body=DeleteFederationRepresentativeGroupBody,
    responses(
        (status=200, content_type="application/json", body=DeleteFederationRepresentativeGroupResponse),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=409, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db))]
#[axum::debug_handler]
pub async fn delete_federation_representative_group(
    Extension(db): Extension<ReloadableSqlite>,
    _: Granted<permit::ManageSystem>,
    Json(body): Json<DeleteFederationRepresentativeGroupBody>,
) -> Result<Json<DeleteFederationRepresentativeGroupResponse>, HttpError> {
    let db = db.get().await.clone();
    let mut tx = begin_write(&db).await?;
    // The foreign key is the rule; this words its violation.
    let deleted = sqlx::query!(
        "DELETE FROM federation_representative_groups WHERE id = ?",
        body.id
    )
    .execute(&mut *tx)
    .await
    .map_err(|e| match &e {
        sqlx::Error::Database(db) if db.is_foreign_key_violation() => HttpError::Conflict(
            "Die Videoqualifikation verwendet diese Gruppe; entferne sie dort zuerst.".into(),
        ),
        _ => e.into(),
    })?;
    if deleted.rows_affected() == 0 {
        return Err(HttpError::NotFound);
    }
    tx.commit().await?;
    info!("Deleted federation representative group {}", body.id);
    Ok(Json(DeleteFederationRepresentativeGroupResponse {}))
}
