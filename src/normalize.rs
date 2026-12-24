//! Loudness-normalized copies of the uploaded songs.
//!
//! After an upload, a background job runs ffmpeg's `loudnorm` filter (EBU
//! R128, two passes) and writes an mp3 at [`TARGET_LUFS`] next to the
//! original. The music players use the copy by default and can fall back to
//! the original. ffmpeg must be installed on the server (see the README); the
//! `FFMPEG` environment variable can point to another binary.

use std::{
    path::{Path, PathBuf},
    process::Stdio,
    sync::atomic::{AtomicI64, Ordering},
};

use crate::{
    ids::ActId,
    song_files,
    system_settings::{self, DEFAULT_FFMPEG_MAX_JOBS},
};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use tokio::{
    process::Command,
    sync::{Mutex, Notify},
};
use tracing::{error, info, warn};
use uuid::Uuid;

use crate::reloadable_sqlite::ReloadableSqlite;

/// Integrated loudness target of the normalized copies.
pub const TARGET_LUFS: f64 = -14.0;
/// Maximum true peak of the copies.
const TARGET_TRUE_PEAK: f64 = -1.0;
const TARGET_LRA: f64 = 5.0;

/// The right to run one ffmpeg job, until it is dropped. The limit is a system
/// setting read before every job, so a change needs no restart: a higher one
/// counts as soon as a running job ends.
struct JobSlot;

/// Held by the next job in line while it waits for a slot; the others queue
/// for it in order.
static NEXT: Mutex<()> = Mutex::const_new(());
static RUNNING: AtomicI64 = AtomicI64::new(0);
static JOB_ENDED: Notify = Notify::const_new();

impl JobSlot {
    async fn acquire(db: &ReloadableSqlite) -> Self {
        let _next = NEXT.lock().await;
        loop {
            let pool = db.get().await.clone();
            let limit = match system_settings::get(&pool).await {
                Ok(settings) => settings.ffmpeg_max_jobs,
                Err(e) => {
                    warn!("Couldn't read the ffmpeg limit, using the default: {e}");
                    None
                }
            };
            // Only the holder of `NEXT` adds to it.
            if RUNNING.load(Ordering::SeqCst) < limit.unwrap_or(DEFAULT_FFMPEG_MAX_JOBS) {
                RUNNING.fetch_add(1, Ordering::SeqCst);
                return Self;
            }
            JOB_ENDED.notified().await;
        }
    }
}

impl Drop for JobSlot {
    fn drop(&mut self) {
        RUNNING.fetch_sub(1, Ordering::SeqCst);
        // Kept for the next in line if it isn't waiting yet.
        JOB_ENDED.notify_one();
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema, sqlx::Type,
)]
#[serde(rename_all = "snake_case")]
#[sqlx(rename_all = "snake_case")]
pub enum NormalizationStatus {
    Pending,
    Done,
    /// The loudness couldn't be matched, but the original may be fine: the
    /// players use it.
    Failed,
    /// ffmpeg can't read the original (empty, corrupt, no mp3): it won't
    /// play, the club has to upload another file.
    Invalid,
}

/// Why [`normalize`] failed.
#[derive(Debug, thiserror::Error)]
pub enum NormalizeError {
    /// The measuring pass (which decodes the whole file) failed: the original
    /// is unplayable.
    #[error("{0}")]
    Invalid(String),
    /// Anything else, e.g. the encoding pass: the original may be fine.
    #[error("{0}")]
    Failed(String),
}

impl NormalizeError {
    pub fn status(&self) -> NormalizationStatus {
        match self {
            Self::Invalid(_) => NormalizationStatus::Invalid,
            Self::Failed(_) => NormalizationStatus::Failed,
        }
    }
}

/// The file name of a new normalized copy. It is new for every upload, so a
/// job for an older upload can't overwrite the copy of a newer one.
pub fn normalized_file_name(act_id: ActId) -> String {
    format!("{act_id}.{}.normalized.mp3", Uuid::now_v7())
}

