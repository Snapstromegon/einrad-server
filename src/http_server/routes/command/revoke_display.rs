use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use tracing::{info, instrument};
use utoipa::ToSchema;

use crate::{
    displays,
    http_server::{ClientError, HttpError, extractor::auth::Granted},
    ids::DisplayId,
    live::{LiveBus, Topic},
    reloadable_sqlite::ReloadableSqlite,
    roles::permit,
};

#[derive(Debug, Serialize, ToSchema)]
pub struct RevokeDisplayResponse {}

#[derive(Debug, Deserialize, ToSchema)]
pub struct RevokeDisplayBody {
    id: DisplayId,
}

/// Unpairs a display (Entkoppeln, #591): its next poll shows the pairing
/// screen again. A display that is already revoked stays so.
#[utoipa::path(
    post,
    tags=["command", "display"],
    path="/revoke_display",
    request_body=RevokeDisplayBody,
    responses(
        (status=200, content_type="application/json", body=RevokeDisplayResponse),
        (status=401, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db))]
#[axum::debug_handler]
pub async fn revoke_display(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(live): Extension<LiveBus>,
    _: Granted<permit::ControlMusic>,
    Json(body): Json<RevokeDisplayBody>,
) -> Result<Json<RevokeDisplayResponse>, HttpError> {
    let db = db.get().await.clone();
    let now = displays::now();
    let found = sqlx::query!(
        "UPDATE displays SET revoked_at = coalesce(revoked_at, ?) WHERE id = ?",
        now,
        body.id,
    )
    .execute(&db)
    .await?;
    if found.rows_affected() == 0 {
        return Err(HttpError::NotFoundMessage(
            "Der Bildschirm existiert nicht mehr.".into(),
        ));
    }
    info!("Display {} revoked", body.id);
    live.publish(Topic::Displays);
    Ok(Json(RevokeDisplayResponse {}))
}
