use std::sync::Arc;

use axum::{
    Extension,
    extract::Query,
    http::header,
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use tracing::instrument;
use utoipa::IntoParams;

use crate::{
    http_server::{
        ClientError, HttpError, HttpServerOptions, extractor::auth::Auth,
        routes::query::get_song::SongBytes,
    },
    ids::KuerfotoId,
    kuerfotos,
    reloadable_sqlite::ReloadableSqlite,
    roles::Permission,
};

#[derive(Debug, Deserialize, IntoParams)]
pub struct GetKuerfotoImageQuery {
    id: KuerfotoId,
    /// A small copy, for grids.
    #[serde(default)]
    thumbnail: bool,
}

/// The resized copy of a Kürfoto, without metadata, for an `<img>` element.
/// Needs the permission to see the unpublished startlist or to control the
/// music. A missing copy is rebuilt from the original.
#[utoipa::path(
    get,
    tags=["query", "photos"],
    path="/get_kuerfoto_image",
    params(GetKuerfotoImageQuery),
    responses(
        (status=200, content((SongBytes = "image/jpeg"), (SongBytes = "image/png"), (SongBytes = "image/webp"))),
        (status=401, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, options))]
pub async fn get_kuerfoto_image(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(options): Extension<Arc<HttpServerOptions>>,
    auth: Auth,
    Query(query): Query<GetKuerfotoImageQuery>,
) -> Result<Response, HttpError> {
    if !(auth.can(Permission::ViewUnpublishedStartlist) || auth.can(Permission::ControlMusic)) {
        return Err(HttpError::ForbiddenMessage(
            "Dafür fehlt die Berechtigung.".to_owned(),
        ));
    }
    let db = db.get().await.clone();
    let (original_file, resized_file): (String, String) =
        sqlx::query_as("SELECT original_file, resized_file FROM kuerfotos WHERE id = ?")
            .bind(query.id)
            .fetch_optional(&db)
            .await?
            .ok_or(HttpError::NotFound)?;
    let mut bytes = kuerfotos::resized(&options.data_path, &original_file, &resized_file)
        .await
        .ok_or(HttpError::NotFound)?;
    if query.thumbnail {
        bytes = kuerfotos::thumbnail(bytes)
            .await
            .map_err(|_| HttpError::InternalServerError)?;
    }
    let content_type = image::guess_format(&bytes)
        .map_err(|_| HttpError::NotFound)?
        .to_mime_type();
    Ok((
        [
            (header::CONTENT_TYPE, content_type),
            // Checked anew each time: access can be taken away.
            (header::CACHE_CONTROL, "private, no-cache"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        bytes,
    )
        .into_response())
}