/// Queues a fresh normalized copy of the uploaded song `source` of `act_id`
/// and normalizes it in the background. The act points at the new copy right
/// away (status `pending`) and the previous copy is deleted: for songs without
/// a playable copy (resume, restore, failed jobs). An upload does the same in
/// its own transaction, a re-normalization keeps the playable copy.
///
/// Returns false when the act no longer has `source`, e.g. after an upload.
pub async fn queue(
    db: &ReloadableSqlite,
    data_path: &Path,
    act_id: ActId,
    source: String,
) -> sqlx::Result<bool> {
    let pool = db.get().await.clone();
    let previous = sqlx::query_scalar::<_, Option<String>>(
        "SELECT song_file_normalized FROM acts WHERE id = ?",
    )
    .bind(act_id)
    .fetch_optional(&pool)
    .await?
    .flatten();
    let target = normalized_file_name(act_id);
    let updated = sqlx::query(
        "UPDATE acts SET song_file_normalized = ?, normalization_status = 'pending', \
         normalization_queued_at = ?, normalization_started_at = NULL, \
         song_duration_ms = NULL WHERE id = ? AND song_file = ?",
    )
    .bind(&target)
    .bind(OffsetDateTime::now_utc())
    .bind(act_id)
    .bind(&source)
    .execute(&pool)
    .await?;
    if updated.rows_affected() != 1 {
        return Ok(false);
    }
    if let Some(previous) = previous {
        remove_file(&song_files::normalized_dir(data_path).join(previous)).await;
    }
    start_job(
        db.clone(),
        data_path.to_owned(),
        act_id,
        source,
        target,
        None,
    );
    Ok(true)
}

/// Normalizes `source` into `target` in the background and records the
/// result for `act_id`.
///
/// Without `replaces` the act already points at `target`. With it, the act
/// keeps playing that copy and only switches to `target` once it is ready.
/// Either way, nothing happens if the act got another copy meanwhile.
pub fn start_job(
    db: ReloadableSqlite,
    data_path: PathBuf,
    act_id: ActId,
    source: String,
    target: String,
    replaces: Option<String>,
) {
    tokio::spawn(async move {
        let _slot = JobSlot::acquire(&db).await;
        let current = replaces.as_deref().unwrap_or(&target);
        let now = OffsetDateTime::now_utc();
        let pool = db.get().await.clone();
        if let Err(e) = sqlx::query!(
            "UPDATE acts SET normalization_started_at = ? \
             WHERE id = ? AND song_file_normalized = ? AND normalization_queued_at IS NOT NULL",
            now,
            act_id,
            current,
        )
        .execute(&pool)
        .await
        {
            error!("Couldn't save that the song of act {act_id} is being normalized: {e}");
        }
        drop(pool);
        let normalized_dir = song_files::normalized_dir(&data_path);
        let target_path = normalized_dir.join(&target);
        let started = std::time::Instant::now();
        let result = match tokio::fs::create_dir_all(&normalized_dir).await {
            Ok(()) => {
                normalize(
                    &song_files::uploaded_dir(&data_path).join(&source),
                    &target_path,
                )
                .await
            }
            Err(e) => Err(NormalizeError::Failed(e.to_string())),
        };
        crate::metrics::metrics()
            .normalization_finished(result.is_ok(), started.elapsed().as_secs_f64());
        let (status, duration_ms) = match &result {
            Ok(duration_ms) => (NormalizationStatus::Done, Some(*duration_ms)),
            Err(e) => {
                warn!("Couldn't normalize the song of act {act_id}: {e}");
                (e.status(), None)
            }
        };
        if replaces.is_some() && result.is_err() {
            remove_file(&target_path).await;
            let pool = db.get().await.clone();
            if let Err(e) = sqlx::query!(
                "UPDATE acts SET normalization_queued_at = NULL, normalization_started_at = NULL \
                 WHERE id = ? AND song_file_normalized = ?",
                act_id,
                current,
            )
            .execute(&pool)
            .await
            {
                error!("Couldn't save the normalization of act {act_id}: {e}");
            }
            return;
        }
        let pool = db.get().await.clone();
        let updated = sqlx::query!(
            r#"
            UPDATE acts SET song_file_normalized = ?, normalization_status = ?,
                normalization_queued_at = NULL, normalization_started_at = NULL,
                song_duration_ms = ?
            WHERE id = ? AND song_file_normalized = ?
            "#,
            target,
            status,
            duration_ms,
            act_id,
            current,
        )
        .execute(&pool)
        .await;
        match updated {
            Ok(done) if done.rows_affected() == 1 => {
                info!("Normalized the song of act {act_id}: {status:?}");
            }
            Ok(_) => {
                // A newer upload replaced this one meanwhile.
                remove_file(&target_path).await;
            }
            Err(e) => error!("Couldn't save the normalization of act {act_id}: {e}"),
        }
    });
}

