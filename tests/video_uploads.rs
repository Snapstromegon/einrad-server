//! Integration tests for the uploaded act videos: who may upload what, the
//! upload winning over a downloaded copy, the shared size limits and that no
//! file stays behind.

mod common;

use std::time::Duration;

use axum::{
    Router,
    http::{StatusCode, header},
    routing::get,
};
use common::{RawResponse, TestApp, TestResponse};
use einrad_server::{
    video_download::{DownloadSettings, IpPolicy},
    video_uploads,
};
use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;

const GIB: i64 = 1 << 30;

/// Just enough of an mp4 to pass the check: an `ftyp` box and some payload.
fn mp4(payload: &str) -> Vec<u8> {
    let mut bytes = b"\x00\x00\x00\x18ftypmp42".to_vec();
    bytes.extend_from_slice(payload.as_bytes());
    bytes
}

struct Setup {
    app: TestApp,
    admin: String,
    organizer: String,
    club: String,
    /// A video act without an application.
    act: String,
}

async fn setup() -> Setup {
    let settings = DownloadSettings {
        ip_policy: IpPolicy::AllowLoopback,
    };
    let app = TestApp::with_video_downloads(common::in_memory_migrated().await, settings).await;
    let admin = app.create_admin().await;
    let organizer = app.create_organizer().await;
    let (club, club_id) = app.create_club_owner("Max Mueller", "RC Beispiel").await;
    let act = app.add_single_act(&club, club_id, "Anna").await.to_string();
    let setup = Setup {
        app,
        admin,
        organizer,
        club,
        act,
    };
    set_format(&setup, "video").await;
    setup
}

async fn command(app: &TestApp, cookie: &str, name: &str, body: Value) -> TestResponse {
    app.post(&format!("/api/command/{name}"), body, Some(cookie))
        .await
}

async fn ok(app: &TestApp, cookie: &str, name: &str, body: Value) {
    let response = command(app, cookie, name, body).await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
}

async fn set_format(s: &Setup, format: &str) {
    let body = json!({ "act_id": s.act, "act_format": format });
    ok(&s.app, &s.admin, "set_act_format", body).await;
}

async fn upload_as(
    app: &TestApp,
    cookie: Option<&str>,
    act: &str,
    content_type: &str,
    contents: &[u8],
) -> TestResponse {
    app.post_multipart(
        &format!("/api/command/upload_act_video?act_id={act}"),
        &[],
        ("kuer.mp4", content_type, contents),
        cookie,
    )
    .await
}

async fn upload(s: &Setup, contents: &[u8]) -> TestResponse {
    upload_as(&s.app, Some(&s.organizer), &s.act, "video/mp4", contents).await
}

async fn uploaded(s: &Setup, contents: &[u8]) {
    let response = upload(s, contents).await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
}

async fn delete_upload(s: &Setup) {
    let body = json!({ "act_id": s.act });
    let response = s
        .app
        .post(
            "/api/command/delete_act_video_upload",
            body,
            Some(&s.organizer),
        )
        .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
}

async fn media(s: &Setup) -> RawResponse {
    s.app
        .get_raw(
            &format!("/api/query/get_video_application_media?act_id={}", s.act),
            &[(header::COOKIE, &s.organizer)],
        )
        .await
}

fn files(app: &TestApp) -> usize {
    std::fs::read_dir(app.data_path().join("video_uploads"))
        .map(|d| d.count())
        .unwrap_or(0)
}

async fn act_videos(s: &Setup) -> Value {
    s.app
        .get("/api/query/list_act_videos", Some(&s.organizer))
        .await
        .body
}

async fn set_cap(s: &Setup, gib: i64) {
    let body = json!({ "max_video_gib": null, "storage_cap_gib": gib });
    ok(&s.app, &s.admin, "set_video_size_limits", body).await;
}

