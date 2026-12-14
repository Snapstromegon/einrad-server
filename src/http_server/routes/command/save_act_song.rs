use crate::ids::ActId;
use std::{collections::HashMap, path::Path, sync::Arc};

use axum::{
    Extension, Json,
    extract::{Multipart, Query},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};
use tokio::fs::DirBuilder;
use tracing::instrument;
use utoipa::ToSchema;

use crate::{
    groups::ensure_act_access,
    http_server::{ClientError, HttpError, HttpServerOptions, extractor::auth::Auth},
    normalize,
    reloadable_sqlite::ReloadableSqlite,
    system_status::Capabilities,
};

#[derive(Debug, Serialize, ToSchema)]
pub struct SaveActSongResponse {}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SaveActSongQuery {
    act_id: ActId,
}

/// The largest song file a club can upload.
pub const MAX_SONG_SIZE: usize = 50 * 1024 * 1024;
/// The request limit for commands: a song plus the multipart overhead.
/// Image uploads have none (ADR 0010).
pub const MAX_REQUEST_SIZE: usize = MAX_SONG_SIZE + 1024 * 1024;

pub type Metadata = HashMap<String, String>;

#[derive(ToSchema, Debug)]
pub struct Upload {
    #[allow(dead_code)]
    #[schema(value_type = String, format = Binary)]
    pub file_content: Vec<u8>,
    #[allow(dead_code)]
    pub metadata: Option<Metadata>,
}

/// How many bytes after the ID3 tag (or the start) may precede the first
/// MPEG audio frame.
const SYNC_WINDOW: usize = 4096;

/// A cheap check without ffmpeg that `data` starts like an mp3: an optional
/// ID3v2 tag, then an MPEG audio frame header. Empty and garbage files fail;
/// ffmpeg still has the last word (`NormalizationStatus::Invalid`).
///
/// A file that starts with `ID3` needs a well-formed tag header (7-bit size
/// bytes) that fits into the file, and the audio after it.
fn looks_like_mp3(data: &[u8]) -> bool {
    let mut start = 0;
    if let Some(header) = data.strip_prefix(b"ID3") {
        // Version (2), flags (1), then the size as four 7-bit bytes.
        let &[_, _, flags, a, b, c, d, ..] = header else {
            return false;
        };
        if [a, b, c, d].iter().any(|byte| byte & 0x80 != 0) {
            return false;
        }
        let size = (usize::from(a) << 21)
            | (usize::from(b) << 14)
            | (usize::from(c) << 7)
            | usize::from(d);
        let footer = if flags & 0x10 != 0 { 10 } else { 0 };
        start = 10 + size + footer;
        if start > data.len() {
            return false;
        }
    }
    let window = &data[start..data.len().min(start + SYNC_WINDOW)];
    window.windows(3).any(is_frame_header)
}

/// The start of an MPEG audio frame header: 11 sync bits, a version and layer
/// that aren't reserved, a bitrate index that isn't invalid and a sample rate
/// index that isn't reserved.
fn is_frame_header(header: &[u8]) -> bool {
    let [first, second, third] = *header else {
        return false;
    };
    first == 0xFF
        && second & 0xE0 == 0xE0
        && second & 0x18 != 0x08
        && second & 0x06 != 0
        && third >> 4 != 0xF
        && (third >> 2) & 0x03 != 0x03
}

/// Upload an act's song.
///
/// Replaces an earlier upload, which also resets `song_checked`: the new file
/// hasn't been checked yet. Only clubs with a rider in the act, the club that
/// created a group, and admins can upload; clubs only until the music
/// deadline. Only mp3 files up to 10 MiB are accepted: the file needs an MPEG
/// audio frame header (an ID3 tag before it is optional), otherwise, e.g. for
/// an empty file, the answer is a 400 with a message. A loudness-normalized
/// copy is made in the background (see `normalize`).
#[utoipa::path(
    post,
    tags=["command", "club"],
    path="/save_act_song",
    request_body=Upload,
    responses(
        (status=200, content_type="application/json", body=SaveActSongResponse),
        (status=400, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db))]
#[axum::debug_handler]
pub async fn save_act_song(
    Extension(db): Extension<ReloadableSqlite>,
    http_options: Extension<Arc<HttpServerOptions>>,
    auth: Auth,
    capabilities: Capabilities,
    Query(query): Query<SaveActSongQuery>,
    mut body: Multipart,
) -> Result<Json<SaveActSongResponse>, HttpError> {
    if !capabilities.can_upload_music {
        return Err(HttpError::StatusCode(StatusCode::FORBIDDEN));
    }
    let reloadable_db = db.clone();
    let db = db.get().await.clone();
    ensure_act_access(&mut *db.acquire().await?, &auth, query.act_id).await?;
    let entry = body
        .next_field()
        .await
        .map_err(|e| HttpError::StatusCode(e.status()))?
        .ok_or(HttpError::StatusCode(StatusCode::BAD_REQUEST))?;

    let file_name = entry
        .file_name()
        .ok_or(HttpError::StatusCode(StatusCode::BAD_REQUEST))?
        .to_string();

    // The announcement asks for mp3 files. The client shows the message.
    let is_mp3 = Path::new(&file_name)
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("mp3"));
    if !is_mp3 {
        return Err(HttpError::StatusCode(StatusCode::BAD_REQUEST));
    }

    let save_file_name = format!("{}.mp3", query.act_id);

    let path = crate::song_files::uploaded_dir(&http_options.data_path).join(&save_file_name);
    // A body over the request limit fails here, as 413.
    let data = entry
        .bytes()
        .await
        .map_err(|e| HttpError::StatusCode(e.status()))?;
    if data.len() > MAX_SONG_SIZE {
        return Err(HttpError::StatusCode(StatusCode::PAYLOAD_TOO_LARGE));
    }
    if !looks_like_mp3(&data) {
        return Err(HttpError::BadRequestMessage(
            "Die Datei ist keine gültige MP3 (leer oder beschädigt). Bitte wähle eine andere Datei."
                .to_string(),
        ));
    }
    DirBuilder::new()
        .recursive(true)
        .create(path.parent().unwrap())
        .await
        .map_err(|e| HttpError::ErrorMessages(e.to_string()))?;
    // Unlike `File::write_all`, this only returns once the whole song is
    // written: the normalization below reads it right away.
    tokio::fs::write(&path, &data)
        .await
        .map_err(|e| HttpError::ErrorMessages(e.to_string()))?;
    let previous_normalized = sqlx::query_scalar!(
        "SELECT song_file_normalized FROM acts WHERE id = ?",
        query.act_id
    )
    .fetch_optional(&db)
    .await?
    .flatten();
    let normalized = normalize::normalized_file_name(query.act_id);
    sqlx::query!(
        r#"
        UPDATE acts
        SET song_file_name = ?, song_file = ?, song_checked = FALSE,
            song_file_normalized = ?, normalization_status = 'pending',
            song_duration_ms = NULL
        WHERE id = ?
        "#,
        file_name,
        save_file_name,
        normalized,
        query.act_id,
    )
    .execute(&db)
    .await?;
    if let Some(previous) = previous_normalized {
        normalize::remove_file(
            &crate::song_files::normalized_dir(&http_options.data_path).join(previous),
        )
        .await;
    }
    normalize::spawn(
        reloadable_db,
        http_options.data_path.clone(),
        query.act_id,
        save_file_name,
        normalized,
    );

    Ok(Json(SaveActSongResponse {}))
}
