//! Builds the normal-mode server from resolved settings. The binary does it
//! at a normal start, and the first-run setup does it for the handover into
//! normal mode (ADR 0011), so both run the same code.

use std::sync::Arc;

use eyre::eyre;
use sqlx::SqlitePool;
use tracing::{info, warn};

use crate::{
    club_mails,
    config::Settings,
    http_server::{HttpServer, HttpServerOptions},
    image_fetch::ImageFetcher,
    jwt::JWTConfig,
    kuerfotos,
    live::{self, LiveBus},
    normalize,
    photos::Photos,
    player::PlayerHub,
    rack::Rack,
    reloadable_sqlite::ReloadableSqlite,
    seed::{self, Report},
    setup, system_settings,
    video_download::{DownloadSettings, VideoDownloads},
};

/// The normal-mode server, ready to serve.
pub struct NormalMode {
    pub server: HttpServer,
    /// The keys the server's sessions are signed with.
    pub jwt: Arc<JWTConfig>,
}

/// Everything a normal start does after the competition file was applied:
/// the competition (or setup mode when there is none), JWT keys,
/// player hub and background jobs. Nothing is bound or served yet. A setup
/// token file left in `config_dir` is removed: the setup isn't needed.
///
/// # Errors
/// If a component can't start.
pub async fn build(
    db: SqlitePool,
    settings: Settings,
    report: &Report,
    config_dir: &std::path::Path,
) -> eyre::Result<NormalMode> {
    setup::remove_stale_token_file(config_dir);
    match seed::startup_competition(&db).await.map_err(|e| eyre!(e))? {
        Some(competition) => info!(
            "Running competition {} ({})",
            competition.name, competition.id
        ),
        None => warn!(
            "No competition yet: starting in setup mode. An admin imports the competition file \
             in the admin UI (Wettkampf)."
        ),
    }

    info!("Build JWT config");
    let jwt_algorithm = jsonwebtoken::Algorithm::HS512;
    let mut validator = jsonwebtoken::Validation::new(jwt_algorithm);
    validator.validate_aud = false;
    let jwt = Arc::new(JWTConfig::new(
        jsonwebtoken::EncodingKey::from_secret(settings.jwt_secret.as_bytes()),
        jsonwebtoken::DecodingKey::from_secret(settings.jwt_secret.as_bytes()),
        jwt_algorithm,
        validator,
        settings.insecure_cookies,
    ));

    // SMTP from the CLI, environment or file is written to the database, which
    // the mail extractors read (ADR 0028); without it the stored one stays.
    system_settings::apply_configured_smtp(&db, settings.smtp().as_ref()).await?;
    let db = ReloadableSqlite::new(db, settings.database_url);
    ensure_data_folders(&settings.data_path)?;
    tidy_song_files(&db, &settings.data_path).await?;
    club_mails::resume(&db).await?;
    // Songs uploaded while the server was down or before normalization existed.
    normalize::resume(&db, &settings.data_path).await?;
    normalize::backfill_durations(&db, &settings.data_path).await?;

    let photos = Photos::new().map_err(|e| eyre!(e))?;
    let live = LiveBus::default();
    live::nats::start(&live, &settings.nats);
    let player_hub = PlayerHub::new(db.clone(), live.clone());
    player_hub.load_queue().await?;
    if let Some(name) = settings.local_player {
        start_local_player(&player_hub, &settings.data_path, name);
    }
    // URL images (logo, break image, sponsors) are downloaded in the
    // background, so an unreachable server never delays the start (#291).
    ImageFetcher::shared().refresh_in_background(db.clone(), None);
    photos.start(db.clone());
    kuerfotos::start_cleaner(db.clone(), settings.data_path.clone());
    let video_downloads = VideoDownloads::new(DownloadSettings::default());
    video_downloads.start(db.clone(), settings.data_path.clone());

    let rack = Arc::new(Rack::new(settings.rack));
    rack.start(db.clone(), &live);

    let server = HttpServer::new(
        HttpServerOptions {
            bind_address: settings.http_address,
            base_url: settings.base_url.to_string(),
            data_path: settings.data_path,
            reload_db_token: settings.reload_db_token,
            metrics_token: settings.metrics_token,
            competition_file_id: report.file_id.clone(),
            rack,
            video_downloads,
        },
        db,
        jwt.clone(),
        player_hub,
        photos,
        live,
    );
    Ok(NormalMode { server, jwt })
}

#[cfg(feature = "local-audio")]
fn start_local_player(hub: &Arc<PlayerHub>, data_path: &std::path::Path, name: String) {
    crate::player::local::start(hub.clone(), data_path.to_owned(), name);
}

#[cfg(not(feature = "local-audio"))]
fn start_local_player(_hub: &Arc<PlayerHub>, _data_path: &std::path::Path, name: String) {
    warn!(
        "LOCAL_PLAYER is set to {name:?}, but this server was built without the local-audio feature; the server player is off."
    );
}

/// Moves songs that still sit flat in `data_path` into `songs/uploaded` and
/// `songs/normalized` (ADR 0026, #449) and removes partial uploads.
async fn tidy_song_files(db: &ReloadableSqlite, data_path: &std::path::Path) -> eyre::Result<()> {
    let pool = db.get().await.clone();
    let rows: Vec<(Option<String>, Option<String>)> =
        sqlx::query_as("SELECT song_file, song_file_normalized FROM acts")
            .fetch_all(&pool)
            .await?;
    let uploaded = rows.iter().filter_map(|r| r.0.clone()).collect();
    let normalized = rows.iter().filter_map(|r| r.1.clone()).collect();
    crate::song_files::migrate_flat_songs(data_path, &uploaded, &normalized)
        .map_err(|e| eyre!("cannot move songs into their folders: {e}"))?;
    crate::song_files::remove_partial_uploads(data_path)
        .map_err(|e| eyre!("cannot remove partial uploads: {e}"))?;
    Ok(())
}

/// Folders for Kürfotos under `data_path` (ADR 0026). Created if missing, so
/// a fresh or older data folder needs no manual step.
fn ensure_data_folders(data_path: &std::path::Path) -> eyre::Result<()> {
    for folder in [
        "photos/original",
        "photos/resized",
        "songs/uploaded",
        "songs/normalized",
        "video_forms",
        "video_applications",
        "video_downloads",
    ] {
        let path = data_path.join(folder);
        std::fs::create_dir_all(&path)
            .map_err(|e| eyre!("cannot create data folder {}: {e}", path.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_photo_folders_and_is_idempotent() {
        let dir = std::env::temp_dir().join(format!("data-folders-{}", uuid::Uuid::new_v4()));
        ensure_data_folders(&dir).unwrap();
        ensure_data_folders(&dir).unwrap();
        assert!(dir.join("photos/original").is_dir());
        assert!(dir.join("photos/resized").is_dir());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
