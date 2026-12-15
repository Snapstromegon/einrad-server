use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use tracing::{info, instrument};
use utoipa::ToSchema;

use crate::{
    federation_representatives,
    http_server::{ClientError, HttpError, extractor::auth::Granted},
    reloadable_sqlite::ReloadableSqlite,
    roles::permit,
};

#[derive(Debug, Deserialize, ToSchema)]
pub struct ImportFederationRepresentativePresetBody {
    /// The preset's name, e.g. "Deutschland".
    name: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ImportFederationRepresentativePresetResponse {}

/// Imports a preset group of federation representatives (Verbandsvertreter),
/// as the setup offers them. People and a group that already exist (by
/// address or name) are kept as they are. System.
#[utoipa::path(
    post,
    tags=["command", "video-qualification"],
    path="/import_federation_representative_preset",
    request_body=ImportFederationRepresentativePresetBody,
    responses(
        (status=200, content_type="application/json", body=ImportFederationRepresentativePresetResponse),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db))]
#[axum::debug_handler]
pub async fn import_federation_representative_preset(
    Extension(db): Extension<ReloadableSqlite>,
    _: Granted<permit::ManageSystem>,
    Json(body): Json<ImportFederationRepresentativePresetBody>,
) -> Result<Json<ImportFederationRepresentativePresetResponse>, HttpError> {
    let db = db.get().await.clone();
    if !federation_representatives::add_preset(&db, &body.name).await? {
        return Err(HttpError::NotFound);
    }
    info!("Imported the representative group {}", body.name);
    Ok(Json(ImportFederationRepresentativePresetResponse {}))
}
