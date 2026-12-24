//! The info board's photos as images: `/api/photos/newest` and
//! `/api/photos/random` redirect to `/api/photos/{id}`, which never changes.
//! All three are for paired displays and logged-in users only.

use std::sync::Arc;

use axum::{
    Extension,
    extract::{Path, Query},
    http::{
        StatusCode,
        header::{CACHE_CONTROL, CONTENT_TYPE, LOCATION},
    },
    response::{IntoResponse, Response},
};
use tracing::warn;

use crate::{
    http_server::extractor::display::InfoBoardViewer,
    photos::{PhotoInfo, Photos},
};

fn redirect(photo: Option<PhotoInfo>) -> Response {
    match photo {
        Some(photo) => (
            StatusCode::FOUND,
            [(LOCATION, photo.url), (CACHE_CONTROL, "no-store".into())],
        )
            .into_response(),
        None => (StatusCode::NOT_FOUND, [(CACHE_CONTROL, "no-store")]).into_response(),
    }
}

/// The newest photo (after an act).
pub async fn newest(_: InfoBoardViewer, Extension(photos): Extension<Arc<Photos>>) -> Response {
    redirect(photos.newest())
}

/// One of the recent photos (in breaks).
pub async fn random(_: InfoBoardViewer, Extension(photos): Extension<Arc<Photos>>) -> Response {
    let recent = photos.recent();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as usize)
        .unwrap_or_default();
    redirect((!recent.is_empty()).then(|| recent[nanos % recent.len()].clone()))
}

#[derive(Debug, serde::Deserialize)]
pub struct ImageQuery {
    /// A small copy, for grids.
    #[serde(default)]
    thumbnail: bool,
}

pub async fn image(
    _: InfoBoardViewer,
    Extension(photos): Extension<Arc<Photos>>,
    Path(id): Path<String>,
    Query(query): Query<ImageQuery>,
) -> Response {
    let image = if query.thumbnail {
        photos.thumbnail(&id).await
    } else {
        photos.image(&id).await
    };
    match image {
        Ok(Some(image)) => (
            [
                (CONTENT_TYPE, image.content_type),
                // The id changes with the file.
                (CACHE_CONTROL, "public, max-age=31536000, immutable".into()),
            ],
            image.bytes,
        )
            .into_response(),
        Ok(None) => StatusCode::NOT_FOUND.into_response(),
        Err(e) => {
            warn!("Couldn't load photo {id}: {e}");
            StatusCode::BAD_GATEWAY.into_response()
        }
    }
}
