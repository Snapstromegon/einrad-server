use axum::{Extension, Json, http::StatusCode};
use tracing::instrument;

use crate::{
    awards::{self, Awards},
    http_server::{ClientError, HttpError, extractor::auth::Auth},
    reloadable_sqlite::ReloadableSqlite,
    roles::Permission,
};

/// The award ceremony as the awards page shows it, places included: only for
/// those who enter them or run the ceremony.
#[utoipa::path(
    get,
    tags=["query", "awards"],
    path="/get_awards",
    responses(
        (status=200, content_type="application/json", body=Awards),
        (status=401, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, auth))]
pub async fn get_awards(
    auth: Auth,
    Extension(db): Extension<ReloadableSqlite>,
) -> Result<Json<Awards>, HttpError> {
    if !auth.can(Permission::ControlMusic) && !auth.can(Permission::ManageResults) {
        return Err(HttpError::StatusCode(StatusCode::FORBIDDEN));
    }
    let db = db.get().await.clone();
    Ok(Json(awards::load(&mut *db.acquire().await?).await?))
}
