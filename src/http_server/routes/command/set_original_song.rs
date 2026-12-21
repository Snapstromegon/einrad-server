use crate::ids::ActId;
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use tracing::{info, instrument};
use utoipa::ToSchema;

use crate::{
    http_server::{ClientError, HttpError, extractor::auth::Granted},
    reloadable_sqlite::ReloadableSqlite,
    roles::permit,
};

#[derive(Debug, Serialize, ToSchema)]
pub struct SetOriginalSongResponse {}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SetOriginalSongBody {
    act_id: ActId,
    use_original_song: bool,
}

/// Choose whether an act should play its uploaded song or normalized copy.
#[utoipa::path(
    post,
    tags=["command", "admin"],
    path="/set_original_song",
    request_body=SetOriginalSongBody,
    responses(
        (status=200, content_type="application/json", body=SetOriginalSongResponse),
        (status=401, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db))]
pub async fn set_original_song(
    Extension(db): Extension<ReloadableSqlite>,
    auth: Granted<permit::CheckSongs>,
    Json(body): Json<SetOriginalSongBody>,
) -> Result<Json<SetOriginalSongResponse>, HttpError> {
    let db = db.get().await.clone();
    let updated = sqlx::query!(
        "UPDATE acts SET use_original_song = ? WHERE id = ?",
        body.use_original_song,
        body.act_id,
    )
    .execute(&db)
    .await?;
    if updated.rows_affected() == 0 {
        return Err(HttpError::NotFound);
    }
    info!(
        "{} set act {} to play the {} song",
        auth.name,
        body.act_id,
        if body.use_original_song {
            "original"
        } else {
            "normalized"
        }
    );
    Ok(Json(SetOriginalSongResponse {}))
}
