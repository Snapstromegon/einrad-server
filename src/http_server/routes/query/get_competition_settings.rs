use std::sync::Arc;

use axum::{Extension, Json};
use serde::Serialize;
use tracing::instrument;
use utoipa::ToSchema;

use crate::{
    competition::{Competition, Features, ResolvedFeatures},
    http_server::{ClientError, HttpError, HttpServerOptions, extractor::auth::Granted},
    photos::{PhotosLogin, PhotosSettings},
    reloadable_sqlite::ReloadableSqlite,
    roles::permit,
};

#[derive(Debug, Serialize, ToSchema)]
pub struct CompetitionSettings {
    pub competition: Competition,
    /// The typed photo source, without its password.
    pub photos: Option<PhotosSettings>,
    /// Whether a password is stored for `photos`.
    pub photos_password_set: bool,
    /// Or the saved login the photos come from.
    pub photos_login: Option<PhotosLogin>,
    /// What the features the competition leaves unset are: the build
    /// default.
    pub feature_defaults: ResolvedFeatures,
    /// The id in the competition file the server started with, if it
    /// differs from the competition's: that file is ignored.
    pub file_id_mismatch: Option<String>,
}

/// The competition's settings to edit; the photo password is write-only. Admin.
#[utoipa::path(
    get,
    tags=["query", "competition"],
    path="/get_competition_settings",
    responses(
        (status=200, content_type="application/json", body=CompetitionSettings),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, http_options))]
pub async fn get_competition_settings(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(http_options): Extension<Arc<HttpServerOptions>>,
    _: Granted<permit::ManageCompetition>,
) -> Result<Json<CompetitionSettings>, HttpError> {
    let db = db.get().await.clone();
    let mut competition = Competition::current(&db)
        .await?
        .ok_or(HttpError::NotFound)?;
    let mut photos = competition.photos.take();
    let password = photos.as_mut().and_then(|photos| photos.password.take());
    // An older source may hold one in its URL; the user stays, so saving it
    // again says where both belong.
    if let Some(photos) = &mut photos
        && let Ok(mut url) = url::Url::parse(&photos.source)
        && url.password().is_some()
        && url.set_password(None).is_ok()
    {
        photos.source = url.into();
    }
    Ok(Json(CompetitionSettings {
        photos_password_set: password.is_some(),
        photos,
        photos_login: competition.photos_login.take(),
        feature_defaults: Features::default().resolve(),
        file_id_mismatch: http_options
            .competition_file_id
            .clone()
            .filter(|id| *id != competition.id),
        competition,
    }))
}
