use std::sync::Arc;

use axum::{
    Extension,
    extract::Query,
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use tracing::instrument;
use utoipa::IntoParams;

use crate::{
    groups::ensure_act_access,
    http_server::{
        ClientError, HttpError, HttpServerOptions, extractor::auth::Auth,
        routes::query::get_song::SongBytes,
    },
    ids::ActId,
    reloadable_sqlite::ReloadableSqlite,
    video_applications::{APPLICATIONS_DIR, is_pdf_name},
};

#[derive(Debug, Deserialize, IntoParams)]
pub struct GetVideoApplicationPdfQuery {
    act_id: ActId,
}

/// The completed application PDF an act's club uploaded. Only for clubs with
/// access to the act and admins; the file is never served otherwise.
#[utoipa::path(
    get,
    tags=["query", "video-qualification"],
    path="/get_video_application_pdf",
    params(GetVideoApplicationPdfQuery),
    responses(
        (status=200, content((SongBytes = "application/pdf"))),
        (status=401, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, options))]
pub async fn get_video_application_pdf(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(options): Extension<Arc<HttpServerOptions>>,
    auth: Auth,
    Query(query): Query<GetVideoApplicationPdfQuery>,
) -> Result<Response, HttpError> {
    let db = db.get().await.clone();
    let mut conn = db.acquire().await?;
    ensure_act_access(&mut conn, &auth, query.act_id).await?;
    let name: Option<String> =
        sqlx::query_scalar("SELECT pdf_file FROM video_applications WHERE act_id = ?")
            .bind(query.act_id)
            .fetch_optional(&mut *conn)
            .await?
            .flatten();
    let name = name
        .filter(|name| is_pdf_name(name))
        .ok_or(HttpError::NotFound)?;
    let bytes = tokio::fs::read(options.data_path.join(APPLICATIONS_DIR).join(name))
        .await
        .map_err(|_| HttpError::NotFound)?;
    let mut response = (StatusCode::OK, bytes).into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/pdf"),
    );
    Ok(response)
}
