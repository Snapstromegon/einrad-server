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
    photos::{
        Password, PasswordMoved, Photos, PhotosLogin, PhotosSettings, TEST_TIMEOUT, USERINFO,
        has_userinfo, login_settings,
    },
    reloadable_sqlite::ReloadableSqlite,
    roles::permit,
};

pub(super) struct PhotoForm {
    pub photos: Option<PhotosSettings>,
    pub login: Option<PhotosLogin>,
    pub warning: Option<&'static str>,
}

/// `None` for an empty or blank text.
pub(super) fn filled(text: Option<String>) -> Option<String> {
    text.map(|text| text.trim().to_string())
        .filter(|text| !text.is_empty())
}

/// The photo source as the competition form has it: typed `photos`, without a
/// password that of `stored` (see [`PhotosSettings::keep_password`]), or a
/// saved `login`. With a warning if a share link now has no password.
pub(super) fn photo_form(
    photos: Option<PhotosSettings>,
    login: Option<PhotosLogin>,
    stored: Option<&PhotosSettings>,
) -> Result<PhotoForm, HttpError> {
    let mut warning = None;
    let photos = photos
        .map(|photos| PhotosSettings {
            source: photos.source.trim().to_string(),
            user: filled(photos.user),
            password: photos.password.filter(|password| !password.is_empty()),
        })
        .filter(|photos| !photos.source.is_empty())
        .map(|photos| {
            if has_userinfo(&photos.source) {
                return Err(HttpError::BadRequestMessage(USERINFO.into()));
            }
            match photos.keep_password(stored) {
                Ok(Password::Settled(photos)) => Ok(photos),
                Ok(Password::NoneForShare(photos)) => {
                    warning = Some(
                        "Für den neuen Freigabe-Link ist kein Passwort gespeichert. Hat die \
                         Freigabe eines, bitte eintragen.",
                    );
                    Ok(photos)
                }
                Err(PasswordMoved) => Err(HttpError::BadRequestMessage(
                    "Bei anderem Server oder Benutzer braucht es das Passwort erneut.".into(),
                )),
            }
        })
        .transpose()?;
    let login = login
        .map(|login| {
            login
                .normalized()
                .ok_or_else(|| HttpError::BadRequestMessage("Der Ordner ist ungültig.".into()))
        })
        .transpose()?;
    if photos.is_some() && login.is_some() {
        return Err(HttpError::BadRequestMessage(
            "Entweder eine Adresse oder ein Nextcloud-Profil.".into(),
        ));
    }
    Ok(PhotoForm {
        photos,
        login,
        warning,
    })
}

/// The source of `login`, if `auth` may use its profile: the system's ones only
/// the system admin, or anyone allowed could browse the operator's account.
pub(in crate::http_server::routes) async fn usable_login(
    db: &mut sqlx::SqliteConnection,
    auth: &Auth,
    login: &PhotosLogin,
) -> Result<PhotosSettings, HttpError> {
    let missing = || HttpError::BadRequestMessage("Das Nextcloud-Profil gibt es nicht.".into());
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
/// password uses the stored one as saving does. A system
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
    let form = photo_form(body.photos, body.photos_login, current.photos.as_ref())?;
    let settings = match (form.photos, form.login) {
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
