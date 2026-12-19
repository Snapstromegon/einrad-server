//! The act format of an act, live or video (#590): how it is set by hand and
//! by deciding a video application, and what it does to the order and the
//! song checks.

mod common;

use axum::http::StatusCode;
use common::{TestApp, in_memory_migrated};
use serde_json::{Value, json};

async fn act(app: &TestApp, cookie: &str, id: impl ToString) -> Value {
    app.get(
        &format!("/api/query/get_act?act_id={}", id.to_string()),
        Some(cookie),
    )
    .await
    .body
}

#[tokio::test]
async fn an_organizer_switches_the_act_format_and_it_starts_live() {
    let app = TestApp::new(in_memory_migrated().await).await;
    let admin = app.create_admin().await;
    let (club, club_id) = app.create_club_owner("Max Mueller", "RC Beispiel").await;
    let anna = app.add_single_act(&club, club_id, "Anna").await;
    assert_eq!(act(&app, &admin, anna).await["act_format"], "live");

    let set = |cookie: String, format: &'static str| {
        let app = &app;
        async move {
            app.post(
                "/api/command/set_act_format",
                json!({ "act_id": anna, "act_format": format }),
                Some(&cookie),
            )
            .await
        }
    };
    assert_eq!(
        set(club.clone(), "video").await.status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(set(admin.clone(), "video").await.status, StatusCode::OK);
    assert_eq!(act(&app, &admin, anna).await["act_format"], "video");
    assert_eq!(set(admin.clone(), "live").await.status, StatusCode::OK);
    assert_eq!(act(&app, &admin, anna).await["act_format"], "live");
    assert_eq!(
        set(admin, "hologram").await.status,
        StatusCode::UNPROCESSABLE_ENTITY
    );
}
