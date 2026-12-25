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
    groups::ensure_act_access,
    http_server::{
        ClientError, HttpError, HttpServerOptions,
        extractor::display::InfoBoardViewer,
        routes::{
            http_types::ActParticipant,
            query::{
                get_act_song_download::{content_disposition, sanitize_file_name},
                get_song::SongBytes,
            },
        },
    },
    ids::ActId,
    reloadable_sqlite::ReloadableSqlite,
    roles::Permission,
    video_download::{is_video_name, video_path},
    video_uploads::upload_path,
};

#[derive(Debug, Deserialize, IntoParams)]
pub struct GetVideoApplicationMediaQuery {
    act_id: ActId,
    /// Send it as a download, named after the act: category, group or riders,
    /// act name.
    #[serde(default)]
    download: bool,
}

/// "Einzel U15-Max Müller-Regen.mp4", without what the act lacks.
async fn download_name(
    db: &sqlx::SqlitePool,
    act_id: ActId,
    content_type: &str,
) -> sqlx::Result<String> {
    let act = sqlx::query!(
        r#"
        SELECT
            name,
            group_name,
            CAST(category AS TEXT) as "category?: String",
            participants as "participants!: sqlx::types::Json<Vec<ActParticipant>>"
        FROM view_act WHERE id = ?
        "#,
        act_id
    )
    .fetch_one(db)
    .await?;
    let who = act.group_name.unwrap_or_else(|| {
        let riders: Vec<String> = act
            .participants
            .iter()
            .map(|p| format!("{} {}", p.firstname, p.lastname))
            .collect();
        riders.join(", ")
    });
    let parts: Vec<String> = [act.category.unwrap_or_default(), who, act.name]
        .iter()
        .filter_map(|part| sanitize_file_name(part))
        .collect();
    let extension = match content_type {
        "video/quicktime" => "mov",
        "video/webm" => "webm",
        "video/x-matroska" | "video/matroska" => "mkv",
        "video/ogg" => "ogv",
        "video/x-msvideo" => "avi",
        "video/mpeg" => "mpg",
        _ => "mp4",
    };
    Ok(format!("{}.{extension}", parts.join("-")))
}

/// An act's video on the server, the upload or else the downloaded copy, for
/// a `<video>` element.
/// For users who control the music or manage the competition, for a club with
/// access to the act and for paired info boards (ADR 0035). Supports range requests (seeking). Only
/// `video/*` files are kept and served; the bytes may come from a club, so they
/// go out with `nosniff` and a sandbox policy without scripts. The sandbox
/// keeps the origin, so the browser's own player in a new tab can fetch the
/// ranges with the login cookie.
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
    viewer: InfoBoardViewer,
    Query(query): Query<GetVideoApplicationMediaQuery>,
    request: Request,
) -> Result<Response, HttpError> {
    let db = db.get().await.clone();
    if let InfoBoardViewer::User(auth) = viewer
        && !auth.can(Permission::ControlMusic)
        && !auth.can(Permission::ManageCompetition)
    {
        ensure_act_access(&mut *db.acquire().await?, &auth, query.act_id).await?;
    }
    let (name, content_type, uploaded): (String, String, bool) =
        sqlx::query_as("SELECT file, content_type, uploaded FROM view_act_video WHERE act_id = ?")
            .bind(query.act_id)
            .fetch_optional(&db)
            .await?
            .filter(|(name, content_type, _): &(String, String, bool)| {
                is_video_name(name) && content_type.starts_with("video/")
            })
            .ok_or(HttpError::NotFound)?;
    let path = if uploaded {
        upload_path(&options.data_path, &name)
    } else {
        video_path(&options.data_path, &name)
    };
    let mut response = match ServeFile::new(path).oneshot(request).await {
        Ok(response) => response.map(Body::new),
        Err(never) => match never {},
    };
    if response.status() == axum::http::StatusCode::NOT_FOUND {
        return Err(HttpError::NotFound);
    }
    let headers = response.headers_mut();
    if let Ok(value) = HeaderValue::from_str(&content_type) {
        headers.insert(header::CONTENT_TYPE, value);
    }
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("sandbox allow-same-origin"),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("private"));
    if query.download {
        let name = download_name(&db, query.act_id, &content_type).await?;
        if let Ok(value) = HeaderValue::from_str(&content_disposition(&name)) {
            headers.insert(header::CONTENT_DISPOSITION, value);
        }
    }
    Ok(response)
}
