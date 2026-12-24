use std::sync::Arc;

use axum::{Extension, Json, extract::Query};
use serde::{Deserialize, Serialize};
use tracing::instrument;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    http_server::{
        ClientError, HttpError, extractor::auth::Granted,
        routes::command::test_photo_source::usable_login,
    },
    photos::{Photos, PhotosLogin},
    reloadable_sqlite::ReloadableSqlite,
    roles::permit,
};

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ListNextcloudFoldersParams {
    profile_id: Uuid,
    /// Below the account's root; empty or left out for the root.
    #[serde(default)]
    folder: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct NextcloudFolders {
    /// The names of the folders directly in the folder, by name.
    folders: Vec<String>,
    /// Why they couldn't be listed (German).
    error: Option<String>,
}

/// The folders in one folder of a saved Nextcloud login, to choose the photo
/// source. A system login needs the system admin. Admin.
#[utoipa::path(
    get,
    tags=["query", "competition"],
    path="/list_nextcloud_folders",
    params(ListNextcloudFoldersParams),
    responses(
        (status=200, content_type="application/json", body=NextcloudFolders),
        (status=400, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, photos))]
pub async fn list_nextcloud_folders(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(photos): Extension<Arc<Photos>>,
    auth: Granted<permit::ManageCompetition>,
    Query(params): Query<ListNextcloudFoldersParams>,
) -> Result<Json<NextcloudFolders>, HttpError> {
    let db = db.get().await.clone();
    let login = PhotosLogin {
        profile_id: params.profile_id,
        folder: params.folder,
    }
    .normalized()
    .ok_or_else(|| HttpError::BadRequestMessage("Der Ordner ist ungültig.".into()))?;
    let settings = usable_login(&mut *db.acquire().await?, &auth, &login).await?;
    Ok(Json(match photos.subfolders(&settings).await {
        Ok(folders) => NextcloudFolders {
            folders,
            error: None,
        },
        Err(error) => NextcloudFolders {
            folders: vec![],
            error: Some(error.connection_message()),
        },
    }))
}
