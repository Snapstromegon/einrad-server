use axum::{Extension, Json};
use tracing::instrument;

use crate::{
    federation_representatives::{self, FederationRepresentatives},
    http_server::{ClientError, HttpError, extractor::auth::Granted},
    reloadable_sqlite::ReloadableSqlite,
    roles::permit,
};

/// The federation representatives (Verbandsvertreter) the system admins keep
/// and their groups, for the video qualification and for keeping them. Admin.
#[utoipa::path(
    get,
    tags=["query", "video-qualification"],
    path="/get_federation_representatives",
    responses(
        (status=200, content_type="application/json", body=FederationRepresentatives),
        (status=403, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db))]
pub async fn get_federation_representatives(
    Extension(db): Extension<ReloadableSqlite>,
    _: Granted<permit::ManageCompetition>,
) -> Result<Json<FederationRepresentatives>, HttpError> {
    let db = db.get().await.clone();
    let mut conn = db.acquire().await?;
    Ok(Json(federation_representatives::load(&mut conn).await?))
}