/// Queues a fresh normalized copy for one act. A playable copy stays in use
/// until the new one is ready. Returns false when the act or its uploaded song
/// is missing.
pub async fn queue_replacement(
    db: &ReloadableSqlite,
    data_path: &Path,
    act_id: ActId,
) -> sqlx::Result<bool> {
    let pool = db.get().await.clone();
    let Some((Some(source), copy, status)) =
        sqlx::query_as::<_, (Option<String>, Option<String>, Option<NormalizationStatus>)>(
            "SELECT song_file, song_file_normalized, normalization_status FROM acts WHERE id = ?",
        )
        .bind(act_id)
        .fetch_optional(&pool)
        .await?
    else {
        return Ok(false);
    };
    if !song_files::uploaded_dir(data_path).join(&source).is_file() {
        return Ok(false);
    }
    let playable = copy.filter(|copy| {
        status == Some(NormalizationStatus::Done)
            && song_files::normalized_dir(data_path).join(copy).is_file()
    });
    match playable {
        Some(copy) => {
            // Queued twice, it keeps its first place in the list.
            sqlx::query(
                "UPDATE acts SET normalization_queued_at = COALESCE(normalization_queued_at, ?) \
                 WHERE id = ? AND song_file_normalized = ?",
            )
            .bind(OffsetDateTime::now_utc())
            .bind(act_id)
            .bind(&copy)
            .execute(&pool)
            .await?;
            start_job(
                db.clone(),
                data_path.to_owned(),
                act_id,
                source,
                normalized_file_name(act_id),
                Some(copy),
            );
            Ok(true)
        }
        None => queue(db, data_path, act_id, source).await,
    }
}

/// Queues a fresh normalized copy for each act whose uploaded original exists.
/// Missing originals are skipped; returns the number of jobs started.
pub async fn queue_all_replacements(
    db: &ReloadableSqlite,
    data_path: &Path,
) -> sqlx::Result<usize> {
    let pool = db.get().await.clone();
    let act_ids = sqlx::query_scalar::<_, ActId>(
        "SELECT id FROM acts WHERE song_file IS NOT NULL ORDER BY id",
    )
    .fetch_all(&pool)
    .await?;
    let mut queued = 0;
    for act_id in act_ids {
        if queue_replacement(db, data_path, act_id).await? {
            queued += 1;
        }
    }
    Ok(queued)
}

/// Starts the jobs that didn't run or didn't finish, e.g. because the server
/// stopped meanwhile or the songs were uploaded before this feature existed.
pub async fn resume(db: &ReloadableSqlite, data_path: &Path) -> sqlx::Result<()> {
    let pool = db.get().await.clone();
    let acts = sqlx::query!(
        r#"
        SELECT id as "id!: ActId", song_file as "song_file!"
        FROM acts
        WHERE song_file IS NOT NULL
            AND (normalization_status IS NULL OR normalization_status = 'pending')
        "#
    )
    .fetch_all(&pool)
    .await?;
    if !acts.is_empty() {
        info!("Normalizing {} song(s) in the background", acts.len());
    }
    for act in acts {
        queue(db, data_path, act.id, act.song_file).await?;
    }
    // Replacements of a copy that stays in use.
    let replacements = sqlx::query_scalar::<_, ActId>(
        "UPDATE acts SET normalization_queued_at = NULL, normalization_started_at = NULL \
         WHERE normalization_queued_at IS NOT NULL AND normalization_status <> 'pending' \
         RETURNING id",
    )
    .fetch_all(&pool)
    .await?;
    for act_id in replacements {
        queue_replacement(db, data_path, act_id).await?;
    }

    Ok(())
}

