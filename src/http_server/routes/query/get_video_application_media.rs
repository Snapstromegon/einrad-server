use std::sync::Arc;

use axum::{
    Extension,
    body::Body,
    extract::{Query, Request},
    http::{HeaderValue, header},
    response::Response,
};
use serde::Deserialize;
use tower::ServiceExt;
use tower_http::services::ServeFile;
use tracing::instrument;
use utoipa::IntoParams;

use crate::{
    http_server::{
        ClientError, HttpError, HttpServerOptions, extractor::auth::Granted,
        routes::query::get_song::SongBytes,
    },
    ids::ActId,
    reloadable_sqlite::ReloadableSqlite,
    roles::permit,
    video_download::{is_video_name, video_path},
};

#[derive(Debug, Deserialize, IntoParams)]
pub struct GetVideoApplicationMediaQuery {
    act_id: ActId,
}

/// The downloaded video of an act's application, for a `<video>` element.
/// Only for users who control the music (admins included): never for clubs,
/// whose video URL could otherwise be used to read back files of a Nextcloud
/// account. Supports range requests (seeking). The bytes come from a club, so
/// they are served as a download type with `nosniff` and a sandbox policy.
#[utoipa::path(
    get,
    tags=["query", "video-qualification"],
    path="/get_video_application_media",
    params(GetVideoApplicationMediaQuery),
    responses(
        (status=200, content((SongBytes = "video/mp4"))),
        (status=206, content((SongBytes = "video/mp4"))),
        (status=401, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, options, request))]
pub async fn get_video_application_media(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(options): Extension<Arc<HttpServerOptions>>,
    _: Granted<permit::ControlMusic>,
    Query(query): Query<GetVideoApplicationMediaQuery>,
    request: Request,
) -> Result<Response, HttpError> {
    let db = db.get().await.clone();
    let row: Option<(Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT video_file, video_content_type FROM video_applications WHERE act_id = ?",
    )
    .bind(query.act_id)
    .fetch_optional(&db)
    .await?;
    let name = row
        .as_ref()
        .and_then(|r| r.0.as_deref())
        .filter(|name| is_video_name(name))
        .ok_or(HttpError::NotFound)?;
    let content_type = row
        .as_ref()
        .and_then(|r| r.1.as_deref())
        .filter(|t| t.starts_with("video/"))
        .unwrap_or("application/octet-stream");
    let mut response = match ServeFile::new(video_path(&options.data_path, name))
        .oneshot(request)
        .await
    {
        Ok(response) => response.map(Body::new),
        Err(never) => match never {},
    };
    if response.status() == axum::http::StatusCode::NOT_FOUND {
        return Err(HttpError::NotFound);
    }
    let headers = response.headers_mut();
    if let Ok(value) = HeaderValue::from_str(content_type) {
        headers.insert(header::CONTENT_TYPE, value);
    }
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("sandbox"),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("private"));
    Ok(response)
}
