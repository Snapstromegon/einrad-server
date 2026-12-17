//! The read-only System view's endpoint (#526).

mod common;

use axum::http::StatusCode;
use common::TestApp;

#[tokio::test]
async fn system_admin_sees_the_settings_without_the_secret() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let admin = app.create_admin().await;
    einrad_server::system_settings::set_jwt_secret(&app.db, "hunter2-top-secret")
        .await
        .unwrap();

    let response = app
        .get("/api/query/get_system_settings", Some(&admin))
        .await;
    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.body["jwt_secret_set"], true);
    assert!(!response.body.to_string().contains("hunter2-top-secret"));
}

#[tokio::test]
async fn only_the_system_admin_may_read_the_settings() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let organizer = app.create_organizer().await;
    let uri = "/api/query/get_system_settings";
    assert_eq!(
        app.get(uri, Some(&organizer)).await.status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(app.get(uri, None).await.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn the_official_video_form_url_is_a_system_setting_with_a_default() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let admin = app.create_admin().await;
    let set = |url: serde_json::Value| {
        app.post(
            "/api/command/set_official_video_form_url",
            serde_json::json!({ "url": url }),
            Some(&admin),
        )
    };
    let get = |uri: &'static str| app.get(uri, Some(&admin));
    let system = get("/api/query/get_system_settings").await.body;
    assert_eq!(system["official_video_form_url"], serde_json::Value::Null);
    let default = system["official_video_form_url_default"].clone();

    assert_eq!(
        set("ftp://x.example/f.pdf".into()).await.status,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        set("https://example.org/form.pdf".into()).await.status,
        StatusCode::OK
    );
    let videos = get("/api/query/get_video_qualification_settings")
        .await
        .body;
    assert_eq!(videos["official_form_url"], "https://example.org/form.pdf");

    assert_eq!(set(" ".into()).await.status, StatusCode::OK);
    let videos = get("/api/query/get_video_qualification_settings")
        .await
        .body;
    assert_eq!(videos["official_form_url"], default);

    let organizer = app.create_organizer().await;
    let response = app
        .post(
            "/api/command/set_official_video_form_url",
            serde_json::json!({ "url": "https://example.org/x.pdf" }),
            Some(&organizer),
        )
        .await;
    assert_eq!(response.status, StatusCode::FORBIDDEN);
}

async fn set_video_downloads(app: &TestApp, cookie: &str, enabled: bool) -> common::TestResponse {
    app.post(
        "/api/command/set_video_downloads",
        serde_json::json!({ "enabled": enabled }),
        Some(cookie),
    )
    .await
}

#[tokio::test]
async fn video_downloads_are_a_system_setting_off_by_default() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let admin = app.create_admin().await;
    let get = || app.get("/api/query/get_system_settings", Some(&admin));
    assert_eq!(get().await.body["video_downloads"], false);

    assert_eq!(
        set_video_downloads(&app, &admin, true).await.status,
        StatusCode::OK
    );
    assert_eq!(get().await.body["video_downloads"], true);
    assert_eq!(
        set_video_downloads(&app, &admin, false).await.status,
        StatusCode::OK
    );
    assert_eq!(get().await.body["video_downloads"], false);

    let organizer = app.create_organizer().await;
    assert_eq!(
        set_video_downloads(&app, &organizer, true).await.status,
        StatusCode::FORBIDDEN
    );
}

#[tokio::test]
async fn the_system_view_lists_the_system_profiles_and_share_roots_without_secrets() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let admin = app.create_admin().await;
    for (path, body) in [
        (
            "save_nextcloud_profile",
            serde_json::json!({ "scope": "system", "name": "Verband",
                "instance_url": "https://cloud.example.org", "username": "reader",
                "app_password": "system-secret" }),
        ),
        (
            "save_nextcloud_profile",
            serde_json::json!({ "scope": "event", "name": "Event",
                "instance_url": "https://cloud.example.org", "username": "reader",
                "app_password": "event-secret" }),
        ),
        (
            "save_video_share_root",
            serde_json::json!({ "scope": "system", "instance_url": "https://cloud.example.org",
                "share_token": "SysTok", "password": "share-secret" }),
        ),
    ] {
        let response = app
            .post(&format!("/api/command/{path}"), body, Some(&admin))
            .await;
        assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    }

    let system = app
        .get("/api/query/get_system_settings", Some(&admin))
        .await
        .body;
    // Only the system level, and no secret.
    assert_eq!(system["nextcloud_profiles"].as_array().unwrap().len(), 1);
    assert_eq!(system["nextcloud_profiles"][0]["name"], "Verband");
    assert_eq!(system["share_roots"][0]["has_password"], true);
    let text = system.to_string();
    for secret in ["system-secret", "event-secret", "share-secret"] {
        assert!(!text.contains(secret), "{secret}");
    }
}
