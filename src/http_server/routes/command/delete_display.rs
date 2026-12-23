use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use tracing::{info, instrument};
use utoipa::ToSchema;

use crate::{
    http_server::{ClientError, HttpError, extractor::auth::Granted},
    ids::DisplayId,
    live::{LiveBus, Topic},
    reloadable_sqlite::ReloadableSqlite,
    roles::permit,
};

#[derive(Debug, Serialize, ToSchema)]
pub struct DeleteDisplayResponse {}

#[derive(Debug, Deserialize, ToSchema)]
pub struct DeleteDisplayBody {
    id: DisplayId,
}

/// Deletes a display from the list (Löschen, #591). Its device cookie stops
/// working with the next poll, like after revoking it.
#[utoipa::path(
    post,
    tags=["command", "display"],
    path="/delete_display",
    request_body=DeleteDisplayBody,
    responses(
        (status=200, content_type="application/json", body=DeleteDisplayResponse),
        (status=401, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db))]
#[axum::debug_handler]
pub async fn delete_display(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(live): Extension<LiveBus>,
    _: Granted<permit::ControlMusic>,
    Json(body): Json<DeleteDisplayBody>,
) -> Result<Json<DeleteDisplayResponse>, HttpError> {
    let db = db.get().await.clone();
    let deleted = sqlx::query!("DELETE FROM displays WHERE id = ?", body.id)
        .execute(&db)
        .await?;
    if deleted.rows_affected() == 0 {
        return Err(HttpError::NotFoundMessage(
            "Der Bildschirm existiert nicht mehr.".into(),
        ));
    }
    info!("Display {} deleted", body.id);
    live.publish(Topic::Displays);
    Ok(Json(DeleteDisplayResponse {}))
}
