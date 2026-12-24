//! The photo source from a saved Nextcloud login, and testing a source before
//! saving it.

mod common;

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{
    Router,
    extract::Request,
    http::{Method, StatusCode, header},
    response::{IntoResponse, Response},
    routing::any,
};
use common::TestApp;
use einrad_server::photos::PhotosSettings;
use serde_json::{Value, json};
use uuid::Uuid;

/// What the fake server got: path and the `Authorization` or `Cookie` header.
type Seen = Arc<Mutex<Vec<(String, String)>>>;

fn answer(entries: &[&str]) -> Response {
    let responses: String = entries
        .iter()
        .map(|href| {
            let props = if href.ends_with('/') {
                "<d:resourcetype><d:collection/></d:resourcetype>".to_owned()
            } else {
                "<d:getlastmodified>Tue, 13 Oct 2026 10:00:00 GMT</d:getlastmodified>\
                 <d:getcontenttype>image/jpeg</d:getcontenttype><d:resourcetype/>\
                 <oc:fileid>1</oc:fileid>"
                    .to_owned()
            };
            format!(
                "<d:response><d:href>{href}</d:href><d:propstat><d:prop>{props}</d:prop>\
                 <d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>"
            )
        })
        .collect();
    (
        StatusCode::MULTI_STATUS,
        format!(
            r#"<?xml version="1.0"?><d:multistatus xmlns:d="DAV:" xmlns:oc="http://owncloud.org/ns">{responses}</d:multistatus>"#
        ),
    )
        .into_response()
}

const ANNA: &str = "Basic YW5uYTpnZWhlaW0="; // anna:geheim
const ROOT: &str = "/remote.php/dav/files/anna/";
const FOTOS: &str = "/remote.php/dav/files/anna/Fotos%20S%C3%BCd/";