/// Queues the normalization again for acts whose original song exists but
/// whose normalized copy doesn't, e.g. after a database restore (the songs
/// aren't part of a backup). Returns how many were queued.
pub async fn requeue_missing(db: &ReloadableSqlite, data_path: &Path) -> sqlx::Result<usize> {
    let pool = db.get().await.clone();
    let acts: Vec<(ActId, String, Option<String>)> = sqlx::query_as(
        "SELECT id, song_file, song_file_normalized FROM acts WHERE song_file IS NOT NULL",
    )
    .fetch_all(&pool)
    .await?;
    let mut queued = 0;
    for (id, song_file, normalized) in acts {
        let original_exists = song_files::uploaded_dir(data_path)
            .join(&song_file)
            .is_file();
        let normalized_exists = normalized
            .as_ref()
            .is_some_and(|n| song_files::normalized_dir(data_path).join(n).is_file());
        if !original_exists || normalized_exists {
            continue;
        }
        if queue(db, data_path, id, song_file).await? {
            queued += 1;
        }
    }
    Ok(queued)
}

/// Measures the length of the songs that were normalized (or failed to be)
/// before it was stored, e.g. after an update or a database restore. Runs
/// in the background, within the ffmpeg limit; unreadable songs keep no length.
pub async fn backfill_durations(db: &ReloadableSqlite, data_path: &Path) -> sqlx::Result<()> {
    let pool = db.get().await.clone();
    let acts = sqlx::query!(
        r#"
        SELECT id as "id!: ActId", song_file as "song_file!",
            song_file_normalized as "song_file_normalized!"
        FROM acts
        WHERE song_file IS NOT NULL AND song_duration_ms IS NULL
            AND normalization_status IN ('done', 'failed')
        "#
    )
    .fetch_all(&pool)
    .await?;
    for act in acts {
        let db = db.clone();
        let source = song_files::uploaded_dir(data_path).join(act.song_file);
        tokio::spawn(async move {
            let _slot = JobSlot::acquire(&db).await;
            let duration_ms = match scan_duration_ms(&source).await {
                Ok(duration_ms) => duration_ms,
                Err(e) => {
                    warn!("Couldn't measure the song of act {}: {e}", act.id);
                    return;
                }
            };
            let pool = db.get().await.clone();
            // The normalized name changes with every upload: a newer one wins.
            if let Err(e) = sqlx::query!(
                "UPDATE acts SET song_duration_ms = ? WHERE id = ? AND song_file_normalized = ?",
                duration_ms,
                act.id,
                act.song_file_normalized,
            )
            .execute(&pool)
            .await
            {
                error!("Couldn't save the song length of act {}: {e}", act.id);
            }
        });
    }
    Ok(())
}

/// Deletes a file that may already be gone.
pub async fn remove_file(path: &Path) {
    if let Err(e) = tokio::fs::remove_file(path).await
        && e.kind() != std::io::ErrorKind::NotFound
    {
        warn!("Couldn't delete {}: {e}", path.display());
    }
}

/// The measurements of loudnorm's first pass.
#[derive(Debug, Deserialize)]
struct Measurement {
    input_i: String,
    input_tp: String,
    input_lra: String,
    input_thresh: String,
    target_offset: String,
}

fn ffmpeg() -> Command {
    let mut command = Command::new(std::env::var("FFMPEG").unwrap_or_else(|_| "ffmpeg".into()));
    command
        .arg("-hide_banner")
        .arg("-nostdin")
        .stdin(Stdio::null())
        .kill_on_drop(true);
    command
}

