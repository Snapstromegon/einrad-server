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
