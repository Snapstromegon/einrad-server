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
pub struct RenameDisplayResponse {}

#[derive(Debug, Deserialize, ToSchema)]
pub struct RenameDisplayBody {
    id: DisplayId,
    name: String,
}

/// Renames a paired display (#591).
#[utoipa::path(
    post,
    tags=["command", "display"],
    path="/rename_display",
    request_body=RenameDisplayBody,
    responses(
        (status=200, content_type="application/json", body=RenameDisplayResponse),
        (status=400, content_type="application/json", body=ClientError),
        (status=401, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db))]
#[axum::debug_handler]
pub async fn rename_display(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(live): Extension<LiveBus>,
    _: Granted<permit::ControlMusic>,
    Json(body): Json<RenameDisplayBody>,
) -> Result<Json<RenameDisplayResponse>, HttpError> {
    let db = db.get().await.clone();
    let name = body.name.trim();
    if name.is_empty() {
        return Err(HttpError::BadRequestMessage(
            "Der Bildschirm braucht einen Namen.".into(),
        ));
    }
    let renamed = sqlx::query!("UPDATE displays SET name = ? WHERE id = ?", name, body.id)
        .execute(&db)
        .await?;
    if renamed.rows_affected() == 0 {
        return Err(HttpError::NotFoundMessage(
            "Der Bildschirm existiert nicht mehr.".into(),
        ));
    }
    info!("Display {} renamed to {name}", body.id);
    live.publish(Topic::Displays);
    Ok(Json(RenameDisplayResponse {}))
}