/// The length of a song in milliseconds: the last `time=HH:MM:SS.cc` of
/// ffmpeg's progress output after decoding the whole file. `None` when there
/// is none or it is zero.
fn parse_duration_ms(stderr: &str) -> Option<i64> {
    let (hours, rest) = stderr.rsplit_once("time=")?.1.split_once(':')?;
    let (minutes, seconds) = rest.split_once(':')?;
    let seconds: f64 = seconds
        .split(|c: char| !c.is_ascii_digit() && c != '.')
        .next()?
        .parse()
        .ok()?;
    let ms = ((hours.parse::<f64>().ok()? * 60.0 + minutes.parse::<f64>().ok()?) * 60.0 + seconds)
        * 1000.0;
    (ms >= 1.0).then(|| ms.round() as i64)
}

/// Decodes the whole `source` without writing anything, just to read its
/// length (see [`parse_duration_ms`]).
async fn scan_duration_ms(source: &Path) -> Result<i64, String> {
    let output = ffmpeg()
        .arg("-i")
        .arg(source)
        .args(["-f", "null", "-"])
        .output()
        .await
        .map_err(|e| format!("Couldn't run ffmpeg: {e}"))?;
    let stderr = String::from_utf8_lossy(&output.stderr);
    if !output.status.success() {
        return Err(format!("ffmpeg failed to scan: {}", last_line(&stderr)));
    }
    parse_duration_ms(&stderr).ok_or_else(|| "ffmpeg printed no duration".to_string())
}

/// Runs the two `loudnorm` passes: the first measures (and times) the
/// original, the second dynamically adjusts its loudness range. Returns the
/// length of the original in milliseconds.
pub async fn normalize(source: &Path, target: &Path) -> Result<i64, NormalizeError> {
    let filter = format!("loudnorm=I={TARGET_LUFS}:TP={TARGET_TRUE_PEAK}:LRA={TARGET_LRA}");
    let output = ffmpeg()
        .arg("-i")
        .arg(source)
        .args([
            "-af",
            &format!("{filter}:print_format=json"),
            "-f",
            "null",
            "-",
            // A second, unfiltered output: loudnorm holds back the last
            // seconds, so the final `time=` would be too short without it.
            "-map",
            "0:a",
            "-f",
            "null",
            "-",
        ])
        .output()
        .await
        .map_err(cant_run)?;
    let stderr = String::from_utf8_lossy(&output.stderr);
    if !output.status.success() {
        return Err(NormalizeError::Invalid(format!(
            "ffmpeg failed to measure: {}",
            last_line(&stderr)
        )));
    }
    let duration_ms = parse_duration_ms(&stderr)
        .ok_or_else(|| NormalizeError::Invalid("ffmpeg printed no duration".to_string()))?;
    let json = stderr
        .rfind('{')
        .map(|start| &stderr[start..])
        .and_then(|rest| rest.find('}').map(|end| &rest[..=end]))
        .ok_or_else(|| {
            NormalizeError::Invalid("ffmpeg printed no loudness measurement".to_string())
        })?;
    let measured: Measurement = serde_json::from_str(json)
        .map_err(|e| NormalizeError::Failed(format!("Unexpected loudnorm output: {e}")))?;

    let output = ffmpeg()
        .arg("-y")
        .arg("-i")
        .arg(source)
        .args([
            "-af",
            &format!(
                "{filter}:measured_I={}:measured_TP={}:measured_LRA={}:measured_thresh={}:offset={}:linear=false",
                measured.input_i,
                measured.input_tp,
                measured.input_lra,
                measured.input_thresh,
                measured.target_offset,
            ),
            // loudnorm works at 192 kHz; mp3 players expect 44.1 kHz.
            "-ar",
            "44100",
            "-map_metadata",
            "-1",
            "-vn",
            "-codec:a",
            "libmp3lame",
            "-b:a",
            "192k",
            "-f",
            "mp3",
        ])
        .arg(target)
        .output()
        .await
        .map_err(cant_run)?;
    if !output.status.success() {
        remove_file(target).await;
        return Err(NormalizeError::Failed(format!(
            "ffmpeg failed to normalize: {}",
            last_line(&String::from_utf8_lossy(&output.stderr))
        )));
    }
    Ok(duration_ms)
}

