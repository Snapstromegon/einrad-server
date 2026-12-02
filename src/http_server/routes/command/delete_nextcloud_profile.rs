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
pub struct DeleteNextcloudProfileBody {
    id: Uuid,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DeleteNextcloudProfileResponse {}

/// Deletes a Nextcloud profile. Refused while a share root maps to it. Admin.
#[utoipa::path(
    post,
    tags=["command", "video-qualification"],
    path="/delete_nextcloud_profile",
    request_body=DeleteNextcloudProfileBody,
    responses(
        (status=200, content_type="application/json", body=DeleteNextcloudProfileResponse),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=409, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db))]
#[axum::debug_handler]
pub async fn delete_nextcloud_profile(
    Extension(db): Extension<ReloadableSqlite>,
    _: Granted<permit::ManageCompetition>,
    Json(body): Json<DeleteNextcloudProfileBody>,
) -> Result<Json<DeleteNextcloudProfileResponse>, HttpError> {
    let db = db.get().await.clone();
    let mut tx = begin_write(&db).await?;
    // The foreign key is the rule; this words its violation.
    let deleted = sqlx::query!("DELETE FROM nextcloud_profiles WHERE id = ?", body.id)
        .execute(&mut *tx)
        .await
        .map_err(|e| match &e {
            sqlx::Error::Database(db) if db.is_foreign_key_violation() => {
                HttpError::Conflict("Das Profil wird von einem Freigabe-Eintrag verwendet.".into())
            }
            _ => e.into(),
        })?;
    if deleted.rows_affected() == 0 {
        return Err(HttpError::NotFound);
    }
    tx.commit().await?;
    info!("Deleted Nextcloud profile {}", body.id);
    Ok(Json(DeleteNextcloudProfileResponse {}))
}
