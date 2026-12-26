//! The act format of an act, live or video (#590): how it is set by hand and
//! by deciding a video application, and what it does to the order and the
//! song checks.

mod common;

use axum::http::StatusCode;
use common::{TestApp, in_memory_migrated};
use serde_json::{Value, json};

const URL: &str = "https://cloud.example.org/s/AbCdEf";

async fn act_of(app: &TestApp, cookie: &str, id: impl ToString) -> Value {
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
    assert_eq!(act_of(&app, &admin, anna).await["act_format"], "live");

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
    assert_eq!(act_of(&app, &admin, anna).await["act_format"], "video");
    assert_eq!(set(admin.clone(), "live").await.status, StatusCode::OK);
    assert_eq!(act_of(&app, &admin, anna).await["act_format"], "live");
    assert_eq!(
        set(admin, "hologram").await.status,
        StatusCode::UNPROCESSABLE_ENTITY
    );
}

async fn enable_video_qualification(app: &TestApp, admin: &str) {
    let response = app
        .post(
            "/api/command/edit_video_qualification_settings",
            json!({ "settings": {
                "enabled": true, "submission": "upload_auto_mail", "club_tracking": true,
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

async fn apply(app: &TestApp, club: &str, act: impl ToString) {
    let response = app
        .post_file_with_fields(
            "/api/command/save_video_application",
            &[("act_id", &act.to_string()), ("video_url", URL)],
            "a.pdf",
            b"",
            Some(club),
        )
        .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
}

async fn decide(app: &TestApp, admin: &str, act: impl ToString, status: &str) {
    let response = app
        .post(
            "/api/command/decide_video_application",
            json!({ "act_id": act.to_string(), "status": status, "public_note": "", "video_url": URL }),
            Some(admin),
        )
        .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
}

async fn order_of(app: &TestApp, admin: &str, act: impl ToString) -> Value {
    act_of(app, admin, act).await["act_order"].clone()
}

#[tokio::test]
async fn confirming_makes_the_act_a_video_act_at_the_end_of_its_category() {
    let app = TestApp::new(in_memory_migrated().await).await;
    let admin = app.create_admin().await;
    enable_video_qualification(&app, &admin).await;
    let (club, club_id) = app.create_club_owner("Max Mueller", "RC Beispiel").await;
    let anna = app.add_single_act(&club, club_id, "Anna").await;
    let berta = app.add_single_act(&club, club_id, "Berta").await;
    let cora = app.add_single_act(&club, club_id, "Cora").await;
    for (act, order) in [(anna, 1), (berta, 2), (cora, 3)] {
        let response = app
            .post(
                "/api/command/set_act_order",
                json!({ "act_id": act, "order": order }),
                Some(&admin),
            )
            .await;
        assert_eq!(response.status, StatusCode::OK);
    }
    apply(&app, &club, anna).await;
    assert_eq!(act_of(&app, &admin, anna).await["act_format"], "live");

    decide(&app, &admin, anna, "confirmed").await;
    assert_eq!(act_of(&app, &admin, anna).await["act_format"], "video");
    assert_eq!(order_of(&app, &admin, anna).await, 4);
    assert_eq!(order_of(&app, &admin, berta).await, 2);

    // A rejection sets it back to live and keeps the position.
    decide(&app, &admin, anna, "denied").await;
    assert_eq!(act_of(&app, &admin, anna).await["act_format"], "live");
    assert_eq!(order_of(&app, &admin, anna).await, 4);
}

#[tokio::test]
async fn the_review_chip_data_is_for_whoever_sees_the_acts_and_the_url_for_who_can_play() {
    let app = TestApp::new(in_memory_migrated().await).await;
    let admin = app.create_admin().await;
    enable_video_qualification(&app, &admin).await;
    let (club, club_id) = app.create_club_owner("Max Mueller", "RC Beispiel").await;
    let anna = app.add_single_act(&club, club_id, "Anna").await;
    app.add_single_act(&club, club_id, "Berta").await;
    apply(&app, &club, anna).await;
    decide(&app, &admin, anna, "confirmed").await;
    let checker = app.cookie_for(
        app.create_user_with_roles("Erika Musterfrau", &["music_check"])
            .await,
    );
    let uri = "/api/query/list_act_videos";

    let as_admin = app.get(uri, Some(&admin)).await;
    assert_eq!(as_admin.status, StatusCode::OK, "{:?}", as_admin.body);
    let [video] = as_admin.body.as_array().unwrap().as_slice() else {
        panic!("one act has an application: {:?}", as_admin.body);
    };
    assert_eq!(video["act_id"], anna.to_string());
    assert_eq!(video["application"]["status"], "confirmed");
    assert_eq!(video["application"]["download"]["state"], "disabled");
    assert_eq!(video["application"]["video_url"], URL);

    let as_checker = app.get(uri, Some(&checker)).await;
    assert_eq!(as_checker.status, StatusCode::OK);
    assert_eq!(as_checker.body[0]["application"]["status"], "confirmed");
    assert_eq!(as_checker.body[0]["application"]["video_url"], Value::Null);

    assert_eq!(
        app.get(uri, Some(&club)).await.status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(app.get(uri, None).await.status, StatusCode::UNAUTHORIZED);
}
