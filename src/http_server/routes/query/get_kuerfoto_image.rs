use std::{path::Path, sync::Arc, time::UNIX_EPOCH};

use axum::{
    Extension,
    extract::Query,
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use tracing::instrument;
use utoipa::IntoParams;

use crate::{
    awards,
    http_server::{
        ClientError, HttpError, HttpServerOptions,
        extractor::{
            auth::{self, Auth},
            display::InfoBoardViewer,
        },
        routes::{etag::if_none_match, query::get_song::SongBytes},
    },
    ids::{ActId, KuerfotoId},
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
/// music; without it, the info board (a paired display or any login) gets the
/// photos of the act it shows right now. A missing copy is rebuilt from the
/// original.
#[utoipa::path(
    get,
    tags=["query", "photos"],
    path="/get_kuerfoto_image",
    params(GetKuerfotoImageQuery),
    responses(
        (status=200, content((SongBytes = "image/jpeg"), (SongBytes = "image/png"), (SongBytes = "image/webp"))),
        (status=304, description="The copy named in `If-None-Match` is still the current one"),
        (status=401, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, options, auth, viewer, headers))]
pub async fn get_kuerfoto_image(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(options): Extension<Arc<HttpServerOptions>>,
    // Both: a browser that is also a paired display keeps its user's rights.
    auth: Result<Auth, auth::Error>,
    viewer: Result<InfoBoardViewer, auth::Error>,
    headers: HeaderMap,
    Query(query): Query<GetKuerfotoImageQuery>,
) -> Result<Response, HttpError> {
    let permitted = auth.is_ok_and(|auth| {
        auth.can(Permission::ViewUnpublishedStartlist) || auth.can(Permission::ControlMusic)
    });
    if !permitted && let Err(e) = viewer {
        return Ok(e.into_response());
    }
    let db = db.get().await.clone();
    let row: Option<(ActId, String, String)> =
        sqlx::query_as("SELECT act_id, original_file, resized_file FROM kuerfotos WHERE id = ?")
            .bind(query.id)
            .fetch_optional(&db)
            .await?;
    if !permitted {
        // Of the shown act only, and only if the event shows photos.
        let step = awards::screen(&mut *db.acquire().await?).await?;
        let shown = sqlx::query(
            "SELECT 1 FROM award_queue_entries
            WHERE id = ? AND act_id = ? AND (SELECT award_show_photos FROM competition LIMIT 1)",
        )
        .bind(step.and_then(|step| step.entry_id))
        .bind(row.as_ref().map(|row| row.0))
        .fetch_optional(&db)
        .await?;
        if shown.is_none() {
            return Err(HttpError::ForbiddenMessage(
                "Dafür fehlt die Berechtigung.".to_owned(),
            ));
        }
    }
    let (_, original_file, resized_file) = row.ok_or(HttpError::NotFound)?;
    // Checked anew each time: access can be taken away.
    let cache_control = (header::CACHE_CONTROL, "private, no-cache");
    // Taken before the bytes are read: a retry in between then costs one more
    // download rather than keeping the old photo under the new tag.
    let etag = etag(
        &kuerfotos::resized_path(&options.data_path, &resized_file),
        query.thumbnail,
    )
    .await;
    if let Some(etag) = &etag
        && if_none_match(&headers, etag) == Some(true)
    {
        return Ok((
            StatusCode::NOT_MODIFIED,
            [(header::ETAG, etag.as_str()), cache_control],
        )
            .into_response());
    }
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
    let mut response = (
        [
            (header::CONTENT_TYPE, content_type),
            cache_control,
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        bytes,
    )
        .into_response();
    if let Some(etag) = etag.and_then(|etag| etag.parse().ok()) {
        response.headers_mut().insert(header::ETAG, etag);
    }
    Ok(response)
}

/// Tags the served copy by its time and size; `None` while it has to be
/// rebuilt.
async fn etag(path: &Path, thumbnail: bool) -> Option<String> {
    let file = tokio::fs::metadata(path).await.ok()?;
    let modified = file.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    let size = if thumbnail { "-t" } else { "" };
    Some(format!(
        "\"{:x}-{:x}{size}\"",
        modified.as_nanos(),
        file.len()
    ))
}
