use std::sync::Arc;

use crate::{
    http_server::{ClientError, HttpError, HttpServerOptions, extractor::auth::Granted},
    normalize,
    reloadable_sqlite::ReloadableSqlite,
    roles::permit,
};
use axum::{Extension, Json};
use serde::Serialize;
use tracing::{info, instrument};
use utoipa::ToSchema;

#[derive(Debug, Serialize, ToSchema)]
pub struct RenormalizeAllSongsResponse {
    pub queued_count: usize,
}

/// Re-normalize all songs whose uploaded original is available.
#[utoipa::path(
    post,
    tags=["command", "admin"],
    path="/renormalize_all_songs",
    responses(
        (status=200, content_type="application/json", body=RenormalizeAllSongsResponse),
        (status=401, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, options))]
pub async fn renormalize_all_songs(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(options): Extension<Arc<HttpServerOptions>>,
    auth: Granted<permit::ManageBackups>,
) -> Result<Json<RenormalizeAllSongsResponse>, HttpError> {
    let queued_count = normalize::queue_all_replacements(&db, &options.data_path).await?;
    info!(
        "{} queued re-normalization for {queued_count} song(s)",
        auth.name
    );
    Ok(Json(RenormalizeAllSongsResponse { queued_count }))
}
