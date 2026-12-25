use std::{path::PathBuf, sync::Arc};

use axum::{
    Extension, Json,
    extract::{Multipart, Query, multipart::Field},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};
use sqlx::SqliteConnection;
use time::OffsetDateTime;
use tokio::{fs::File, io::AsyncWriteExt};
use tracing::{error, info, instrument, warn};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    http_server::{ClientError, HttpError, HttpServerOptions, extractor::auth::Granted},
    ids::ActId,
    reloadable_sqlite::{ReloadableSqlite, begin_write},
    roles::permit,
    system_settings::{self, SystemSettings},
    video_download::over_limit,
    video_uploads::{SIGNATURE_LEN, UPLOADS_DIR, is_video_data, remove_trashed_files, upload_path},
};

#[derive(Debug, Deserialize, ToSchema)]
pub struct UploadActVideoQuery {
    act_id: ActId,
}

/// The multipart body: the video as its only file.
#[derive(ToSchema, Debug)]
pub struct ActVideoUpload {
    #[allow(dead_code)]
    #[schema(value_type = String, format = Binary)]
    pub file: Vec<u8>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct UploadActVideoResponse {}

/// The largest video and the bytes the storage cap leaves for this act's
/// upload; the one it replaces doesn't count.
struct Limits {
    max_video: u64,
    room: u64,
}

async fn limits(
    db: &mut SqliteConnection,
    settings: &SystemSettings,
    act_id: ActId,
) -> Result<Limits, HttpError> {
    let used: i64 = sqlx::query_scalar(
        "SELECT (SELECT COALESCE(SUM(video_size), 0) FROM video_applications)
            + (SELECT COALESCE(SUM(size), 0) FROM act_video_uploads WHERE act_id <> ?)",
    )
    .bind(act_id)
    .fetch_one(db)
    .await?;
    Ok(Limits {
        max_video: settings.video_max_size(),
        room: settings
            .video_storage_cap()
            .map_or(u64::MAX, |cap| cap.saturating_sub(used.max(0) as u64)),
    })
}

impl Limits {
    fn check(&self, size: u64) -> Result<(), HttpError> {
        match over_limit(size, self.max_video, self.room) {
            Some(error) => Err(HttpError::BadRequestMessage(error.to_string())),
            None => Ok(()),
        }
    }
}

/// A video act, or one with an application, which is live until it is accepted.
async fn ensure_takes_video(db: &mut SqliteConnection, act_id: ActId) -> Result<(), HttpError> {
    let takes_video: Option<bool> = sqlx::query_scalar(
        "SELECT act_format = 'video'
            OR EXISTS (SELECT 1 FROM video_applications WHERE act_id = acts.id)
        FROM acts WHERE id = ?",
    )
    .bind(act_id)
    .fetch_optional(db)
    .await?;
    match takes_video {
        Some(true) => Ok(()),
        Some(false) => Err(HttpError::BadRequestMessage(
            "Nur Video-Küren und Küren mit Videoantrag haben ein Video.".into(),
        )),
        None => Err(HttpError::NotFound),
    }
}

/// A file being written; removed unless it got its final name. Also when the
/// client gives up and the request is dropped.
struct Part(PathBuf);

impl Drop for Part {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn io_error(e: std::io::Error) -> HttpError {
    error!("Couldn't store an uploaded video: {e}");
    HttpError::InternalServerError
}

fn not_a_video() -> HttpError {
    HttpError::BadRequestMessage("Die Datei ist kein Video.".into())
}

/// Streams the field to `part`, refusing what is no video or over a limit as
/// soon as it shows. Returns the size.
async fn receive(mut field: Field<'_>, part: &Part, limits: &Limits) -> Result<u64, HttpError> {
    let mut file = File::create(&part.0).await.map_err(io_error)?;
    let mut size = 0u64;
    let mut head = Vec::with_capacity(SIGNATURE_LEN);
    while let Some(chunk) = field
        .chunk()
        .await
        .map_err(|e| HttpError::StatusCode(e.status()))?
    {
        size += chunk.len() as u64;
        limits.check(size)?;
        if head.len() < SIGNATURE_LEN {
            let missing = (SIGNATURE_LEN - head.len()).min(chunk.len());
            head.extend_from_slice(&chunk[..missing]);
            if head.len() == SIGNATURE_LEN && !is_video_data(&head) {
                return Err(not_a_video());
            }
        }
        file.write_all(&chunk).await.map_err(io_error)?;
    }
    if head.len() < SIGNATURE_LEN {
        return Err(not_a_video());
    }
    // A failed last write only shows in the flush.
    file.flush().await.map_err(io_error)?;
    file.sync_all().await.map_err(io_error)?;
    Ok(size)
}

/// Upload the video of a video act or one with a video application, replacing an earlier upload. It wins over
/// a downloaded copy, and works while video downloads are off. Only video
/// files, within the size limits of the system settings. Organizer.
#[utoipa::path(
    post,
    tags=["command", "video-qualification"],
    path="/upload_act_video",
    params(("act_id" = ActId, Query)),
    request_body=ActVideoUpload,
    responses(
        (status=200, content_type="application/json", body=UploadActVideoResponse),
        (status=400, content_type="application/json", body=ClientError),
        (status=401, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, options, body, _granted))]
#[axum::debug_handler]
pub async fn upload_act_video(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(options): Extension<Arc<HttpServerOptions>>,
    _granted: Granted<permit::ManageCompetition>,
    Query(query): Query<UploadActVideoQuery>,
    mut body: Multipart,
) -> Result<Json<UploadActVideoResponse>, HttpError> {
    let pool = db.get().await.clone();
    let act_id = query.act_id;
    ensure_takes_video(&mut *pool.acquire().await?, act_id).await?;
    let field = body
        .next_field()
        .await
        .map_err(|e| HttpError::StatusCode(e.status()))?
        .ok_or(HttpError::StatusCode(StatusCode::BAD_REQUEST))?;
    let content_type = field
        .content_type()
        .and_then(|t| t.split(';').next())
        .map(|t| t.trim().to_lowercase())
        .filter(|t| t.starts_with("video/"))
        .ok_or_else(not_a_video)?;
    tokio::fs::create_dir_all(options.data_path.join(UPLOADS_DIR))
        .await
        .map_err(io_error)?;
    let name = Uuid::now_v7().to_string();
    let part = Part(upload_path(&options.data_path, &format!("{name}.part")));
    let settings = system_settings::get(&pool).await?;
    let room = limits(&mut *pool.acquire().await?, &settings, act_id).await?;
    let size = receive(field, &part, &room).await?;
    // Again: a restored backup meanwhile replaced the database.
    let pool = db.get().await.clone();

    // Spawned, so a client that gives up can't stop between the file and its row.
    let data_path = options.data_path.clone();
    tokio::spawn(async move {
        // All of it may have changed while the video came in.
        let settings = system_settings::get(&pool).await?;
        let mut tx = begin_write(&pool).await?;
        ensure_takes_video(&mut tx, act_id).await?;
        limits(&mut tx, &settings, act_id).await?.check(size)?;
        sqlx::query(
            "INSERT INTO act_video_uploads (act_id, file, size, content_type, uploaded_at)
            VALUES (?, ?, ?, ?, ?)
            ON CONFLICT (act_id) DO UPDATE SET file = excluded.file, size = excluded.size,
                content_type = excluded.content_type, uploaded_at = excluded.uploaded_at",
        )
        .bind(act_id)
        .bind(&name)
        .bind(size as i64)
        .bind(content_type)
        .bind(OffsetDateTime::now_utc())
        .execute(&mut *tx)
        .await?;
        let file = upload_path(&data_path, &name);
        tokio::fs::rename(&part.0, &file).await.map_err(io_error)?;
        if let Err(e) = tx.commit().await {
            let _ = tokio::fs::remove_file(file).await;
            return Err(e.into());
        }
        info!("Stored an uploaded video of act {act_id} ({size} bytes)");
        if let Err(e) = remove_trashed_files(&pool, &data_path).await {
            warn!("Cannot remove the replaced video yet: {e}");
        }
        Ok::<_, HttpError>(())
    })
    .await
    .map_err(|e| {
        error!("Storing a video panicked: {e}");
        HttpError::InternalServerError
    })??;
    Ok(Json(UploadActVideoResponse {}))
}
