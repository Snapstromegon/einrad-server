//! Integration tests for the video downloads (#414, ADR 0032): the worker
//! against a local fake server (never the internet), limits, the address
//! guard, credentials, the retry and deletion endpoints and the private,
//! range-capable media endpoint.

mod common;

use std::{
    net::SocketAddr,
    sync::{Arc, Mutex},
};

use axum::{
    Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use common::{TestApp, TestResponse};
use einrad_server::video_download::{DownloadSettings, IpPolicy};
use serde_json::{Value, json};

const VIDEO_LEN: usize = 600;

fn base64(input: &str) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in input.as_bytes().chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, b)| n | (u32::from(*b) << (16 - 8 * i)));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn basic(user: &str, password: &str) -> String {
    format!("Basic {}", base64(&format!("{user}:{password}")))
}

type Seen = Arc<Mutex<Vec<(String, Option<String>)>>>;

#[derive(Clone, Default)]
struct Fake {
    /// The Authorization header of every request, by path.
    seen: Seen,
    /// Where `cross.mp4` redirects to.
    cross: Arc<Mutex<String>>,
    broken: Arc<Mutex<bool>>,
}

impl Fake {
    fn auth_of(&self, path: &str) -> Vec<Option<String>> {
        let seen = self.seen.lock().unwrap();
        seen.iter()
            .filter(|(p, _)| p == path)
            .map(|(_, a)| a.clone())
            .collect()
    }
}

fn video() -> Response {
    let bytes: Vec<u8> = (0..VIDEO_LEN).map(|i| (i % 251) as u8).collect();
    ([(header::CONTENT_TYPE, "video/mp4")], bytes).into_response()
}

fn redirect(to: &str) -> Response {
    (StatusCode::FOUND, [(header::LOCATION, to.to_string())]).into_response()
}

fn record(fake: &Fake, path: &str, headers: &HeaderMap) -> Option<String> {
    let auth = headers
        .get(header::AUTHORIZATION)
        .map(|v| v.to_str().unwrap().to_string());
    fake.seen
        .lock()
        .unwrap()
        .push((path.to_string(), auth.clone()));
    auth
}

fn needs(auth: Option<String>, expected: &str) -> Option<Response> {
    (auth.as_deref() != Some(expected)).then(|| StatusCode::UNAUTHORIZED.into_response())
}

async fn serve_fake() -> (SocketAddr, Fake) {
    let fake = Fake::default();
    let router = Router::new()
        .route(
            "/v.mp4",
            get(|State(f): State<Fake>, headers: HeaderMap| async move {
                record(&f, "/v.mp4", &headers);
                if *f.broken.lock().unwrap() {
                    StatusCode::INTERNAL_SERVER_ERROR.into_response()
                } else {
                    video()
                }
            }),
        )
        .route(
            "/big.mp4",
            get(|| async { ([(header::CONTENT_TYPE, "video/mp4")], vec![7u8; 5000]) }),
        )
        .route(
            "/page",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
                    "<html></html>",
                )
            }),
        )
        .route("/to-video", get(|| async { redirect("/v.mp4") }))
        .route(
            "/to-private",
            get(|| async { redirect("http://169.254.169.254/latest/meta-data/") }),
        )
        .route("/loop", get(|| async { redirect("/loop") }))
        .route(
            "/public.php/dav/files/{token}",
            get(
                |State(f): State<Fake>, Path(token): Path<String>, headers: HeaderMap| async move {
                    let auth = record(&f, &format!("/share/{token}"), &headers);
                    let expected = match token.as_str() {
                        "tok" => Some("share-pw"),
                        "club" => Some("club-pw"),
                        _ => None,
                    };
                    if let Some(pw) = expected
                        && let Some(denied) = needs(auth, &basic("anonymous", pw))
                    {
                        return denied;
                    }
                    video()
                },
            ),
        )
        .route(
            "/remote.php/dav/files/reader/{*rest}",
            get(
                |State(f): State<Fake>, Path(rest): Path<String>, headers: HeaderMap| async move {
                    let auth = record(&f, &format!("/dav/{rest}"), &headers);
                    if let Some(denied) = needs(auth, &basic("reader", "app-pw")) {
                        return denied;
                    }
                    if rest == "cross.mp4" {
                        return redirect(&f.cross.lock().unwrap().clone());
                    }
                    video()
                },
            ),
        )
        .with_state(fake.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (addr, fake)
}

