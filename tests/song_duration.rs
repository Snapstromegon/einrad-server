//! `acts.song_duration_ms`: the length of the original song, measured by
//! ffmpeg after the upload or later for songs that don't have it yet.

mod common;

use std::{path::Path, time::Duration};

use axum::http::StatusCode;
use common::TestApp;
use einrad_server::{ids::ActId, normalize, reloadable_sqlite::ReloadableSqlite};
use serde_json::json;

fn ffmpeg() -> String {
    std::env::var("FFMPEG").unwrap_or_else(|_| "ffmpeg".into())
}

fn has_ffmpeg() -> bool {
    std::process::Command::new(ffmpeg())
        .arg("-version")
        .output()
        .is_ok_and(|output| output.status.success())
}

/// Writes a sine tone of `seconds` to `path`.
fn write_tone(path: &Path, seconds: u32) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let status = std::process::Command::new(ffmpeg())
        .args(["-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i"])
        .arg(format!("sine=frequency=440:duration={seconds}"))
        .arg(path)
        .status()
        .unwrap();
    assert!(status.success());
}

async fn duration_of(db: &sqlx::SqlitePool, act: ActId) -> Option<i64> {
    sqlx::query_scalar("SELECT song_duration_ms FROM acts WHERE id = ?")
        .bind(act)
        .fetch_one(db)
        .await
        .unwrap()
}

async fn wait_for_duration(db: &sqlx::SqlitePool, act: ActId) -> Option<i64> {
    for _ in 0..100 {
        if let Some(ms) = duration_of(db, act).await {
            return Some(ms);
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    None
}

fn near_three_seconds(ms: i64) -> bool {
    (2_900..=3_100).contains(&ms)
}

#[tokio::test]
async fn backfill_measures_finished_songs_only() {
    if !has_ffmpeg() {
        eprintln!("Skipped: ffmpeg is not installed");
        return;
    }
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let (owner, club) = app.create_club_owner("Max Müller", "RSV").await;
    let mut acts = vec![];
    for (name, status) in [
        ("Anna", "done"),
        ("Berta", "failed"),
        ("Clara", "invalid"),
        ("Dora", "pending"),
    ] {
        let act = app.add_single_act(&owner, club, name).await;
        write_tone(
            &app.data_path()
                .join("songs/uploaded")
                .join(format!("{act}.mp3")),
            3,
        );
        sqlx::query(
            "UPDATE acts SET song_file = ?, song_file_normalized = 'n.mp3', normalization_status = ? WHERE id = ?",
        )
        .bind(format!("{act}.mp3"))
        .bind(status)
        .bind(act)
        .execute(&app.db)
        .await
        .unwrap();
        acts.push(act);
    }
    let no_song = app.add_single_act(&owner, club, "Emma").await;

    normalize::backfill_durations(
        &ReloadableSqlite::new(app.db.clone(), "memory".to_string()),
        app.data_path(),
    )
    .await
    .unwrap();

    assert!(near_three_seconds(
        wait_for_duration(&app.db, acts[0]).await.unwrap()
    ));
    assert!(near_three_seconds(
        wait_for_duration(&app.db, acts[1]).await.unwrap()
    ));
    for act in [acts[2], acts[3], no_song] {
        assert_eq!(duration_of(&app.db, act).await, None);
    }
}

/// An upload is measured by the normalization, without an extra run.
#[tokio::test]
async fn an_upload_gets_its_duration() {
    if !has_ffmpeg() {
        eprintln!("Skipped: ffmpeg is not installed");
        return;
    }
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let (owner, club) = app.create_club_owner("Max Müller", "RSV").await;
    let act = app.add_single_act(&owner, club, "Anna").await;
    let tone = app.data_path().join("tone.mp3");
    write_tone(&tone, 3);

    let response = app
        .post_file(
            &format!("/api/command/save_act_song?act_id={act}"),
            "Ton.mp3",
            &std::fs::read(&tone).unwrap(),
            Some(&owner),
        )
        .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);

    assert!(near_three_seconds(
        wait_for_duration(&app.db, act).await.unwrap()
    ));
    let response = app
        .get(&format!("/api/query/get_act?act_id={act}"), Some(&owner))
        .await;
    assert!(near_three_seconds(
        response.body["song_duration_ms"].as_i64().unwrap()
    ));
}

#[tokio::test]
async fn clearing_the_song_clears_its_duration() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let (owner, club) = app.create_club_owner("Max Müller", "RSV").await;
    let act = app.add_single_act(&owner, club, "Anna").await;
    sqlx::query("UPDATE acts SET song_file = 'a.mp3', song_duration_ms = 3000 WHERE id = ?")
        .bind(act)
        .execute(&app.db)
        .await
        .unwrap();
    let admin = app.create_admin().await;

    let response = app
        .post(
            "/api/command/clear_act_song",
            json!({ "act_id": act }),
            Some(&admin),
        )
        .await;

    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    assert_eq!(duration_of(&app.db, act).await, None);
}
