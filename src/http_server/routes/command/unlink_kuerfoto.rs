use crate::live::{LiveBus, Topic};
use std::sync::Arc;

use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use tracing::{info, instrument};
use utoipa::ToSchema;

use crate::{
    http_server::{ClientError, HttpError, HttpServerOptions, extractor::auth::Granted},
    ids::KuerfotoId,
    kuerfotos,
    reloadable_sqlite::{ReloadableSqlite, begin_write},
    roles::permit,
};

#[derive(Debug, Serialize, ToSchema)]
pub struct UnlinkKuerfotoResponse {}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UnlinkKuerfotoBody {
    id: KuerfotoId,
}

/// Unlinks a Kürfoto from its act: deletes its row and both files.
#[utoipa::path(
    post,
    tags=["command", "photos"],
    path="/unlink_kuerfoto",
    request_body=UnlinkKuerfotoBody,
    responses(
        (status=200, content_type="application/json", body=UnlinkKuerfotoResponse),
        (status=401, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, options, live))]
pub async fn unlink_kuerfoto(
    Extension(live): Extension<LiveBus>,
    Extension(db): Extension<ReloadableSqlite>,
    Extension(options): Extension<Arc<HttpServerOptions>>,
    auth: Granted<permit::ManageActPhotos>,
    Json(body): Json<UnlinkKuerfotoBody>,
) -> Result<Json<UnlinkKuerfotoResponse>, HttpError> {
    let db = db.get().await.clone();
    let mut transaction = begin_write(&db).await?;
    let (original_file, resized_file): (String, String) =
        sqlx::query_as("DELETE FROM kuerfotos WHERE id = ? RETURNING original_file, resized_file")
            .bind(body.id)
            .fetch_optional(&mut *transaction)
            .await?
            .ok_or(HttpError::NotFound)?;
    // The files only go once the row is gone for good.
    transaction.commit().await?;
    live.publish(Topic::Timeplan);
    // Now rather than at the next cleanup, which also retries a failure.
    kuerfotos::remove_files(&options.data_path, &original_file, &resized_file).await;
    info!("{} unlinked the Kürfoto {}", auth.name, body.id);
    Ok(Json(UnlinkKuerfotoResponse {}))
}