fn settings(max_video: u64, cap: u64) -> DownloadSettings {
    DownloadSettings {
        enabled: true,
        storage_cap: cap,
        max_video,
        ip_policy: IpPolicy::AllowLoopback,
    }
}

async fn app(max_video: u64, cap: u64) -> TestApp {
    TestApp::with_video_downloads(common::in_memory_migrated().await, settings(max_video, cap))
        .await
}

async fn set_mode(app: &TestApp, admin: &str, mode: &str) {
    let response = app
        .post(
            "/api/command/edit_video_qualification_settings",
            json!({ "settings": {
                "mode": mode, "form_source": "bundled", "form_url": null,
                "instructions": "", "public_event_contact": "", "public_representative_contact": "",
                "event_recipients": [], "representative_recipients": [],
                "eligible_act_types": ["single"], "deadline": null,
            }}),
            Some(admin),
        )
        .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
}

/// An admin, a club owner with a first act, in the full mode `on`.
async fn setup(app: &TestApp) -> (String, String, String) {
    let admin = app.create_admin().await;
    set_mode(app, &admin, "on").await;
    let (club, club_id) = app.create_club_owner("Max Mueller", "RC Beispiel").await;
    let act = app.add_single_act(&club, club_id, "Anna").await;
    (admin, club, act.to_string())
}

async fn save(
    app: &TestApp,
    club: &str,
    act: &str,
    url: &str,
    password: Option<&str>,
) -> TestResponse {
    let mut fields = vec![("act_id", act), ("video_url", url)];
    if let Some(password) = password {
        fields.push(("share_password", password));
    }
    let response = app
        .post_file_with_fields(
            "/api/command/save_video_application",
            &fields,
            "a.pdf",
            b"",
            Some(club),
        )
        .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    response
}

async fn download_of(app: &TestApp, club: &str, act: &str) -> Value {
    app.get(
        &format!("/api/query/get_video_application?act_id={act}"),
        Some(club),
    )
    .await
    .body["application"]["download"]
        .clone()
}

fn files(app: &TestApp) -> usize {
    std::fs::read_dir(app.data_path().join("video_downloads"))
        .map(|d| d.count())
        .unwrap_or(0)
}

async fn media(app: &TestApp, cookie: &str, act: &str, range: Option<&str>) -> common::RawResponse {
    let mut headers = vec![(header::COOKIE, cookie)];
    if let Some(range) = range {
        headers.push((header::RANGE, range));
    }
    app.get_raw(
        &format!("/api/query/get_video_application_media?act_id={act}"),
        &headers,
    )
    .await
}

