//! Paired displays (#591): the pairing flow, the gate on the info board's
//! endpoints and the admin view's commands.

mod common;

use axum::http::{StatusCode, header};
use common::{TestApp, TestResponse};
use einrad_server::live::{Event, Topic};
use serde_json::{Value, json};
use tokio::sync::broadcast::error::TryRecvError;
use uuid::Uuid;

const PAIRED_ONLY: &[&str] = &[
    "/api/query/list_sponsors",
    "/api/competition/break-image",
    "/api/competition/sponsors/1/image",
    "/api/photos/newest",
    "/api/photos/random",
    "/api/photos/unknown-id",
    "/api/query/get_photos",
];

const PUBLIC: &[&str] = &[
    "/api/query/predict_timeplan?public=true",
    "/api/query/list_acts",
    "/api/competition/logo",
];

/// The `name=value` pair `response` sets for the cookie `name`.
fn set_cookie(response: &TestResponse, name: &str) -> Option<String> {
    response
        .headers
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find(|v| v.starts_with(&format!("{name}=")))
        .map(str::to_owned)
}

fn pair(cookie: &str) -> String {
    cookie.split(';').next().unwrap().to_owned()
}

/// A board asks for a code; returns the code and the pairing cookie.
async fn request_code(app: &TestApp) -> (Value, String) {
    let response = app
        .post("/api/command/request_pairing_code", json!({}), None)
        .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    let cookie = pair(&set_cookie(&response, "display_pairing").unwrap());
    (response.body, cookie)
}

async fn poll(app: &TestApp, cookie: &str) -> TestResponse {
    app.post("/api/command/poll_display", json!({}), Some(cookie))
        .await
}

async fn confirm(app: &TestApp, user: &str, pin: &str, name: &str) -> TestResponse {
    app.post(
        "/api/command/pair_display",
        json!({ "pin": pin, "name": name }),
        Some(user),
    )
    .await
}

/// A paired display: pairs a board and returns its device cookie.
async fn paired_display(app: &TestApp, user: &str, name: &str) -> String {
    let (code, pairing) = request_code(app).await;
    let confirmed = confirm(app, user, code["pin"].as_str().unwrap(), name).await;
    assert_eq!(confirmed.status, StatusCode::OK, "{:?}", confirmed.body);
    let polled = poll(app, &pairing).await;
    assert_eq!(polled.body["state"], "paired");
    pair(&set_cookie(&polled, "display").unwrap())
}

async fn music_user(app: &TestApp) -> String {
    let id = app
        .create_user_with_roles("Max Müller", &["music_control"])
        .await;
    app.cookie_for(id)
}

#[tokio::test]
async fn the_info_board_endpoints_need_a_display_or_a_login_the_others_stay_public() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let user = music_user(&app).await;
    let display = paired_display(&app, &user, "Eingang").await;

    for uri in PAIRED_ONLY {
        let anonymous = app.get(uri, None).await;
        assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED, "{uri}");
        for cookie in [&user, &display] {
            let status = app.get(uri, Some(cookie)).await.status;
            assert_ne!(status, StatusCode::UNAUTHORIZED, "{uri}");
            assert_ne!(status, StatusCode::FORBIDDEN, "{uri}");
        }
    }
    for uri in PUBLIC {
        assert_eq!(app.get(uri, None).await.status, StatusCode::OK, "{uri}");
    }
    // A made-up cookie is no display.
    let forged = app
        .get("/api/query/list_sponsors", Some("display=forged"))
        .await;
    assert_eq!(forged.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn a_board_pairs_with_a_code_a_user_confirms() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let user = music_user(&app).await;
    let (code, pairing) = request_code(&app).await;
    let pin = code["pin"].as_str().unwrap();
    assert_eq!(pin.len(), 6);
    // The secret is only in the HttpOnly cookie.
    let secret = pairing.split_once('=').unwrap().1;
    assert!(!code.to_string().contains(secret));

    // Until confirmed, the board keeps its code, also after a reload.
    let waiting = poll(&app, &pairing).await;
    assert_eq!(waiting.body["state"], "pairing");
    assert_eq!(waiting.body["pin"], pin);
    assert!(set_cookie(&waiting, "display").is_none());

    // Only ControlMusic confirms, and only a known code.
    let anonymous = app
        .post(
            "/api/command/pair_display",
            json!({ "pin": pin, "name": "Eingang" }),
            None,
        )
        .await;
    assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);
    let other = app.create_user("Erika Beispiel", false).await;
    let other = app.cookie_for(other);
    assert_eq!(
        confirm(&app, &other, pin, "Eingang").await.status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        confirm(&app, &user, "000000", "Eingang").await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        confirm(&app, &user, pin, "  ").await.status,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        confirm(&app, &user, pin, "Eingang").await.status,
        StatusCode::OK
    );
    // One time: a second confirmation finds nothing to confirm.
    assert_eq!(
        confirm(&app, &user, pin, "Eingang").await.status,
        StatusCode::NOT_FOUND
    );

    let paired = poll(&app, &pairing).await;
    assert_eq!(paired.body, json!({ "state": "paired" }));
    let device = set_cookie(&paired, "display").unwrap();
    assert!(device.contains("HttpOnly"), "{device}");
    // The pairing cookie is cleared; the code is gone; the display's token is the cookie's value.
    assert!(
        set_cookie(&paired, "display_pairing")
            .unwrap()
            .contains("Max-Age=0")
    );
    let codes: i64 = sqlx::query_scalar("SELECT count(*) FROM display_pairing_codes")
        .fetch_one(&app.db)
        .await
        .unwrap();
    assert_eq!(codes, 0);
    let token = pair(&device);
    let token = token.split_once('=').unwrap().1;
    let stored: String = sqlx::query_scalar("SELECT token FROM displays")
        .fetch_one(&app.db)
        .await
        .unwrap();
    assert_eq!(stored, token);

    // The same pairing cookie claims nothing twice.
    assert_eq!(poll(&app, &pairing).await.body["state"], "unpaired");
    // With the device cookie, the poll stays paired.
    assert_eq!(poll(&app, &pair(&device)).await.body["state"], "paired");
}

