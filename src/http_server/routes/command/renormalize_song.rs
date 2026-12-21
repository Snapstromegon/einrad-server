use std::sync::Arc;

use crate::{
    http_server::{ClientError, HttpError, HttpServerOptions, extractor::auth::Granted},
    ids::ActId,
    normalize,
    reloadable_sqlite::ReloadableSqlite,
    roles::permit,
};
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use tracing::{info, instrument};
use utoipa::ToSchema;

#[derive(Debug, Serialize, ToSchema)]
pub struct RenormalizeSongResponse {}

#[derive(Debug, Deserialize, ToSchema)]
pub struct RenormalizeSongBody {
    act_id: ActId,
}

/// Re-normalize an act's uploaded song.
#[utoipa::path(
    post,
    tags=["command", "admin"],
    path="/renormalize_song",
    request_body=RenormalizeSongBody,
    responses(
        (status=200, content_type="application/json", body=RenormalizeSongResponse),
        (status=401, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, options))]
pub async fn renormalize_song(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(options): Extension<Arc<HttpServerOptions>>,
    auth: Granted<permit::CheckSongs>,
    Json(body): Json<RenormalizeSongBody>,
) -> Result<Json<RenormalizeSongResponse>, HttpError> {
    if !normalize::queue_replacement(&db, &options.data_path, body.act_id).await? {
        return Err(HttpError::NotFound);
    }
    info!(
        "{} queued re-normalization for act {}",
        auth.name, body.act_id
    );
    Ok(Json(RenormalizeSongResponse {}))
}
