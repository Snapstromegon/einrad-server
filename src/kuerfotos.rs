//! Kürfotos (#444): photos linked to acts, fetched and kept by the server.
//!
//! A Kürfoto is one photo of one act, from the competition's photo source
//! (stored by its location) or a pasted URL. The server fetches it, keeps the
//! original in `photos/original` and a copy of at most [`MAX_EDGE`] pixels
//! without metadata in `photos/resized` (ADR 0026), and serves only that copy:
//! phones and the info board never load a third-party URL.
//!
//! This module holds what several endpoints share: the DTO, the fetching of
//! URLs, the image processing and the files. The endpoints own the rows.

use std::{
    io::ErrorKind,
    path::{Path, PathBuf},
    time::Duration,
};

use image::{ImageFormat, Limits};
use serde::Serialize;
use time::OffsetDateTime;
use tokio::sync::Semaphore;
use tracing::warn;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    ids::{ActId, KuerfotoId},
    logo,
    reloadable_sqlite::ReloadableSqlite,
    video_download::{FetchError, Fetcher, IpPolicy},
};

/// The most bytes a photo may have.
pub const MAX_BYTES: usize = 25 * 1024 * 1024;
/// The longest side of the resized copy, in pixels.
pub const MAX_EDGE: u32 = 1920;
/// The longest side of a thumbnail, for grids on phones.
pub const THUMBNAIL_EDGE: u32 = 400;
/// The most memory the decoded photo may take, about 89 megapixels; a file
/// within [`MAX_BYTES`] that needs more is a decompression bomb.
const MAX_DECODED: u64 = 256 * 1024 * 1024;
/// How long a whole download may take.
const TIMEOUT: Duration = Duration::from_secs(60);
/// One photo is decoded at a time, which bounds the memory.
static DECODING: Semaphore = Semaphore::const_new(1);
/// How often files of deleted Kürfotos are removed.
const CLEAN_EVERY: Duration = Duration::from_secs(30);

const ORIGINAL_FOLDER: &str = "photos/original";
const RESIZED_FOLDER: &str = "photos/resized";

/// Where a Kürfoto comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(rename_all = "snake_case")]
pub enum SourceKind {
    /// The competition's photo source.
    PhotoSource,
    /// A pasted URL.
    Url,
}

/// Whether the server has the photo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(rename_all = "snake_case")]
pub enum Status {
    Available,
    /// "nicht erreichbar": the source couldn't be fetched, or the file is
    /// gone. The Kürfoto stays linked and a retry is possible.
    Unreachable,
}

/// A Kürfoto as clients see it. The source is left out: a pasted URL may
/// hold a token.
#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct Kuerfoto {
    pub id: KuerfotoId,
    pub act_id: ActId,
    pub source_kind: SourceKind,
    pub status: Status,
    /// Why the last fetch failed.
    pub error: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub created_at: OffsetDateTime,
    #[serde(skip)]
    pub original_file: String,
    /// The resized image.
    #[sqlx(skip)]
    pub image_url: String,
}

impl Kuerfoto {
    /// The row as clients see it. Without its original, e.g. after a backup
    /// of older rows was restored, it is unreachable until a retry.
    #[must_use]
    pub fn checked(mut self, data_path: &Path) -> Self {
        self.image_url = format!("/api/query/get_kuerfoto_image?id={}", self.id);
        if self.status == Status::Available
            && !original_path(data_path, &self.original_file).is_file()
        {
            self.status = Status::Unreachable;
            self.error = Some("Die Datei fehlt.".to_owned());
        }
        self
    }
}

/// Downloads the photo of a pasted URL: public addresses only, as for the
/// videos, and at most [`MAX_BYTES`]. The error is for people and never
/// holds the URL.
pub async fn fetch_url(url: &str, policy: IpPolicy) -> Result<Vec<u8>, String> {
    let fetched = match Fetcher::new(policy) {
        Ok(fetcher) => fetcher.fetch_bytes(url, MAX_BYTES, TIMEOUT).await,
        Err(e) => Err(e),
    };
    fetched.map_err(|e| match e {
        FetchError::TooLarge => "Die Datei ist größer als 25 MB.".to_owned(),
        e => e.to_string(),
    })
}

/// Checks that `bytes` are an image (JPEG, PNG or WebP, told from the content)
/// and makes the resized copy: upright by its EXIF orientation, at most
/// `max_edge` pixels on the long side, encoded anew, which drops the
/// metadata (e.g. the GPS position).
fn scale(bytes: &[u8], max_edge: u32) -> Result<Vec<u8>, String> {
    let format = match image::guess_format(bytes) {
        Ok(format @ (ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::WebP)) => format,
        _ => return Err("Die Datei ist kein Bild im Format JPEG, PNG oder WebP.".to_owned()),
    };
    let mut limits = Limits::default();
    limits.max_alloc = Some(MAX_DECODED);
    logo::scale(bytes, format, max_edge, limits).map_err(|e| e.to_string())
}