#[tokio::test]
async fn an_expired_code_is_refused_and_replaced() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let user = music_user(&app).await;
    let (code, pairing) = request_code(&app).await;
    let pin = code["pin"].as_str().unwrap();
    sqlx::query("UPDATE display_pairing_codes SET expires_at = '2020-01-01 00:00:00.0 +00:00:00'")
        .execute(&app.db)
        .await
        .unwrap();

    assert_eq!(
        confirm(&app, &user, pin, "Eingang").await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(poll(&app, &pairing).await.body["state"], "unpaired");
    // Asking again removes the expired row.
    request_code(&app).await;
    let codes: i64 = sqlx::query_scalar("SELECT count(*) FROM display_pairing_codes")
        .fetch_one(&app.db)
        .await
        .unwrap();
    assert_eq!(codes, 1);
}

#[tokio::test]
async fn without_a_competition_nothing_pairs() {
    let app = TestApp::without_competition(common::in_memory_migrated().await).await;
    let user = music_user(&app).await;
    let (code, _) = request_code(&app).await;
    assert_eq!(
        confirm(&app, &user, code["pin"].as_str().unwrap(), "Eingang")
            .await
            .status,
        StatusCode::CONFLICT
    );
}

#[tokio::test]
async fn revocation_and_the_end_of_the_event_take_effect_on_the_next_poll() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let user = music_user(&app).await;
    let display = paired_display(&app, &user, "Eingang").await;
    let list = app.get("/api/query/list_displays", Some(&user)).await.body;
    let id = list[0]["id"].clone();

    // Valid until the end of the day after the last day.
    sqlx::query("UPDATE competition SET end_date = date('now', '-2 days')")
        .execute(&app.db)
        .await
        .unwrap();
    assert_eq!(poll(&app, &display).await.body["state"], "unpaired");
    assert_eq!(
        app.get("/api/query/list_sponsors", Some(&display))
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        app.get("/api/query/list_displays", Some(&user)).await.body[0]["validity"],
        "expired"
    );
    sqlx::query("UPDATE competition SET end_date = date('now', '-1 days')")
        .execute(&app.db)
        .await
        .unwrap();
    assert_eq!(poll(&app, &display).await.body["state"], "paired");

    let revoke = app
        .post(
            "/api/command/revoke_display",
            json!({ "id": id }),
            Some(&user),
        )
        .await;
    assert_eq!(revoke.status, StatusCode::OK);
    assert_eq!(poll(&app, &display).await.body["state"], "unpaired");
    assert_eq!(
        app.get("/api/query/list_sponsors", Some(&display))
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        app.get("/api/query/list_displays", Some(&user)).await.body[0]["validity"],
        "revoked"
    );
}

/// The board polls every 2 s: only the poll that pairs it is news.
#[tokio::test]
async fn only_the_pairing_poll_publishes_an_event() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let user = music_user(&app).await;
    let (code, pairing) = request_code(&app).await;
    let mut events = app.live.subscribe();

    poll(&app, &pairing).await;
    confirm(&app, &user, code["pin"].as_str().unwrap(), "Eingang").await;
    assert_eq!(events.try_recv(), Err(TryRecvError::Empty));

    let paired = poll(&app, &pairing).await;
    assert_eq!(events.try_recv(), Ok(Event::Changed(Topic::Displays)));
    poll(&app, &pair(&set_cookie(&paired, "display").unwrap())).await;
    assert_eq!(events.try_recv(), Err(TryRecvError::Empty));
}

