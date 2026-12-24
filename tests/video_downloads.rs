//! Integration tests for the video downloads (#414, ADR 0035): the worker
//! against a local fake server (never the internet), limits, the address
//! guard, credentials, the retry and deletion endpoints and the private,
//! range-capable media endpoint.

mod common;

use std::{
    collections::HashMap,
    net::SocketAddr,
    sync::{Arc, Mutex},
};

use axum::{
    Form, Router,
    body::Body,
    extract::{Path, State},
    http::{HeaderMap, Method, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{any, get},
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
    /// The Cookie headers received.
    cookies: Arc<Mutex<Vec<String>>>,
    /// Where `cross.mp4` redirects to.
    cross: Arc<Mutex<String>>,
    broken: Arc<Mutex<bool>>,
}

impl Fake {
    /// The passwords posted to a share's login.
    fn logins(&self, token: &str) -> Vec<String> {
        self.auth_of(&format!("/login/{token}"))
            .into_iter()
            .flatten()
            .collect()
    }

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
    if let Some(cookie) = headers.get(header::COOKIE) {
        let cookie = cookie.to_str().unwrap().to_string();
        fake.cookies.lock().unwrap().push(cookie);
    }
    auth
}

/// Nextcloud answers public share requests (`public.php`) only with
/// `X-Requested-With: XMLHttpRequest`, password or not: without it, 401.
fn public_share(headers: &HeaderMap) -> Option<Response> {
    (headers
        .get("x-requested-with")
        .and_then(|v| v.to_str().ok())
        != Some("XMLHttpRequest"))
    .then(|| StatusCode::UNAUTHORIZED.into_response())
}

fn needs(auth: Option<String>, expected: &str) -> Option<Response> {
    (auth.as_deref() != Some(expected)).then(|| StatusCode::UNAUTHORIZED.into_response())
}

/// The password of a protected share.
fn share_password(token: &str) -> Option<&'static str> {
    match token {
        "tok" => Some("share-pw"),
        "club" | "away" | "leaving" | "moved" => Some("club-pw"),
        _ => None,
    }
}

fn session(headers: &HeaderMap) -> Option<&str> {
    let cookies = headers.get(header::COOKIE)?.to_str().ok()?;
    cookies
        .split("; ")
        .find_map(|c| c.strip_prefix("nc_session="))
}

fn set_session(response: Response, value: &str) -> Response {
    let cookie = format!("nc_session={value}; path=/; HttpOnly; SameSite=Lax");
    ([(header::SET_COOKIE, cookie)], response).into_response()
}

/// A protected share's DAV knows only the session of its web login, as
/// Nextcloud 34 does: basic auth is refused, right password or not.
fn share_denied(token: &str, headers: &HeaderMap) -> Option<Response> {
    let logged_in = session(headers) == Some(&format!("in-{token}"));
    let refused = share_password(token).is_some()
        && (headers.contains_key(header::AUTHORIZATION) || !logged_in);
    public_share(headers).or_else(|| refused.then(|| StatusCode::UNAUTHORIZED.into_response()))
}

const REQUEST_TOKEN: &str = "t0k+en/1=:abc";

