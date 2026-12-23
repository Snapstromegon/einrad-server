//! The background work queues on the System view.

mod common;

use axum::http::StatusCode;
use common::TestApp;
use serde_json::{Value, json};
use uuid::Uuid;

const URI: &str = "/api/query/list_work_queues";

/// Kind, whether paused, and the jobs as subject, title and whether running.
async fn queues(app: &TestApp, admin: &str) -> Vec<Value> {
    let response = app.get(URI, Some(admin)).await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    let short = |job: &Value| json!([job["subject"], job["title"], job["running"]]);
    response
        .body
        .as_array()
        .unwrap()
        .iter()
        .map(|queue| {
            let jobs: Vec<_> = queue["jobs"]
                .as_array()
                .unwrap()
                .iter()
                .map(short)
                .collect();
            json!([queue["kind"], queue["paused"], jobs])
        })
        .collect()
}

#[tokio::test]
async fn only_the_system_admin_sees_the_queues() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let organizer = app.create_organizer().await;
    assert_eq!(
        app.get(URI, Some(&organizer)).await.status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(app.get(URI, None).await.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn the_queues_list_only_open_work_in_its_order() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let admin = app.create_admin().await;
    let (club, club_id) = app.create_club_owner("Erika", "RV Bonn").await;
    let mut acts = Vec::new();
    for name in ["Anna", "Berta", "Clara"] {
        acts.push(app.add_single_act(&club, club_id, name).await);
    }
    // Berta was queued before Anna; Clara's song is done.
    for (act, queued, status) in [
        (acts[0], 2, "pending"),
        (acts[1], 1, "pending"),
        (acts[2], 0, "done"),
    ] {
        sqlx::query(
            "UPDATE acts SET name = 'Kür', song_file = 'a.mp3', song_file_normalized = ?,
                normalization_status = ? WHERE id = ?",
        )
        .bind(format!(
            "{act}.0000000{queued}-0000-7000-8000-000000000000.normalized.mp3"
        ))
        .bind(status)
        .bind(act)
        .execute(&app.db)
        .await
        .unwrap();
    }
    for (act, state, at) in [
        (acts[0], "queued", "2026-12-01 10:00:00+00:00"),
        (acts[1], "downloading", "2026-12-01 11:00:00+00:00"),
        (acts[2], "failed", "2026-12-01 09:00:00+00:00"),
    ] {
        sqlx::query(
            "INSERT INTO video_applications
                (id, act_id, video_url, submitted_at, updated_at, download_state)
            VALUES (?1, ?2, 'https://example.org/s/secret-token', ?3, ?3, ?4)",
        )
        .bind(Uuid::now_v7())
        .bind(act)
        .bind(at)
        .bind(state)
        .execute(&app.db)
        .await
        .unwrap();
    }
    let mail = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO club_mails (id, sent_at, user_name, subject, body)
        VALUES (?, '2026-12-01 12:00:00+00:00', 'Max Müller', 'Infos', '')",
    )
    .bind(mail)
    .execute(&app.db)
    .await
    .unwrap();
    for (club_name, address, status) in [
        (Some("RV Bonn"), "bonn@example.org", "sent"),
        (Some("RSC Köln"), "koeln@example.org", "pending"),
        (None, "max@example.org", "pending"),
    ] {
        sqlx::query(
            "INSERT INTO club_mail_messages (mail_id, club_name, addresses, subject, body, status)
            VALUES (?, ?, ?, 'Infos', '', ?)",
        )
        .bind(mail)
        .bind(club_name)
        .bind(json!([address]).to_string())
        .bind(status)
        .execute(&app.db)
        .await
        .unwrap();
    }
    let set = async |on: bool| {
        sqlx::query("UPDATE system_settings SET video_downloads = ?")
            .bind(on)
            .execute(&app.db)
            .await
            .unwrap();
        sqlx::query("UPDATE video_qualification_settings SET enabled = TRUE")
            .execute(&app.db)
            .await
            .unwrap();
    };

    set(true).await;
    let listed = queues(&app, &admin).await;
    let rider = |name: &str| {
        // The helper's riders share a last name.
        listed[0][2]
            .as_array()
            .unwrap()
            .iter()
            .map(|job| job[0].as_str().unwrap().to_owned())
            .find(|subject| subject.starts_with(name))
            .unwrap()
    };
    let (anna, berta) = (rider("Anna"), rider("Berta"));
    assert_eq!(
        listed,
        [
            json!([
                "song_normalization",
                false,
                [[berta, "Kür", false], [anna, "Kür", false]]
            ]),
            json!([
                "video_downloads",
                false,
                [[berta, "Kür", true], [anna, "Kür", false]]
            ]),
            json!([
                "club_mails",
                false,
                [
                    ["RSC Köln", "Infos", false],
                    ["max@example.org", "Infos", false]
                ]
            ]),
        ]
    );
    let body = app.get(URI, Some(&admin)).await.body.to_string();
    assert!(!body.contains("secret-token"), "{body}");

    set(false).await;
    assert_eq!(queues(&app, &admin).await[1][1], true, "downloads are off");
}