/// An enabled qualification with downloads on and a ready copy of the act's
/// video from a local server.
async fn download_a_copy(s: &Setup) {
    let router = Router::new().route(
        "/v.mp4",
        get(|| async { ([(header::CONTENT_TYPE, "video/mp4")], "downloaded") }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let settings = json!({ "settings": {
        "enabled": true, "submission": "upload_auto_mail", "club_tracking": true,
        "form_source": "bundled", "form_url": null, "instructions": "",
        "event_contacts": [], "federation_representatives": [],
        "federation_representative_groups": [],
        "eligible_act_types": ["single"], "deadline": null,
    }});
    ok(
        &s.app,
        &s.admin,
        "edit_video_qualification_settings",
        settings,
    )
    .await;
    ok(
        &s.app,
        &s.admin,
        "set_video_downloads",
        json!({ "enabled": true }),
    )
    .await;
    save_application(s, &format!("http://{address}/v.mp4")).await;
    s.app.download_videos().await;
}

async fn save_application(s: &Setup, url: &str) {
    let response = s
        .app
        .post_file_with_fields(
            "/api/command/save_video_application",
            &[("act_id", &s.act), ("video_url", url)],
            "a.pdf",
            b"",
            Some(&s.club),
        )
        .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
}

#[tokio::test]
async fn an_organizer_uploads_a_video_while_downloads_are_off() {
    let s = setup().await;
    assert_eq!(media(&s).await.status, StatusCode::NOT_FOUND);
    uploaded(&s, &mp4("one")).await;

    let served = media(&s).await;
    assert_eq!(served.status, StatusCode::OK);
    assert_eq!(served.bytes, mp4("one"));
    assert_eq!(served.headers[header::CONTENT_TYPE], "video/mp4");
    assert_eq!(served.headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    let videos = act_videos(&s).await;
    assert_eq!(videos[0]["act_id"], json!(s.act), "{videos}");
    assert_eq!(videos[0]["application"], Value::Null);
    assert_eq!(videos[0]["upload"]["size"], json!(mp4("one").len()));
}

#[tokio::test]
async fn only_organizers_upload_and_only_for_video_acts() {
    let s = setup().await;
    let music = s
        .app
        .create_user_with_roles("Mia Beispiel", &["music_control"])
        .await;
    let music = s.app.cookie_for(music);
    for (cookie, status) in [
        (Some(s.club.as_str()), StatusCode::FORBIDDEN),
        (Some(music.as_str()), StatusCode::FORBIDDEN),
        (None, StatusCode::UNAUTHORIZED),
    ] {
        let response = upload_as(&s.app, cookie, &s.act, "video/mp4", &mp4("x")).await;
        assert_eq!(response.status, status, "{:?}", response.body);
    }
    let unknown = uuid::Uuid::now_v7().to_string();
    let response = upload_as(&s.app, Some(&s.admin), &unknown, "video/mp4", &mp4("x")).await;
    assert_eq!(response.status, StatusCode::NOT_FOUND);
    set_format(&s, "live").await;
    assert_eq!(upload(&s, &mp4("x")).await.status, StatusCode::BAD_REQUEST);
    assert_eq!(files(&s.app), 0);
}

/// So the organizer can watch it before deciding.
#[tokio::test]
async fn a_live_act_with_an_application_takes_a_video() {
    let s = setup().await;
    download_a_copy(&s).await;
    set_format(&s, "live").await;
    uploaded(&s, &mp4("mine")).await;
    assert_eq!(media(&s).await.bytes, mp4("mine"));
}

#[tokio::test]
async fn a_download_is_named_after_its_act() {
    let s = setup().await;
    let named = async || {
        let uri = format!(
            "/api/query/get_video_application_media?act_id={}&download=true",
            s.act
        );
        let served = s.app.get_raw(&uri, &[(header::COOKIE, &s.organizer)]).await;
        assert_eq!(served.status, StatusCode::OK);
        served.headers[header::CONTENT_DISPOSITION]
            .to_str()
            .unwrap()
            .to_string()
    };
    uploaded(&s, &mp4("one")).await;
    sqlx::query("UPDATE acts SET name = 'Regen/Sonne'")
        .execute(&s.app.db)
        .await
        .unwrap();
    let name = named().await;
    assert!(name.starts_with("attachment; "), "{name}");
    assert!(
        name.contains("\"EWU13-Anna Muster-Regen_Sonne.mp4\""),
        "{name}"
    );
    assert!(
        media(&s)
            .await
            .headers
            .get(header::CONTENT_DISPOSITION)
            .is_none()
    );
    let response = upload_as(
        &s.app,
        Some(&s.organizer),
        &s.act,
        "video/quicktime",
        &mp4("one"),
    )
    .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    assert!(named().await.contains("-Regen_Sonne.mov\""));
}

#[tokio::test]
async fn anything_but_a_video_is_refused_and_nothing_is_kept() {
    let s = setup().await;
    for (content_type, contents) in [
        ("video/mp4", b"%PDF-1.7 not a video at all".to_vec()),
        ("video/mp4", b"abc".to_vec()),
        ("video/mp4", vec![]),
        ("application/pdf", mp4("x")),
    ] {
        let response = upload_as(&s.app, Some(&s.admin), &s.act, content_type, &contents).await;
        assert_eq!(response.status, StatusCode::BAD_REQUEST, "{content_type}");
        assert_eq!(files(&s.app), 0);
    }
}

#[tokio::test]
async fn replacing_and_deleting_leave_no_old_file() {
    let s = setup().await;
    uploaded(&s, &mp4("one")).await;
    uploaded(&s, &mp4("two")).await;
    assert_eq!(files(&s.app), 1);
    assert_eq!(media(&s).await.bytes, mp4("two"));
    // Also after the act went back to live, or the upload would be stuck.
    set_format(&s, "live").await;
    delete_upload(&s).await;
    delete_upload(&s).await;
    assert_eq!(files(&s.app), 0);
    assert_eq!(media(&s).await.status, StatusCode::NOT_FOUND);
    assert_eq!(act_videos(&s).await, json!([]));
}

#[tokio::test]
async fn an_upload_wins_over_the_downloaded_copy_until_it_is_deleted() {
    let s = setup().await;
    download_a_copy(&s).await;
    assert_eq!(media(&s).await.bytes, b"downloaded");
    uploaded(&s, &mp4("mine")).await;
    assert_eq!(media(&s).await.bytes, mp4("mine"));
    let videos = act_videos(&s).await;
    assert_eq!(videos.as_array().unwrap().len(), 1, "{videos}");
    assert_eq!(videos[0]["application"]["download"]["state"], "ready");
    assert!(videos[0]["upload"].is_object());
    let applications = s
        .app
        .get("/api/query/list_video_applications", Some(&s.organizer))
        .await
        .body;
    assert_eq!(applications["applications"][0]["act_format"], "video");
    assert!(applications["applications"][0]["upload"].is_object());

    // Deleting all downloaded copies leaves uploads alone.
    ok(
        &s.app,
        &s.admin,
        "set_video_downloads",
        json!({ "enabled": false }),
    )
    .await;
    ok(&s.app, &s.admin, "delete_all_video_downloads", json!(null)).await;
    assert_eq!(media(&s).await.bytes, mp4("mine"));

    ok(
        &s.app,
        &s.admin,
        "set_video_downloads",
        json!({ "enabled": true }),
    )
    .await;
    let body = json!({ "act_id": s.act });
    ok(&s.app, &s.admin, "retry_video_download", body).await;
    s.app.download_videos().await;
    delete_upload(&s).await;
    assert_eq!(media(&s).await.bytes, b"downloaded");
}

#[tokio::test]
async fn the_system_view_shows_what_the_storage_cap_counts() {
    let s = setup().await;
    download_a_copy(&s).await;
    uploaded(&s, &mp4("mine")).await;
    let settings = s
        .app
        .get("/api/query/get_system_settings", Some(&s.admin))
        .await
        .body;
    assert_eq!(settings["stored_videos"], 1);
    assert_eq!(settings["stored_video_bytes"], "downloaded".len());
    assert_eq!(settings["uploaded_videos"], 1);
    assert_eq!(settings["uploaded_video_bytes"], mp4("mine").len());
}

#[tokio::test]
async fn uploads_and_downloads_share_the_storage_cap() {
    let s = setup().await;
    set_cap(&s, 1).await;
    download_a_copy(&s).await;
    // Pretend the copy fills the cap but for a few bytes.
    sqlx::query("UPDATE video_applications SET video_size = ?")
        .bind(GIB - 20)
        .execute(&s.app.db)
        .await
        .unwrap();
    let full = upload(&s, &mp4("more than twenty bytes")).await;
    assert_eq!(full.status, StatusCode::BAD_REQUEST, "{:?}", full.body);
    assert!(
        full.body.to_string().contains("Speicher"),
        "{:?}",
        full.body
    );
    assert_eq!(files(&s.app), 0);

    // The upload being replaced doesn't count against its replacement.
    uploaded(&s, &mp4("")).await;
    sqlx::query("UPDATE act_video_uploads SET size = ?")
        .bind(GIB - 5)
        .execute(&s.app.db)
        .await
        .unwrap();
    sqlx::query("UPDATE video_applications SET video_size = 1")
        .execute(&s.app.db)
        .await
        .unwrap();
    uploaded(&s, &mp4("again")).await;

    // And an upload leaves a download no room.
    sqlx::query("UPDATE act_video_uploads SET size = ?")
        .bind(GIB - 5)
        .execute(&s.app.db)
        .await
        .unwrap();
    let body = json!({ "act_id": s.act });
    ok(&s.app, &s.admin, "delete_video_download", body.clone()).await;
    ok(&s.app, &s.admin, "retry_video_download", body).await;
    s.app.download_videos().await;
    let error: Option<String> = sqlx::query_scalar("SELECT download_error FROM video_applications")
        .fetch_one(&s.app.db)
        .await
        .unwrap();
    assert_eq!(error.as_deref(), Some("Der Speicher für Videos ist voll."));
}

#[tokio::test]
async fn deleting_the_act_removes_its_file() {
    let s = setup().await;
    let (club_id, rider): (einrad_server::ids::ClubId, einrad_server::ids::RiderId) =
        sqlx::query_as(
            "SELECT rider.club_id, rider.id FROM act_participants
            JOIN rider ON rider.id = act_participants.rider_id WHERE act_id = ?",
        )
        .bind(s.act.parse::<einrad_server::ids::ActId>().unwrap())
        .fetch_one(&s.app.db)
        .await
        .unwrap();
    let group = s.app.create_group(&s.club, club_id, "Die Gruppe").await;
    let group = group.to_string();
    let body = json!({ "act_id": group, "act_format": "video" });
    ok(&s.app, &s.admin, "set_act_format", body).await;
    uploaded(&s, &mp4("single")).await;
    let response = upload_as(&s.app, Some(&s.admin), &group, "video/webm", &mp4("group")).await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    assert_eq!(files(&s.app), 2);

    ok(
        &s.app,
        &s.club,
        "set_single",
        json!({ "rider_id": rider, "single": false }),
    )
    .await;
    ok(
        &s.app,
        &s.club,
        "delete_club_group",
        json!({ "act_id": group }),
    )
    .await;
    video_uploads::remove_trashed_files(&s.app.db, s.app.data_path())
        .await
        .unwrap();
    assert_eq!(files(&s.app), 0);
}

#[tokio::test]
async fn an_upload_that_breaks_off_leaves_nothing() {
    let s = setup().await;
    let address = s.app.serve().await;
    let mut stream = tokio::net::TcpStream::connect(address).await.unwrap();
    let request = format!(
        "POST /api/command/upload_act_video?act_id={} HTTP/1.1\r\nHost: {address}\r\n\
        Cookie: {}\r\nContent-Type: multipart/form-data; boundary=b\r\n\
        Content-Length: 1000000\r\n\r\n--b\r\n\
        Content-Disposition: form-data; name=\"file\"; filename=\"k.mp4\"\r\n\
        Content-Type: video/mp4\r\n\r\n",
        s.act, s.organizer
    );
    stream.write_all(request.as_bytes()).await.unwrap();
    stream.write_all(&mp4(&"x".repeat(100_000))).await.unwrap();
    wait_for_files(&s.app, 1).await;
    drop(stream);
    wait_for_files(&s.app, 0).await;
    assert_eq!(act_videos(&s).await, json!([]));
}

async fn wait_for_files(app: &TestApp, count: usize) {
    for _ in 0..500 {
        if files(app) == count {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("{} files instead of {count}", files(app));
}
