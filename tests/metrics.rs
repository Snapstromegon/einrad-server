//! `GET /metrics` (Prometheus).

mod common;

use axum::http::StatusCode;
use common::{METRICS_TOKEN, TestApp, rider_body};
use serde_json::json;

/// The metrics live in one registry per process, which a scrape refreshes
/// from its test's database and then renders; scrapes of tests running in
/// parallel would mix their values.
static SCRAPE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn scrape(app: &TestApp) -> String {
    let _alone = SCRAPE.lock().await;
    let response = app.get_with_bearer("/metrics", METRICS_TOKEN).await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    assert!(
        response.headers[axum::http::header::CONTENT_TYPE]
            .to_str()
            .unwrap()
            .starts_with("application/openmetrics-text")
    );
    response.body.as_str().unwrap().to_string()
}

fn has_line(body: &str, line: &str) -> bool {
    body.lines().any(|l| l == line)
}

#[tokio::test]
async fn metrics_need_the_token() {
    let db = common::in_memory_migrated().await;
    let app = TestApp::new(db).await;

    let missing = app.get("/metrics", None).await;
    assert_eq!(missing.status, StatusCode::UNAUTHORIZED);
    let wrong = app.get_with_bearer("/metrics", "wrong").await;
    assert_eq!(wrong.status, StatusCode::UNAUTHORIZED);
    // An admin login isn't enough either.
    let admin = app.create_admin().await;
    let as_admin = app.get("/metrics", Some(&admin)).await;
    assert_eq!(as_admin.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn metrics_count_registrations_acts_and_money() {
    let db = common::in_memory_migrated().await;
    // Start fees only; with the jury registration the jury fee adds to it.
    let app = TestApp::without_jury_registration(db).await;
    let (cookie, club_id) = app.create_club_owner("Owner", "RSV").await;
    app.add_single_act(&cookie, club_id, "Anna").await;
    let berta = app
        .add_rider(&cookie, rider_body(club_id, "Berta", false, true))
        .await;
    let mut carla = rider_body(club_id, "Carla", true, true);
    carla["partner_id"] = json!(berta);
    app.add_rider(&cookie, carla).await;
    let admin = app.create_admin().await;
    app.post(
        "/api/command/create_booking",
        json!({ "club_id": club_id, "amount": 20.0, "date": "2027-03-01" }),
        Some(&admin),
    )
    .await;

    let body = scrape(&app).await;

    assert!(has_line(&body, "einrad_server_clubs 1"), "{body}");
    assert!(has_line(&body, "einrad_server_riders 3"), "{body}");
    assert!(
        has_line(&body, r#"einrad_server_riders_by_club{club="RSV"} 3"#),
        "{body}"
    );
    assert!(
        has_line(
            &body,
            r#"einrad_server_acts{act_type="single",state="categorized"} 2"#
        ),
        "{body}"
    );
    assert!(
        has_line(
            &body,
            r#"einrad_server_acts{act_type="pair",state="categorized"} 1"#
        ),
        "{body}"
    );
    assert!(
        has_line(&body, r#"einrad_server_songs{state="missing"} 3"#),
        "{body}"
    );
    assert!(
        has_line(&body, "einrad_server_registration_open 1"),
        "{body}"
    );
    assert!(
        has_line(&body, "einrad_server_payments_received_euros 20.0"),
        "{body}"
    );
    // Anna 1 start, Berta 1 (pair), Carla 2 (single and pair): 4 × 15 €.
    assert!(
        has_line(&body, "einrad_server_fees_due_euros 60.0"),
        "{body}"
    );
    // Requests are counted by their matched route.
    assert!(
        body.contains(r#"einrad_server_http_requests_total{method="POST",route="/api/command/create_booking",status="200"}"#),
        "{body}"
    );
    assert!(body.contains("einrad_server_build_info{version="), "{body}");
    assert!(body.ends_with("# EOF\n"), "{body}");
}

#[tokio::test]
async fn metrics_show_the_live_timeplan() {
    let db = common::in_memory_migrated().await;
    let app = TestApp::new(db).await;
    let (cookie, club_id) = app.create_club_owner("Owner", "RSV").await;
    app.add_single_act(&cookie, club_id, "Anna").await;
    let admin = app.create_admin().await;
    for _ in 0..3 {
        app.post("/api/command/timeplan_forward", json!(null), Some(&admin))
            .await;
    }

    let body = scrape(&app).await;

    assert!(has_line(&body, "einrad_server_acts_performed 1"), "{body}");
    assert!(
        body.contains("einrad_server_timeplan_delay_seconds "),
        "{body}"
    );
    assert!(
        body.contains(r#"einrad_server_timeplan_entries{status="ended"} "#),
        "{body}"
    );
    assert!(
        body.contains("einrad_server_timeplan_predicted_end_timestamp_seconds "),
        "{body}"
    );
}

#[tokio::test]
async fn a_withdrawn_act_counts_in_no_category() {
    let db = common::in_memory_migrated().await;
    let app = TestApp::new(db).await;
    let (cookie, club_id) = app.create_club_owner("Owner", "RSV").await;
    app.add_single_act(&cookie, club_id, "Anna").await;
    let berta = app.add_single_act(&cookie, club_id, "Berta").await;
    let admin = app.create_admin().await;
    app.post(
        "/api/command/set_act_withdrawn",
        json!({ "act_id": berta, "withdrawn": true }),
        Some(&admin),
    )
    .await;

    let body = scrape(&app).await;

    assert!(
        has_line(
            &body,
            r#"einrad_server_acts{act_type="single",state="withdrawn"} 1"#
        ),
        "{body}"
    );
    assert!(
        has_line(
            &body,
            r#"einrad_server_acts_by_category{category="EWU13"} 1"#
        ),
        "{body}"
    );
}

#[tokio::test]
async fn metrics_show_the_deadlines() {
    let db = common::in_memory_migrated().await;
    let app = TestApp::new(db).await;
    sqlx::query(
        "UPDATE competition SET registration_start = '2026-09-20T00:00:00Z', \
         registration_end = '2027-04-30T21:59:59Z', music_upload_end = '2027-01-20T23:59:59Z'",
    )
    .execute(&app.db)
    .await
    .unwrap();

    let body = scrape(&app).await;

    assert!(
        has_line(
            &body,
            "einrad_server_registration_start_timestamp_seconds 1789862400"
        ),
        "{body}"
    );
    assert!(
        has_line(
            &body,
            "einrad_server_music_upload_end_timestamp_seconds 1800489599"
        ),
        "{body}"
    );
    // The fixture's payment deadline 2027-05-15 ends with that day (in the
    // server's local offset, UTC in tests).
    assert!(
        has_line(
            &body,
            "einrad_server_payment_deadline_timestamp_seconds 1810425600"
        ),
        "{body}"
    );
    // Without a deadline of its own, the jury registration ends with the
    // registration.
    assert!(
        has_line(
            &body,
            "einrad_server_judge_registration_end_timestamp_seconds 1809122399"
        ),
        "{body}"
    );

    sqlx::query("UPDATE competition SET jury_registration_end = '2027-04-15T18:00:00Z'")
        .execute(&app.db)
        .await
        .unwrap();
    let body = scrape(&app).await;

    assert!(
        has_line(
            &body,
            "einrad_server_judge_registration_end_timestamp_seconds 1807812000"
        ),
        "{body}"
    );
}

#[tokio::test]
async fn users_are_counted_by_verification_status_and_by_the_old_verified_flag() {
    let db = common::in_memory_migrated().await;
    let app = TestApp::without_smtp(db).await;
    app.create_user("Max Müller", false).await;
    for (name, status) in [("Erika Mustermann", "pending"), ("Anna Schmidt", "skipped")] {
        sqlx::query(
            "INSERT INTO users (id, email, email_verification, name, password) VALUES (?, ?, ?, ?, 'x')",
        )
        .bind(einrad_server::ids::UserId::new())
        .bind(common::email_for(name))
        .bind(status)
        .bind(name)
        .execute(&app.db)
        .await
        .unwrap();
    }

    let body = scrape(&app).await;

    for (verified, status) in [
        ("true", "verified"),
        ("false", "pending"),
        ("false", "skipped"),
    ] {
        let line = format!("einrad_server_users{{verified=\"{verified}\",status=\"{status}\"}} 1");
        assert!(has_line(&body, &line), "{line}\n{body}");
    }
}
