use std::sync::Arc;

use axum::{Extension, Json};
use tracing::instrument;

use crate::{
    http_server::{ClientError, extractor::auth::Granted},
    photos::{PhotoInfo, Photos},
    roles::permit,
};

/// The newest photos of the competition's photo source, newest first, at most
/// 50, to link as Kürfotos. Hidden photos and GIFs are left out. `url` with
/// `?thumbnail=true` is a small copy.
#[utoipa::path(
    get,
    tags=["query", "photos"],
    path="/list_photos",
    responses(
        (status=200, content_type="application/json", body=Vec<PhotoInfo>),
        (status=401, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(photos))]
pub async fn list_photos(
    _: Granted<permit::ManageActPhotos>,
    Extension(photos): Extension<Arc<Photos>>,
) -> Json<Vec<PhotoInfo>> {
    Json(photos.pickable())
}
