//! Videos the organizer uploads for video acts (ADR 0035), e.g. when the
//! download of the submitted link doesn't work. An upload wins over a
//! downloaded copy (`view_act_video`).

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use serde::Serialize;
use time::OffsetDateTime;
use tracing::warn;
use utoipa::ToSchema;

use crate::{reloadable_sqlite::ReloadableSqlite, video_download::is_video_name};

/// Data folder of the uploaded videos (ADR 0026). Unlike the downloaded
/// copies they can't be fetched again.
pub const UPLOADS_DIR: &str = "video_uploads";

const CLEAN_EVERY: Duration = Duration::from_secs(300);

/// An act's uploaded video.
#[derive(Debug, Serialize, ToSchema)]
pub struct UploadInfo {
    pub size: i64,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub uploaded_at: OffsetDateTime,
}

/// The bytes [`is_video_data`] needs.
pub const SIGNATURE_LEN: usize = 12;

/// Whether a file starting with `head` is a video container: MP4 or
/// QuickTime, WebM or Matroska, Ogg, AVI or MPEG.
pub fn is_video_data(head: &[u8]) -> bool {
    let Some(head) = head.get(..SIGNATURE_LEN) else {
        return false;
    };
    matches!(&head[4..8], b"ftyp" | b"moov" | b"mdat" | b"wide")
        || head.starts_with(&[0x1A, 0x45, 0xDF, 0xA3])
        || head.starts_with(b"OggS")
        || (head.starts_with(b"RIFF") && &head[8..] == b"AVI ")
        || head.starts_with(&[0, 0, 1, 0xBA])
}

/// The upload `name` in the data folder.
pub fn upload_path(data_path: &Path, name: &str) -> PathBuf {
    data_path.join(UPLOADS_DIR).join(name)
}

/// Removes the files of replaced and deleted uploads, which triggers note
/// however the row went (also with its act).
pub async fn remove_trashed_files(db: &sqlx::SqlitePool, data_path: &Path) -> sqlx::Result<()> {
    let trash: Vec<(i64, String)> = sqlx::query_as("SELECT id, file FROM act_video_upload_trash")
        .fetch_all(db)
        .await?;
    for (id, file) in trash {
        if is_video_name(&file)
            && let Err(e) = tokio::fs::remove_file(upload_path(data_path, &file)).await
            && e.kind() != std::io::ErrorKind::NotFound
        {
            warn!("Cannot remove an uploaded video: {e}");
            continue;
        }
        sqlx::query("DELETE FROM act_video_upload_trash WHERE id = ?")
            .bind(id)
            .execute(db)
            .await?;
    }
    Ok(())
}

/// Removes half-written uploads of a stopped server, then the files of gone
/// uploads, regularly.
pub fn start_cleaner(db: ReloadableSqlite, data_path: PathBuf) {
    tokio::spawn(async move {
        if let Ok(mut entries) = tokio::fs::read_dir(data_path.join(UPLOADS_DIR)).await {
            while let Ok(Some(entry)) = entries.next_entry().await {
                if entry.path().extension().is_some_and(|e| e == "part") {
                    let _ = tokio::fs::remove_file(entry.path()).await;
                }
            }
        }
        loop {
            let pool = db.get().await.clone();
            if let Err(e) = remove_trashed_files(&pool, &data_path).await {
                warn!("Cannot remove the files of gone video uploads: {e}");
            }
            tokio::time::sleep(CLEAN_EVERY).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn video_containers_are_recognized() {
        for head in [
            &b"\0\0\0\x18ftypmp42"[..],
            b"\0\0\0\x14ftypqt  ",
            b"\x1A\x45\xDF\xA3\x9F\x42\x86\x81\x01\x42\xF7\x81",
            b"OggS\0\x02\0\0\0\0\0\0",
            b"RIFF\x10\0\0\0AVI ",
        ] {
            assert!(is_video_data(head), "{head:?}");
        }
        for head in [&b"%PDF-1.7 and more"[..], b"RIFF\x10\0\0\0WAVE", b"ftyp"] {
            assert!(!is_video_data(head), "{head:?}");
        }
    }
}