#[tokio::test]
async fn the_admin_view_lists_renames_and_deletes_displays() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let user = music_user(&app).await;
    let other = app.cookie_for(app.create_user("Erika Beispiel", false).await);
    assert_eq!(
        app.get("/api/query/list_displays", Some(&other))
            .await
            .status,
        StatusCode::FORBIDDEN
    );
    let display = paired_display(&app, &user, "Eingang").await;

    let list = app.get("/api/query/list_displays", Some(&user)).await.body;
    assert_eq!(list.as_array().unwrap().len(), 1);
    let entry = &list[0];
    assert_eq!(entry["name"], "Eingang");
    assert_eq!(entry["paired_by"], "Max Müller");
    assert_eq!(entry["validity"], "valid");
    assert_eq!(entry["valid_until"], "2027-06-07");
    // Never seen yet: polls come with the device cookie.
    assert_eq!(entry["online"], false);
    assert!(entry["last_seen_at"].is_null());

    let id = entry["id"].clone();
    assert_eq!(poll(&app, &display).await.body["state"], "paired");
    let seen = app.get("/api/query/list_displays", Some(&user)).await.body;
    assert_eq!(seen[0]["online"], true);
    let first_seen = seen[0]["last_seen_at"].clone();
    // Polls within 10 s leave the time alone.
    poll(&app, &display).await;
    assert_eq!(
        app.get("/api/query/list_displays", Some(&user)).await.body[0]["last_seen_at"],
        first_seen
    );

    let rename = |name: &'static str| {
        app.post(
            "/api/command/rename_display",
            json!({ "id": id, "name": name }),
            Some(&user),
        )
    };
    assert_eq!(rename("  ").await.status, StatusCode::BAD_REQUEST);
    assert_eq!(rename("Halle").await.status, StatusCode::OK);
    assert_eq!(
        app.get("/api/query/list_displays", Some(&user)).await.body[0]["name"],
        "Halle"
    );

    let delete = app
        .post(
            "/api/command/delete_display",
            json!({ "id": id }),
            Some(&user),
        )
        .await;
    assert_eq!(delete.status, StatusCode::OK);
    assert_eq!(
        app.get("/api/query/list_displays", Some(&user)).await.body,
        json!([])
    );
    assert_eq!(
        app.post(
            "/api/command/delete_display",
            json!({ "id": id }),
            Some(&user)
        )
        .await
        .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(poll(&app, &display).await.body["state"], "unpaired");
}

#[tokio::test]
async fn a_paired_display_loads_videos_and_a_stale_login_does_not_block_it() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let user = music_user(&app).await;
    let display = paired_display(&app, &user, "Eingang").await;
    let (owner, club_id) = app.create_club_owner("Owner", "RSV").await;
    let act = app.add_single_act(&owner, club_id, "Anna").await;
    let file = Uuid::new_v4().to_string();
    sqlx::query(
        "INSERT INTO video_applications
            (id, act_id, video_url, submitted_at, updated_at,
             download_state, video_file, video_size, video_content_type)
        VALUES (?, ?, 'https://example.org/v', '', '', 'ready', ?, 5, 'video/mp4')",
    )
    .bind(Uuid::new_v4())
    .bind(act)
    .bind(&file)
    .execute(&app.db)
    .await
    .unwrap();
    let path = einrad_server::video_download::video_path(app.data_path(), &file);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, "video").unwrap();

    let uri = format!("/api/query/get_video_application_media?act_id={act}");
    let ok = app.get_raw(&uri, &[(header::COOKIE, &display)]).await;
    assert_eq!(ok.status, StatusCode::OK);
    assert_eq!(ok.bytes, b"video");
    let range = [
        (header::COOKIE, display.as_str()),
        (header::RANGE, "bytes=1-2"),
    ];
    let part = app.get_raw(&uri, &range).await;
    assert_eq!(part.status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(part.bytes, b"id");

    // An old login cookie on the display.
    let stale = format!("jwt=expired; {display}");
    assert_eq!(
        app.get_raw(&uri, &[(header::COOKIE, &stale)]).await.status,
        StatusCode::OK
    );
    assert_eq!(
        app.get("/api/query/get_video_playback", Some(&stale))
            .await
            .status,
        StatusCode::OK
    );

    let refused = async || {
        assert_eq!(
            app.get_raw(&uri, &[(header::COOKIE, &display)])
                .await
                .status,
            StatusCode::UNAUTHORIZED
        );
    };
    sqlx::query("UPDATE competition SET end_date = date('now', '-2 days')")
        .execute(&app.db)
        .await
        .unwrap();
    refused().await;
    sqlx::query("UPDATE competition SET end_date = date('now')")
        .execute(&app.db)
        .await
        .unwrap();
    let list = app.get("/api/query/list_displays", Some(&user)).await.body;
    let revoked = app
        .post(
            "/api/command/revoke_display",
            json!({ "id": list[0]["id"] }),
            Some(&user),
        )
        .await;
    assert_eq!(revoked.status, StatusCode::OK);
    refused().await;
}
