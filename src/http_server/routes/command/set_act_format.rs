use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use tracing::{info, instrument};
use utoipa::ToSchema;

use crate::{
    act_format::ActFormat,
    http_server::{ClientError, HttpError, extractor::auth::Granted},
    ids::ActId,
    reloadable_sqlite::ReloadableSqlite,
    roles::permit,
};

#[derive(Debug, Serialize, ToSchema)]
pub struct SetActFormatResponse {}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SetActFormatBody {
    act_id: ActId,
    act_format: ActFormat,
}

/// Sets an act's format, live or video, by hand. Deciding a video application
/// sets it too (`decide_video_application`), and moves the act to the end of
/// its category. This command leaves the order alone.
#[utoipa::path(
    post,
    tags=["command", "admin"],
    path="/set_act_format",
    request_body=SetActFormatBody,
    responses(
        (status=200, content_type="application/json", body=SetActFormatResponse),
        (status=401, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db))]
pub async fn set_act_format(
    Extension(db): Extension<ReloadableSqlite>,
    _: Granted<permit::ManageCompetition>,
    Json(body): Json<SetActFormatBody>,
) -> Result<Json<SetActFormatResponse>, HttpError> {
    let db = db.get().await.clone();
    info!("Setting act {} to {:?}", body.act_id, body.act_format);
    let updated = sqlx::query("UPDATE acts SET act_format = ? WHERE id = ?")
        .bind(body.act_format)
        .bind(body.act_id)
        .execute(&db)
        .await?
        .rows_affected();
    if updated == 0 {
        return Err(HttpError::NotFound);
    }
    Ok(Json(SetActFormatResponse {}))
}
