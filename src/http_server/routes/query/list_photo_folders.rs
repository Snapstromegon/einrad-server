use std::sync::Arc;

use axum::{Extension, Json};
use tracing::instrument;

use crate::{
    http_server::{ClientError, extractor::auth::Granted},
    photos::{PhotoFolders, Photos},
    roles::permit,
};

/// The folders of the competition's photo source, to narrow `list_photos`
/// down, each with its count of photos to link.
#[utoipa::path(
    get,
    tags=["query", "photos"],
    path="/list_photo_folders",
    responses(
        (status=200, content_type="application/json", body=PhotoFolders),
        (status=401, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(photos))]
pub async fn list_photo_folders(
    _: Granted<permit::ManageActPhotos>,
    Extension(photos): Extension<Arc<Photos>>,
) -> Json<PhotoFolders> {
    Json(photos.folders())
}