/// The web login of a password protected share.
fn login_routes() -> Router<Fake> {
    Router::new()
        .route(
            "/index.php/s/{token}",
            get(
                |State(f): State<Fake>, Path(token): Path<String>| async move {
                    match token.as_str() {
                        "missing" => StatusCode::NOT_FOUND.into_response(),
                        "leaving" => redirect(&f.cross.lock().unwrap().clone()),
                        _ => set_session(
                            redirect(&format!("/index.php/s/{token}/authenticate/showShare")),
                            "fresh",
                        ),
                    }
                },
            ),
        )
        .route(
            "/index.php/s/{token}/authenticate/showShare",
            get(|headers: HeaderMap| async move {
                if session(&headers) != Some("fresh") {
                    return StatusCode::PRECONDITION_FAILED.into_response();
                }
                let page =
                    format!(r#"<!DOCTYPE html><head data-requesttoken="{REQUEST_TOKEN}"></head>"#);
                ([(header::CONTENT_TYPE, "text/html")], page).into_response()
            })
            .post(
                |State(f): State<Fake>,
                 Path(token): Path<String>,
                 headers: HeaderMap,
                 Form(form): Form<HashMap<String, String>>| async move {
                    if session(&headers) != Some("fresh")
                        || form.get("requesttoken").map(String::as_str) != Some(REQUEST_TOKEN)
                    {
                        return StatusCode::PRECONDITION_FAILED.into_response();
                    }
                    let password = form.get("password").cloned();
                    f.seen
                        .lock()
                        .unwrap()
                        .push((format!("/login/{token}"), password.clone()));
                    if password.as_deref() != share_password(&token) {
                        // The form again, not a redirect.
                        return "Wrong password".into_response();
                    }
                    if token == "away" {
                        return redirect(&f.cross.lock().unwrap().clone());
                    }
                    set_session(
                        redirect(&format!("/index.php/s/{token}")),
                        &format!("in-{token}"),
                    )
                },
            ),
        )
}

/// A WebDAV `PROPFIND` answer: the folder itself and two children.
fn multistatus() -> Response {
    (
        StatusCode::MULTI_STATUS,
        [(header::CONTENT_TYPE, "application/xml; charset=utf-8")],
        r#"<?xml version="1.0"?><d:multistatus xmlns:d="DAV:">
        <d:response><d:href>/f/</d:href></d:response>
        <d:response><d:href>/f/a.mp4</d:href></d:response>
        <d:response><d:href>/f/b.mp4</d:href></d:response></d:multistatus>"#,
    )
        .into_response()
}

/// Answers a folder listing as Nextcloud does: `Depth: 1` is required.
fn list(
    f: &Fake,
    label: &str,
    method: &Method,
    headers: &HeaderMap,
    credentials: Option<(&str, &str)>,
) -> Response {
    let auth = record(f, label, headers);
    if method.as_str() != "PROPFIND" {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    if headers.get("depth").and_then(|d| d.to_str().ok()) != Some("1") {
        return StatusCode::BAD_REQUEST.into_response();
    }
    match credentials {
        Some((user, password)) => needs(auth, &basic(user, password)).unwrap_or_else(multistatus),
        None => multistatus(),
    }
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
        // Announces `n` bytes, then breaks off: only the limit checks on the
        // header are exercised, never gigabytes of data.
        .route(
            "/claims/{n}",
            get(|Path(n): Path<u64>| async move {
                // The pause lets the headers go out before the break.
                let broken = futures_util::stream::once(async {
                    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                    Err(std::io::Error::other("broken off"))
                });
                let body = Body::from_stream(futures_util::StreamExt::chain(
                    futures_util::stream::iter([Ok(axum::body::Bytes::from_static(b"x"))]),
                    broken,
                ));
                (
                    [
                        (header::CONTENT_TYPE, "video/mp4".to_string()),
                        (header::CONTENT_LENGTH, n.to_string()),
                    ],
                    body,
                )
            }),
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
        .route(
            "/doc.pdf",
            get(|| async { ([(header::CONTENT_TYPE, "application/pdf")], "%PDF-1.7") }),
        )
        .route("/untyped", get(|| async { Body::from("no type") }))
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
                    record(&f, &format!("/share/{token}"), &headers);
                    if let Some(denied) = share_denied(&token, &headers) {
                        return denied;
                    }
                    // A file the share's server has elsewhere.
                    if token == "moved" {
                        return redirect(&f.cross.lock().unwrap().clone());
                    }
                    video()
                },
            ),
        )
        .route(
            "/public.php/dav/files/{token}/",
            any(
                |State(f): State<Fake>,
                 method: Method,
                 Path(token): Path<String>,
                 headers: HeaderMap| async move {
                    let label = format!("/list/share/{token}");
                    if let Some(denied) = share_denied(&token, &headers) {
                        record(&f, &label, &headers);
                        return denied;
                    }
                    match token.as_str() {
                        "missing" => StatusCode::NOT_FOUND.into_response(),
                        "broken" => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
                        _ => list(&f, &label, &method, &headers, None),
                    }
                },
            ),
        )
        .route(
            "/remote.php/dav/files/reader/",
            any(
                |State(f): State<Fake>, method: Method, headers: HeaderMap| async move {
                    list(
                        &f,
                        "/list/dav/",
                        &method,
                        &headers,
                        Some(("reader", "app-pw")),
                    )
                },
            ),
        )
        .route(
            "/remote.php/dav/files/reader/{*rest}",
            any(
                |State(f): State<Fake>,
                 method: Method,
                 Path(rest): Path<String>,
                 headers: HeaderMap| async move {
                    if method.as_str() == "PROPFIND" {
                        return list(
                            &f,
                            &format!("/list/dav/{rest}"),
                            &method,
                            &headers,
                            Some(("reader", "app-pw")),
                        );
                    }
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
        .merge(login_routes())
        .with_state(fake.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (addr, fake)
}

async fn app() -> TestApp {
    let settings = DownloadSettings {
        ip_policy: IpPolicy::AllowLoopback,
    };
    TestApp::with_video_downloads(common::in_memory_migrated().await, settings).await
}

/// Edits the event's video qualification: enabled or not, the submission and
/// whether clubs track.
async fn set_settings(app: &TestApp, admin: &str, enabled: bool, submission: &str, tracking: bool) {
    let response = app
        .post(
            "/api/command/edit_video_qualification_settings",
            json!({ "settings": {
                "enabled": enabled, "submission": submission, "club_tracking": tracking,
                "form_source": "bundled", "form_url": null, "instructions": "",
                "event_contacts": [], "federation_representatives": [],
                "federation_representative_groups": [],
                "eligible_act_types": ["single"], "deadline": null,
            }}),
            Some(admin),
        )
        .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
}

async fn set_enabled(app: &TestApp, admin: &str, enabled: bool) {
    set_settings(app, admin, enabled, "upload_auto_mail", true).await;
}

/// The system setting; only a system admin may change it.
async fn set_system_downloads(app: &TestApp, admin: &str, on: bool) {
    let response = app
        .post(
            "/api/command/set_video_downloads",
            json!({ "enabled": on }),
            Some(admin),
        )
        .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
}

/// An admin, a club owner with a first act, the video qualification enabled
/// and the system downloading.
async fn setup(app: &TestApp) -> (String, String, String) {
    let setup = setup_without_system_downloads(app).await;
    set_system_downloads(app, &setup.0, true).await;
    setup
}

async fn setup_without_system_downloads(app: &TestApp) -> (String, String, String) {
    let admin = app.create_admin().await;
    set_enabled(app, &admin, true).await;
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
    let app = app().await;
    let (admin, club, act) = setup_without_system_downloads(&app).await;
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
async fn the_system_switch_is_noticed_without_a_restart() {
    let app = app().await;
    let (admin, club, act) = setup_without_system_downloads(&app).await;
    let (addr, fake) = serve_fake().await;
    save(&app, &club, &act, &format!("http://{addr}/v.mp4"), None).await;
    app.download_videos().await;
    assert!(fake.seen.lock().unwrap().is_empty());

    // Switched on, the queued application is downloaded by the next pass.
    set_system_downloads(&app, &admin, true).await;
    assert_eq!(download_of(&app, &club, &act).await["state"], "queued");
    app.download_videos().await;
    assert_eq!(download_of(&app, &club, &act).await["state"], "ready");

    // Switched off again, a new video is neither fetched nor shown as queued;
    // the copy that exists stays visible.
    let (club2, club_id) = app.create_club_owner("Erika Beispiel", "RC Zwei").await;
    let act2 = app
        .add_single_act(&club2, club_id, "Berta")
        .await
        .to_string();
    set_system_downloads(&app, &admin, false).await;
    save(&app, &club2, &act2, &format!("http://{addr}/v.mp4"), None).await;
    app.download_videos().await;
    assert_eq!(download_of(&app, &club2, &act2).await["state"], "disabled");
    assert_eq!(download_of(&app, &club, &act).await["state"], "ready");
    assert_eq!(
        fake.auth_of("/v.mp4").len(),
        1,
        "only the first was fetched"
    );
}

#[tokio::test]
async fn downloads_follow_the_enabled_qualification_not_the_submission_or_tracking() {
    let app = app().await;
    let (admin, _, _) = setup(&app).await;
    let (addr, fake) = serve_fake().await;
    // Every submission and tracking choice downloads while enabled.
    let (club2, club_id) = app.create_club_owner("Erika Beispiel", "RC Zwei").await;
    let mut acts = vec![];
    for name in ["Berta", "Carla", "Dora"] {
        acts.push(app.add_single_act(&club2, club_id, name).await.to_string());
    }
    set_settings(&app, &admin, true, "club_mail", false).await;
    save(
        &app,
        &club2,
        &acts[0],
        &format!("http://{addr}/v.mp4"),
        None,
    )
    .await;
    set_settings(&app, &admin, true, "upload_club_mail", true).await;
    save(
        &app,
        &club2,
        &acts[1],
        &format!("http://{addr}/v.mp4"),
        None,
    )
    .await;
    // The qualification is switched off before the worker runs: nothing is fetched.
    set_enabled(&app, &admin, false).await;
    app.download_videos().await;
    assert!(fake.seen.lock().unwrap().is_empty());
    let shown = download_of(&app, &club2, &acts[0]).await;
    assert_eq!(shown["state"], "disabled");

    // Enabled again, the queued ones are downloaded whatever the submission.
    set_settings(&app, &admin, true, "club_mail", false).await;
    app.download_videos().await;
    for act in &acts[..2] {
        assert_eq!(download_of(&app, &club2, act).await["state"], "ready");
    }
}

#[tokio::test]
async fn a_public_link_is_downloaded_and_served_privately_with_ranges() {
    let app = app().await;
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
    // Opened in a tab of its own, the browser's player must still reach the
    // bytes with the login: no scripts, but the server's own origin.
    assert_eq!(
        full.headers[header::CONTENT_SECURITY_POLICY],
        "sandbox allow-same-origin"
    );
    let part = media(&app, &admin, &act, Some("bytes=10-19")).await;
    assert_eq!(part.status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(part.bytes, full.bytes[10..20]);
    assert_eq!(
        part.headers[header::CONTENT_RANGE],
        format!("bytes 10-19/{VIDEO_LEN}")
    );

    // Music control and the act's own club may play it; another club, the
    // music check and anonymous users may not.
    let music = app.cookie_for(
        app.create_user_with_roles("Erika Musterfrau", &["music_control"])
            .await,
    );
    assert_eq!(media(&app, &music, &act, None).await.status, StatusCode::OK);
    assert_eq!(media(&app, &club, &act, None).await.status, StatusCode::OK);
    let (other_club, _) = app.create_club_owner("Max Schmidt", "TV Andere").await;
    assert_eq!(
        media(&app, &other_club, &act, None).await.status,
        StatusCode::FORBIDDEN
    );
    let checker = app.cookie_for(
        app.create_user_with_roles("Mia Beispiel", &["music_check"])
            .await,
    );
    assert_eq!(
        media(&app, &checker, &act, None).await.status,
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
async fn anything_but_a_video_fails_without_leaking_the_url() {
    let app = app().await;
    let (_, club, act) = setup(&app).await;
    let (addr, _) = serve_fake().await;
    for (path, message) in [
        ("page", "kein Video"),
        ("doc.pdf", "kein Video"),
        ("untyped", "kein Video"),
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
        assert_eq!(files(&app), 0, "{path}: nothing is kept");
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
    let app = app().await;
    let (admin, club, act) = setup(&app).await;
    let (addr, fake) = serve_fake().await;
    let (other, other_fake) = serve_fake().await;
    let saved = app
        .post(
            "/api/command/save_nextcloud_profile",
            json!({ "scope": "event", "name": "Verband", "instance_url": format!("http://{addr}"),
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
    let app = app().await;
    let (admin, club, act) = setup(&app).await;
    let (addr, fake) = serve_fake().await;
    let root = app
        .post(
            "/api/command/save_video_share_root",
            json!({ "scope": "event", "share_link": format!("http://{addr}/s/tok"),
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
    assert_eq!(fake.logins("tok"), ["share-pw"]);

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
    decide(
        &app,
        &admin,
        &act,
        "confirmed",
        &format!("http://{addr}/s/club"),
    )
    .await;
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
    assert_eq!(fake.logins("tok"), ["share-pw"]);
}

/// Records a decision and the video URL the admin leaves or corrects.
async fn decide(app: &TestApp, admin: &str, act: &str, status: &str, url: &str) {
    let response = app
        .post(
            "/api/command/decide_video_application",
            json!({ "act_id": act, "status": status, "public_note": "", "video_url": url }),
            Some(admin),
        )
        .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
}

#[tokio::test]
async fn an_admin_can_retry_a_failed_download() {
    let app = app().await;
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

/// A club-owned application with a downloaded video and an uploaded PDF,
/// confirmed by the admin. Returns the admin, the club, the act and the URL.
async fn confirmed_with_video_and_pdf(app: &TestApp) -> (String, String, String, String) {
    let (admin, club, act) = setup(app).await;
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
    decide(app, &admin, &act, "confirmed", &url).await;
    (admin, club, act, url)
}

fn pdfs(app: &TestApp) -> usize {
    std::fs::read_dir(app.data_path().join("video_applications"))
        .unwrap()
        .count()
}

async fn first_application(app: &TestApp, admin: &str) -> Value {
    app.get("/api/query/list_video_applications", Some(admin))
        .await
        .body["applications"][0]
        .clone()
}

#[tokio::test]
async fn deleting_the_video_keeps_link_pdf_and_decision_until_a_retry() {
    let app = app().await;
    let (admin, club, act, url) = confirmed_with_video_and_pdf(&app).await;
    assert_eq!((files(&app), pdfs(&app)), (1, 1));

    let body = json!({ "act_id": act });
    let denied = app
        .post(
            "/api/command/delete_video_download",
            body.clone(),
            Some(&club),
        )
        .await;
    assert_eq!(denied.status, StatusCode::FORBIDDEN);
    for _ in 0..2 {
        let deleted = app
            .post(
                "/api/command/delete_video_download",
                body.clone(),
                Some(&admin),
            )
            .await;
        assert_eq!(deleted.status, StatusCode::OK, "{:?}", deleted.body);
    }
    assert_eq!((files(&app), pdfs(&app)), (0, 1));
    assert_eq!(
        media(&app, &admin, &act, None).await.status,
        StatusCode::NOT_FOUND
    );

    let entry = first_application(&app, &admin).await;
    assert_eq!(entry["status"], "confirmed");
    assert_eq!(entry["video_url"], url);
    assert_eq!(entry["has_pdf"], true);
    assert_eq!(entry["download"]["state"], "deleted");
    assert!(entry["download"]["video_deleted_at"].is_string());
    assert!(entry["download"]["pdf_deleted_at"].is_null());
    let kinds: Vec<_> = entry["history"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["kind"].clone())
        .collect();
    assert_eq!(kinds, ["submitted", "decided"]);

    // It stays deleted: the worker does not fetch it again, nor does the
    // club saving the same link.
    app.download_videos().await;
    save(&app, &club, &act, &url, None).await;
    app.download_videos().await;
    assert_eq!(files(&app), 0);
    assert_eq!(download_of(&app, &club, &act).await["state"], "deleted");

    // Only the admin's retry downloads it again.
    let retried = app
        .post("/api/command/retry_video_download", body, Some(&admin))
        .await;
    assert_eq!(retried.status, StatusCode::OK, "{:?}", retried.body);
    app.download_videos().await;
    let download = download_of(&app, &club, &act).await;
    assert_eq!(download["state"], "ready");
    assert!(download["video_deleted_at"].is_null());
    assert_eq!(files(&app), 1);
}

#[tokio::test]
async fn a_new_link_after_deleting_the_video_is_downloaded() {
    let app = app().await;
    let (admin, club, act, _) = confirmed_with_video_and_pdf(&app).await;
    let deleted = app
        .post(
            "/api/command/delete_video_download",
            json!({ "act_id": act }),
            Some(&admin),
        )
        .await;
    assert_eq!(deleted.status, StatusCode::OK, "{:?}", deleted.body);
    let (addr, _) = serve_fake().await;
    let again = save(&app, &club, &act, &format!("http://{addr}/to-video"), None).await;
    assert_eq!(again.body["application"]["status"], "pending");
    assert_eq!(again.body["application"]["download"]["state"], "queued");
    app.download_videos().await;
    assert_eq!(download_of(&app, &club, &act).await["state"], "ready");
}

#[tokio::test]
async fn deleting_the_pdf_keeps_video_and_link_and_a_new_pdf_clears_the_mark() {
    let app = app().await;
    let (admin, club, act, url) = confirmed_with_video_and_pdf(&app).await;

    let body = json!({ "act_id": act });
    let denied = app
        .post(
            "/api/command/delete_video_application_pdf",
            body.clone(),
            Some(&club),
        )
        .await;
    assert_eq!(denied.status, StatusCode::FORBIDDEN);
    for _ in 0..2 {
        let deleted = app
            .post(
                "/api/command/delete_video_application_pdf",
                body.clone(),
                Some(&admin),
            )
            .await;
        assert_eq!(deleted.status, StatusCode::OK, "{:?}", deleted.body);
    }
    assert_eq!((files(&app), pdfs(&app)), (1, 0));
    let entry = first_application(&app, &admin).await;
    assert_eq!(entry["status"], "confirmed");
    assert_eq!(entry["video_url"], url);
    assert_eq!(entry["has_pdf"], false);
    assert_eq!(entry["download"]["state"], "ready");
    assert!(entry["download"]["pdf_deleted_at"].is_string());
    assert!(entry["download"]["video_deleted_at"].is_null());

    // A new PDF counts as a resubmission and clears the mark.
    let response = app
        .post_file_with_fields(
            "/api/command/save_video_application",
            &[("act_id", &act), ("video_url", &url)],
            "b.pdf",
            b"%PDF-1.7 y",
            Some(&club),
        )
        .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    assert_eq!(response.body["application"]["status"], "pending");
    assert_eq!(pdfs(&app), 1);
    let entry = first_application(&app, &admin).await;
    assert_eq!(entry["has_pdf"], true);
    assert!(entry["download"]["pdf_deleted_at"].is_null());
}

#[tokio::test]
async fn a_new_url_replaces_the_downloaded_copy() {
    let app = app().await;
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
    let app = app().await;
    let (admin, club, act) = setup(&app).await;
    let (addr, fake) = serve_fake().await;
    let profile = app
        .post(
            "/api/command/save_nextcloud_profile",
            json!({ "scope": "event", "name": "Verband", "instance_url": format!("http://{addr}"),
                    "username": "reader", "app_password": "app-pw" }),
            Some(&admin),
        )
        .await;
    let root = app
        .post(
            "/api/command/save_video_share_root",
            json!({ "scope": "event", "share_link": format!("http://{addr}/s/map"),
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

#[tokio::test]
async fn system_profiles_and_share_roots_are_used_like_the_events() {
    let app = app().await;
    let (admin, club, act) = setup(&app).await;
    let (addr, fake) = serve_fake().await;
    let profile = app
        .post(
            "/api/command/save_nextcloud_profile",
            json!({ "scope": "system", "name": "Verband", "instance_url": format!("http://{addr}"),
                    "username": "reader", "app_password": "app-pw" }),
            Some(&admin),
        )
        .await;
    assert_eq!(profile.status, StatusCode::OK, "{:?}", profile.body);
    let root = app
        .post(
            "/api/command/save_video_share_root",
            json!({ "scope": "system", "share_link": format!("http://{addr}/s/tok"), "password": "share-pw", "clear_password": false }),
            Some(&admin),
        )
        .await;
    assert_eq!(root.status, StatusCode::OK, "{:?}", root.body);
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
    assert_eq!(fake.logins("tok"), ["share-pw"]);
}

#[tokio::test]
async fn an_admins_url_correction_downloads_the_corrected_video() {
    let app = app().await;
    let (admin, club, act) = setup(&app).await;
    let (addr, _) = serve_fake().await;
    save(&app, &club, &act, &format!("http://{addr}/v.mp4"), None).await;
    app.download_videos().await;
    assert_eq!(download_of(&app, &club, &act).await["state"], "ready");
    assert_eq!(files(&app), 1);

    let corrected = format!("http://{addr}/to-video");
    decide(&app, &admin, &act, "pending", &corrected).await;
    assert_eq!(files(&app), 0, "the old copy goes at once");
    let view = app
        .get(
            &format!("/api/query/get_video_application?act_id={act}"),
            Some(&club),
        )
        .await;
    assert_eq!(view.body["application"]["download"]["state"], "queued");
    assert_eq!(view.body["application"]["video_url"], corrected);
    let kinds: Vec<_> = view.body["application"]["history"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["kind"].clone())
        .collect();
    assert_eq!(kinds, ["submitted", "url_corrected"]);
    app.download_videos().await;
    assert_eq!(download_of(&app, &club, &act).await["state"], "ready");
    assert_eq!(files(&app), 1);

    // The same URL again changes nothing: the copy stays.
    decide(&app, &admin, &act, "pending", &corrected).await;
    assert_eq!(files(&app), 1);
    assert_eq!(download_of(&app, &club, &act).await["state"], "ready");
}

const GIB: u64 = 1 << 30;

async fn set_limits(
    app: &TestApp,
    admin: &str,
    max: Option<i64>,
    cap: Option<i64>,
) -> TestResponse {
    app.post(
        "/api/command/set_video_size_limits",
        json!({ "max_video_gib": max, "storage_cap_gib": cap }),
        Some(admin),
    )
    .await
}

/// The error of the next download of `path` on the fake, after a retry.
async fn failure_of(app: &TestApp, admin: &str, club: &str, act: &str, url: &str) -> String {
    save(app, club, act, url, None).await;
    app.post(
        "/api/command/retry_video_download",
        json!({ "act_id": act }),
        Some(admin),
    )
    .await;
    app.download_videos().await;
    let download = download_of(app, club, act).await;
    assert_eq!(download["state"], "failed", "{download}");
    download["error"].as_str().unwrap().to_string()
}

#[tokio::test]
async fn the_size_limit_is_a_system_setting_with_a_10_gib_default() {
    let app = app().await;
    let (admin, club, act) = setup(&app).await;
    let (addr, _) = serve_fake().await;
    let eleven = format!("http://{addr}/claims/{}", 11 * GIB);
    let nine = format!("http://{addr}/claims/{}", 9 * GIB);

    let e = failure_of(&app, &admin, &club, &act, &eleven).await;
    assert!(e.contains("größer"), "{e}");
    // Under the default, the download starts (and only breaks off later).
    let error = failure_of(&app, &admin, &club, &act, &nine).await;
    assert!(
        !error.contains("größer") && !error.contains("Speicher"),
        "{error}"
    );

    // A lowered limit counts at once, without a restart.
    let set = set_limits(&app, &admin, Some(8), None).await;
    assert_eq!(set.status, StatusCode::OK, "{:?}", set.body);
    assert!(
        failure_of(&app, &admin, &club, &act, &nine)
            .await
            .contains("größer")
    );
    // Empty means the default again.
    set_limits(&app, &admin, None, None).await;
    let error = failure_of(&app, &admin, &club, &act, &nine).await;
    assert!(!error.contains("größer"), "{error}");

    let view = app
        .get("/api/query/get_system_settings", Some(&admin))
        .await;
    assert_eq!(view.body["video_max_size_gib"], Value::Null);
    assert_eq!(view.body["video_max_size_gib_default"], 10);
    set_limits(&app, &admin, Some(3), Some(7)).await;
    let view = app
        .get("/api/query/get_system_settings", Some(&admin))
        .await;
    assert_eq!(view.body["video_max_size_gib"], 3);
    assert_eq!(view.body["video_storage_cap_gib"], 7);
}

#[tokio::test]
async fn the_storage_cap_is_unlimited_by_default_and_counts_all_copies_when_set() {
    let app = app().await;
    let (admin, club, act) = setup(&app).await;
    let (addr, _) = serve_fake().await;
    // A first video is stored; the cap is measured against its size.
    save(&app, &club, &act, &format!("http://{addr}/v.mp4"), None).await;
    app.download_videos().await;
    sqlx::query("UPDATE video_applications SET video_size = ?")
        .bind((GIB - 100) as i64)
        .execute(&app.db)
        .await
        .unwrap();
    let (club2, club_id) = app.create_club_owner("Erika Beispiel", "RC Zwei").await;
    let act2 = app
        .add_single_act(&club2, club_id, "Berta")
        .await
        .to_string();
    let url = |n: u64| format!("http://{addr}/claims/{n}");

    // No cap by default: nothing is "full".
    let error = failure_of(&app, &admin, &club2, &act2, &url(1000)).await;
    assert!(!error.contains("Speicher"), "{error}");

    set_limits(&app, &admin, None, Some(1)).await;
    assert!(
        failure_of(&app, &admin, &club2, &act2, &url(1000))
            .await
            .contains("Speicher")
    );
    let error = failure_of(&app, &admin, &club2, &act2, &url(50)).await;
    assert!(!error.contains("Speicher"), "{error}");

    set_limits(&app, &admin, None, None).await;
    let error = failure_of(&app, &admin, &club2, &act2, &url(1000)).await;
    assert!(!error.contains("Speicher"), "{error}");
}

#[tokio::test]
async fn size_limits_must_be_positive_and_need_the_system_admin() {
    let app = app().await;
    let (admin, club, _) = setup(&app).await;
    for (max, cap) in [(Some(0), None), (None, Some(0)), (Some(-1), None)] {
        let response = set_limits(&app, &admin, max, cap).await;
        assert_eq!(response.status, StatusCode::BAD_REQUEST, "{max:?} {cap:?}");
    }
    assert_eq!(
        set_limits(&app, &club, Some(5), None).await.status,
        StatusCode::FORBIDDEN
    );
}

/// The stored copies the System view reports: count and bytes.
async fn stored(app: &TestApp, admin: &str) -> (Value, Value) {
    let body = app
        .get("/api/query/get_system_settings", Some(admin))
        .await
        .body;
    (
        body["stored_videos"].clone(),
        body["stored_video_bytes"].clone(),
    )
}

async fn delete_all(app: &TestApp, cookie: &str) -> StatusCode {
    app.post(
        "/api/command/delete_all_video_downloads",
        json!({}),
        Some(cookie),
    )
    .await
    .status
}

#[tokio::test]
async fn a_system_admin_deletes_all_copies_once_downloads_are_off() {
    let app = app().await;
    let (admin, club, act, url) = confirmed_with_video_and_pdf(&app).await;
    assert_eq!((files(&app), pdfs(&app)), (1, 1));
    assert_eq!(stored(&app, &admin).await.0, 1);

    // Only while downloads are off, and only for the system admin.
    assert_eq!(delete_all(&app, &admin).await, StatusCode::CONFLICT);
    set_system_downloads(&app, &admin, false).await;
    assert_eq!(delete_all(&app, &club).await, StatusCode::FORBIDDEN);
    assert_eq!(files(&app), 1);

    assert_eq!(delete_all(&app, &admin).await, StatusCode::OK);
    assert_eq!((files(&app), pdfs(&app)), (0, 1));
    assert_eq!(stored(&app, &admin).await, (json!(0), json!(0)));
    let entry = first_application(&app, &admin).await;
    assert_eq!(entry["download"]["state"], "deleted");
    assert_eq!(entry["video_url"], url);
    assert_eq!(entry["status"], "confirmed");
    assert_eq!(entry["has_pdf"], true);
    assert_eq!(download_of(&app, &club, &act).await["state"], "deleted");
}

const TEST_ROOT: &str = "/api/command/test_video_share_root";
const TEST_PROFILE: &str = "/api/command/test_nextcloud_profile";

fn root_body(link: &str, password: Option<&str>) -> Value {
    json!({ "scope": "event", "share_link": link, "password": password,
            "clear_password": false, "profile_id": null, "folder_path": null })
}

fn profile_body(addr: SocketAddr, password: Option<&str>) -> Value {
    json!({ "scope": "event", "name": "Verband", "instance_url": format!("http://{addr}"),
            "username": "reader", "app_password": password })
}

async fn tested(app: &TestApp, admin: &str, path: &str, body: Value) -> Value {
    let response = app.post(path, body, Some(admin)).await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    response.body
}

#[tokio::test]
async fn testing_a_share_root_counts_the_entries_below_the_share() {
    let app = app().await;
    let admin = app.create_admin().await;
    let (addr, fake) = serve_fake().await;
    let link = |token: &str| format!("http://{addr}/s/{token}");

    let result = tested(
        &app,
        &admin,
        TEST_ROOT,
        root_body(&link("tok"), Some("share-pw")),
    )
    .await;
    assert_eq!(result, json!({ "entries": 2, "error": null }));
    assert_eq!(fake.logins("tok"), ["share-pw"]);
    // A share without a password is listed without credentials.
    let open = tested(&app, &admin, TEST_ROOT, root_body(&link("open"), None)).await;
    assert_eq!(open["entries"], 2);
    assert_eq!(fake.auth_of("/list/share/open"), [None]);
    // A password a share doesn't need is never sent.
    let unneeded = tested(&app, &admin, TEST_ROOT, root_body(&link("open"), Some("x"))).await;
    assert_eq!(unneeded["entries"], 2);
    assert!(fake.logins("open").is_empty());
    // Nothing was saved.
    assert_eq!(
        app.get("/api/query/get_video_qualification_settings", Some(&admin))
            .await
            .body["share_roots"],
        json!([])
    );
}

#[tokio::test]
async fn a_mapped_share_root_is_listed_through_the_profiles_folder() {
    let app = app().await;
    let admin = app.create_admin().await;
    let (addr, fake) = serve_fake().await;
    let profile = app
        .post(
            "/api/command/save_nextcloud_profile",
            profile_body(addr, Some("app-pw")),
            Some(&admin),
        )
        .await;
    let mut body = root_body(&format!("http://{addr}/s/map"), None);
    body["profile_id"] = profile.body["id"].clone();
    body["folder_path"] = json!("Videos");
    let result = tested(&app, &admin, TEST_ROOT, body).await;
    assert_eq!(result["entries"], 2, "{result:?}");
    assert_eq!(
        fake.auth_of("/list/dav/Videos/"),
        [Some(basic("reader", "app-pw"))]
    );
    assert!(fake.auth_of("/list/share/map").is_empty());
}

#[tokio::test]
async fn an_empty_password_field_tests_with_the_stored_password() {
    let app = app().await;
    let admin = app.create_admin().await;
    let (addr, _) = serve_fake().await;
    let link = format!("http://{addr}/s/tok");
    let saved = app
        .post(
            "/api/command/save_video_share_root",
            root_body(&link, Some("share-pw")),
            Some(&admin),
        )
        .await;
    let mut body = root_body(&link, None);
    body["id"] = saved.body["id"].clone();
    assert_eq!(
        tested(&app, &admin, TEST_ROOT, body.clone()).await["entries"],
        2
    );
    // A typed password wins; clearing means none.
    body["password"] = json!("typed-wrong");
    assert!(tested(&app, &admin, TEST_ROOT, body.clone()).await["error"].is_string());
    body["password"] = Value::Null;
    body["clear_password"] = json!(true);
    assert!(tested(&app, &admin, TEST_ROOT, body).await["error"].is_string());

    let mut profile = profile_body(addr, None);
    let stored = app
        .post(
            "/api/command/save_nextcloud_profile",
            profile_body(addr, Some("app-pw")),
            Some(&admin),
        )
        .await;
    profile["id"] = stored.body["id"].clone();
    assert_eq!(
        tested(&app, &admin, TEST_PROFILE, profile.clone()).await["entries"],
        2
    );
    profile["app_password"] = json!("typed-wrong");
    assert!(tested(&app, &admin, TEST_PROFILE, profile).await["error"].is_string());
}

#[tokio::test]
async fn testing_a_profile_lists_the_users_top_level() {
    let app = app().await;
    let admin = app.create_admin().await;
    let (addr, fake) = serve_fake().await;
    let result = tested(
        &app,
        &admin,
        TEST_PROFILE,
        profile_body(addr, Some("app-pw")),
    )
    .await;
    assert_eq!(result, json!({ "entries": 2, "error": null }));
    assert_eq!(
        fake.auth_of("/list/dav/"),
        [Some(basic("reader", "app-pw"))]
    );
    // A new profile has no stored password to fall back on.
    let missing = app
        .post(TEST_PROFILE, profile_body(addr, None), Some(&admin))
        .await;
    assert_eq!(missing.status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn a_failed_connection_test_says_why_and_never_echoes_secrets() {
    let app = app().await;
    let admin = app.create_admin().await;
    let (addr, _) = serve_fake().await;
    let closed = {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        listener.local_addr().unwrap()
    };
    let cases = [
        (
            root_body(&format!("http://{addr}/s/tok"), Some("wrong-pw")),
            "Zugangsdaten",
        ),
        (
            root_body(&format!("http://{addr}/s/missing"), None),
            "Nicht gefunden",
        ),
        (
            root_body(&format!("http://{addr}/s/broken"), None),
            "Status 500",
        ),
        (
            root_body("http://169.254.169.254/s/tok", None),
            "nicht erlaubt",
        ),
        (
            root_body(&format!("http://{closed}/s/tok"), None),
            "nicht erreichbar",
        ),
    ];
    for (body, reason) in cases {
        let result = tested(&app, &admin, TEST_ROOT, body).await;
        assert_eq!(result["entries"], Value::Null);
        let error = result["error"].as_str().unwrap();
        assert!(error.contains(reason), "{error}");
        assert!(!result.to_string().contains("wrong-pw"));
    }
    let wrong = tested(
        &app,
        &admin,
        TEST_PROFILE,
        profile_body(addr, Some("wrong-pw")),
    )
    .await;
    assert!(wrong["error"].as_str().unwrap().contains("Zugangsdaten"));
    let not_a_share = app
        .post(
            TEST_ROOT,
            root_body(&format!("http://{addr}/x"), None),
            Some(&admin),
        )
        .await;
    assert_eq!(not_a_share.status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn connection_tests_follow_the_save_commands_permissions() {
    let app = app().await;
    let organizer = app.create_organizer().await;
    let admin = app.create_admin().await;
    let (addr, _) = serve_fake().await;
    let system = |mut body: Value| {
        body["scope"] = json!("system");
        body
    };
    for (path, body) in [
        (TEST_ROOT, root_body(&format!("http://{addr}/s/open"), None)),
        (TEST_PROFILE, profile_body(addr, Some("app-pw"))),
    ] {
        let denied = app.post(path, system(body.clone()), Some(&organizer)).await;
        assert_eq!(denied.status, StatusCode::FORBIDDEN);
        assert_eq!(
            tested(&app, &organizer, path, body.clone()).await["entries"],
            2
        );
        assert_eq!(tested(&app, &admin, path, system(body)).await["entries"], 2);
    }
}

#[tokio::test]
async fn a_share_login_never_leaves_the_shares_origin() {
    let app = app().await;
    let (admin, club, act) = setup(&app).await;
    let (addr, fake) = serve_fake().await;
    let (other, other_fake) = serve_fake().await;
    *fake.cross.lock().unwrap() = format!("http://{other}/v.mp4");

    // The login answers with a redirect elsewhere: not followed.
    let url = format!("http://{addr}/s/away");
    save(&app, &club, &act, &url, Some("club-pw")).await;
    app.download_videos().await;
    assert_eq!(download_of(&app, &club, &act).await["state"], "failed");
    assert!(other_fake.seen.lock().unwrap().is_empty());

    // The login page is elsewhere: the password is not sent.
    let url = format!("http://{addr}/s/leaving");
    save(&app, &club, &act, &url, Some("club-pw")).await;
    app.download_videos().await;
    assert_eq!(download_of(&app, &club, &act).await["state"], "failed");
    assert!(fake.logins("leaving").is_empty());

    let result = tested(&app, &admin, TEST_ROOT, root_body(&url, Some("club-pw"))).await;
    assert_eq!(result["entries"], Value::Null, "{result:?}");

    // The logged in share redirects the file elsewhere: fetched there
    // without the session.
    other_fake.seen.lock().unwrap().clear();
    let url = format!("http://{addr}/s/moved");
    save(&app, &club, &act, &url, Some("club-pw")).await;
    app.download_videos().await;
    assert_eq!(download_of(&app, &club, &act).await["state"], "ready");
    assert_eq!(other_fake.auth_of("/v.mp4"), [None]);
    assert!(other_fake.cookies.lock().unwrap().is_empty());
}
