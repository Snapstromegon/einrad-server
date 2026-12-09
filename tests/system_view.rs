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
