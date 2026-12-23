//! How many ffmpeg jobs run at once. In a file of its own: the jobs of a
//! process share the limit, so other tests would take part.

mod common;

use axum::http::StatusCode;
use common::TestApp;
use einrad_server::{normalize, reloadable_sqlite::ReloadableSqlite};
use serde_json::{Value, json};
use std::time::Duration;

/// Normalizes the songs of all acts and returns the most that ran at once.
async fn most_at_once(app: &TestApp, db: &ReloadableSqlite) -> i64 {
    sqlx::raw_sql(
        "DELETE FROM running;
        UPDATE acts SET normalization_queued_at = '2026-12-01 12:00:00+00:00'",
    )
    .execute(&app.db)
    .await
    .unwrap();
    normalize::resume(db, app.data_path()).await.unwrap();
    for _ in 0..400 {
        let open: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM acts WHERE normalization_queued_at IS NOT NULL",
        )
        .fetch_one(&app.db)
        .await
        .unwrap();
        if open == 0 {
            return sqlx::query_scalar("SELECT MAX(jobs) FROM running")
                .fetch_one(&app.db)
                .await
                .unwrap();
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the songs are never done");
}

#[tokio::test]
async fn the_ffmpeg_limit_is_a_system_setting_with_a_default_of_one() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let admin = app.create_admin().await;
    let (club, club_id) = app.create_club_owner("Erika", "RV Bonn").await;
    let uploaded = app.data_path().join("songs/uploaded");
    std::fs::create_dir_all(&uploaded).unwrap();
    // A second of silence as WAV, so every job takes a moment.
    let samples = 8_000u32;
    let mut wav = Vec::new();
    wav.extend(b"RIFF");
    wav.extend((36 + samples).to_le_bytes());
    wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    wav.extend(8_000u32.to_le_bytes());
    wav.extend(8_000u32.to_le_bytes());
    wav.extend(b"\x01\0\x08\0data");
    wav.extend(samples.to_le_bytes());
    wav.extend(vec![128; samples as usize]);
    std::fs::write(uploaded.join("a.mp3"), wav).unwrap();
    for name in ["Anna", "Berta", "Clara", "Dora", "Emma"] {
        app.add_single_act(&club, club_id, name).await;
    }
    sqlx::raw_sql(
        "UPDATE acts SET song_file = 'a.mp3', song_file_normalized = hex(id) || '.mp3',
            normalization_status = 'done';
        CREATE TABLE running (jobs INTEGER);
        CREATE TRIGGER count_running AFTER UPDATE OF normalization_started_at ON acts
        WHEN NEW.normalization_started_at IS NOT NULL
        BEGIN
            INSERT INTO running
            SELECT COUNT(*) FROM acts WHERE normalization_started_at IS NOT NULL;
        END",
    )
    .execute(&app.db)
    .await
    .unwrap();
    let db = ReloadableSqlite::new(app.db.clone(), String::new());
    let set = async |cookie: &str, max: Option<i64>| {
        let body = json!({ "max_jobs": max });
        app.post("/api/command/set_ffmpeg_max_jobs", body, Some(cookie))
            .await
            .status
    };
    let view = async || {
        app.get("/api/query/get_system_settings", Some(&admin))
            .await
            .body
    };

    assert_eq!(view().await["ffmpeg_max_jobs"], Value::Null);
    assert_eq!(view().await["ffmpeg_max_jobs_default"], 1);
    assert_eq!(most_at_once(&app, &db).await, 1);

    // Counts without a restart, and so does going back.
    assert_eq!(set(&admin, Some(3)).await, StatusCode::OK);
    assert_eq!(view().await["ffmpeg_max_jobs"], 3);
    assert_eq!(most_at_once(&app, &db).await, 3);
    assert_eq!(set(&admin, Some(0)).await, StatusCode::BAD_REQUEST);
    assert_eq!(set(&club, Some(9)).await, StatusCode::FORBIDDEN);
    assert_eq!(set(&admin, None).await, StatusCode::OK);
    assert_eq!(most_at_once(&app, &db).await, 1);
}
