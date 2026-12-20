use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use tracing::{info, instrument};
use utoipa::ToSchema;

use crate::{
    http_server::{ClientError, HttpError, extractor::auth::Granted},
    reloadable_sqlite::ReloadableSqlite,
    roles::permit,
    utils::is_http_url,
};

#[derive(Debug, Deserialize, ToSchema)]
pub struct SetOfficialVideoFormUrlBody {
    /// Blank or missing resets to the built-in default.
    url: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SetOfficialVideoFormUrlResponse {}

/// Sets the federation's official video qualification form URL, the one the
/// form source `official` links to. Blank resets it to the built-in default.
/// Systemadmin only.
#[utoipa::path(
    post,
    tags=["command", "admin"],
    path="/set_official_video_form_url",
    request_body=SetOfficialVideoFormUrlBody,
    responses(
        (status=200, content_type="application/json", body=SetOfficialVideoFormUrlResponse),
        (status=400, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db))]
pub async fn set_official_video_form_url(
    Extension(db): Extension<ReloadableSqlite>,
    _: Granted<permit::ManageSystem>,
    Json(body): Json<SetOfficialVideoFormUrlBody>,
) -> Result<Json<SetOfficialVideoFormUrlResponse>, HttpError> {
    let url = body
        .url
        .map(|url| url.trim().to_string())
        .filter(|url| !url.is_empty());
    if url.as_deref().is_some_and(|url| !is_http_url(url)) {
        return Err(HttpError::BadRequestMessage(
            "Die URL muss eine http(s)-URL sein.".into(),
        ));
    }
    let db = db.get().await.clone();
    sqlx::query!(
        "UPDATE system_settings SET official_video_form_url = ? WHERE id = 1",
        url
    )
    .execute(&db)
    .await?;
    info!("Official video form URL is now {url:?}");
    Ok(Json(SetOfficialVideoFormUrlResponse {}))
}
