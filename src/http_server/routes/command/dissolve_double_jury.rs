use axum::{Extension, Json, http::StatusCode};
use serde::{Deserialize, Serialize};
use tracing::{info, instrument};
use utoipa::ToSchema;

use crate::{
    http_server::{ClientError, HttpError, extractor::auth::Granted},
    ids::DoubleJuryId,
    jury::JuryEnabled,
    reloadable_sqlite::ReloadableSqlite,
    roles::permit,
};

#[derive(Debug, Serialize, ToSchema)]
pub struct DissolveDoubleJuryResponse {}

#[derive(Debug, Deserialize, ToSchema)]
pub struct DissolveDoubleJuryBody {
    pub id: DoubleJuryId,
}

/// Dissolve a Double jury (Doppeljury): its offsets are cleared, the
/// assignments keep their local seats. Jury lead.
#[utoipa::path(
    post,
    tags=["command", "jury"],
    path="/dissolve_double_jury",
    request_body=DissolveDoubleJuryBody,
    responses(
        (status=200, content_type="application/json", body=DissolveDoubleJuryResponse),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db))]
#[axum::debug_handler]
pub async fn dissolve_double_jury(
    _jury: JuryEnabled,
    Extension(db): Extension<ReloadableSqlite>,
    _: Granted<permit::ManageJury>,
    Json(body): Json<DissolveDoubleJuryBody>,
) -> Result<Json<DissolveDoubleJuryResponse>, HttpError> {
    let db = db.get().await.clone();
    info!("Dissolving double jury {}", body.id);
    let result = sqlx::query!(
        "DELETE FROM double_jury_sessions WHERE double_jury_id = ?",
        body.id
    )
    .execute(&db)
    .await?;
    if result.rows_affected() == 0 {
        return Err(HttpError::StatusCode(StatusCode::NOT_FOUND));
    }
    Ok(Json(DissolveDoubleJuryResponse {}))
}
