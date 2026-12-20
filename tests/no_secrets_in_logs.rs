//! Passwords and tokens sent to the server must never reach the log output,
//! not even through the span fields `#[instrument]` records for a handler.

mod common;

use std::sync::{Arc, Mutex};

use axum::http::StatusCode;
use common::{TestApp, email_for};
use serde_json::json;
use tracing_subscriber::fmt::MakeWriter;

#[derive(Clone, Default)]
struct Captured(Arc<Mutex<Vec<u8>>>);

impl Captured {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().unwrap()).into_owned()
    }
}

impl std::io::Write for Captured {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for Captured {
    type Writer = Captured;
    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

#[tokio::test]
async fn login_with_unknown_email_does_not_log_the_password() {
    let captured = Captured::default();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        .with_writer(captured.clone())
        .finish();
    let _guard = tracing::subscriber::set_default(subscriber);

    let db = common::in_memory_migrated().await;
    let app = TestApp::new(db).await;

    let response = app
        .post(
            "/api/command/login",
            json!({ "email": email_for("Max Müller"), "password": "geheim-123" }),
            None,
        )
        .await;

    assert_eq!(response.status, StatusCode::UNAUTHORIZED);
    let logs = captured.text();
    assert!(
        logs.contains("Failed to find user"),
        "the handler's error event was not captured: {logs}"
    );
    assert!(
        !logs.contains("geheim-123"),
        "password leaked into logs: {logs}"
    );
}

#[tokio::test]
async fn a_video_share_password_does_not_reach_the_logs() {
    let captured = Captured::default();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        .with_writer(captured.clone())
        .finish();
    let _guard = tracing::subscriber::set_default(subscriber);

    let app = TestApp::new(common::in_memory_migrated().await).await;
    let admin = app.create_admin().await;
    let settings = json!({
        "enabled": true, "submission": "club_mail", "club_tracking": false,
        "form_source": "bundled", "form_url": null,
        "instructions": "", "event_contacts": [], "federation_representatives": [],
        "federation_representative_groups": [],
        "eligible_act_types": ["single"], "deadline": null,
    });
    app.post(
        "/api/command/edit_video_qualification_settings",
        json!({ "settings": settings }),
        Some(&admin),
    )
    .await;
    let (club, club_id) = app.create_club_owner("Max Mueller", "RC Beispiel").await;
    let act = app.add_single_act(&club, club_id, "Anna").await.to_string();
    let url = "https://cloud.example.org/s/Token123";
    let response = app
        .post_file_with_fields(
            "/api/command/save_video_application",
            &[
                ("act_id", &act),
                ("video_url", url),
                ("share_password", "geheim-video-pw"),
            ],
            "antrag.pdf",
            b"",
            Some(&club),
        )
        .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    app.get(
        &format!("/api/query/get_video_url_hint?url={url}"),
        Some(&club),
    )
    .await;
    let logs = captured.text();
    assert!(!logs.contains("geheim-video-pw"), "{logs}");
    assert!(!logs.contains("Token123"), "{logs}");
}

#[tokio::test]
async fn the_download_worker_logs_neither_share_tokens_nor_passwords() {
    use einrad_server::video_download::{DownloadSettings, IpPolicy};
    let captured = Captured::default();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        .with_writer(captured.clone())
        .finish();
    let _guard = tracing::subscriber::set_default(subscriber);

    let settings = DownloadSettings {
        ip_policy: IpPolicy::AllowLoopback,
    };
    let app = TestApp::with_video_downloads(common::in_memory_migrated().await, settings).await;
    let admin = app.create_admin().await;
    let settings = json!({
        "enabled": true, "submission": "upload_auto_mail", "club_tracking": true,
        "form_source": "bundled", "form_url": null,
        "instructions": "", "event_contacts": [], "federation_representatives": [],
        "federation_representative_groups": [],
        "eligible_act_types": ["single"], "deadline": null,
    });
    app.post(
        "/api/command/edit_video_qualification_settings",
        json!({ "settings": settings }),
        Some(&admin),
    )
    .await;
    app.post(
        "/api/command/set_video_downloads",
        json!({ "enabled": true }),
        Some(&admin),
    )
    .await;
    let (club, club_id) = app.create_club_owner("Max Mueller", "RC Beispiel").await;
    let act = app.add_single_act(&club, club_id, "Anna").await.to_string();
    // Nothing listens on the port: the failure path logs too.
    let url = "http://127.0.0.1:9/s/Token123";
    app.post_file_with_fields(
        "/api/command/save_video_application",
        &[
            ("act_id", &act),
            ("video_url", url),
            ("share_password", "geheim-video-pw"),
        ],
        "antrag.pdf",
        b"",
        Some(&club),
    )
    .await;
    app.download_videos().await;
    let logs = captured.text();
    assert!(
        logs.contains("Video download"),
        "the worker's event was not captured: {logs}"
    );
    assert!(!logs.contains("geheim-video-pw"), "{logs}");
    assert!(!logs.contains("Token123"), "{logs}");
}

#[tokio::test]
async fn the_pairing_secret_and_the_device_token_do_not_reach_the_logs() {
    let captured = Captured::default();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        .with_writer(captured.clone())
        .finish();
    let _guard = tracing::subscriber::set_default(subscriber);

    let db = common::in_memory_migrated().await;
    let app = TestApp::new(db).await;
    let user = app
        .create_user_with_roles("Max Müller", &["music_control"])
        .await;
    let user = app.cookie_for(user);

    let cookie_of = |response: &common::TestResponse, name: &str| {
        response
            .headers
            .get_all(axum::http::header::SET_COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok())
            .find(|v| v.starts_with(&format!("{name}=")))
            .map(|v| v.split(';').next().unwrap().to_owned())
            .unwrap()
    };
    let code = app
        .post("/api/command/request_pairing_code", json!({}), None)
        .await;
    let pairing = cookie_of(&code, "display_pairing");
    app.post(
        "/api/command/pair_display",
        json!({ "pin": code.body["pin"], "name": "Eingang" }),
        Some(&user),
    )
    .await;
    let paired = app
        .post("/api/command/poll_display", json!({}), Some(&pairing))
        .await;
    let device = cookie_of(&paired, "display");
    app.post("/api/command/poll_display", json!({}), Some(&device))
        .await;
    app.get("/api/query/list_sponsors", Some(&device)).await;

    let logs = captured.text();
    for secret in [&pairing, &device] {
        let value = secret.split_once('=').unwrap().1;
        assert!(!logs.contains(value), "a display secret leaked into logs");
    }
}
