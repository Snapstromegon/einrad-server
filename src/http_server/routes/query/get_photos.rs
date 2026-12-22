use std::sync::Arc;

use axum::{Extension, Json};
use serde::Serialize;
use tracing::instrument;
use utoipa::ToSchema;

use crate::{
    http_server::extractor::{auth::Granted, display::InfoBoardViewer},
    photos::{PhotoInfo, Photos},
    roles::permit,
};

#[derive(Debug, Serialize, ToSchema)]
pub struct PhotosOverview {
    /// Whether the competition has a valid photo source
    /// (`[competition.photos]`).
    pub configured: bool,
    /// The newest photo that isn't hidden: the info board shows it after an
    /// act.
    pub newest: Option<PhotoInfo>,
    /// How many recent photos breaks choose from.
    pub recent: usize,
    /// For who manages act photos: why the source couldn't be listed last time.
    pub error: Option<String>,
}

/// The info board's photos: the newest one and how many there are. For paired
/// displays and logged-in users only.
#[utoipa::path(
    get,
    tags=["query", "photos"],
    path="/get_photos",
    responses(
        (status=200, content_type="application/json", body=PhotosOverview),
        (status=401, content_type="text/plain", body=String),
    ),
)]
#[instrument(skip(photos))]
pub async fn get_photos(
    _: InfoBoardViewer,
    Extension(photos): Extension<Arc<Photos>>,
    manager: Option<Granted<permit::ManageActPhotos>>,
) -> Json<PhotosOverview> {
    Json(PhotosOverview {
        configured: photos.configured(),
        newest: photos.newest(),
        recent: photos.recent().len(),
        error: photos.error().filter(|_| manager.is_some()),
    })
}