/// ffmpeg didn't start: nothing is known about the song.
fn cant_run(e: std::io::Error) -> NormalizeError {
    NormalizeError::Failed(format!("Couldn't run ffmpeg: {e}"))
}

fn last_line(output: &str) -> &str {
    output.trim().lines().last().unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!("normalize-{}", Uuid::new_v4()));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Measures the integrated loudness of `file` with ffmpeg.
    async fn loudness(file: &Path) -> f64 {
        let output = ffmpeg()
            .arg("-i")
            .arg(file)
            .args(["-af", "ebur128", "-f", "null", "-"])
            .output()
            .await
            .unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        let summary = &stderr[stderr.rfind("Integrated loudness:").unwrap()..];
        let line = summary.lines().nth(1).unwrap();
        line.trim()
            .trim_start_matches("I:")
            .trim()
            .trim_end_matches("LUFS")
            .trim()
            .parse()
            .unwrap()
    }

    async fn loudness_range(file: &Path) -> f64 {
        let output = ffmpeg()
            .arg("-i")
            .arg(file)
            .args([
                "-af",
                &format!("loudnorm=I={TARGET_LUFS}:TP={TARGET_TRUE_PEAK}:LRA={TARGET_LRA}:print_format=json"),
                "-f",
                "null",
                "-",
            ])
            .output()
            .await
            .unwrap();
        assert!(output.status.success());
        let stderr = String::from_utf8_lossy(&output.stderr);
        let start = stderr.rfind('{').unwrap();
        let end = stderr[start..].find('}').unwrap() + start;
        serde_json::from_str::<Measurement>(&stderr[start..=end])
            .unwrap()
            .input_lra
            .parse()
            .unwrap()
    }

    #[tokio::test]
    async fn normalizing_a_medley_reduces_its_loudness_range() {
        if !has_ffmpeg() {
            eprintln!("Skipped: ffmpeg is not installed");
            return;
        }
        let dir = TempDir::new();
        let source = dir.0.join("medley.mp3");
        let status = ffmpeg()
            .args([
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=5",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=5",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=5",
                "-filter_complex",
                "[0:a]volume=1[a0];[1:a]volume=0.1[a1];[2:a]volume=0.01[a2];[a0][a1][a2]concat=n=3:v=0:a=1[out]",
                "-map",
                "[out]",
            ])
            .args(["-codec:a", "libmp3lame", "-b:a", "192k"])
            .arg(&source)
            .status()
            .await
            .unwrap();
        assert!(status.success());

        let before = loudness_range(&source).await;
        normalize(&source, &dir.0.join("normalized.mp3"))
            .await
            .unwrap();
        let after = loudness_range(&dir.0.join("normalized.mp3")).await;

        assert!(before > 10.0, "{before}");
        assert!(after < before - 5.0, "before: {before}, after: {after}");
    }

    fn has_ffmpeg() -> bool {
        std::process::Command::new(std::env::var("FFMPEG").unwrap_or_else(|_| "ffmpeg".into()))
            .arg("-version")
            .output()
            .is_ok_and(|output| output.status.success())
    }

    #[tokio::test]
    async fn quiet_song_is_raised_to_the_target() {
        if !has_ffmpeg() {
            eprintln!("Skipped: ffmpeg is not installed");
            return;
        }
        let dir = TempDir::new();
        let source = dir.0.join("quiet.mp3");
        // Ten seconds of a quiet sine tone.
        let status = ffmpeg()
            .args([
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=10",
                "-af",
                "volume=0.05",
            ])
            .arg(&source)
            .status()
            .await
            .unwrap();
        assert!(status.success());
        let target = dir.0.join("normalized.mp3");

        normalize(&source, &target).await.unwrap();

        let before = loudness(&source).await;
        let after = loudness(&target).await;
        assert!(before < TARGET_LUFS - 10.0, "{before}");
        assert!((after - TARGET_LUFS).abs() < 1.5, "{after}");
    }

    /// Writes `seconds` of a sine tone as mp3 to `path`.
    async fn write_tone(path: &Path, seconds: u32) {
        let status = ffmpeg()
            .args(["-f", "lavfi", "-i"])
            .arg(format!("sine=frequency=440:duration={seconds}"))
            .arg(path)
            .status()
            .await
            .unwrap();
        assert!(status.success());
    }

    #[tokio::test]
    async fn scan_reads_the_length_of_a_song() {
        if !has_ffmpeg() {
            eprintln!("Skipped: ffmpeg is not installed");
            return;
        }
        let dir = TempDir::new();
        let source = dir.0.join("tone.mp3");
        write_tone(&source, 10).await;

        let ms = scan_duration_ms(&source).await.unwrap();

        // mp3 frames make the length slightly off.
        assert!((9_900..=10_100).contains(&ms), "{ms}");
    }

    #[tokio::test]
    async fn normalizing_reports_the_length_of_the_original() {
        if !has_ffmpeg() {
            eprintln!("Skipped: ffmpeg is not installed");
            return;
        }
        let dir = TempDir::new();
        let source = dir.0.join("tone.mp3");
        write_tone(&source, 10).await;

        let ms = normalize(&source, &dir.0.join("normalized.mp3"))
            .await
            .unwrap();

        assert!((9_900..=10_100).contains(&ms), "{ms}");
    }

    #[test]
    fn duration_is_the_last_progress_time() {
        let stderr = "size=N/A time=00:00:01.00 bitrate=N/A\rsize=N/A time=01:02:03.45 bitrate=N/A speed=900x\n";
        assert_eq!(parse_duration_ms(stderr), Some(3_723_450));
        assert_eq!(parse_duration_ms("time=00:00:00.00"), None);
        assert_eq!(parse_duration_ms("no progress"), None);
    }

    #[tokio::test]
    async fn broken_file_fails_without_output() {
        if !has_ffmpeg() {
            eprintln!("Skipped: ffmpeg is not installed");
            return;
        }
        let dir = TempDir::new();
        let source = dir.0.join("broken.mp3");
        std::fs::write(&source, b"not an mp3").unwrap();
        let target = dir.0.join("normalized.mp3");

        assert!(matches!(
            normalize(&source, &target).await,
            Err(NormalizeError::Invalid(_))
        ));
        assert!(!target.exists());
    }

    #[tokio::test]
    async fn empty_file_is_invalid() {
        if !has_ffmpeg() {
            eprintln!("Skipped: ffmpeg is not installed");
            return;
        }
        let dir = TempDir::new();
        let source = dir.0.join("empty.mp3");
        std::fs::write(&source, b"").unwrap();

        let result = normalize(&source, &dir.0.join("normalized.mp3")).await;

        assert!(
            matches!(result, Err(NormalizeError::Invalid(_))),
            "{result:?}"
        );
    }

    /// The original is fine and only the encoding fails: the original plays,
    /// so this is `Failed`, not `Invalid`.
    #[tokio::test]
    async fn failing_encode_of_a_playable_song_is_failed() {
        if !has_ffmpeg() {
            eprintln!("Skipped: ffmpeg is not installed");
            return;
        }
        let dir = TempDir::new();
        let source = dir.0.join("tone.mp3");
        let status = ffmpeg()
            .args(["-f", "lavfi", "-i", "sine=frequency=440:duration=2"])
            .arg(&source)
            .status()
            .await
            .unwrap();
        assert!(status.success());
        let target = dir.0.join("missing-directory").join("normalized.mp3");

        let result = normalize(&source, &target).await;

        assert!(
            matches!(result, Err(NormalizeError::Failed(_))),
            "{result:?}"
        );
    }

    #[test]
    fn errors_map_to_statuses() {
        assert_eq!(
            NormalizeError::Invalid(String::new()).status(),
            NormalizationStatus::Invalid
        );
        assert_eq!(
            NormalizeError::Failed(String::new()).status(),
            NormalizationStatus::Failed
        );
    }
}
