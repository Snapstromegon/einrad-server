use crate::ids::ActId;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
};

use axum::{
    Extension, Json,
    body::Bytes,
    extract::{Multipart, Query},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use tokio::{fs::File, io::AsyncWriteExt};
use tracing::{error, instrument};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    groups::ensure_act_access,
    http_server::{ClientError, HttpError, HttpServerOptions, extractor::auth::Auth},
    normalize,
    reloadable_sqlite::{ReloadableSqlite, begin_write},
    song_files,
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
/// Replaces an earlier upload, which also resets `song_checked` (the new file
/// hasn't been checked yet) and the choice to play the original. A failed
/// upload leaves the earlier one as it was. Only clubs with a rider in the
/// act, the club that created a group, and admins can upload; clubs only until
/// the music deadline. Only mp3 files up to 50 MiB are accepted: the file
/// needs an MPEG audio frame header (an ID3 tag before it is optional), otherwise, e.g. for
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
    // Spawned, so a client that gives up can't stop between the file and its row.
    tokio::spawn(store_song(
        reloadable_db,
        http_options.data_path.clone(),
        query.act_id,
        file_name,
        data,
    ))
    .await
    .map_err(|e| {
        error!("Storing a song panicked: {e}");
        HttpError::InternalServerError
    })??;

    Ok(Json(SaveActSongResponse {}))
}

/// Stores `data` as the act's new, unchecked song and queues its normalized
/// copy. The file is written next to the stored one and only renamed over it
/// right before the row is committed, so a failure up to then leaves the
/// previous song as it was.
async fn store_song(
    db: ReloadableSqlite,
    data_path: PathBuf,
    act_id: ActId,
    file_name: String,
    data: Bytes,
) -> Result<(), HttpError> {
    let dir = song_files::uploaded_dir(&data_path);
    let song_file = format!("{act_id}.mp3");
    let partial = dir.join(format!("{song_file}.{}.part", Uuid::now_v7()));
    let target = normalize::normalized_file_name(act_id);
    let io_error = |e: std::io::Error| {
        error!("Couldn't store the song of act {act_id}: {e}");
        HttpError::InternalServerError
    };
    let stored = async {
        tokio::fs::create_dir_all(&dir).await.map_err(io_error)?;
        let mut file = File::create(&partial).await.map_err(io_error)?;
        file.write_all(&data).await.map_err(io_error)?;
        file.sync_all().await.map_err(io_error)?;

        let pool = db.get().await.clone();
        let mut transaction = begin_write(&pool).await?;
        let previous =
            sqlx::query_scalar!("SELECT song_file_normalized FROM acts WHERE id = ?", act_id)
                .fetch_optional(&mut *transaction)
                .await?
                .ok_or(HttpError::NotFound)?;
        let now = OffsetDateTime::now_utc();
        sqlx::query!(
            "UPDATE acts SET song_file = ?, song_file_name = ?, song_checked = FALSE, \
             use_original_song = FALSE, song_file_normalized = ?, \
             normalization_status = 'pending', normalization_queued_at = ?, \
             normalization_started_at = NULL, song_duration_ms = NULL WHERE id = ?",
            song_file,
            file_name,
            target,
            now,
            act_id,
        )
        .execute(&mut *transaction)
        .await?;
        tokio::fs::rename(&partial, dir.join(&song_file))
            .await
            .map_err(io_error)?;
        transaction.commit().await?;
        Ok::<_, HttpError>(previous)
    }
    .await;
    let previous = match stored {
        Ok(previous) => previous,
        Err(e) => {
            normalize::remove_file(&partial).await;
            return Err(e);
        }
    };
    if let Some(previous) = previous {
        normalize::remove_file(&song_files::normalized_dir(&data_path).join(previous)).await;
    }
    normalize::start_job(db, data_path, act_id, song_file, target, None);
    Ok(())
}
