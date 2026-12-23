//! How many ffmpeg jobs run at once. In a file of its own: the jobs of a
//! process share the limit, so other tests would take part.

#![cfg(unix)]

mod common;

use axum::http::StatusCode;
use common::TestApp;
use einrad_server::{normalize, reloadable_sqlite::ReloadableSqlite};
use serde_json::{Value, json};
use std::{os::unix::fs::PermissionsExt, time::Duration};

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

#[test]
fn the_ffmpeg_limit_is_a_system_setting_with_a_default_of_one() {
    // Stands in for ffmpeg, which may be missing: jobs that fail at once never
    // overlap.
    let slow = std::env::temp_dir().join(format!("slow-ffmpeg-{}", uuid::Uuid::now_v7()));
    std::fs::write(&slow, "#!/bin/sh\nsleep 0.2\nexit 1\n").unwrap();
    std::fs::set_permissions(&slow, std::fs::Permissions::from_mode(0o755)).unwrap();
    // SAFETY: the only test of this process, and no other thread runs yet.
    unsafe { std::env::set_var("FFMPEG", &slow) };
    tokio::runtime::Runtime::new()
        .unwrap()
        .block_on(the_limit_applies());
    std::fs::remove_file(slow).unwrap();
}

async fn the_limit_applies() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let admin = app.create_admin().await;
    let (club, club_id) = app.create_club_owner("Erika", "RV Bonn").await;
    let uploaded = app.data_path().join("songs/uploaded");
    std::fs::create_dir_all(&uploaded).unwrap();
    std::fs::write(uploaded.join("a.mp3"), b"").unwrap();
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