/// A Nextcloud with the account anna (app password "geheim"), a password
/// protected share `Pw1` (password "geheim") that refuses basic auth, and a
/// web page.
fn nextcloud(seen: &Seen, request: &Request) -> Response {
    let path = request.uri().path().to_owned();
    let header_of = |name| {
        request
            .headers()
            .get(name)
            .map(|v| v.to_str().unwrap().to_owned())
            .unwrap_or_default()
    };
    let auth = header_of(header::AUTHORIZATION);
    let cookie = header_of(header::COOKIE);
    seen.lock()
        .unwrap()
        .push((path.clone(), format!("{auth}{cookie}")));
    let get = request.method() == Method::GET;
    match path.as_str() {
        "/page/" => "<html><body>Hallo</body></html>".into_response(),
        "/index.php/s/Pw1" => (
            [(header::SET_COOKIE, "nc_session=fresh; Path=/")],
            r#"<head data-requesttoken="t0ken"></head>"#,
        )
            .into_response(),
        "/index.php/s/Pw1/authenticate/showShare" => (
            StatusCode::SEE_OTHER,
            [
                (header::LOCATION, "/index.php/s/Pw1"),
                (header::SET_COOKIE, "nc_session=in; Path=/"),
            ],
        )
            .into_response(),
        "/public.php/webdav/" => StatusCode::UNAUTHORIZED.into_response(),
        p if p.starts_with("/public.php/dav/files/Pw1/") => {
            if cookie != "nc_session=in" || !auth.is_empty() {
                return StatusCode::UNAUTHORIZED.into_response();
            }
            if get {
                ([(header::CONTENT_TYPE, "image/jpeg")], "of the share").into_response()
            } else {
                answer(&[
                    "/public.php/dav/files/Pw1/",
                    "/public.php/dav/files/Pw1/a.jpg",
                ])
            }
        }
        "/index.php/apps/files_sharing/publicpreview/Pw1" if cookie == "nc_session=in" => {
            ([(header::CONTENT_TYPE, "image/jpeg")], "preview").into_response()
        }
        p if p.starts_with("/remote.php/") && auth != ANNA => {
            StatusCode::UNAUTHORIZED.into_response()
        }
        ROOT => answer(&[ROOT, FOTOS, "/remote.php/dav/files/anna/Musik/"]),
        FOTOS if !get => answer(&[
            FOTOS,
            "/remote.php/dav/files/anna/Fotos%20S%C3%BCd/a.jpg",
            "/remote.php/dav/files/anna/Fotos%20S%C3%BCd/b.jpg",
        ]),
        p if get && p.starts_with(FOTOS) => {
            ([(header::CONTENT_TYPE, "image/jpeg")], "original").into_response()
        }
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

/// A fake server's URL and what it got.
async fn serve() -> (String, Seen) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let seen = Seen::default();
    let log = seen.clone();
    tokio::spawn(async move {
        let app = Router::new().fallback(any(move |request: Request| {
            let log = log.clone();
            async move { nextcloud(&log, &request) }
        }));
        axum::serve(listener, app).await.unwrap();
    });
    (url, seen)
}

struct Setup {
    app: TestApp,
    url: String,
    seen: Seen,
    system_admin: String,
    organizer: String,
}

async fn setup() -> Setup {
    let db = common::in_memory_migrated().await;
    let app = TestApp::new(db).await;
    let system_admin = app.create_admin().await;
    let organizer = app.create_organizer().await;
    let (url, seen) = serve().await;
    Setup {
        app,
        url,
        seen,
        system_admin,
        organizer,
    }
}

async fn profile(s: &Setup, scope: &str) -> String {
    let response = s
        .app
        .post(
            "/api/command/save_nextcloud_profile",
            json!({ "scope": scope, "id": null, "name": scope, "instance_url": s.url,
                "username": "anna", "app_password": "geheim" }),
            Some(&s.system_admin),
        )
        .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    response.body["id"].as_str().unwrap().to_owned()
}

fn login(profile: &str, folder: &str) -> Value {
    json!({ "profile_id": profile, "folder": folder })
}

async fn settings(s: &Setup, cookie: &str) -> Value {
    s.app
        .get("/api/query/get_competition_settings", Some(cookie))
        .await
        .body
}

async fn save(s: &Setup, cookie: &str, photos: Value, photos_login: Value) -> common::TestResponse {
    let competition = settings(s, cookie).await["competition"].clone();
    s.app
        .post(
            "/api/command/edit_competition",
            json!({ "competition": competition, "photos": photos, "photos_login": photos_login }),
            Some(cookie),
        )
        .await
}

async fn test(s: &Setup, cookie: &str, photos: Value, photos_login: Value) -> common::TestResponse {
    s.app
        .post(
            "/api/command/test_photo_source",
            json!({ "photos": photos, "photos_login": photos_login }),
            Some(cookie),
        )
        .await
}

async fn folders(s: &Setup, cookie: &str, profile: &str, folder: &str) -> common::TestResponse {
    s.app
        .get(
            &format!("/api/query/list_nextcloud_folders?profile_id={profile}&folder={folder}"),
            Some(cookie),
        )
        .await
}

fn found(photos: u64) -> Value {
    json!({ "photos": photos, "partial": false, "error": null })
}

fn failed(error: &str) -> Value {
    json!({ "photos": null, "partial": false, "error": error })
}

async fn photo_count(s: &Setup) -> Value {
    s.app
        .get("/api/query/get_photos", Some(&s.system_admin))
        .await
        .body["recent"]
        .clone()
}

#[tokio::test]
async fn a_login_and_folder_is_the_photo_source() {
    let s = setup().await;
    let event = profile(&s, "event").await;

    let listed = folders(&s, &s.organizer, &event, "").await;
    assert_eq!(
        listed.body,
        json!({ "folders": ["Fotos Süd", "Musik"], "error": null })
    );
    let chosen = login(&event, "/Fotos Süd/");
    let tested = test(&s, &s.organizer, Value::Null, chosen.clone()).await;
    assert_eq!(tested.body, found(2), "{:?}", tested.status);
    // Testing doesn't change the source.
    assert!(!s.app.photos.configured());

    let response = save(&s, &s.organizer, Value::Null, chosen).await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    s.app.sync_photos().await.unwrap();
    assert_eq!(photo_count(&s).await, 2);
    let body = settings(&s, &s.organizer).await;
    assert_eq!(body["photos"], Value::Null);
    assert_eq!(body["photos_login"], login(&event, "Fotos Süd"));
    assert!(!body.to_string().contains("geheim"));

    // A used login can't be deleted.
    let deleted = s
        .app
        .post(
            "/api/command/delete_nextcloud_profile",
            json!({ "scope": "event", "id": event }),
            Some(&s.organizer),
        )
        .await;
    assert_eq!(deleted.status, StatusCode::CONFLICT);

    // The running sync follows a new app password.
    s.app
        .post(
            "/api/command/save_nextcloud_profile",
            json!({ "scope": "event", "id": event, "name": "event", "instance_url": s.url,
                "username": "anna", "app_password": "falsch" }),
            Some(&s.organizer),
        )
        .await;
    let error = s.app.sync_photos().await.unwrap_err();
    assert!(
        error.ends_with("Der Server verlangt Zugangsdaten, die nicht passen."),
        "{error}"
    );
}

#[tokio::test]
async fn a_system_login_is_for_the_system_admin() {
    let s = setup().await;
    let system = profile(&s, "system").await;
    let chosen = login(&system, "Fotos Süd");
    let forbidden = async || {
        assert_eq!(
            save(&s, &s.organizer, Value::Null, chosen.clone())
                .await
                .status,
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            test(&s, &s.organizer, Value::Null, chosen.clone())
                .await
                .status,
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            folders(&s, &s.organizer, &system, "").await.status,
            StatusCode::FORBIDDEN
        );
    };
    forbidden().await;
    assert!(s.seen.lock().unwrap().is_empty());

    let unknown = Uuid::now_v7().to_string();
    let guessed = login(&unknown, "");
    for status in [
        save(&s, &s.organizer, Value::Null, guessed.clone())
            .await
            .status,
        test(&s, &s.organizer, Value::Null, guessed).await.status,
        folders(&s, &s.organizer, &unknown, "").await.status,
    ] {
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    let response = save(&s, &s.system_admin, Value::Null, chosen.clone()).await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    // The organizer saves other settings, keeping it, but nothing else of it.
    let response = save(&s, &s.organizer, Value::Null, chosen.clone()).await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    assert_eq!(settings(&s, &s.organizer).await["photos_login"], chosen);
    let elsewhere = save(&s, &s.organizer, Value::Null, login(&system, "Musik")).await;
    assert_eq!(elsewhere.status, StatusCode::FORBIDDEN);
    assert_eq!(
        test(&s, &s.organizer, Value::Null, chosen.clone())
            .await
            .status,
        StatusCode::FORBIDDEN
    );

    // A folder can't leave the account.
    let outside = save(&s, &s.system_admin, Value::Null, login(&system, "../bob")).await;
    assert_eq!(outside.status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn only_competition_managers_test_and_browse() {
    let s = setup().await;
    let event = profile(&s, "event").await;
    let (owner, _) = s.app.create_club_owner("Owner", "RSV").await;
    let typed = json!({ "source": "/tmp", "user": null, "password": null });
    assert_eq!(
        test(&s, &owner, typed, Value::Null).await.status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        folders(&s, &owner, &event, "").await.status,
        StatusCode::FORBIDDEN
    );
}

#[tokio::test]
async fn switching_a_typed_address_to_a_login_keeps_hidden_and_linked_photos() {
    let s = setup().await;
    let event = profile(&s, "event").await;
    let typed = json!({ "source": format!("{}/remote.php/dav/files/anna/Fotos Süd/", s.url),
        "user": "anna", "password": "geheim" });
    assert_eq!(
        save(&s, &s.organizer, typed, Value::Null).await.status,
        StatusCode::OK
    );
    s.app.sync_photos().await.unwrap();
    let newest = async || {
        s.app
            .get("/api/query/get_photos", Some(&s.system_admin))
            .await
            .body["newest"]["id"]
            .clone()
    };
    let hidden = newest().await;
    let response = s
        .app
        .post(
            "/api/command/set_photo_hidden",
            json!({ "id": hidden, "hidden": true }),
            Some(&s.system_admin),
        )
        .await;
    assert_eq!(response.status, StatusCode::OK);
    let (owner, club) = s.app.create_club_owner("Owner", "RSV").await;
    let act = s.app.add_single_act(&owner, club, "Max").await;
    let link = async || {
        let response = s
            .app
            .post(
                "/api/command/link_kuerfoto_from_source",
                json!({ "act_id": act, "photo_id": newest().await }),
                Some(&s.system_admin),
            )
            .await;
        response.status
    };
    assert_eq!(link().await, StatusCode::OK);
    let (location, source) = s
        .app
        .photos
        .location_of(newest().await.as_str().unwrap())
        .unwrap();

    let chosen = login(&event, "Fotos Süd");
    assert_eq!(
        save(&s, &s.organizer, Value::Null, chosen).await.status,
        StatusCode::OK
    );
    s.app.sync_photos().await.unwrap();
    assert_eq!(photo_count(&s).await, 1);
    assert_eq!(link().await, StatusCode::CONFLICT);
    // A photo linked under the typed address is still readable.
    assert_eq!(
        s.app
            .photos
            .read_original(&location, &source)
            .await
            .unwrap(),
        b"original"
    );
}

#[tokio::test]
async fn a_stored_password_stays_with_its_address() {
    let s = setup().await;
    let address = |url: &str, password: Value| {
        json!({ "source": format!("{url}/remote.php/dav/files/anna/Fotos%20S%C3%BCd"),
            "user": "anna", "password": password })
    };
    assert_eq!(
        save(
            &s,
            &s.organizer,
            address(&s.url, json!("geheim")),
            Value::Null
        )
        .await
        .status,
        StatusCode::OK
    );
    assert_eq!(
        test(&s, &s.organizer, address(&s.url, Value::Null), Value::Null)
            .await
            .body,
        found(2)
    );
    // Saving without it keeps it.
    save(&s, &s.organizer, address(&s.url, Value::Null), Value::Null).await;
    s.app.sync_photos().await.unwrap();
    assert_eq!(photo_count(&s).await, 2);
}

const MOVED: &str = "Bei anderem Server oder Benutzer braucht es das Passwort erneut.";

fn folder(url: &str, folder: &str, user: Value, password: Value) -> Value {
    json!({ "source": format!("{url}/remote.php/dav/files/anna/{folder}"),
        "user": user, "password": password })
}

async fn stored(s: &Setup) -> (Value, Option<String>) {
    let source = settings(s, &s.organizer).await["photos"]["source"].clone();
    let password = sqlx::query_scalar("SELECT photos_password FROM competition")
        .fetch_one(&s.app.db)
        .await
        .unwrap();
    (source, password)
}

#[tokio::test]
async fn another_folder_of_the_same_account_keeps_the_password() {
    let s = setup().await;
    let typed = folder(&s.url, "Musik", json!("anna"), json!("geheim"));
    save(&s, &s.organizer, typed, Value::Null).await;
    let moved = folder(&s.url, "Fotos%20S%C3%BCd", json!("anna"), Value::Null);
    assert_eq!(
        test(&s, &s.organizer, moved.clone(), Value::Null)
            .await
            .body,
        found(2)
    );
    let response = save(&s, &s.organizer, moved, Value::Null).await;
    assert_eq!(
        response.body["warnings"],
        json!([]),
        "{:?}",
        response.status
    );
    assert_eq!(stored(&s).await.1.as_deref(), Some("geheim"));
    s.app.sync_photos().await.unwrap();
    assert_eq!(photo_count(&s).await, 2);
}

#[tokio::test]
async fn a_password_without_a_user_survives_an_unchanged_save() {
    let s = setup().await;
    let typed = folder(&s.url, "Musik", Value::Null, json!("geheim"));
    save(&s, &s.organizer, typed, Value::Null).await;
    let unchanged = folder(&s.url, "Musik", Value::Null, Value::Null);
    save(&s, &s.organizer, unchanged, Value::Null).await;
    assert_eq!(stored(&s).await.1.as_deref(), Some("geheim"));
}

#[tokio::test]
async fn another_server_or_user_needs_the_password_again() {
    let s = setup().await;
    let typed = folder(&s.url, "Fotos%20S%C3%BCd", json!("anna"), json!("geheim"));
    save(&s, &s.organizer, typed, Value::Null).await;
    let before = stored(&s).await;
    let (other, seen) = serve().await;
    for moved in [
        folder(&other, "Fotos%20S%C3%BCd", json!("anna"), Value::Null),
        folder(&s.url, "Fotos%20S%C3%BCd", json!("bob"), Value::Null),
    ] {
        for response in [
            save(&s, &s.organizer, moved.clone(), Value::Null).await,
            test(&s, &s.organizer, moved.clone(), Value::Null).await,
        ] {
            assert_eq!(response.status, StatusCode::BAD_REQUEST, "{moved}");
            assert_eq!(response.body["message"], MOVED);
        }
    }
    assert_eq!(stored(&s).await, before);
    assert!(seen.lock().unwrap().is_empty());
}

#[tokio::test]
async fn another_share_link_saves_with_a_warning() {
    let s = setup().await;
    let share = |token: &str, password: Value| json!({ "source": format!("{}/s/{token}", s.url), "user": null, "password": password });
    save(&s, &s.organizer, share("Pw1", json!("geheim")), Value::Null).await;
    let response = save(&s, &s.organizer, share("Other", Value::Null), Value::Null).await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    assert_eq!(response.body["warnings"].as_array().unwrap().len(), 1);
    assert_eq!(stored(&s).await.1, None);
}

#[tokio::test]
async fn without_a_password_to_lose_nothing_is_refused() {
    let s = setup().await;
    let (other, _) = serve().await;
    for source in [
        folder(&s.url, "Musik", json!("anna"), Value::Null),
        folder(&other, "Musik", json!("bob"), Value::Null),
        folder(&s.url, "Musik", json!("anna"), json!("geheim")),
        json!({ "source": "/srv/photos", "user": null, "password": null }),
        folder(&s.url, "Musik", json!("anna"), json!("geheim")),
        Value::Null,
    ] {
        let response = save(&s, &s.organizer, source.clone(), Value::Null).await;
        assert_eq!(response.status, StatusCode::OK, "{source}");
        assert_eq!(response.body["warnings"], json!([]), "{source}");
    }
}

#[tokio::test]
async fn a_password_in_the_address_is_neither_shown_nor_taken() {
    let s = setup().await;
    let message = "Benutzer und Passwort gehören in die Felder „Benutzer“ und „Passwort“, \
        nicht in die Adresse.";
    let source = "http://anna:geheim@127.0.0.1:1/dav";
    common::set_photos(
        &s.app.db,
        Some(&PhotosSettings {
            source: source.into(),
            user: None,
            password: None,
        }),
    )
    .await;
    let shown = settings(&s, &s.organizer).await["photos"].clone();
    assert_eq!(shown["source"], "http://anna@127.0.0.1:1/dav");
    for typed in [
        shown,
        json!({ "source": source, "user": null, "password": null }),
    ] {
        for response in [
            save(&s, &s.organizer, typed.clone(), Value::Null).await,
            test(&s, &s.organizer, typed.clone(), Value::Null).await,
        ] {
            assert_eq!(response.status, StatusCode::BAD_REQUEST, "{typed}");
            assert_eq!(response.body["message"], message);
        }
    }
    let _ = s.app.sync_photos().await;
    let overview = s
        .app
        .get("/api/query/get_photos", Some(&s.system_admin))
        .await;
    assert_eq!(overview.body["error"], message);
}

#[tokio::test]
async fn a_share_roots_password_stays_with_its_link() {
    let s = setup().await;
    let (other, seen) = serve().await;
    let body = |id: Value, url: &str| {
        json!({ "scope": "event", "id": id, "share_link": format!("{url}/s/Pw1"),
            "clear_password": false, "profile_id": null, "folder_path": null,
            "password": if id.is_null() { json!("geheim") } else { Value::Null } })
    };
    let created = s
        .app
        .post(
            "/api/command/save_video_share_root",
            body(Value::Null, &s.url),
            Some(&s.organizer),
        )
        .await;
    assert_eq!(created.status, StatusCode::OK, "{:?}", created.body);
    let id = created.body["id"].clone();
    for command in ["save_video_share_root", "test_video_share_root"] {
        let response = s
            .app
            .post(
                &format!("/api/command/{command}"),
                body(id.clone(), &other),
                Some(&s.organizer),
            )
            .await;
        assert_eq!(response.status, StatusCode::BAD_REQUEST, "{command}");
    }
    assert!(seen.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_shares_password_survives_a_leftover_user() {
    let s = setup().await;
    let share = |user: Value, password: Value| json!({ "source": format!("{}/s/Pw1", s.url), "user": user, "password": password });
    save(
        &s,
        &s.organizer,
        share(json!("anna"), json!("geheim")),
        Value::Null,
    )
    .await;
    save(
        &s,
        &s.organizer,
        share(Value::Null, Value::Null),
        Value::Null,
    )
    .await;
    assert_eq!(
        settings(&s, &s.organizer).await["photos_password_set"],
        true
    );
}

#[tokio::test]
async fn a_profile_password_stays_with_its_address() {
    let s = setup().await;
    let event = profile(&s, "event").await;
    let (other, seen) = serve().await;
    let moved = json!({ "scope": "event", "id": event, "name": "event", "instance_url": other,
        "username": "anna", "app_password": null });
    for command in ["save_nextcloud_profile", "test_nextcloud_profile"] {
        let response = s
            .app
            .post(
                &format!("/api/command/{command}"),
                moved.clone(),
                Some(&s.organizer),
            )
            .await;
        assert_eq!(response.status, StatusCode::BAD_REQUEST, "{command}");
    }
    assert!(seen.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_password_protected_share_is_logged_in_to() {
    let s = setup().await;
    let share = json!({ "source": format!("{}/s/Pw1", s.url), "user": null, "password": "geheim" });
    assert_eq!(
        test(&s, &s.organizer, share.clone(), Value::Null)
            .await
            .body,
        found(1)
    );
    save(&s, &s.organizer, share, Value::Null).await;
    s.app.sync_photos().await.unwrap();
    s.app.sync_photos().await.unwrap();
    let image = s.app.get("/api/photos/newest", Some(&s.system_admin)).await;
    let location = image.headers[header::LOCATION].to_str().unwrap();
    let image = s.app.get(location, Some(&s.system_admin)).await;
    assert_eq!(image.body, "preview");
    // One login for the test and one for the source, not one per listing.
    let logins = s
        .seen
        .lock()
        .unwrap()
        .iter()
        .filter(|(path, _)| path.ends_with("showShare"))
        .count();
    assert_eq!(logins, 2);
}

#[tokio::test]
async fn a_test_says_what_is_wrong() {
    let s = setup().await;
    let typed = |source: String| json!({ "source": source, "user": "anna", "password": "geheim" });
    for (source, error) in [
        (
            format!("{}/remote.php/dav/files/anna/Fehlt", s.url),
            "Nicht gefunden: Link oder Ordner stimmen nicht.",
        ),
        (
            format!("{}/page", s.url),
            "Die Adresse ist kein WebDAV-Ordner.",
        ),
        (
            "http://127.0.0.1:1/dav".to_owned(),
            "Der Server ist nicht erreichbar.",
        ),
        (
            "/no/such/folder".to_owned(),
            "Den Ordner gibt es nicht oder er ist nicht lesbar.",
        ),
    ] {
        let tested = test(&s, &s.organizer, typed(source.clone()), Value::Null).await;
        assert_eq!(tested.body, failed(error), "{source}");
    }

    let folder = std::env::temp_dir().join(format!("cup-test-login-{}", Uuid::new_v4()));
    std::fs::create_dir_all(folder.join("tag")).unwrap();
    std::fs::write(folder.join("tag/a.jpg"), "a").unwrap();
    let tested = test(
        &s,
        &s.organizer,
        typed(folder.display().to_string()),
        Value::Null,
    )
    .await;
    std::fs::remove_dir_all(&folder).unwrap();
    assert_eq!(tested.body, found(1));
}

#[tokio::test]
async fn a_hanging_server_ends_with_a_message() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let source = format!("http://{}/dav", listener.local_addr().unwrap());
    let photos = einrad_server::photos::Photos::new().unwrap();
    let settings = PhotosSettings {
        source,
        user: None,
        password: None,
    };
    // Accepted by the system, never answered.
    let error = photos
        .test(&settings, Duration::from_millis(100))
        .await
        .err()
        .unwrap();
    assert_eq!(
        error.connection_message(),
        "Zeitüberschreitung: keine Antwort."
    );
}

#[tokio::test]
async fn the_export_leaves_the_login_out_and_an_import_keeps_it() {
    let s = setup().await;
    let event = profile(&s, "event").await;
    let chosen = login(&event, "Fotos Süd");
    save(&s, &s.organizer, Value::Null, chosen.clone()).await;
    let file = s
        .app
        .get("/api/query/export_competition", Some(&s.organizer))
        .await
        .body;
    let file = file.as_str().unwrap();
    assert!(!file.contains("geheim") && !file.contains("anna"), "{file}");
    let imported = s
        .app
        .post(
            "/api/command/import_competition",
            json!({ "file": file }),
            Some(&s.organizer),
        )
        .await;
    assert_eq!(imported.status, StatusCode::OK, "{:?}", imported.body);
    assert_eq!(settings(&s, &s.organizer).await["photos_login"], chosen);

    // A file with a source of its own replaces the login.
    let with_source = format!("{file}\n[competition.photos]\nsource = \"/srv/photos\"\n");
    let imported = s
        .app
        .post(
            "/api/command/import_competition",
            json!({ "file": with_source }),
            Some(&s.organizer),
        )
        .await;
    assert_eq!(imported.status, StatusCode::OK, "{:?}", imported.body);
    let body = settings(&s, &s.organizer).await;
    assert_eq!(body["photos_login"], Value::Null);
    assert_eq!(body["photos"]["source"], "/srv/photos");
}
