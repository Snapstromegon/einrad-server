//! `GET /api/query/get_act_song_download`: a music manager downloads an act's
//! original upload under its original file name, to analyze playback failures.

mod common;

use axum::http::{StatusCode, header};
use common::TestApp;
use einrad_server::ids::ActId;
use uuid::Uuid;

const URL: &str = "/api/query/get_act_song_download?act_id=";
const BYTES: &[u8] = b"original upload bytes";

/// An act with an uploaded song written straight into the data folder.
async fn act_with_song(app: &TestApp, status: Option<&str>, name: &str) -> (ActId, String) {
    let n = Uuid::now_v7();
    let (owner, club) = app
        .create_club_owner(&format!("Owner {n}"), &format!("RSV {n}"))
        .await;
    let act = app.add_single_act(&owner, club, "Anna").await;
    let file = format!("{act}.mp3");
    std::fs::create_dir_all(app.data_path().join("songs/uploaded")).unwrap();
    std::fs::write(app.data_path().join("songs/uploaded").join(&file), BYTES).unwrap();
    sqlx::query(
        "UPDATE acts SET song_file = ?, song_file_name = ?, normalization_status = ? WHERE id = ?",
    )
    .bind(&file)
    .bind(name)
    .bind(status)
    .bind(act)
    .execute(&app.db)
    .await
    .unwrap();
    (act, owner)
}

async fn music_manager(app: &TestApp) -> String {
    let id = app.create_user_with_roles("Mia", &["music_check"]).await;
    app.cookie_for(id)
}

async fn download(app: &TestApp, act: ActId, cookie: Option<&str>) -> common::RawResponse {
    let uri = format!("{URL}{act}");
    match cookie {
        Some(cookie) => app.get_raw(&uri, &[(header::COOKIE, cookie)]).await,
        None => app.get_raw(&uri, &[]).await,
    }
}

fn disposition(response: &common::RawResponse) -> String {
    response.headers[header::CONTENT_DISPOSITION]
        .to_str()
        .unwrap()
        .to_string()
}

#[tokio::test]
async fn a_music_manager_gets_the_original_under_its_original_name() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let (act, _) = act_with_song(&app, Some("done"), "Mein Lied.mp3").await;
    let cookie = music_manager(&app).await;

    let response = download(&app, act, Some(&cookie)).await;

    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.bytes, BYTES);
    let disposition = disposition(&response);
    assert!(disposition.starts_with("attachment;"), "{disposition}");
    assert!(
        disposition.contains("filename=\"Mein Lied.mp3\""),
        "{disposition}"
    );
}

#[tokio::test]
async fn it_works_in_every_normalization_status() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let cookie = music_manager(&app).await;
    for status in [
        None,
        Some("pending"),
        Some("done"),
        Some("failed"),
        Some("invalid"),
    ] {
        let (act, _) = act_with_song(&app, status, "x.mp3").await;
        let response = download(&app, act, Some(&cookie)).await;
        assert_eq!(response.status, StatusCode::OK, "{status:?}");
        assert_eq!(response.bytes, BYTES, "{status:?}");
    }
}

#[tokio::test]
async fn admins_may_download_too() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let (act, _) = act_with_song(&app, None, "x.mp3").await;
    let admin = app.create_admin().await;
    assert_eq!(
        download(&app, act, Some(&admin)).await.status,
        StatusCode::OK
    );
}

#[tokio::test]
async fn everyone_else_gets_401_or_403() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let (act, owner) = act_with_song(&app, None, "x.mp3").await;

    let anonymous = download(&app, act, None).await;
    assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);
    assert_ne!(anonymous.bytes, BYTES);

    let forbidden = download(&app, act, Some(&owner)).await;
    assert_eq!(forbidden.status, StatusCode::FORBIDDEN);
    assert_ne!(forbidden.bytes, BYTES);
}

#[tokio::test]
async fn an_act_without_a_song_answers_404() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let (owner, club) = app.create_club_owner("Owner", "RSV").await;
    let act = app.add_single_act(&owner, club, "Anna").await;
    let cookie = music_manager(&app).await;

    assert_eq!(
        download(&app, act, Some(&cookie)).await.status,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn a_missing_file_and_an_unknown_act_answer_404() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let (act, _) = act_with_song(&app, None, "x.mp3").await;
    let cookie = music_manager(&app).await;

    std::fs::remove_file(
        app.data_path()
            .join("songs/uploaded")
            .join(format!("{act}.mp3")),
    )
    .unwrap();
    assert_eq!(
        download(&app, act, Some(&cookie)).await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        download(&app, ActId::new(), Some(&cookie)).await.status,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn the_file_name_is_sanitized() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let cookie = music_manager(&app).await;
    let (act, _) = act_with_song(&app, None, "../Mü\"ller;\r\nX-Evil: 1/\\.mp3").await;

    let response = download(&app, act, Some(&cookie)).await;

    assert_eq!(response.status, StatusCode::OK);
    let disposition = disposition(&response);
    assert!(disposition.is_ascii(), "{disposition}");
    assert!(!disposition.contains(".."), "{disposition}");
    assert!(!disposition.contains('/'), "{disposition}");
    assert!(!disposition.contains('\\'), "{disposition}");
    // The only quotes are the ones around the ASCII fallback.
    assert_eq!(disposition.matches('"').count(), 2, "{disposition}");
    // The umlaut survives in the UTF-8 form.
    assert!(disposition.contains("filename*=UTF-8''"), "{disposition}");
    assert!(disposition.contains("M%C3%BC"), "{disposition}");
}

#[tokio::test]
async fn a_name_that_sanitizes_to_nothing_falls_back_to_the_stored_name() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let cookie = music_manager(&app).await;
    let (act, _) = act_with_song(&app, None, "...").await;

    let disposition = disposition(&download(&app, act, Some(&cookie)).await);

    assert!(
        disposition.contains(&format!("filename=\"{act}.mp3\"")),
        "{disposition}"
    );
}
