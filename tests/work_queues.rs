//! The background work queues on the System view.

mod common;

use axum::http::StatusCode;
use common::TestApp;
use einrad_server::{club_mails, normalize, reloadable_sqlite::ReloadableSqlite};
use serde_json::{Value, json};
use std::time::Duration;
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
    // Berta was queued before Anna, to replace a copy in use; Clara's song is
    // done.
    for (act, queued, status) in [
        (acts[0], Some("2026-12-01 11:00:00+00:00"), "pending"),
        (acts[1], Some("2026-12-01 10:00:00+00:00"), "done"),
        (acts[2], None, "done"),
    ] {
        sqlx::query(
            "UPDATE acts SET name = 'Kür', song_file = 'a.mp3', normalization_queued_at = ?,
                normalization_status = ? WHERE id = ?",
        )
        .bind(queued)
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
    // What is running comes first, whenever it was queued.
    sqlx::query(
        "UPDATE acts SET normalization_started_at = '2026-12-01 12:00:00+00:00' WHERE id = ?",
    )
    .bind(acts[0])
    .execute(&app.db)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE club_mail_messages SET sending_started_at = '2026-12-01 12:00:00+00:00'
        WHERE club_name IS NULL",
    )
    .execute(&app.db)
    .await
    .unwrap();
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
                [[anna, "Kür", true], [berta, "Kür", false]]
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
                    ["max@example.org", "Infos", true],
                    ["RSC Köln", "Infos", false]
                ]
            ]),
        ]
    );
    let body = app.get(URI, Some(&admin)).await.body.to_string();
    assert!(!body.contains("secret-token"), "{body}");

    set(false).await;
    assert_eq!(queues(&app, &admin).await[1][1], true, "downloads are off");
}

/// Logs every time the mark is set: the work itself is too quick to watch.
async fn log_starts(app: &TestApp, trigger: &'static str) {
    sqlx::raw_sql("CREATE TABLE starts (id)")
        .execute(&app.db)
        .await
        .unwrap();
    sqlx::raw_sql(trigger).execute(&app.db).await.unwrap();
}

async fn count(app: &TestApp, sql: &'static str) -> i64 {
    sqlx::query_scalar(sql).fetch_one(&app.db).await.unwrap()
}

const STARTS: &str = "SELECT COUNT(*) FROM starts";

const QUEUED: &str = "SELECT COUNT(*) FROM acts WHERE normalization_queued_at IS NOT NULL";

/// Waits until no song is queued any more.
async fn songs_done(app: &TestApp) {
    for _ in 0..200 {
        if count(app, QUEUED).await == 0 {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the song is never done");
}

#[tokio::test]
async fn a_song_is_queued_until_it_is_normalized() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let (club, club_id) = app.create_club_owner("Erika", "RV Bonn").await;
    let act = app.add_single_act(&club, club_id, "Anna").await;
    log_starts(
        &app,
        "CREATE TRIGGER log_starts AFTER UPDATE OF normalization_started_at ON acts
        WHEN NEW.normalization_started_at IS NOT NULL
        BEGIN INSERT INTO starts VALUES (NEW.id); END",
    )
    .await;
    for dir in ["songs/uploaded", "songs/normalized"] {
        std::fs::create_dir_all(app.data_path().join(dir)).unwrap();
    }
    std::fs::write(app.data_path().join("songs/uploaded/a.mp3"), b"no song").unwrap();
    let copy = app.data_path().join("songs/normalized/copy.mp3");
    std::fs::write(&copy, b"the copy in use").unwrap();
    sqlx::query(
        "UPDATE acts SET song_file = 'a.mp3', song_file_normalized = 'copy.mp3',
            normalization_status = 'done'",
    )
    .execute(&app.db)
    .await
    .unwrap();
    let db = ReloadableSqlite::new(app.db.clone(), String::new());

    // Replacing a finished copy is work as well, though the act stays "done".
    assert!(
        normalize::queue_replacement(&db, app.data_path(), act)
            .await
            .unwrap()
    );
    assert_eq!(count(&app, QUEUED).await, 1);
    songs_done(&app).await;
    assert_eq!(count(&app, STARTS).await, 1);
    assert!(copy.is_file());

    // The server stopped during a replacement: the next start does it again.
    sqlx::query(
        "UPDATE acts SET normalization_queued_at = '2026-12-01 12:00:00+00:00',
            normalization_started_at = '2026-12-01 12:00:01+00:00'",
    )
    .execute(&app.db)
    .await
    .unwrap();
    normalize::resume(&db, app.data_path()).await.unwrap();
    songs_done(&app).await;
    assert!(copy.is_file());
    let starts = count(&app, STARTS).await;

    // Without a copy in use the act is "pending" meanwhile.
    normalize::queue(&db, app.data_path(), act, "a.mp3".into())
        .await
        .unwrap();
    assert_eq!(count(&app, QUEUED).await, 1);
    songs_done(&app).await;
    assert_eq!(count(&app, STARTS).await, starts + 1);
}

#[tokio::test]
async fn a_mail_is_running_only_while_it_is_sent() {
    // The mail server can't be reached: every mail fails.
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let admin = app.create_admin().await;
    log_starts(
        &app,
        "CREATE TRIGGER log_starts AFTER UPDATE OF sending_started_at ON club_mail_messages
        WHEN NEW.sending_started_at IS NOT NULL
        BEGIN INSERT INTO starts VALUES (NEW.id); END",
    )
    .await;
    let mail = json!({
        "subject": "Infos",
        "body": "Hallo",
        "extra_recipients": [{ "email": "max@example.org" }, { "email": "erika@example.org" }],
    });
    let sent = app
        .post("/api/command/send_club_mail", mail, Some(&admin))
        .await;
    assert_eq!(sent.status, StatusCode::OK, "{:?}", sent.body);
    assert_eq!(count(&app, STARTS).await, 2);
    let running = "SELECT COUNT(*) FROM club_mail_messages WHERE sending_started_at IS NOT NULL";
    assert_eq!(count(&app, running).await, 0);

    // A stop while sending leaves the mark; the next start clears it.
    sqlx::query(
        "UPDATE club_mail_messages SET status = 'pending', error = NULL,
            sending_started_at = '2026-12-01 12:00:00+00:00'",
    )
    .execute(&app.db)
    .await
    .unwrap();
    club_mails::clear_interrupted(&app.db).await.unwrap();
    assert_eq!(count(&app, running).await, 0);
}