/// [`scale`] off the async runtime; gives the original back.
async fn process(bytes: Vec<u8>, max_edge: u32) -> Result<(Vec<u8>, Vec<u8>), String> {
    let permit = DECODING.acquire().await.map_err(|e| e.to_string())?;
    tokio::task::spawn_blocking(move || {
        // Held until the work is done, also if the request is gone.
        let _permit = permit;
        scale(&bytes, max_edge).map(|resized| (bytes, resized))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// A copy of at most [`THUMBNAIL_EDGE`] pixels, made on demand and never
/// stored.
pub async fn thumbnail(bytes: Vec<u8>) -> Result<Vec<u8>, String> {
    process(bytes, THUMBNAIL_EDGE).await.map(|(_, small)| small)
}

#[must_use]
pub fn original_path(data_path: &Path, name: &str) -> PathBuf {
    data_path.join(ORIGINAL_FOLDER).join(name)
}

#[must_use]
pub fn resized_path(data_path: &Path, name: &str) -> PathBuf {
    data_path.join(RESIZED_FOLDER).join(name)
}

/// Writes next to `path` and renames, so a reader never sees half a file and
/// a failed write keeps the old one.
async fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let part = path.with_extension(format!("{}.part", Uuid::now_v7()));
    let written = async {
        if let Some(folder) = path.parent() {
            // `photos/resized` is a cache that may be deleted at any time.
            tokio::fs::create_dir_all(folder).await?;
        }
        tokio::fs::write(&part, bytes).await?;
        tokio::fs::rename(&part, path).await
    }
    .await;
    if let Err(e) = written {
        warn!("Couldn't write {}: {e}", path.display());
        let _ = tokio::fs::remove_file(&part).await;
        return Err("Die Datei konnte nicht gespeichert werden.".to_owned());
    }
    Ok(())
}

/// Checks `bytes` and stores the original and the resized copy. The original
/// is named as the resized copy is.
pub async fn store(data_path: &Path, name: &str, bytes: Vec<u8>) -> Result<(), String> {
    let (original, resized) = process(bytes, MAX_EDGE).await?;
    write(&original_path(data_path, name), &original).await?;
    write(&resized_path(data_path, name), &resized).await
}

/// The resized copy, rebuilt from the original if it is gone: `photos/resized`
/// is a cache (ADR 0026). `None` if there is neither.
pub async fn resized(data_path: &Path, original_file: &str, resized_file: &str) -> Option<Vec<u8>> {
    let path = resized_path(data_path, resized_file);
    if let Ok(bytes) = tokio::fs::read(&path).await {
        return Some(bytes);
    }
    let original = tokio::fs::read(original_path(data_path, original_file))
        .await
        .ok()?;
    let (_, resized) = process(original, MAX_EDGE)
        .await
        .map_err(|e| warn!("Couldn't rebuild {resized_file}: {e}"))
        .ok()?;
    // Served even if it can't be stored.
    let _ = write(&path, &resized).await;
    Some(resized)
}

/// Removes both files of a Kürfoto; one that isn't there is fine. False if
/// one is left.
pub async fn remove_files(data_path: &Path, original_file: &str, resized_file: &str) -> bool {
    let mut removed = true;
    for path in [
        original_path(data_path, original_file),
        resized_path(data_path, resized_file),
    ] {
        if let Err(e) = tokio::fs::remove_file(&path).await
            && e.kind() != ErrorKind::NotFound
        {
            warn!("Couldn't remove {}: {e}", path.display());
            removed = false;
        }
    }
    removed
}

/// Removes the files of deleted Kürfotos. A trigger notes them when a row
/// goes, whether the Kürfoto was unlinked or its act deleted, so no endpoint
/// that deletes acts has to know about files. Only noted files are removed:
/// with a wrong or empty database, photos stay.
pub async fn remove_trashed_files(db: &sqlx::SqlitePool, data_path: &Path) -> sqlx::Result<()> {
    let trash: Vec<(i64, String, String)> =
        sqlx::query_as("SELECT id, original_file, resized_file FROM kuerfoto_trash")
            .fetch_all(db)
            .await?;
    for (id, original_file, resized_file) in trash {
        if remove_files(data_path, &original_file, &resized_file).await {
            sqlx::query("DELETE FROM kuerfoto_trash WHERE id = ?")
                .bind(id)
                .execute(db)
                .await?;
        }
    }
    Ok(())
}

/// Removes half-written files of a stopped server, then the files of deleted
/// Kürfotos, regularly.
pub fn start_cleaner(db: ReloadableSqlite, data_path: PathBuf) {
    tokio::spawn(async move {
        for folder in [ORIGINAL_FOLDER, RESIZED_FOLDER] {
            if let Ok(mut entries) = tokio::fs::read_dir(data_path.join(folder)).await {
                while let Ok(Some(entry)) = entries.next_entry().await {
                    if entry.path().extension().is_some_and(|e| e == "part") {
                        let _ = tokio::fs::remove_file(entry.path()).await;
                    }
                }
            }
        }
        loop {
            let pool = db.get().await.clone();
            if let Err(e) = remove_trashed_files(&pool, &data_path).await {
                warn!("Couldn't remove the files of deleted Kürfotos: {e}");
            }
            tokio::time::sleep(CLEAN_EVERY).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode(width: u32, height: u32, format: ImageFormat) -> Vec<u8> {
        let image = image::RgbImage::from_fn(width, height, |x, y| {
            image::Rgb([(x % 255) as u8, (y % 255) as u8, 7])
        });
        let mut bytes = Vec::new();
        image
            .write_to(&mut std::io::Cursor::new(&mut bytes), format)
            .unwrap();
        bytes
    }

    fn dimensions(bytes: &[u8]) -> (u32, u32) {
        let image = image::load_from_memory(bytes).unwrap();
        (image.width(), image.height())
    }

    /// A JPEG with the EXIF a camera writes: an orientation and, standing for
    /// the position, a marker.
    fn with_exif(jpeg: &[u8], orientation: u8) -> Vec<u8> {
        let mut payload = b"Exif\0\0MM\0*\0\0\0\x08\0\x01".to_vec();
        payload.extend_from_slice(&[0x01, 0x12, 0, 3, 0, 0, 0, 1, 0, orientation, 0, 0]);
        payload.extend_from_slice(b"\0\0\0\0GPS-MARKER");
        let mut bytes = jpeg[..2].to_vec();
        bytes.extend_from_slice(&[0xff, 0xe1]);
        bytes.extend_from_slice(&((payload.len() + 2) as u16).to_be_bytes());
        bytes.extend_from_slice(&payload);
        bytes.extend_from_slice(&jpeg[2..]);
        bytes
    }

    fn contains(bytes: &[u8], needle: &[u8]) -> bool {
        bytes.windows(needle.len()).any(|w| w == needle)
    }

    #[test]
    fn a_photo_is_scaled_to_the_long_side_and_small_ones_stay() {
        let landscape = scale(&encode(3840, 2160, ImageFormat::Jpeg), MAX_EDGE).unwrap();
        assert_eq!(dimensions(&landscape), (1920, 1080));
        let portrait = scale(&encode(1000, 3000, ImageFormat::Png), MAX_EDGE).unwrap();
        assert_eq!(dimensions(&portrait), (640, 1920));
        let small = scale(&encode(800, 600, ImageFormat::WebP), MAX_EDGE).unwrap();
        assert_eq!(dimensions(&small), (800, 600));
    }

    #[test]
    fn the_exif_rotation_is_applied_before_the_metadata_is_stripped() {
        // Orientation 6: the camera was turned a quarter.
        let photo = with_exif(&encode(64, 32, ImageFormat::Jpeg), 6);
        assert!(contains(&photo, b"Exif"));
        let resized = scale(&photo, MAX_EDGE).unwrap();
        assert_eq!(dimensions(&resized), (32, 64));
        assert!(!contains(&resized, b"Exif"));
        assert!(!contains(&resized, b"GPS-MARKER"));
    }

    #[test]
    fn a_small_file_with_huge_dimensions_is_refused() {
        let mut bomb = encode(8, 8, ImageFormat::Jpeg);
        let frame = bomb.windows(2).position(|w| w == [0xff, 0xc0]).unwrap();
        // Marker, length, precision, then height and width.
        bomb[frame + 5..frame + 9].copy_from_slice(&[0x75, 0x30, 0x75, 0x30]);
        let error = scale(&bomb, MAX_EDGE).unwrap_err();
        assert!(error.to_lowercase().contains("limit"), "{error}");
    }

    #[test]
    fn what_is_no_photo_is_refused() {
        for bytes in [
            b"Das ist kein Bild".as_slice(),
            b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>",
            b"GIF89a....",
            b"",
        ] {
            assert!(scale(bytes, MAX_EDGE).is_err());
        }
    }
}
