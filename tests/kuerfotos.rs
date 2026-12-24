//! Integration tests for Kürfotos (#444): photos linked to acts, fetched and
//! kept by the server, from the competition's photo source or a pasted URL.

mod common;

use std::{
    io::Cursor,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use axum::{
    Router,
    body::{Body, Bytes},
    extract::Path,
    http::{StatusCode, header},
    response::{IntoResponse, Redirect},
    routing::get,
};
use common::{TempDir, TestApp};
use einrad_server::{
    ids::ActId,
    kuerfotos,
    photos::PhotosSettings,
    player::{ControllerMessage, Playback, PlaybackState, PlayerHub, PlayerKind},
    reloadable_sqlite::ReloadableSqlite,
    video_download::{DownloadSettings, FetchError, Fetcher, IpPolicy},
};
use futures_util::{StreamExt, stream};
use image::{ImageFormat, RgbImage};
use serde_json::{Value, json};
use tokio::sync::Semaphore;
use uuid::Uuid;

fn encode(width: u32, height: u32, format: ImageFormat) -> Vec<u8> {
    let image = RgbImage::from_fn(width, height, |x, y| {
        image::Rgb([(x % 255) as u8, (y % 255) as u8, 90])
    });
    let mut bytes = Vec::new();
    image
        .write_to(&mut Cursor::new(&mut bytes), format)
        .unwrap();
    bytes
}

fn dimensions(bytes: &[u8]) -> (u32, u32) {
    let image = image::load_from_memory(bytes).unwrap();
    (image.width(), image.height())
}

/// A web server on a free local port that serves photos, until the test
/// ends.
struct Remote {
    base: String,
    /// Whether `/flaky.jpg` is there.
    flaky: Arc<AtomicBool>,
    /// A request for `/slow.png` takes a permit of `asked` and then waits for
    /// one of `answer`.
    asked: Arc<Semaphore>,
    answer: Arc<Semaphore>,
}

impl Remote {
    async fn start() -> Self {
        let flaky = Arc::new(AtomicBool::new(false));
        let flaky_route = flaky.clone();
        let asked = Arc::new(Semaphore::new(0));
        let answer = Arc::new(Semaphore::new(0));
        let (asked_route, answer_route) = (asked.clone(), answer.clone());
        let failing = (
            asked.clone(),
            answer.clone(),
            Arc::new(AtomicBool::new(true)),
        );
        let app = Router::new()
            .route(
                "/fails-once.png",
                get(move || {
                    let (asked, answer, first) = failing.clone();
                    async move {
                        if first.swap(false, Ordering::SeqCst) {
                            asked.add_permits(1);
                            answer.acquire().await.unwrap().forget();
                            return StatusCode::NOT_FOUND.into_response();
                        }
                        encode(30, 20, ImageFormat::Png).into_response()
                    }
                }),
            )
            .route(
                "/slow.png",
                get(move || {
                    let (asked, answer) = (asked_route.clone(), answer_route.clone());
                    async move {
                        asked.add_permits(1);
                        answer.acquire().await.unwrap().forget();
                        encode(30, 20, ImageFormat::Png)
                    }
                }),
            )
            // No length announced: only counting while reading can stop it.
            .route(
                "/endless",
                get(|| async {
                    Body::from_stream(stream::repeat_with(|| {
                        Ok::<_, std::io::Error>(Bytes::from(vec![0u8; 64 * 1024]))
                    }))
                }),
            )
            .route(
                "/drip",
                get(|| async {
                    Body::from_stream(stream::repeat(()).then(|()| async {
                        tokio::time::sleep(Duration::from_millis(20)).await;
                        Ok::<_, std::io::Error>(Bytes::from_static(b"."))
                    }))
                }),
            )
            .route(
                "/to-private",
                get(|| async { Redirect::temporary("http://10.0.0.1/x.jpg") }),
            )
            .route(
                "/to-mapped",
                get(|| async { Redirect::temporary("http://[::ffff:10.0.0.1]/x.jpg") }),
            )
            .route(
                "/big.jpg",
                get(|| async {
                    (
                        [(header::CONTENT_TYPE, "image/jpeg")],
                        encode(3000, 2000, ImageFormat::Jpeg),
                    )
                }),
            )
            .route(
                "/small.png",
                get(|| async {
                    (
                        [(header::CONTENT_TYPE, "image/png")],
                        encode(300, 200, ImageFormat::Png),
                    )
                }),
            )
            // A raw file on GitHub says text/plain; the content tells.
            .route(
                "/plain.png",
                get(|| async {
                    (
                        [(header::CONTENT_TYPE, "text/plain")],
                        encode(300, 200, ImageFormat::Png),
                    )
                }),
            )
            .route("/text", get(|| async { "Das ist kein Bild" }))
            .route(
                "/huge.jpg",
                get(|| async {
                    (
                        [(header::CONTENT_TYPE, "image/jpeg")],
                        vec![0u8; 26 * 1024 * 1024],
                    )
                }),
            )
            .route(
                "/flaky.jpg",
                get(move || {
                    let flaky = flaky_route.clone();
                    async move {
                        if flaky.load(Ordering::SeqCst) {
                            (
                                StatusCode::OK,
                                [(header::CONTENT_TYPE, "image/jpeg")],
                                encode(400, 300, ImageFormat::Jpeg),
                            )
                                .into_response()
                        } else {
                            StatusCode::NOT_FOUND.into_response()
                        }
                    }
                }),
            )
            .route("/to-big", get(|| async { Redirect::temporary("/big.jpg") }))
            .route(
                "/to-ftp",
                get(|| async { Redirect::temporary("ftp://example.org/x.jpg") }),
            )
            .route(
                "/loop/{n}",
                get(|Path(n): Path<u32>| async move {
                    Redirect::temporary(&format!("/loop/{}", n + 1))
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Self {
            base: format!("http://{addr}"),
            flaky,
            asked,
            answer,
        }
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }
}

/// A folder removed again when dropped, used as photo source.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("cup-test-kuerfotos-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn write(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }

    fn settings(&self) -> PhotosSettings {
        PhotosSettings {
            source: self.0.to_string_lossy().into_owned(),
            user: None,
            password: None,
        }
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct Setup {
    app: TestApp,
    admin: String,
    act: ActId,
}

/// Pasted URLs may name localhost, where the tests serve their photos.
async fn loopback_app() -> TestApp {
    let settings = DownloadSettings {
        ip_policy: IpPolicy::AllowLoopback,
    };
    TestApp::with_video_downloads(common::in_memory_migrated().await, settings).await
}

async fn setup() -> Setup {
    start(loopback_app().await).await
}

async fn start(app: TestApp) -> Setup {
    let admin = app.create_admin().await;
    let (owner, club) = app.create_club_owner("Max Müller", "RSV Beispiel").await;
    let act = app.add_single_act(&owner, club, "Erika").await;
    Setup { app, admin, act }
}

impl Setup {
    async fn link_url(&self, act: ActId, url: &str) -> common::TestResponse {
        self.app
            .post(
                "/api/command/link_kuerfoto_url",
                json!({ "act_id": act, "url": url }),
                Some(&self.admin),
            )
            .await
    }

    async fn link_url_ok(&self, url: &str) -> Value {
        let response = self.link_url(self.act, url).await;
        assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
        response.body
    }

    async fn list(&self, act: ActId) -> Vec<Value> {
        let response = self
            .app
            .get(
                &format!("/api/query/list_kuerfotos?act_id={act}"),
                Some(&self.admin),
            )
            .await;
        assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
        response.body.as_array().unwrap().clone()
    }

    async fn command(&self, command: &str, body: Value) -> common::TestResponse {
        self.app
            .post(&format!("/api/command/{command}"), body, Some(&self.admin))
            .await
    }

    async fn image(&self, kuerfoto: &Value) -> common::RawResponse {
        self.app
            .get_raw(
                kuerfoto["image_url"].as_str().unwrap(),
                &[(header::COOKIE, &self.admin)],
            )
            .await
    }

    fn folder(&self, name: &str) -> PathBuf {
        self.app.data_path().join("photos").join(name)
    }

    fn files(&self, folder: &str) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(self.folder(folder))
            .map(|entries| {
                entries
                    .flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }

    async fn row(&self, id: &str) -> (String, String, Option<String>, Option<String>, String) {
        sqlx::query_as(
            "SELECT source_kind, source, original_file, resized_file, status FROM kuerfotos WHERE id = ?",
        )
        .bind(id.parse::<Uuid>().unwrap())
        .fetch_one(&self.app.db)
        .await
        .unwrap()
    }
}

#[tokio::test]
async fn a_pasted_url_is_fetched_and_kept_in_two_copies() {
    let remote = Remote::start().await;
    let setup = setup().await;

    let kuerfoto = setup.link_url_ok(&remote.url("/big.jpg")).await;
    assert_eq!(kuerfoto["status"], "available");
    assert_eq!(kuerfoto["source_kind"], "url");
    assert!(kuerfoto.get("source").is_none(), "a URL may hold a token");

    let id = kuerfoto["id"].as_str().unwrap();
    // A UUIDv7 (ADR 0018).
    assert_eq!(id.parse::<Uuid>().unwrap().get_version_num(), 7);
    let (_, _, original, resized, status) = setup.row(id).await;
    assert_eq!(status, "available");
    let (original, resized) = (original.unwrap(), resized.unwrap());
    // Bare names; the folder follows from the kind (ADR 0026).
    assert!(!original.contains('/') && !resized.contains('/'));
    let original = std::fs::read(setup.folder("original").join(&original)).unwrap();
    let resized = std::fs::read(setup.folder("resized").join(&resized)).unwrap();
    assert_eq!(dimensions(&original), (3000, 2000));
    assert_eq!(dimensions(&resized), (1920, 1280));

    assert_eq!(setup.list(setup.act).await.len(), 1);

    let url = kuerfoto["image_url"].as_str().unwrap();
    let small = setup
        .app
        .get_raw(
            &format!("{url}&thumbnail=true"),
            &[(header::COOKIE, &setup.admin)],
        )
        .await;
    assert_eq!(small.status, StatusCode::OK);
    assert_eq!(dimensions(&small.bytes), (400, 267));
}

#[tokio::test]
async fn a_small_photo_is_not_scaled_up_and_the_content_tells_the_type() {
    let remote = Remote::start().await;
    let setup = setup().await;
    let kuerfoto = setup.link_url_ok(&remote.url("/plain.png")).await;
    assert_eq!(kuerfoto["status"], "available");
    let image = setup.image(&kuerfoto).await;
    assert_eq!(image.status, StatusCode::OK);
    assert_eq!(image.headers[header::CONTENT_TYPE], "image/png");
    assert_eq!(dimensions(&image.bytes), (300, 200));
}

#[tokio::test]
async fn a_photo_from_the_source_is_linked_by_its_location() {
    let folder = Folder::new();
    let path = folder.write("kuer.jpg", &encode(2400, 1200, ImageFormat::Jpeg));
    let db = common::in_memory_migrated().await;
    let app = TestApp::with_photos(db, folder.settings()).await;
    app.sync_photos().await.unwrap();
    let setup = start(app).await;
    let photo_id = setup.app.photos.newest().unwrap().id;

    let response = setup
        .app
        .post(
            "/api/command/link_kuerfoto_from_source",
            json!({ "act_id": setup.act, "photo_id": photo_id }),
            Some(&setup.admin),
        )
        .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    let (kind, source, original, resized, status) =
        setup.row(response.body["id"].as_str().unwrap()).await;
    // The location, not today's hash id.
    assert_eq!(kind, "photo_source");
    assert_eq!(source, path.to_string_lossy());
    assert_ne!(source, photo_id);
    assert_eq!(status, "available");
    let resized = std::fs::read(setup.folder("resized").join(resized.unwrap())).unwrap();
    assert_eq!(dimensions(&resized), (1920, 960));
    let original = std::fs::read(setup.folder("original").join(original.unwrap())).unwrap();
    assert_eq!(original, std::fs::read(path).unwrap());

    let again = setup
        .app
        .post(
            "/api/command/link_kuerfoto_from_source",
            json!({ "act_id": setup.act, "photo_id": photo_id }),
            Some(&setup.admin),
        )
        .await;
    assert_eq!(again.status, StatusCode::CONFLICT, "{:?}", again.body);

    let unknown = setup
        .app
        .post(
            "/api/command/link_kuerfoto_from_source",
            json!({ "act_id": setup.act, "photo_id": "gibt-es-nicht" }),
            Some(&setup.admin),
        )
        .await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn the_same_photo_on_two_acts_is_stored_twice() {
    let remote = Remote::start().await;
    let setup = setup().await;
    let (owner, club) = setup
        .app
        .create_club_owner("Anna Schmidt", "RSV Zwei")
        .await;
    let other = setup.app.add_single_act(&owner, club, "Paula").await;

    let first = setup.link_url_ok(&remote.url("/small.png")).await;
    let second = setup.link_url(other, &remote.url("/small.png")).await.body;
    assert_ne!(first["id"], second["id"]);
    assert_eq!(setup.files("original").len(), 2);
    assert_eq!(setup.files("resized").len(), 2);
    assert_eq!(setup.list(setup.act).await.len(), 1);
    assert_eq!(setup.list(other).await.len(), 1);

    // Without an act, those of all acts.
    let all = setup
        .app
        .get("/api/query/list_kuerfotos", Some(&setup.admin))
        .await;
    assert_eq!(all.body.as_array().unwrap().len(), 2, "{:?}", all.body);

    // An act's Kürfotos are a set.
    let again = setup.link_url(setup.act, &remote.url("/small.png")).await;
    assert_eq!(again.status, StatusCode::CONFLICT, "{:?}", again.body);
    assert_eq!(setup.list(setup.act).await.len(), 1);
    assert_eq!(setup.files("original").len(), 2);
}

#[tokio::test]
async fn urls_other_than_http_are_refused() {
    let setup = setup().await;
    for url in [
        "ftp://example.org/a.jpg",
        "file:///etc/passwd",
        "kein url",
        "",
    ] {
        let response = setup.link_url(setup.act, url).await;
        assert_eq!(
            response.status,
            StatusCode::BAD_REQUEST,
            "{url}: {:?}",
            response.body
        );
    }
    assert!(setup.list(setup.act).await.is_empty());
}

#[tokio::test]
async fn a_photo_that_cannot_be_fetched_stays_linked_and_a_retry_fetches_it() {
    let remote = Remote::start().await;
    let setup = setup().await;

    for path in [
        "/missing",
        "/text",
        "/huge.jpg",
        "/endless",
        "/to-ftp",
        "/loop/0",
    ] {
        let kuerfoto = setup.link_url_ok(&remote.url(path)).await;
        assert_eq!(kuerfoto["status"], "unreachable", "{path}");
        assert!(
            kuerfoto["error"].as_str().is_some_and(|e| !e.is_empty()),
            "{path}"
        );
    }
    assert_eq!(setup.list(setup.act).await.len(), 6);
    assert!(setup.files("original").is_empty());
    assert!(setup.files("resized").is_empty());

    let flaky = setup.link_url_ok(&remote.url("/flaky.jpg")).await;
    assert_eq!(flaky["status"], "unreachable");
    let id = flaky["id"].as_str().unwrap();
    let retry = |id: &str| {
        setup.app.post(
            "/api/command/retry_kuerfoto",
            json!({ "id": id }),
            Some(&setup.admin),
        )
    };
    assert_eq!(retry(id).await.body["status"], "unreachable");

    remote.flaky.store(true, Ordering::SeqCst);
    let retried = retry(id).await;
    assert_eq!(retried.status, StatusCode::OK, "{:?}", retried.body);
    assert_eq!(retried.body["status"], "available");
    assert_eq!(retried.body["error"], Value::Null);
    assert_eq!(setup.files("original").len(), 1);
    assert_eq!(setup.files("resized").len(), 1);

    // Retrying an available one fetches it again, replacing its files.
    assert_eq!(retry(id).await.body["status"], "available");
    assert_eq!(setup.files("original").len(), 1);
    assert_eq!(setup.files("resized").len(), 1);

    assert_eq!(
        retry(&Uuid::now_v7().to_string()).await.status,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn a_redirect_is_followed() {
    let remote = Remote::start().await;
    let setup = setup().await;
    let kuerfoto = setup.link_url_ok(&remote.url("/to-big")).await;
    assert_eq!(kuerfoto["status"], "available");
}

#[tokio::test]
async fn a_photo_that_disappears_from_the_source_is_unreachable_until_it_is_back() {
    let folder = Folder::new();
    let path = folder.write("kuer.png", &encode(200, 100, ImageFormat::Png));
    let db = common::in_memory_migrated().await;
    let app = TestApp::with_photos(db, folder.settings()).await;
    app.sync_photos().await.unwrap();
    let setup = start(app).await;
    let photo_id = setup.app.photos.newest().unwrap().id;

    // Gone between the listing and the link.
    std::fs::remove_file(&path).unwrap();
    let linked = setup
        .command(
            "link_kuerfoto_from_source",
            json!({ "act_id": setup.act, "photo_id": photo_id }),
        )
        .await
        .body;
    assert_eq!(linked["status"], "unreachable", "{linked}");
    assert_eq!(setup.list(setup.act).await.len(), 1);

    let retry = json!({ "id": linked["id"] });
    folder.write("kuer.png", &encode(200, 100, ImageFormat::Png));
    let back = setup.command("retry_kuerfoto", retry.clone()).await.body;
    assert_eq!(back["status"], "available", "{back}");

    // The server has its copy now: losing the source costs nothing.
    std::fs::remove_file(&path).unwrap();
    let gone = setup.command("retry_kuerfoto", retry.clone()).await.body;
    assert_eq!(gone["status"], "available", "{gone}");
    assert!(gone["error"].is_string());
    assert_eq!(setup.list(setup.act).await[0]["error"], Value::Null);

    // The same location in another photo source is another photo.
    folder.write("kuer.png", &encode(200, 100, ImageFormat::Png));
    let mut other = folder.settings();
    other.source.push('/');
    setup.app.photos.configure(Some(&other));
    let other = setup.command("retry_kuerfoto", retry).await.body;
    assert!(
        other["error"].as_str().unwrap().contains("Fotoquelle"),
        "{other}"
    );
}

#[tokio::test]
async fn a_missing_resized_copy_is_rebuilt_from_the_original() {
    let remote = Remote::start().await;
    let setup = setup().await;
    let kuerfoto = setup.link_url_ok(&remote.url("/big.jpg")).await;
    let id = kuerfoto["id"].as_str().unwrap();
    let (_, _, _, resized, _) = setup.row(id).await;
    let resized = setup.folder("resized").join(resized.unwrap());
    std::fs::remove_file(&resized).unwrap();

    let image = setup.image(&kuerfoto).await;
    assert_eq!(image.status, StatusCode::OK);
    assert_eq!(image.headers[header::CONTENT_TYPE], "image/jpeg");
    assert_eq!(dimensions(&image.bytes), (1920, 1280));
    assert!(resized.is_file(), "the rebuilt copy is stored again");
}

#[tokio::test]
async fn unlinking_deletes_the_row_and_both_files() {
    let remote = Remote::start().await;
    let setup = setup().await;
    let kuerfoto = setup.link_url_ok(&remote.url("/small.png")).await;
    assert_eq!(setup.files("original").len(), 1);

    let response = setup
        .app
        .post(
            "/api/command/unlink_kuerfoto",
            json!({ "id": kuerfoto["id"] }),
            Some(&setup.admin),
        )
        .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    assert!(setup.list(setup.act).await.is_empty());
    assert!(setup.files("original").is_empty());
    assert!(setup.files("resized").is_empty());
    let again = setup
        .app
        .post(
            "/api/command/unlink_kuerfoto",
            json!({ "id": kuerfoto["id"] }),
            Some(&setup.admin),
        )
        .await;
    assert_eq!(again.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn deleting_the_act_deletes_its_kuerfotos_and_their_files() {
    let remote = Remote::start().await;
    let app = loopback_app().await;
    let admin = app.create_admin().await;
    let (owner, club) = app.create_club_owner("Max Müller", "RSV Beispiel").await;
    let rider = app
        .add_rider(&owner, common::rider_body(club, "Erika", true, false))
        .await;
    let act = app.act_of(rider).await;
    let setup = Setup { app, admin, act };
    setup.link_url_ok(&remote.url("/small.png")).await;
    setup.link_url_ok(&remote.url("/big.jpg")).await;
    assert_eq!(setup.files("original").len(), 2);

    // A rider with a second act, deleted as a whole below.
    let other = setup
        .app
        .add_rider(&owner, common::rider_body(club, "Paula", true, false))
        .await;
    let other_act = setup.app.act_of(other).await;
    setup.link_url(other_act, &remote.url("/small.png")).await;

    // The rider's single goes, and the act with it.
    let response = setup
        .app
        .post(
            "/api/command/set_single",
            json!({ "rider_id": rider, "single": false }),
            Some(&setup.admin),
        )
        .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    // A group, deleted by its club.
    let group = setup.app.create_group(&owner, club, "Wirbelwind").await;
    setup.link_url(group, &remote.url("/small.png")).await;
    let response = setup
        .command("delete_club_group", json!({ "act_id": group }))
        .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);

    let response = setup
        .command("delete_rider", json!({ "rider_id": other }))
        .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM kuerfotos")
        .fetch_one(&setup.app.db)
        .await
        .unwrap();
    assert_eq!(left, 0);

    // The server removes the files (at startup and regularly).
    kuerfotos::remove_trashed_files(&setup.app.db, setup.app.data_path())
        .await
        .unwrap();
    assert!(setup.files("original").is_empty());
    assert!(setup.files("resized").is_empty());
}

#[tokio::test]
async fn the_server_fetches_no_internal_addresses() {
    let remote = Remote::start().await;
    let policy = IpPolicy::Strict;
    // The test server listens on 127.0.0.1.
    for url in [
        remote.url("/small.png"),
        "http://localhost/x.png".into(),
        "http://169.254.169.254/latest/meta-data".into(),
        "http://[::1]/x.png".into(),
        "http://[::ffff:127.0.0.1]/x.png".into(),
        "http://2130706433/x.png".into(),
        "http://192.168.1.1/x.png".into(),
    ] {
        let error = kuerfotos::fetch_url(&url, policy).await.unwrap_err();
        assert!(error.contains("nicht erlaubt"), "{url}: {error}");
    }

    // Also after a redirect.
    for path in ["/to-private", "/to-mapped"] {
        let error = kuerfotos::fetch_url(&remote.url(path), IpPolicy::AllowLoopback)
            .await
            .unwrap_err();
        assert!(error.contains("nicht erlaubt"), "{path}: {error}");
    }
}

#[tokio::test]
async fn a_slow_server_runs_into_the_time_limit() {
    let remote = Remote::start().await;
    let fetcher = Fetcher::new(IpPolicy::AllowLoopback).unwrap();
    let fetched = fetcher
        .fetch_bytes(&remote.url("/drip"), 1 << 20, Duration::from_millis(300))
        .await;
    assert_eq!(fetched, Err(FetchError::Timeout));
}

#[tokio::test]
async fn the_fetch_goes_on_when_the_client_disconnects() {
    let remote = Remote::start().await;
    let setup = setup().await;
    let url = remote.url("/slow.png");
    // The request is dropped mid-fetch.
    tokio::select! {
        response = setup.link_url(setup.act, &url) => panic!("{:?}", response.body),
        permit = remote.asked.acquire() => permit.unwrap().forget(),
    }
    // Until the fetch is done, and if the server stops now, a retry is
    // possible.
    assert_eq!(setup.list(setup.act).await[0]["status"], "unreachable");

    remote.answer.add_permits(1);
    tokio::time::timeout(Duration::from_secs(10), async {
        while setup.list(setup.act).await[0]["status"] != "available" {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn a_link_that_fails_late_does_not_undo_a_retry() {
    let remote = Remote::start().await;
    let setup = setup().await;
    // Answers the first request with an error once a permit is there, the
    // next one with the photo.
    let url = remote.url("/fails-once.png");
    let retry = async {
        remote.asked.acquire().await.unwrap().forget();
        let id = setup.list(setup.act).await[0]["id"].clone();
        let retried = setup.command("retry_kuerfoto", json!({ "id": id })).await;
        remote.answer.add_permits(1);
        retried
    };
    let (linked, retried) = tokio::join!(setup.link_url(setup.act, &url), retry);
    assert_eq!(retried.body["status"], "available", "{:?}", retried.body);
    assert_eq!(linked.body["status"], "available", "{:?}", linked.body);
    assert_eq!(setup.list(setup.act).await[0]["status"], "available");
}

#[tokio::test]
async fn an_act_deleted_during_the_fetch_leaves_no_files() {
    let remote = Remote::start().await;
    let setup = setup().await;
    let url = remote.url("/slow.png");
    let delete = async {
        remote.asked.acquire().await.unwrap().forget();
        sqlx::query("DELETE FROM acts WHERE id = ?")
            .bind(setup.act)
            .execute(&setup.app.db)
            .await
            .unwrap();
        remote.answer.add_permits(1);
    };
    let (response, ()) = tokio::join!(setup.link_url(setup.act, &url), delete);
    assert_eq!(
        response.status,
        StatusCode::NOT_FOUND,
        "{:?}",
        response.body
    );
    assert!(setup.files("original").is_empty());
    assert!(setup.files("resized").is_empty());

    let gone = setup.link_url(setup.act, &remote.url("/small.png")).await;
    assert_eq!(gone.status, StatusCode::NOT_FOUND, "{:?}", gone.body);
}

#[tokio::test]
async fn two_retries_at_once_leave_one_set_of_files() {
    let remote = Remote::start().await;
    let setup = setup().await;
    let kuerfoto = setup.link_url_ok(&remote.url("/big.jpg")).await;
    let body = json!({ "id": kuerfoto["id"] });
    let (first, second) = tokio::join!(
        setup.command("retry_kuerfoto", body.clone()),
        setup.command("retry_kuerfoto", body.clone())
    );
    assert_eq!(first.body["status"], "available", "{:?}", first.body);
    assert_eq!(second.body["status"], "available", "{:?}", second.body);
    // No leftover `.part` either.
    assert_eq!(setup.files("original").len(), 1);
    assert_eq!(setup.files("resized").len(), 1);
}

#[tokio::test]
async fn a_file_that_cannot_be_removed_is_tried_again() {
    let remote = Remote::start().await;
    let setup = setup().await;
    let kuerfoto = setup.link_url_ok(&remote.url("/small.png")).await;
    // A folder where the file was can't be removed as a file.
    let resized = setup.folder("resized").join(&setup.files("resized")[0]);
    std::fs::remove_file(&resized).unwrap();
    std::fs::create_dir(&resized).unwrap();
    let trash = || async {
        kuerfotos::remove_trashed_files(&setup.app.db, setup.app.data_path())
            .await
            .unwrap();
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM kuerfoto_trash")
            .fetch_one(&setup.app.db)
            .await
            .unwrap()
    };

    setup
        .command("unlink_kuerfoto", json!({ "id": kuerfoto["id"] }))
        .await;
    assert_eq!(trash().await, 1);
    std::fs::remove_dir(&resized).unwrap();
    assert_eq!(trash().await, 0);
}

#[tokio::test]
async fn after_a_restore_a_kuerfoto_without_files_can_be_fetched_again() {
    let dir = TempDir::new();
    // A real file, as in production: the restore swaps it.
    let db = einrad_server::reloadable_sqlite::connect(&format!(
        "sqlite://{}?mode=rwc",
        dir.0.join("db.sqlite").display()
    ))
    .await
    .unwrap();
    sqlx::migrate!("./migrations").run(&db).await.unwrap();
    let app = TestApp::with_db_dir(db, &dir.0).await;
    let folder = Folder::new();
    folder.write("kuer.png", &encode(200, 100, ImageFormat::Png));
    app.photos.configure(Some(&folder.settings()));
    app.photos.refresh().await.unwrap();
    let photo_id = app.photos.newest().unwrap().id;
    let setup = start(app).await;

    let kuerfoto = setup
        .command(
            "link_kuerfoto_from_source",
            json!({ "act_id": setup.act, "photo_id": photo_id }),
        )
        .await
        .body;
    assert_eq!(kuerfoto["status"], "available", "{kuerfoto}");
    let backup = setup.command("create_db_backup", json!({})).await.body;
    setup
        .command("unlink_kuerfoto", json!({ "id": kuerfoto["id"] }))
        .await;
    let restored = setup
        .command(
            "restore_db_backup",
            json!({ "filename": backup["filename"], "force": false }),
        )
        .await;
    assert_eq!(restored.status, StatusCode::OK, "{:?}", restored.body);

    // The row is back, the files aren't.
    let listed = setup.list(setup.act).await;
    assert_eq!(listed[0]["status"], "unreachable", "{listed:?}");
    assert_eq!(setup.image(&listed[0]).await.status, StatusCode::NOT_FOUND);
    let retried = setup
        .command("retry_kuerfoto", json!({ "id": kuerfoto["id"] }))
        .await;
    assert_eq!(retried.body["status"], "available", "{:?}", retried.body);
    assert_eq!(setup.image(&listed[0]).await.status, StatusCode::OK);
}

#[tokio::test]
async fn who_may_do_what() {
    let remote = Remote::start().await;
    let setup = setup().await;
    let kuerfoto = setup.link_url_ok(&remote.url("/small.png")).await;
    let id = kuerfoto["id"].as_str().unwrap();
    let cookie_of = |roles: &'static [&'static str]| {
        let app = &setup.app;
        async move {
            let user = app
                .create_user_with_roles(&format!("Nutzer {}", Uuid::new_v4()), roles)
                .await;
            app.cookie_for(user)
        }
    };
    let link = |cookie: Option<String>| {
        let setup = &setup;
        // Another address each time: an act has a photo once.
        let url = remote.url(&format!("/small.png?{}", Uuid::new_v4()));
        async move {
            setup
                .app
                .post(
                    "/api/command/link_kuerfoto_url",
                    json!({ "act_id": setup.act, "url": url }),
                    cookie.as_deref(),
                )
                .await
                .status
        }
    };
    // Linking, unlinking and retrying need ManageActPhotos: Fotograf and
    // music control.
    assert_eq!(link(None).await, StatusCode::UNAUTHORIZED);
    assert_eq!(
        link(Some(cookie_of(&["treasurer"]).await)).await,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        link(Some(cookie_of(&["moderation"]).await)).await,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        link(Some(cookie_of(&["photographer"]).await)).await,
        StatusCode::OK
    );
    assert_eq!(
        link(Some(cookie_of(&["music_control"]).await)).await,
        StatusCode::OK
    );
    let treasurer = cookie_of(&["treasurer"]).await;
    for (command, body) in [
        ("unlink_kuerfoto", json!({ "id": id })),
        ("retry_kuerfoto", json!({ "id": id })),
        (
            "link_kuerfoto_from_source",
            json!({ "act_id": setup.act, "photo_id": "x" }),
        ),
    ] {
        let status = setup
            .app
            .post(&format!("/api/command/{command}"), body, Some(&treasurer))
            .await
            .status;
        assert_eq!(status, StatusCode::FORBIDDEN, "{command}");
    }

    // Listing and the image need ViewUnpublishedStartlist or ControlMusic.
    let read = |cookie: Option<String>| {
        let setup = &setup;
        async move {
            let headers: Vec<(header::HeaderName, &str)> = cookie
                .iter()
                .map(|c| (header::COOKIE, c.as_str()))
                .collect();
            let list = setup
                .app
                .get(
                    &format!("/api/query/list_kuerfotos?act_id={}", setup.act),
                    cookie.as_deref(),
                )
                .await
                .status;
            let image = setup
                .app
                .get_raw(&format!("/api/query/get_kuerfoto_image?id={id}"), &headers)
                .await
                .status;
            (list, image)
        }
    };
    assert_eq!(
        read(None).await,
        (StatusCode::UNAUTHORIZED, StatusCode::UNAUTHORIZED)
    );
    assert_eq!(
        read(Some(treasurer.clone())).await,
        (StatusCode::FORBIDDEN, StatusCode::FORBIDDEN)
    );
    for role in ["photographer", "moderation", "music_control", "jury_lead"] {
        let cookie = cookie_of(match role {
            "photographer" => &["photographer"],
            "moderation" => &["moderation"],
            "music_control" => &["music_control"],
            _ => &["jury_lead"],
        })
        .await;
        assert_eq!(
            read(Some(cookie)).await,
            (StatusCode::OK, StatusCode::OK),
            "{role}"
        );
    }
}

#[tokio::test]
async fn kuerfotos_are_not_in_the_competition_file() {
    let remote = Remote::start().await;
    let setup = setup().await;
    setup.link_url_ok(&remote.url("/small.png")).await;
    let export = setup
        .app
        .get("/api/query/export_competition", Some(&setup.admin))
        .await;
    let text = export.body.to_string();
    assert!(!text.contains("small.png"), "{text}");
    assert!(!text.to_lowercase().contains("kuerfoto"), "{text}");
}

/// Kürfotos on the info board during award ceremonies (#448).
struct Ceremony {
    setup: Setup,
    remote: Remote,
    /// The device cookie of a paired board.
    board: String,
    other_act: ActId,
    /// The award group with both acts, tied for the first place.
    group: Value,
}

impl Ceremony {
    /// Two acts with photos (the first has two), a paired board and an award
    /// entry that hasn't started.
    async fn start() -> Self {
        let remote = Remote::start().await;
        let app = loopback_app().await;
        let admin = app.create_admin().await;
        let (owner, club) = app.create_club_owner("Max Müller", "RSV Beispiel").await;
        let act = app.add_single_act(&owner, club, "Erika").await;
        let other_act = app.add_single_act(&owner, club, "Paula").await;
        let setup = Setup { app, admin, act };
        setup.link_url_ok(&remote.url("/small.png")).await;
        setup.link_url_ok(&remote.url("/big.jpg")).await;
        setup.link_url(other_act, &remote.url("/small.png")).await;
        sqlx::query("DELETE FROM timeplan")
            .execute(&setup.app.db)
            .await
            .unwrap();
        for label in ["Siegerehrung", "Ehrung der Jury"] {
            let response = setup
                .command(
                    "add_timeplan_entry",
                    json!({
                        "kind": "custom", "label": label, "duration_seconds": 600,
                        "earliest_start_time": "2026-04-19T09:00:00Z",
                    }),
                )
                .await;
            assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
        }
        let board = paired_board(&setup.app, &setup.admin).await;
        let saved = setup
            .command("save_award_group", json!({ "id": null, "name": "U15" }))
            .await;
        assert_eq!(saved.status, StatusCode::OK, "{:?}", saved.body);
        let group = saved.body["id"].clone();
        for act_id in [setup.act, other_act] {
            setup
                .app
                .player_hub
                .command(ControllerMessage::QueueAdd {
                    act_id,
                    group_id: Some(serde_json::from_value(group.clone()).unwrap()),
                })
                .await
                .unwrap();
        }
        for entry in setup.app.player_hub.subscribe().0.awards.queue {
            let response = setup
                .command(
                    "set_award_place",
                    json!({ "entry_id": entry.id, "place": 1 }),
                )
                .await;
            assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
        }
        Self {
            group,
            setup,
            remote,
            board,
            other_act,
        }
    }

    async fn step(&self, command: &str) {
        let response = self.setup.command(command, json!(null)).await;
        assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    }

    /// Puts the act's place on the ceremony screen, or "Siegerehrung".
    async fn show(&self, act_id: Option<ActId>) -> Result<(), String> {
        let admin = Some(self.setup.admin.as_str());
        let awards = self
            .setup
            .app
            .get("/api/query/get_awards", admin)
            .await
            .body;
        let to = act_id.map(|act_id| {
            // An act that is gone keeps the step it had.
            let entry = awards["queue"]
                .as_array()
                .unwrap()
                .iter()
                .find(|e| e["act_id"] == json!(act_id))
                .unwrap();
            json!({ "group_id": self.group, "entry_id": entry["id"] })
        });
        let response = self
            .setup
            .command("show_award", json!({ "from": awards["screen"], "to": to }))
            .await;
        if response.status == StatusCode::OK {
            Ok(())
        } else {
            Err(response.body.to_string())
        }
    }

    /// The photos the board is told to show.
    async fn shown(&self) -> Vec<String> {
        let response = self
            .setup
            .app
            .get("/api/query/get_award_screen", Some(&self.board))
            .await;
        assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
        serde_json::from_value(response.body["screen"]["entry"]["photos"].clone())
            .unwrap_or_default()
    }

    /// The act on the screen, as the controllers see it.
    async fn controllers_see(&self) -> Option<ActId> {
        self.setup.app.player_hub.load_queue().await.unwrap();
        let awards = self.setup.app.player_hub.subscribe().0.awards;
        let entry = awards.screen?.entry_id?;
        awards
            .queue
            .iter()
            .find(|e| e.id == entry)
            .map(|e| e.act_id)
    }

    async fn image_of(&self, url: &str, cookie: &str) -> common::RawResponse {
        self.setup
            .app
            .get_raw(url, &[(header::COOKIE, cookie)])
            .await
    }

    async fn urls_of(&self, act: ActId) -> Vec<String> {
        self.setup
            .list(act)
            .await
            .iter()
            .map(|k| k["image_url"].as_str().unwrap().to_owned())
            .collect()
    }
}

/// Pairs a board and returns its device cookie.
async fn paired_board(app: &TestApp, admin: &str) -> String {
    let cookie = |response: &common::TestResponse, name: &str| {
        response
            .headers
            .get_all(header::SET_COOKIE)
            .iter()
            .map(|c| c.to_str().unwrap().split(';').next().unwrap().to_owned())
            .find(|c| c.starts_with(&format!("{name}=")))
            .unwrap()
    };
    let code = app
        .post("/api/command/request_pairing_code", json!({}), None)
        .await;
    let pairing = cookie(&code, "display_pairing");
    let paired = app
        .post(
            "/api/command/pair_display",
            json!({ "pin": code.body["pin"], "name": "Halle" }),
            Some(admin),
        )
        .await;
    assert_eq!(paired.status, StatusCode::OK, "{:?}", paired.body);
    let polled = app
        .post("/api/command/poll_display", json!({}), Some(&pairing))
        .await;
    cookie(&polled, "display")
}

#[tokio::test]
async fn kuerfotos_can_only_be_shown_during_an_award_entry() {
    let ceremony = Ceremony::start().await;
    assert!(ceremony.show(Some(ceremony.setup.act)).await.is_err());
    assert_eq!(ceremony.controllers_see().await, None);
    assert!(ceremony.shown().await.is_empty());

    ceremony.step("timeplan_forward").await;
    ceremony.show(Some(ceremony.setup.act)).await.unwrap();
    assert_eq!(ceremony.controllers_see().await, Some(ceremony.setup.act));
}

#[tokio::test]
async fn a_state_without_the_ceremony_takes_the_photos_off_the_board() {
    let ceremony = Ceremony::start().await;
    ceremony.step("timeplan_forward").await;
    let act = ceremony.setup.act;
    let state = |name: &'static str, id: Value, blocks: &[&str]| {
        json!({ "id": id, "name": name, "mode": "together",
            "rotation_seconds": null, "blocks": blocks })
    };
    let ok = |command: &'static str, body: Value| {
        let ceremony = &ceremony;
        async move {
            let response = ceremony.setup.command(command, body).await;
            assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
            response.body
        }
    };
    let states = ceremony
        .setup
        .app
        .get(
            "/api/query/list_info_board_states",
            Some(&ceremony.setup.admin),
        )
        .await
        .body;
    let clock = states
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == "Nur Uhr")
        .unwrap()["id"]
        .clone();
    let own = ok(
        "save_info_board_state",
        state("Ehrung", Value::Null, &["award"]),
    )
    .await["id"]
        .clone();
    let entry = ceremony
        .setup
        .app
        .get("/api/query/list_timeplan", Some(&ceremony.setup.admin))
        .await
        .body[0]
        .clone();
    let choose = |state: Value| {
        json!({ "id": entry["id"], "kind": "custom", "label": entry["label"],
            "duration_seconds": entry["duration_seconds"],
            "earliest_start_time": entry["earliest_start_time"],
            "info_board_state_id": state })
    };

    // The entry gets a state without the ceremony.
    ceremony.show(Some(act)).await.unwrap();
    ok("edit_timeplan_entry", choose(clock)).await;
    assert_eq!(ceremony.controllers_see().await, None);
    assert!(ceremony.show(Some(act)).await.is_err());

    // The entry's state loses the block.
    ok("edit_timeplan_entry", choose(own.clone())).await;
    ceremony.show(Some(act)).await.unwrap();
    ok("save_info_board_state", state("Ehrung", own, &["clock"])).await;
    assert_eq!(ceremony.controllers_see().await, None);
    assert!(ceremony.show(Some(act)).await.is_err());
}

#[tokio::test]
async fn a_break_with_the_ceremony_block_shows_photos() {
    let ceremony = Ceremony::start().await;
    sqlx::query("DELETE FROM timeplan")
        .execute(&ceremony.setup.app.db)
        .await
        .unwrap();
    let block = ceremony
        .setup
        .command(
            "add_timeplan_entry",
            json!({ "kind": "acts", "label": "Ehrungen", "duration_seconds": null,
                "earliest_start_time": "2026-04-19T09:00:00Z" }),
        )
        .await;
    assert_eq!(block.status, StatusCode::OK, "{:?}", block.body);
    let states = ceremony
        .setup
        .app
        .get(
            "/api/query/list_info_board_states",
            Some(&ceremony.setup.admin),
        )
        .await
        .body;
    let award = states
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == "Siegerehrung")
        .unwrap()["id"]
        .clone();
    let order = ceremony
        .setup
        .command(
            "set_block_order",
            json!({ "timeplan_id": block.body["id"], "slots": [{ "Break": { "id": null,
                "label": "Ehrung", "duration_seconds": 600, "info_board_state_id": award } },
                // A block without any start is skipped.
                { "Act": { "act_id": ceremony.setup.act } }] }),
        )
        .await;
    assert_eq!(order.status, StatusCode::OK, "{:?}", order.body);
    ceremony.step("timeplan_forward").await;
    ceremony.show(Some(ceremony.setup.act)).await.unwrap();
}

#[tokio::test]
async fn the_board_gets_the_shown_acts_photos_and_switches_and_hides() {
    let ceremony = Ceremony::start().await;
    ceremony.step("timeplan_forward").await;
    let first = ceremony.urls_of(ceremony.setup.act).await;
    let second = ceremony.urls_of(ceremony.other_act).await;
    // Nothing until shown by hand, and then only that act's images.
    assert!(ceremony.shown().await.is_empty());
    for url in &first {
        let image = ceremony.image_of(url, &ceremony.board).await;
        assert_eq!(image.status, StatusCode::FORBIDDEN);
    }
    ceremony.show(Some(ceremony.setup.act)).await.unwrap();
    assert_eq!(ceremony.shown().await, first);
    let image = ceremony.image_of(&first[0], &ceremony.board).await;
    assert_eq!(image.status, StatusCode::OK);
    let image = ceremony.image_of(&second[0], &ceremony.board).await;
    assert_eq!(image.status, StatusCode::FORBIDDEN);

    ceremony.show(Some(ceremony.other_act)).await.unwrap();
    assert_eq!(ceremony.shown().await, second);
    let image = ceremony.image_of(&first[0], &ceremony.board).await;
    assert_eq!(image.status, StatusCode::FORBIDDEN);

    ceremony.show(None).await.unwrap();
    assert!(ceremony.shown().await.is_empty());
    let image = ceremony.image_of(&second[0], &ceremony.board).await;
    assert_eq!(image.status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn any_login_is_a_board_and_nobody_else_is() {
    let ceremony = Ceremony::start().await;
    ceremony.step("timeplan_forward").await;
    ceremony.show(Some(ceremony.setup.act)).await.unwrap();
    let url = ceremony.urls_of(ceremony.setup.act).await.remove(0);
    let treasurer = ceremony
        .setup
        .app
        .create_user_with_roles("Kasse", &["treasurer"])
        .await;
    let treasurer = ceremony.setup.app.cookie_for(treasurer);
    assert_eq!(
        ceremony.image_of(&url, &treasurer).await.status,
        StatusCode::OK
    );
    // A paired board whose old login cookie no longer counts.
    let expired = format!("jwt=expired; {}", ceremony.board);
    assert_eq!(
        ceremony.image_of(&url, &expired).await.status,
        StatusCode::OK
    );
    let list = ceremony
        .setup
        .app
        .get("/api/query/get_award_screen", Some(&expired))
        .await;
    assert_eq!(list.status, StatusCode::OK, "{:?}", list.body);
    // A paired browser keeps its user's rights.
    ceremony.show(None).await.unwrap();
    let both = format!("{}; {}", ceremony.setup.admin, ceremony.board);
    assert_eq!(ceremony.image_of(&url, &both).await.status, StatusCode::OK);
    // No display and no login: nothing, also for a shown act.
    ceremony.show(Some(ceremony.setup.act)).await.unwrap();
    assert_eq!(
        ceremony.image_of(&url, "other=1").await.status,
        StatusCode::UNAUTHORIZED
    );
    let list = ceremony
        .setup
        .app
        .get("/api/query/get_award_screen", None)
        .await;
    assert_eq!(list.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn leaving_the_award_entry_hides_the_photos_for_good() {
    let ceremony = Ceremony::start().await;
    ceremony.step("timeplan_forward").await;
    let url = ceremony.urls_of(ceremony.setup.act).await.remove(0);
    ceremony.show(Some(ceremony.setup.act)).await.unwrap();

    // On to the next custom entry.
    ceremony.step("timeplan_forward").await;
    assert_eq!(ceremony.controllers_see().await, None);
    assert!(ceremony.shown().await.is_empty());
    let image = ceremony.image_of(&url, &ceremony.board).await;
    assert_eq!(image.status, StatusCode::FORBIDDEN);
    // Back again doesn't bring them back.
    ceremony.step("timeplan_backward").await;
    assert!(ceremony.shown().await.is_empty());

    // An entry ended in another way (e.g. an import): the board still sees it.
    ceremony.show(Some(ceremony.setup.act)).await.unwrap();
    sqlx::query("UPDATE timeplan SET ended_at = started_at WHERE started_at IS NOT NULL")
        .execute(&ceremony.setup.app.db)
        .await
        .unwrap();
    assert!(ceremony.shown().await.is_empty());
    let image = ceremony.image_of(&url, &ceremony.board).await;
    assert_eq!(image.status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn unlinked_unreachable_and_deleted_photos_leave_the_board() {
    let ceremony = Ceremony::start().await;
    ceremony.step("timeplan_forward").await;
    let act = ceremony.setup.act;
    // An unreachable photo is skipped.
    ceremony
        .setup
        .link_url_ok(&ceremony.remote.url("/flaky.jpg"))
        .await;
    ceremony.show(Some(act)).await.unwrap();
    assert_eq!(ceremony.shown().await.len(), 2);

    let photos = ceremony.setup.list(act).await;
    let unlink = |id: Value| {
        ceremony
            .setup
            .command("unlink_kuerfoto", json!({ "id": id }))
    };
    unlink(photos[0]["id"].clone()).await;
    assert_eq!(ceremony.shown().await.len(), 1);
    unlink(photos[1]["id"].clone()).await;
    assert!(
        ceremony.shown().await.is_empty(),
        "only the unreachable one is left"
    );

    ceremony.show(Some(ceremony.other_act)).await.unwrap();
    assert_eq!(ceremony.shown().await.len(), 1);
    sqlx::query("DELETE FROM acts WHERE id = ?")
        .bind(ceremony.other_act)
        .execute(&ceremony.setup.app.db)
        .await
        .unwrap();
    assert!(ceremony.shown().await.is_empty());
}

#[tokio::test]
async fn starting_a_song_shows_nothing_and_a_new_hub_neither() {
    let ceremony = Ceremony::start().await;
    ceremony.step("timeplan_forward").await;
    let app = &ceremony.setup.app;
    sqlx::query("UPDATE acts SET song_file = 'song.mp3'")
        .execute(&app.db)
        .await
        .unwrap();
    let hub = &app.player_hub;
    let player = hub.register(None, "Halle".into(), PlayerKind::Web).await;
    hub.command(ControllerMessage::SelectPlayer {
        player_id: Some(player.id),
    })
    .await
    .unwrap();
    hub.command(ControllerMessage::QueueAdd {
        act_id: ceremony.setup.act,
        group_id: None,
    })
    .await
    .unwrap();
    let queue = hub.subscribe().0.awards.queue;
    let entry = queue.iter().find(|e| e.group_id.is_none()).unwrap().id;
    hub.command(ControllerMessage::QueuePlay { id: entry })
        .await
        .unwrap();
    assert_eq!(ceremony.controllers_see().await, None);
    assert!(ceremony.shown().await.is_empty());

    // Nor in a music control's own browser.
    let controller = hub.controller_connected();
    let playing = Playback {
        act_id: Some(ceremony.setup.act),
        original: false,
        state: PlaybackState::Playing,
        position: 1.0,
        duration: None,
        volume: None,
    };
    hub.local_playback(controller, playing);
    hub.command(ControllerMessage::QueuePlayed { id: entry })
        .await
        .unwrap();
    assert!(ceremony.shown().await.is_empty());

    // And another act's song leaves the shown photos alone.
    ceremony.show(Some(ceremony.other_act)).await.unwrap();
    hub.command(ControllerMessage::QueuePlay { id: entry })
        .await
        .unwrap();
    hub.command(ControllerMessage::Stop).await.unwrap();
    assert_eq!(ceremony.controllers_see().await, Some(ceremony.other_act));
    assert_eq!(ceremony.shown().await.len(), 1);

    // Kept in the database: a restarted server still shows it.
    let restarted = PlayerHub::new(
        ReloadableSqlite::new(app.db.clone(), String::new()),
        app.live.clone(),
    );
    restarted.load_queue().await.unwrap();
    assert_eq!(restarted.subscribe().0.awards, hub.subscribe().0.awards);
    assert!(restarted.subscribe().0.awards.screen.is_some());
}

#[tokio::test]
async fn an_unchanged_image_is_answered_with_304_until_a_retry_replaces_it() {
    let ceremony = Ceremony::start().await;
    ceremony.step("timeplan_forward").await;
    ceremony.show(Some(ceremony.setup.act)).await.unwrap();
    let kuerfoto = ceremony.setup.list(ceremony.setup.act).await.remove(0);
    let url = kuerfoto["image_url"].as_str().unwrap();
    let thumbnail = format!("{url}&thumbnail=true");
    let get = |url: String, cookie: String, tag: Option<String>| {
        let app = &ceremony.setup.app;
        async move {
            let mut headers = vec![(header::COOKIE, cookie.as_str())];
            if let Some(tag) = &tag {
                headers.push((header::IF_NONE_MATCH, tag));
            }
            app.get_raw(&url, &headers).await
        }
    };
    let board = ceremony.board.clone();
    let tag_of = |response: &common::RawResponse| {
        response.headers[header::ETAG].to_str().unwrap().to_owned()
    };
    let full = get(url.into(), board.clone(), None).await;
    let small = get(thumbnail.clone(), board.clone(), None).await;
    assert_ne!(tag_of(&full), tag_of(&small));
    for (url, tag) in [(url.to_owned(), tag_of(&full)), (thumbnail, tag_of(&small))] {
        let again = get(url, board.clone(), Some(tag.clone())).await;
        assert_eq!(again.status, StatusCode::NOT_MODIFIED);
        assert!(again.bytes.is_empty());
        assert_eq!(tag_of(&again), tag);
        assert_eq!(again.headers[header::CACHE_CONTROL], "private, no-cache");
    }

    // Access comes first.
    ceremony.show(None).await.unwrap();
    let hidden = get(url.into(), board.clone(), Some(tag_of(&full))).await;
    assert_eq!(hidden.status, StatusCode::FORBIDDEN);

    ceremony.show(Some(ceremony.setup.act)).await.unwrap();
    tokio::time::sleep(Duration::from_millis(20)).await;
    let response = ceremony
        .setup
        .command("retry_kuerfoto", json!({ "id": kuerfoto["id"] }))
        .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    let replaced = get(url.into(), board, Some(tag_of(&full))).await;
    assert_eq!(replaced.status, StatusCode::OK);
    assert_ne!(tag_of(&replaced), tag_of(&full));
}
