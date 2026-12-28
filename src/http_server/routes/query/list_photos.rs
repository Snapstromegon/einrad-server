use std::sync::Arc;

use axum::{Extension, Json};
use axum_extra::extract::Query;
use serde::Deserialize;
use tracing::instrument;
use utoipa::IntoParams;

use crate::{
    http_server::{ClientError, HttpError, extractor::auth::Granted},
    photos::{Cursor, PhotoPage, Photos},
    roles::permit,
};

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ListPhotosQuery {
    /// Only photos in one of these folders (`list_photo_folders`) or below;
    /// without any, all of them.
    #[serde(default)]
    folder: Vec<String>,
    /// The `next` of the page before.
    after: Option<String>,
}

/// The photos of the competition's photo source to link as Kürfotos, newest
/// first, in pages of 100. Hidden photos and GIFs are left out. `url` with
/// `?thumbnail=true` is a small copy.
#[utoipa::path(
    get,
    tags=["query", "photos"],
    path="/list_photos",
    params(ListPhotosQuery),
    responses(
        (status=200, content_type="application/json", body=PhotoPage),
        (status=400, content_type="application/json", body=ClientError),
        (status=401, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(photos))]
pub async fn list_photos(
    _: Granted<permit::ManageActPhotos>,
    Extension(photos): Extension<Arc<Photos>>,
    Query(query): Query<ListPhotosQuery>,
) -> Result<Json<PhotoPage>, HttpError> {
    let after = query
        .after
        .map(|after| after.parse::<Cursor>())
        .transpose()
        .map_err(|()| HttpError::BadRequestMessage("Ungültige Seite".to_owned()))?;
    Ok(Json(photos.page(&query.folder, after.as_ref())))
}
