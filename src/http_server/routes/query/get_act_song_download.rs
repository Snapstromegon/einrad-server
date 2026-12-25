//! `GET /api/query/get_act_song_download?act_id=<id>`: an act's original
//! upload as a download, for music managers who analyze playback failures.

use std::sync::Arc;

use axum::{
    Extension,
    body::Body,
    extract::{Query, Request},
    http::{HeaderValue, header},
    response::{IntoResponse, Response},
};
use tower::ServiceExt;
use tower_http::services::ServeFile;
use tracing::instrument;

use crate::{
    http_server::{
        ClientError, HttpError, HttpServerOptions, extractor::auth::Granted,
        routes::query::get_song::SongBytes,
    },
    ids::ActId,
    reloadable_sqlite::ReloadableSqlite,
    roles::permit,
};

#[derive(Debug, serde::Deserialize, utoipa::IntoParams)]
pub struct GetActSongDownloadQuery {
    act_id: ActId,
}

/// The name a browser saves the download under: no path parts, quotes or
/// control characters, no leading dots. `None` when nothing is left.
pub(super) fn sanitize_file_name(name: &str) -> Option<String> {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_control()
                || matches!(
                    c,
                    '/' | '\\' | '"' | ';' | ':' | '<' | '>' | '|' | '?' | '*' | '%'
                )
            {
                '_'
            } else {
                c
            }
        })
        .collect();
    let cleaned = cleaned
        .trim()
        .trim_start_matches('.')
        .trim_end()
        .to_string();
    // Without a `..` anywhere, however the dots ended up next to each other.
    let cleaned = cleaned.replace("..", "_");
    (!cleaned.is_empty()).then_some(cleaned)
}

/// A `Content-Disposition` value: an ASCII fallback plus the UTF-8 name
/// (RFC 6266 / 5987).
pub(super) fn content_disposition(name: &str) -> String {
    let ascii: String = name
        .chars()
        .map(|c| if c.is_ascii() { c } else { '_' })
        .collect();
    let mut encoded = String::new();
    for byte in name.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    format!("attachment; filename=\"{ascii}\"; filename*=UTF-8''{encoded}")
}

/// Download an act's original song upload. Music managers.
///
/// This is the file as uploaded, whatever the `normalization_status` says;
/// for a failed or invalid normalization it is the song to analyze. Sent
/// under the uploaded file name.
#[utoipa::path(
    get,
    tags=["query", "act"],
    path="/get_act_song_download",
    params(GetActSongDownloadQuery),
    responses(
        (status=200, content((SongBytes = "audio/mpeg"))),
        (status=401, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, options, request))]
pub async fn get_act_song_download(
    _: Granted<permit::CheckSongs>,
    Extension(db): Extension<ReloadableSqlite>,
    Extension(options): Extension<Arc<HttpServerOptions>>,
    Query(query): Query<GetActSongDownloadQuery>,
    request: Request,
) -> Result<Response, HttpError> {
    let db = db.get().await.clone();
    let row: Option<(Option<String>, Option<String>)> =
        sqlx::query_as("SELECT song_file, song_file_name FROM acts WHERE id = ?")
            .bind(query.act_id)
            .fetch_optional(&db)
            .await?;
    let Some((Some(song_file), name)) = row else {
        return Err(HttpError::NotFound);
    };
    // `song_file` is `<act-id>.mp3`, written by the upload; never a path.
    if song_file.contains(['/', '\\']) || song_file.starts_with('.') {
        return Err(HttpError::NotFound);
    }
    let path = crate::song_files::uploaded_dir(&options.data_path).join(&song_file);
    if !path.is_file() {
        return Err(HttpError::NotFound);
    }
    let download_name = name
        .as_deref()
        .and_then(sanitize_file_name)
        .unwrap_or_else(|| song_file.clone());
    let mut response = match ServeFile::new(path).oneshot(request).await {
        Ok(response) => response.map(Body::new).into_response(),
        Err(never) => match never {},
    };
    if let Ok(value) = HeaderValue::from_str(&content_disposition(&download_name)) {
        response
            .headers_mut()
            .insert(header::CONTENT_DISPOSITION, value);
    }
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::sanitize_file_name;

    #[test]
    fn unsafe_parts_are_replaced() {
        assert_eq!(
            sanitize_file_name("Mein Lied.mp3").as_deref(),
            Some("Mein Lied.mp3")
        );
        assert_eq!(
            sanitize_file_name("a/b\\c.mp3").as_deref(),
            Some("a_b_c.mp3")
        );
        assert_eq!(
            sanitize_file_name("..hidden.mp3").as_deref(),
            Some("hidden.mp3")
        );
        assert_eq!(
            sanitize_file_name("a\"b\r\n.mp3").as_deref(),
            Some("a_b__.mp3")
        );
        assert_eq!(sanitize_file_name("..."), None);
        assert_eq!(sanitize_file_name("  "), None);
    }
}