#[tokio::test]
async fn downloads_are_off_by_default_and_the_url_is_kept() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let (admin, club, act) = setup(&app).await;
    let (addr, fake) = serve_fake().await;
    let url = format!("http://{addr}/v.mp4");
    let view = save(&app, &club, &act, &url, None).await;
    assert_eq!(view.body["application"]["download"]["state"], "disabled");
    assert_eq!(view.body["application"]["video_url"], url);
    app.download_videos().await;
    assert!(fake.seen.lock().unwrap().is_empty(), "nothing is fetched");
    assert_eq!(files(&app), 0);
    assert_eq!(
        media(&app, &admin, &act, None).await.status,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn only_the_full_modes_download() {
    let app = app(10_000, 100_000).await;
    let (admin, club, act) = setup(&app).await;
    set_mode(&app, &admin, "link_tracking").await;
    let (addr, fake) = serve_fake().await;
    let view = save(&app, &club, &act, &format!("http://{addr}/v.mp4"), None).await;
    assert!(view.body["application"]["download"].is_null());
    app.download_videos().await;
    assert!(fake.seen.lock().unwrap().is_empty());
    // Upgrading the mode lets the queued download run.
    set_mode(&app, &admin, "on_without_rep_mail").await;
    app.download_videos().await;
    assert_eq!(download_of(&app, &club, &act).await["state"], "ready");
}

#[tokio::test]
async fn a_public_link_is_downloaded_and_served_privately_with_ranges() {
    let app = app(10_000, 100_000).await;
    let (admin, club, act) = setup(&app).await;
    let (addr, _) = serve_fake().await;
    let view = save(&app, &club, &act, &format!("http://{addr}/to-video"), None).await;
    assert_eq!(view.body["application"]["download"]["state"], "queued");
    app.download_videos().await;
    let download = download_of(&app, &club, &act).await;
    assert_eq!(download["state"], "ready");
    assert_eq!(download["size"], VIDEO_LEN);
    assert_eq!(files(&app), 1);

    let full = media(&app, &admin, &act, None).await;
    assert_eq!(full.status, StatusCode::OK);
    assert_eq!(full.bytes.len(), VIDEO_LEN);
    assert_eq!(full.headers[header::CONTENT_TYPE], "video/mp4");
    assert_eq!(full.headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    let part = media(&app, &admin, &act, Some("bytes=10-19")).await;
    assert_eq!(part.status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(part.bytes, full.bytes[10..20]);
    assert_eq!(
        part.headers[header::CONTENT_RANGE],
        format!("bytes 10-19/{VIDEO_LEN}")
    );

    // Music control may play it; the club and anonymous users may not.
    let music = app.cookie_for(
        app.create_user_with_roles("Erika Musterfrau", &["music_control"])
            .await,
    );
    assert_eq!(media(&app, &music, &act, None).await.status, StatusCode::OK);
    assert_eq!(
        media(&app, &club, &act, None).await.status,
        StatusCode::FORBIDDEN
    );
    let anonymous = app
        .get_raw(
            &format!("/api/query/get_video_application_media?act_id={act}"),
            &[],
        )
        .await;
    assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn the_size_limit_and_the_storage_cap_stop_a_download() {
    let app = app(1000, 1500).await;
    let (admin, club, act) = setup(&app).await;
    let (addr, _) = serve_fake().await;
    save(&app, &club, &act, &format!("http://{addr}/big.mp4"), None).await;
    app.download_videos().await;
    let failed = download_of(&app, &club, &act).await;
    assert_eq!(failed["state"], "failed");
    assert!(failed["error"].as_str().unwrap().contains("1 GiB"));
    assert_eq!(files(&app), 0, "an aborted download leaves nothing");

    // Two videos of 600 bytes fit the cap of 1500, a third doesn't.
    let mut acts = vec![act];
    let (club2, club_id) = app.create_club_owner("Erika Beispiel", "RC Zwei").await;
    for name in ["Berta", "Carla"] {
        acts.push(app.add_single_act(&club2, club_id, name).await.to_string());
    }
    save(&app, &club, &acts[0], &format!("http://{addr}/v.mp4"), None).await;
    for act in &acts[1..] {
        save(&app, &club2, act, &format!("http://{addr}/v.mp4"), None).await;
    }
    app.download_videos().await;
    let states = [
        download_of(&app, &club, &acts[0]).await,
        download_of(&app, &club2, &acts[1]).await,
        download_of(&app, &club2, &acts[2]).await,
    ];
    assert_eq!(states[0]["state"], "ready");
    assert_eq!(states[1]["state"], "ready");
    assert_eq!(states[2]["state"], "failed");
    assert!(states[2]["error"].as_str().unwrap().contains("Speicher"));
    assert_eq!(files(&app), 2);
    let _ = admin;
}

#[tokio::test]
async fn pages_loops_and_internal_redirects_fail_without_leaking_the_url() {
    let app = app(10_000, 100_000).await;
    let (_, club, act) = setup(&app).await;
    let (addr, _) = serve_fake().await;
    for (path, message) in [
        ("page", "Webseite"),
        ("loop", "Weiterleitungen"),
        ("to-private", "nicht erlaubt"),
    ] {
        let url = format!("http://{addr}/{path}");
        save(&app, &club, &act, &url, None).await;
        app.download_videos().await;
        let download = download_of(&app, &club, &act).await;
        assert_eq!(download["state"], "failed", "{path}");
        let error = download["error"].as_str().unwrap();
        assert!(error.contains(message), "{path}: {error}");
        assert!(!error.contains("127.0.0.1"), "{error}");
    }
    // Addresses that are internal from the start are refused before any request.
    for url in [
        "http://10.0.0.1/v.mp4",
        "http://169.254.169.254/",
        "http://localhost/v.mp4",
    ] {
        save(&app, &club, &act, url, None).await;
        app.download_videos().await;
        let download = download_of(&app, &club, &act).await;
        assert_eq!(download["state"], "failed", "{url}");
    }
}

#[tokio::test]
async fn a_profile_authenticates_dav_urls_and_credentials_stay_on_their_origin() {
    let app = app(10_000, 100_000).await;
    let (admin, club, act) = setup(&app).await;
    let (addr, fake) = serve_fake().await;
    let (other, other_fake) = serve_fake().await;
    let saved = app
        .post(
            "/api/command/save_nextcloud_profile",
            json!({ "name": "Verband", "instance_url": format!("http://{addr}"),
                    "username": "reader", "app_password": "app-pw" }),
            Some(&admin),
        )
        .await;
    assert_eq!(saved.status, StatusCode::OK, "{:?}", saved.body);
    save(
        &app,
        &club,
        &act,
        &format!("http://{addr}/remote.php/dav/files/reader/Kuer.mp4"),
        None,
    )
    .await;
    app.download_videos().await;
    assert_eq!(download_of(&app, &club, &act).await["state"], "ready");
    assert_eq!(
        fake.auth_of("/dav/Kuer.mp4"),
        [Some(basic("reader", "app-pw"))]
    );

    // A redirect to another origin gets no credentials.
    *fake.cross.lock().unwrap() = format!("http://{other}/v.mp4");
    save(
        &app,
        &club,
        &act,
        &format!("http://{addr}/remote.php/dav/files/reader/cross.mp4"),
        None,
    )
    .await;
    app.download_videos().await;
    assert_eq!(download_of(&app, &club, &act).await["state"], "ready");
    assert_eq!(other_fake.auth_of("/v.mp4"), [None]);
}

#[tokio::test]
async fn shares_use_their_roots_password_or_the_clubs_for_that_act_only() {
    let app = app(10_000, 100_000).await;
    let (admin, club, act) = setup(&app).await;
    let (addr, fake) = serve_fake().await;
    let root = app
        .post(
            "/api/command/save_video_share_root",
            json!({ "instance_url": format!("http://{addr}"), "share_token": "tok",
                    "password": "share-pw", "clear_password": false }),
            Some(&admin),
        )
        .await;
    assert_eq!(root.status, StatusCode::OK, "{:?}", root.body);
    // A configured share: the root's password; the club's is dropped.
    save(
        &app,
        &club,
        &act,
        &format!("http://{addr}/s/tok"),
        Some("club-pw"),
    )
    .await;
    app.download_videos().await;
    assert_eq!(download_of(&app, &club, &act).await["state"], "ready");
    assert_eq!(
        fake.auth_of("/share/tok"),
        [Some(basic("anonymous", "share-pw"))]
    );

    // An unknown share without a password asks for one; the decision stays when it comes.
    save(&app, &club, &act, &format!("http://{addr}/s/club"), None).await;
    app.download_videos().await;
    assert_eq!(
        download_of(&app, &club, &act).await["state"],
        "needs_password"
    );
    let view = save(
        &app,
        &club,
        &act,
        &format!("http://{addr}/s/club"),
        Some("club-pw"),
    )
    .await;
    assert_eq!(view.body["application"]["status"], "pending");
    decide(&app, &admin, &act, "confirmed").await;
    // The password alone retries and keeps the decision.
    save(
        &app,
        &club,
        &act,
        &format!("http://{addr}/s/club"),
        Some("club-pw2"),
    )
    .await;
    let view = app
        .get(
            &format!("/api/query/get_video_application?act_id={act}"),
            Some(&club),
        )
        .await;
    assert_eq!(view.body["application"]["status"], "confirmed");
    assert_eq!(view.body["application"]["download"]["state"], "queued");
    app.download_videos().await;
    // club-pw2 is wrong: asks again.
    assert_eq!(
        download_of(&app, &club, &act).await["state"],
        "needs_password"
    );
    save(
        &app,
        &club,
        &act,
        &format!("http://{addr}/s/club"),
        Some("club-pw"),
    )
    .await;
    app.download_videos().await;
    assert_eq!(download_of(&app, &club, &act).await["state"], "ready");
    // The club's password was never sent to the configured share.
    assert!(
        fake.auth_of("/share/tok")
            .iter()
            .all(|a| *a == Some(basic("anonymous", "share-pw")))
    );
}

async fn decide(app: &TestApp, admin: &str, act: &str, status: &str) {
    let response = app
        .post(
            "/api/command/decide_video_application",
            json!({ "act_id": act, "status": status, "public_note": "" }),
            Some(admin),
        )
        .await;
    assert_eq!(response.status, StatusCode::OK);
}

#[tokio::test]
async fn an_admin_can_retry_a_failed_download() {
    let app = app(10_000, 100_000).await;
    let (admin, club, act) = setup(&app).await;
    let (addr, fake) = serve_fake().await;
    *fake.broken.lock().unwrap() = true;
    save(&app, &club, &act, &format!("http://{addr}/v.mp4"), None).await;
    app.download_videos().await;
    assert_eq!(download_of(&app, &club, &act).await["state"], "failed");
    *fake.broken.lock().unwrap() = false;

    let body = json!({ "act_id": act });
    let denied = app
        .post(
            "/api/command/retry_video_download",
            body.clone(),
            Some(&club),
        )
        .await;
    assert_eq!(denied.status, StatusCode::FORBIDDEN);
    let retried = app
        .post(
            "/api/command/retry_video_download",
            body.clone(),
            Some(&admin),
        )
        .await;
    assert_eq!(retried.status, StatusCode::OK, "{:?}", retried.body);
    assert_eq!(download_of(&app, &club, &act).await["state"], "queued");
    app.download_videos().await;
    assert_eq!(download_of(&app, &club, &act).await["state"], "ready");
}

#[tokio::test]
async fn deleting_removes_the_bytes_and_urls_but_keeps_decision_and_history() {
    let app = app(10_000, 100_000).await;
    let (admin, club, act) = setup(&app).await;
    let (addr, _) = serve_fake().await;
    let url = format!("http://{addr}/v.mp4");
    let response = app
        .post_file_with_fields(
            "/api/command/save_video_application",
            &[("act_id", &act), ("video_url", &url)],
            "a.pdf",
            b"%PDF-1.7 x",
            Some(&club),
        )
        .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    app.download_videos().await;
    decide(&app, &admin, &act, "confirmed").await;
    assert_eq!(files(&app), 1);
    let pdfs = || {
        std::fs::read_dir(app.data_path().join("video_applications"))
            .unwrap()
            .count()
    };
    assert_eq!(pdfs(), 1);

    let body = json!({ "act_id": act });
    let denied = app
        .post("/api/command/delete_video_media", body.clone(), Some(&club))
        .await;
    assert_eq!(denied.status, StatusCode::FORBIDDEN);
    let deleted = app
        .post("/api/command/delete_video_media", body, Some(&admin))
        .await;
    assert_eq!(deleted.status, StatusCode::OK, "{:?}", deleted.body);
    assert_eq!(files(&app), 0);
    assert_eq!(pdfs(), 0);
    assert_eq!(
        media(&app, &admin, &act, None).await.status,
        StatusCode::NOT_FOUND
    );

    let list = app
        .get("/api/query/list_video_applications", Some(&admin))
        .await;
    let entry = &list.body["applications"][0];
    assert_eq!(entry["status"], "confirmed");
    assert_eq!(entry["video_url"], "");
    assert_eq!(entry["has_pdf"], false);
    assert_eq!(entry["download"]["state"], "deleted");
    assert!(entry["download"]["media_deleted_at"].is_string());
    let kinds: Vec<_> = entry["history"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["kind"].clone())
        .collect();
    assert_eq!(kinds, ["submitted", "decided"]);
    assert!(
        entry["history"]
            .as_array()
            .unwrap()
            .iter()
            .all(|e| e["video_url"] == "")
    );
    let stored: (Option<String>, Option<String>) =
        sqlx::query_as("SELECT video_url, share_password FROM video_applications")
            .fetch_one(&app.db)
            .await
            .unwrap();
    assert_eq!(stored, (None, None));

    // The club may submit a new video; it counts as a new submission.
    let again = save(&app, &club, &act, &url, None).await;
    assert_eq!(again.body["application"]["status"], "pending");
    assert_eq!(again.body["application"]["download"]["state"], "queued");
}

#[tokio::test]
async fn a_new_url_replaces_the_downloaded_copy() {
    let app = app(10_000, 100_000).await;
    let (_, club, act) = setup(&app).await;
    let (addr, _) = serve_fake().await;
    save(&app, &club, &act, &format!("http://{addr}/v.mp4"), None).await;
    app.download_videos().await;
    assert_eq!(files(&app), 1);
    save(&app, &club, &act, &format!("http://{addr}/to-video"), None).await;
    assert_eq!(files(&app), 0, "the old copy goes at once");
    assert_eq!(download_of(&app, &club, &act).await["state"], "queued");
    app.download_videos().await;
    assert_eq!(files(&app), 1);
}

#[tokio::test]
async fn a_mapped_share_is_downloaded_through_the_profiles_folder() {
    let app = app(10_000, 100_000).await;
    let (admin, club, act) = setup(&app).await;
    let (addr, fake) = serve_fake().await;
    let profile = app
        .post(
            "/api/command/save_nextcloud_profile",
            json!({ "name": "Verband", "instance_url": format!("http://{addr}"),
                    "username": "reader", "app_password": "app-pw" }),
            Some(&admin),
        )
        .await;
    let root = app
        .post(
            "/api/command/save_video_share_root",
            json!({ "instance_url": format!("http://{addr}"), "share_token": "map",
                    "password": "ignored", "clear_password": false,
                    "profile_id": profile.body["id"], "folder_path": "Videos" }),
            Some(&admin),
        )
        .await;
    assert_eq!(root.status, StatusCode::OK, "{:?}", root.body);
    save(
        &app,
        &club,
        &act,
        &format!("http://{addr}/s/map?files=a.mp4"),
        None,
    )
    .await;
    app.download_videos().await;
    assert_eq!(download_of(&app, &club, &act).await["state"], "ready");
    assert_eq!(
        fake.auth_of("/dav/Videos/a.mp4"),
        [Some(basic("reader", "app-pw"))]
    );
    assert!(
        fake.auth_of("/share/map").is_empty(),
        "not the share endpoint"
    );
}
