use std::sync::Arc;

use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use tracing::instrument;
use utoipa::ToSchema;

use crate::{
    competition::Competition,
    http_server::{
        ClientError, HttpError,
        extractor::auth::{Auth, Granted},
        routes::command::edit_video_qualification_settings::Scope,
    },
    photos::{Photos, PhotosLogin, PhotosSettings, TEST_TIMEOUT, login_settings},
    reloadable_sqlite::ReloadableSqlite,
    roles::permit,
};

/// `None` for an empty or blank text.
pub(super) fn filled(text: Option<String>) -> Option<String> {
    text.map(|text| text.trim().to_string())
        .filter(|text| !text.is_empty())
}

/// The photo source as the competition form has it: typed `photos`, without a
/// password that of `stored`, or a saved `login`.
pub(super) fn photo_form(
    photos: Option<PhotosSettings>,
    login: Option<PhotosLogin>,
    stored: Option<&PhotosSettings>,
) -> Result<(Option<PhotosSettings>, Option<PhotosLogin>), HttpError> {
    let photos = photos
        .map(|photos| {
            PhotosSettings {
                source: photos.source.trim().to_string(),
                user: filled(photos.user),
                password: photos.password.filter(|password| !password.is_empty()),
            }
            .keep_password(stored)
        })
        .filter(|photos| !photos.source.is_empty());
    let login = login
        .map(|login| {
            login
                .normalized()
                .ok_or_else(|| HttpError::BadRequestMessage("Der Ordner ist ungültig.".into()))
        })
        .transpose()?;
    if photos.is_some() && login.is_some() {
        return Err(HttpError::BadRequestMessage(
            "Entweder eine Adresse oder ein Nextcloud-Zugang.".into(),
        ));
    }
    Ok((photos, login))
}

/// The source of `login`, if `auth` may use its profile: the system's ones only
/// the system admin, or anyone allowed could browse the operator's account.
pub(in crate::http_server::routes) async fn usable_login(
    db: &mut sqlx::SqliteConnection,
    auth: &Auth,
    login: &PhotosLogin,
) -> Result<PhotosSettings, HttpError> {
    let missing = || HttpError::BadRequestMessage("Den Nextcloud-Zugang gibt es nicht.".into());
    let scope = sqlx::query_scalar!(
        r#"SELECT scope as "scope: Scope" FROM nextcloud_profiles WHERE id = ?"#,
        login.profile_id
    )
    .fetch_optional(&mut *db)
    .await?
    .ok_or_else(missing)?;
    scope.ensure_may_edit(auth)?;
    login_settings(db, login).await?.ok_or_else(missing)
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct TestPhotoSourceBody {
    /// A typed source, as `edit_competition` takes it.
    photos: Option<PhotosSettings>,
    /// Or a saved login.
    photos_login: Option<PhotosLogin>,
}

/// The outcome of a photo source test.
#[derive(Debug, Serialize, ToSchema)]
pub struct TestPhotoSourceResponse {
    /// The photos found, if the folder is reachable.
    photos: Option<usize>,
    /// The folder is too big to count them all in time.
    partial: bool,
    /// Why it isn't reachable: a fixed German text, never with a URL, token or
    /// password.
    error: Option<String>,
}

/// Tests the competition form's current, unsaved photo source. An empty
/// password uses the stored one if address and user are unchanged. A system
/// login needs the system admin. Admin.
#[utoipa::path(
    post,
    tags=["command", "competition"],
    path="/test_photo_source",
    request_body=TestPhotoSourceBody,
    responses(
        (status=200, content_type="application/json", body=TestPhotoSourceResponse),
        (status=400, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, photos, body))]
pub async fn test_photo_source(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(photos): Extension<Arc<Photos>>,
    auth: Granted<permit::ManageCompetition>,
    Json(body): Json<TestPhotoSourceBody>,
) -> Result<Json<TestPhotoSourceResponse>, HttpError> {
    let db = db.get().await.clone();
    let current = Competition::current(&db)
        .await?
        .ok_or(HttpError::NotFound)?;
    let settings = match photo_form(body.photos, body.photos_login, current.photos.as_ref())? {
        (Some(typed), _) => typed,
        (None, Some(login)) => usable_login(&mut *db.acquire().await?, &auth, &login).await?,
        (None, None) => {
            return Err(HttpError::BadRequestMessage(
                "Es ist keine Fotoquelle angegeben.".into(),
            ));
        }
    };
    Ok(Json(match photos.test(&settings, TEST_TIMEOUT).await {
        Ok(found) => TestPhotoSourceResponse {
            photos: Some(found.photos),
            partial: found.partial,
            error: None,
        },
        Err(error) => TestPhotoSourceResponse {
            photos: None,
            partial: false,
            error: Some(error.connection_message()),
        },
    }))
}
