//! Integration tests for acts: editing, music uploads, ordering and startlists.

mod common;

use axum::http::StatusCode;
use common::{TestApp, closed_registration, rider_body};
use einrad_server::ids::{ActId, RiderId};
use serde_json::{Value, json};
use uuid::Uuid;

async fn get_act(app: &TestApp, act_id: ActId) -> Value {
    get_act_as(app, None, act_id).await
}

async fn get_act_as(app: &TestApp, cookie: Option<&str>, act_id: ActId) -> Value {
    let response = app
        .get(&format!("/api/query/get_act?act_id={act_id}"), cookie)
        .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    response.body
}

async fn list_acts(app: &TestApp) -> Vec<Value> {
    let response = app.get("/api/query/list_acts", None).await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    response.body.as_array().unwrap().clone()
}

/// Creates a club with one single act and one pair act.
async fn club_with_acts(app: &TestApp) -> (String, ActId, ActId) {
    let (cookie, club_id) = app.create_club_owner("Owner", "RSV").await;
    let single = app.add_single_act(&cookie, club_id, "Anna").await;
    let berta = app
        .add_rider(&cookie, rider_body(club_id, "Berta", false, true))
        .await;
    let mut carla = rider_body(club_id, "Carla", false, true);
    carla["partner_id"] = json!(berta);
    let carla = app.add_rider(&cookie, carla).await;
    let pair = app.act_of(carla).await;
    (cookie, single, pair)
}

#[tokio::test]
async fn get_act_returns_category_and_participants() {
    let db = common::in_memory_migrated().await;
    let app = TestApp::new(db).await;
    let (_, single, pair) = club_with_acts(&app).await;
    let admin = app.create_admin().await;

    let act = get_act_as(&app, Some(&admin), single).await;
    assert_eq!(act["id"], single.to_string());
    assert_eq!(act["act_type"], "single");
    assert_eq!(act["category"], "EWU13");
    assert_eq!(act["song_checked"], false);
    assert_eq!(act["song_file"], Value::Null);
    let participants = act["participants"].as_array().unwrap();
    assert_eq!(participants.len(), 1);
    assert_eq!(participants[0]["firstname"], "Anna");
    assert_eq!(participants[0]["club_name"], "RSV");
    assert_eq!(act["type_conflict"], false);
    // Born 2015-05-01, determining day 2027-06-01.
    let max_age = act["max_age"].as_f64().unwrap();
    assert!((12.0..12.1).contains(&max_age), "{max_age}");

    let act = get_act(&app, pair).await;
    assert_eq!(act["act_type"], "pair");
    assert_eq!(act["category"], "PU13");
    assert_eq!(act["participants"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn song_checker_can_persist_the_original_song_choice() {
    let db = common::in_memory_migrated().await;
    let app = TestApp::new(db).await;
    let (owner, single, _) = club_with_acts(&app).await;
    let checker_id = app
        .create_user_with_roles("Checker", &["music_check"])
        .await;
    let checker = app.cookie_for(checker_id);
    let body = json!({ "act_id": single, "use_original_song": true });

    let forbidden = app
        .post("/api/command/set_original_song", body.clone(), Some(&owner))
        .await;
    assert_eq!(forbidden.status, StatusCode::FORBIDDEN);

    // The music control sets it next to the song it plays.
    let music = app
        .create_user_with_roles("Music", &["music_control"])
        .await;
    let response = app
        .post(
            "/api/command/set_original_song",
            body.clone(),
            Some(&app.cookie_for(music)),
        )
        .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);

    let response = app
        .post("/api/command/set_original_song", body, Some(&checker))
        .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    assert_eq!(
        get_act_as(&app, Some(&checker), single).await["use_original_song"],
        true
    );
    assert_eq!(
        list_acts(&app)
            .await
            .into_iter()
            .find(|act| act["id"] == single.to_string())
            .unwrap()["use_original_song"],
        true
    );

    let response = app
        .post(
            "/api/command/set_original_song",
            json!({ "act_id": single, "use_original_song": false }),
            Some(&checker),
        )
        .await;
    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(
        get_act_as(&app, Some(&checker), single).await["use_original_song"],
        false
    );
}

#[tokio::test]
async fn song_checker_can_renormalize_one_act_and_replace_its_old_copy() {
    let db = common::in_memory_migrated().await;
    let app = TestApp::new(db.clone()).await;
    let (owner, single, pair) = club_with_acts(&app).await;
    let checker_id = app
        .create_user_with_roles("Checker", &["music_check"])
        .await;
    let checker = app.cookie_for(checker_id);
    let uploaded = app.data_path().join("songs/uploaded");
    let normalized = app.data_path().join("songs/normalized");
    std::fs::create_dir_all(&uploaded).unwrap();
    std::fs::create_dir_all(&normalized).unwrap();
    std::fs::write(uploaded.join("source.mp3"), b"").unwrap();
    std::fs::write(normalized.join("old.normalized.mp3"), b"old copy").unwrap();
    std::fs::write(uploaded.join("other.mp3"), b"other").unwrap();
    std::fs::write(normalized.join("other.normalized.mp3"), b"other copy").unwrap();
    sqlx::query(
        "UPDATE acts SET song_file = 'source.mp3', song_file_name = 'source.mp3', \
         song_file_normalized = 'old.normalized.mp3', normalization_status = 'done' \
         WHERE id = ?",
    )
    .bind(single)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE acts SET song_file = 'other.mp3', song_file_name = 'other.mp3', \
         song_file_normalized = 'other.normalized.mp3', normalization_status = 'done' \
         WHERE id = ?",
    )
    .bind(pair)
    .execute(&db)
    .await
    .unwrap();

    let forbidden = app
        .post(
            "/api/command/renormalize_song",
            json!({ "act_id": single }),
            Some(&owner),
        )
        .await;
    assert_eq!(forbidden.status, StatusCode::FORBIDDEN);

    let response = app
        .post(
            "/api/command/renormalize_song",
            json!({ "act_id": single }),
            Some(&checker),
        )
        .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    let queued_file: String =
        sqlx::query_scalar("SELECT song_file_normalized FROM acts WHERE id = ?")
            .bind(single)
            .fetch_one(&db)
            .await
            .unwrap();
    // The status isn't checked here: the job may already have finished.
    assert_ne!(queued_file, "old.normalized.mp3");
    assert_eq!(
        sqlx::query_scalar::<_, String>("SELECT song_file_normalized FROM acts WHERE id = ?")
            .bind(pair)
            .fetch_one(&db)
            .await
            .unwrap(),
        "other.normalized.mp3"
    );

    let mut status = "pending".to_string();
    for _ in 0..100 {
        status = sqlx::query_scalar("SELECT normalization_status FROM acts WHERE id = ?")
            .bind(single)
            .fetch_one(&db)
            .await
            .unwrap();
        if status != "pending" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert!(matches!(status.as_str(), "done" | "failed" | "invalid"));
    assert!(uploaded.join("source.mp3").exists());
    assert!(!normalized.join("old.normalized.mp3").exists());
    assert!(normalized.join("other.normalized.mp3").exists());
}

#[tokio::test]
async fn admin_can_renormalize_all_available_songs_and_skip_missing_uploads() {
    let db = common::in_memory_migrated().await;
    let app = TestApp::new(db.clone()).await;
    let (owner, single, pair) = club_with_acts(&app).await;
    let admin = app.create_admin().await;
    let uploaded = app.data_path().join("songs/uploaded");
    let normalized = app.data_path().join("songs/normalized");
    std::fs::create_dir_all(&uploaded).unwrap();
    std::fs::create_dir_all(&normalized).unwrap();
    std::fs::write(uploaded.join("source.mp3"), b"").unwrap();
    std::fs::write(normalized.join("old.normalized.mp3"), b"old copy").unwrap();
    std::fs::write(normalized.join("missing.normalized.mp3"), b"existing copy").unwrap();
    sqlx::query(
        "UPDATE acts SET song_file = 'source.mp3', song_file_name = 'source.mp3', \
         song_file_normalized = 'old.normalized.mp3', normalization_status = 'done' \
         WHERE id = ?",
    )
    .bind(single)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE acts SET song_file = 'missing.mp3', song_file_name = 'missing.mp3', \
         song_file_normalized = 'missing.normalized.mp3', normalization_status = 'done' \
         WHERE id = ?",
    )
    .bind(pair)
    .execute(&db)
    .await
    .unwrap();

    let forbidden = app
        .post(
            "/api/command/renormalize_all_songs",
            json!({}),
            Some(&owner),
        )
        .await;
    assert_eq!(forbidden.status, StatusCode::FORBIDDEN);

    let response = app
        .post(
            "/api/command/renormalize_all_songs",
            json!({}),
            Some(&admin),
        )
        .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    assert_eq!(response.body["queued_count"], 1);
    let missing_status: String =
        sqlx::query_scalar("SELECT normalization_status FROM acts WHERE id = ?")
            .bind(pair)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(missing_status, "done");
    assert!(normalized.join("missing.normalized.mp3").exists());

    let mut status = "pending".to_string();
    for _ in 0..100 {
        status = sqlx::query_scalar("SELECT normalization_status FROM acts WHERE id = ?")
            .bind(single)
            .fetch_one(&db)
            .await
            .unwrap();
        if status != "pending" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert!(matches!(status.as_str(), "done" | "failed" | "invalid"));
    assert!(uploaded.join("source.mp3").exists());
    assert!(!normalized.join("old.normalized.mp3").exists());
}

/// Category of the act of the given type the rider takes part in.
async fn category_of(app: &TestApp, rider_id: RiderId, act_type: &str) -> Value {
    let act_id: ActId = sqlx::query_scalar(
        "SELECT act_id FROM act_participants JOIN acts ON acts.id = act_id WHERE rider_id = ? AND act_type = ?",
    )
    .bind(rider_id)
    .bind(act_type)
    .fetch_one(&app.db)
    .await
    .unwrap();
    get_act(app, act_id).await["category"].clone()
}

#[tokio::test]
async fn categories_follow_gender_and_age() {
    let db = common::in_memory_migrated().await;
    let app = TestApp::new(db).await;
    let (cookie, club_id) = app.create_club_owner("Owner", "RSV").await;
    let rider = |name: &str, birthdate: &str, male: bool, female: bool, pair: bool| {
        let mut body = rider_body(club_id, name, female, pair);
        body["single_male"] = json!(male);
        if male {
            // The gender follows from the single.
            body["gender"] = Value::Null;
        }
        body["birthdate"] = json!(birthdate);
        body
    };

    // Same age, different gender.
    let max = app
        .add_rider(
            &cookie,
            rider("Max", "2015-05-01T00:00:00.000Z", true, false, false),
        )
        .await;
    let mia = app
        .add_rider(
            &cookie,
            rider("Mia", "2015-05-01T00:00:00.000Z", false, true, false),
        )
        .await;
    assert_eq!(category_of(&app, max, "single").await, "EMU13");
    assert_eq!(category_of(&app, mia, "single").await, "EWU13");

    // Turning 17 on the determining day counts as U19, one day later as U17.
    let older = app
        .add_rider(
            &cookie,
            rider("Olga", "2010-05-31T00:00:00.000Z", false, true, false),
        )
        .await;
    let younger = app
        .add_rider(
            &cookie,
            rider("Yara", "2010-06-01T00:00:00.000Z", false, true, false),
        )
        .await;
    assert_eq!(category_of(&app, older, "single").await, "EWU19");
    assert_eq!(category_of(&app, younger, "single").await, "EWU17");

    let senior = app
        .add_rider(
            &cookie,
            rider("Sepp", "1950-01-01T00:00:00.000Z", true, false, false),
        )
        .await;
    assert_eq!(category_of(&app, senior, "single").await, "EM70+");

    // Pairs aren't split by gender, even if both riders also start in a male single.
    let ben = app
        .add_rider(
            &cookie,
            rider("Ben", "2015-05-01T00:00:00.000Z", true, false, true),
        )
        .await;
    let mut tom = rider("Tom", "2015-05-01T00:00:00.000Z", true, false, true);
    tom["partner_id"] = json!(ben);
    app.add_rider(&cookie, tom).await;
    assert_eq!(category_of(&app, ben, "pair").await, "PU13");
}

#[tokio::test]
async fn get_unknown_act_fails() {
    let db = common::in_memory_migrated().await;
    let app = TestApp::new(db).await;
    let response = app
        .get(
            &format!("/api/query/get_act?act_id={}", Uuid::now_v7()),
            None,
        )
        .await;
    assert_eq!(response.status, StatusCode::INTERNAL_SERVER_ERROR);
}

#[tokio::test]
async fn list_acts_is_sorted_by_category_order() {
    let db = common::in_memory_migrated().await;
    let app = TestApp::new(db).await;
    let (_, single, pair) = club_with_acts(&app).await;

    let acts = list_acts(&app).await;
    let ids: Vec<_> = acts.iter().map(|a| a["id"].as_str().unwrap()).collect();
    assert_eq!(ids, [single.to_string(), pair.to_string()]);
    assert!(acts[0]["category_order"].as_i64() < acts[1]["category_order"].as_i64());
}

#[tokio::test]
async fn edit_club_act_sets_name_and_description() {
    let db = common::in_memory_migrated().await;
    let app = TestApp::new(db).await;
    let (cookie, club_id) = app.create_club_owner("Owner", "RSV").await;
    let single = app.add_single_act(&cookie, club_id, "Anna").await;
    // The moderation input is off by default.
    common::set_moderation_input(&app.db, Some(true)).await;

    let response = app
        .post(
            "/api/command/edit_club_act",
            json!({ "id": single, "name": "Sternenstaub", "description": "Mit Seil" }),
            Some(&cookie),
        )
        .await;

    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    let act = get_act(&app, single).await;
    assert_eq!(act["name"], "Sternenstaub");
    assert_eq!(act["description"], "Mit Seil");
}

#[tokio::test]
async fn disabled_moderation_input_hides_and_preserves_act_description() {
    let db = common::in_memory_migrated().await;
    let app = TestApp::new(db).await;
    let (cookie, club_id) = app.create_club_owner("Owner", "RSV").await;
    let single = app.add_single_act(&cookie, club_id, "Anna").await;
    // The moderation input is off by default.
    common::set_moderation_input(&app.db, Some(true)).await;

    let response = app
        .post(
            "/api/command/edit_club_act",
            json!({ "id": single, "name": "Sternenstaub", "description": "Mit Seil" }),
            Some(&cookie),
        )
        .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);

    common::set_moderation_input(&app.db, Some(false)).await;

    let status = app.get("/api/query/get_system_status", None).await;
    assert_eq!(status.status, StatusCode::OK, "{:?}", status.body);
    assert_eq!(status.body["moderation_input"], false);

    let club_acts = app
        .get(
            &format!("/api/query/list_club_acts?club_id={club_id}"),
            Some(&cookie),
        )
        .await;
    assert_eq!(club_acts.status, StatusCode::OK, "{:?}", club_acts.body);
    let act = club_acts
        .body
        .as_array()
        .unwrap()
        .iter()
        .find(|act| act["id"] == single.to_string())
        .unwrap();
    assert_eq!(act["description"], Value::Null);

    let response = app
        .post(
            "/api/command/edit_club_act",
            json!({ "id": single, "name": "Sternenstaub 2", "description": "ignored" }),
            Some(&cookie),
        )
        .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    assert_eq!(get_act(&app, single).await["description"], "Mit Seil");
}

#[tokio::test]
async fn edit_club_act_is_forbidden_after_music_deadline() {
    let db = common::in_memory_migrated().await;
    let app = TestApp::with_status(db, closed_registration()).await;
    let owner = app.cookie_for(app.create_user("Owner", false).await);

    let response = app
        .post(
            "/api/command/edit_club_act",
            json!({ "id": Uuid::now_v7(), "name": "X", "description": null }),
            Some(&owner),
        )
        .await;

    assert_eq!(response.status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn save_act_song_stores_file_and_metadata() {
    let db = common::in_memory_migrated().await;
    let app = TestApp::new(db).await;
    let (cookie, single, _) = club_with_acts(&app).await;
    let contents = common::FAKE_MP3;

    let response = app
        .post_file(
            &format!("/api/command/save_act_song?act_id={single}"),
            "Mein Lied.mp3",
            contents,
            Some(&cookie),
        )
        .await;

    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    let stored_name = format!("{single}.mp3");
    assert_eq!(
        std::fs::read(app.data_path().join("songs/uploaded").join(&stored_name)).unwrap(),
        contents
    );
    let act = get_act(&app, single).await;
    assert_eq!(act["song_file"], stored_name);
    assert_eq!(act["song_file_name"], "Mein Lied.mp3");
}

/// The normalization starts right after the upload and reads the file, so the
/// song must be written when the command answers. A named pipe makes the
/// write wait for a reader that starts late.
#[cfg(unix)]
#[tokio::test]
async fn save_act_song_answers_after_the_song_is_written() {
    use std::{
        io::Read,
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
        time::Duration,
    };

    let db = common::in_memory_migrated().await;
    let app = TestApp::new(db).await;
    let (cookie, single, _) = club_with_acts(&app).await;
    std::fs::create_dir_all(app.data_path().join("songs/uploaded")).unwrap();
    let path = app
        .data_path()
        .join("songs/uploaded")
        .join(format!("{single}.mp3"));
    let mkfifo = std::process::Command::new("mkfifo")
        .arg(&path)
        .status()
        .unwrap();
    assert!(mkfifo.success());
    // More than a pipe holds, so the write blocks until the reader reads.
    let contents = common::fake_mp3_with(&vec![7u8; 1024 * 1024]);
    let reading = Arc::new(AtomicBool::new(false));
    let reader = std::thread::spawn({
        let reading = reading.clone();
        move || {
            let mut file = std::fs::File::open(path).unwrap();
            std::thread::sleep(Duration::from_millis(500));
            reading.store(true, Ordering::SeqCst);
            let mut data = Vec::new();
            file.read_to_end(&mut data).unwrap();
            data
        }
    });

    let response = app
        .post_file(
            &format!("/api/command/save_act_song?act_id={single}"),
            "Mein Lied.mp3",
            &contents,
            Some(&cookie),
        )
        .await;

    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    assert!(
        reading.load(Ordering::SeqCst),
        "answered before the song was written"
    );
    assert_eq!(reader.join().unwrap(), contents);
}

#[tokio::test]
async fn save_act_song_replaces_previous_upload() {
    let db = common::in_memory_migrated().await;
    let app = TestApp::new(db.clone()).await;
    let (cookie, single, _) = club_with_acts(&app).await;
    let uri = format!("/api/command/save_act_song?act_id={single}");

    let admin = app.create_admin().await;

    app.post_file(
        &uri,
        "first.mp3",
        &common::fake_mp3_with(b"first"),
        Some(&cookie),
    )
    .await;
    let response = app
        .post(
            "/api/command/set_song_checked",
            json!({ "act_id": single, "checked": true }),
            Some(&admin),
        )
        .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    assert_eq!(get_act(&app, single).await["song_checked"], true);
    let first_copy = normalized_file_of(&db, single).await;
    app.post_file(
        &uri,
        "second.mp3",
        &common::fake_mp3_with(b"second"),
        Some(&cookie),
    )
    .await;

    assert_eq!(
        std::fs::read(
            app.data_path()
                .join("songs/uploaded")
                .join(format!("{single}.mp3"))
        )
        .unwrap(),
        common::fake_mp3_with(b"second")
    );
    let act = get_act(&app, single).await;
    assert_eq!(act["song_file_name"], "second.mp3");
    // The new song never shares a row with the old song's normalized copy.
    assert_ne!(normalized_file_of(&db, single).await, first_copy);
    // Nobody has listened to the new file yet.
    assert_eq!(act["song_checked"], false);
}

#[tokio::test]
async fn only_the_acts_clubs_and_admins_edit_an_act() {
    let db = common::in_memory_migrated().await;
    let app = TestApp::new(db).await;
    let (_, single, _) = club_with_acts(&app).await;
    let (intruder, _) = app.create_club_owner("Intruder", "ESV").await;
    let loner = app.cookie_for(app.create_user("Loner", false).await);
    let admin = app.create_admin().await;
    let song_uri = format!("/api/command/save_act_song?act_id={single}");

    for cookie in [&intruder, &loner] {
        let response = app
            .post(
                "/api/command/edit_club_act",
                json!({ "id": single, "name": "Gekapert", "description": null }),
                Some(cookie),
            )
            .await;
        assert_eq!(
            response.status,
            StatusCode::FORBIDDEN,
            "{:?}",
            response.body
        );
        let response = app
            .post_file(&song_uri, "fremd.mp3", b"fremd", Some(cookie))
            .await;
        assert_eq!(
            response.status,
            StatusCode::FORBIDDEN,
            "{:?}",
            response.body
        );
    }
    let act = get_act(&app, single).await;
    assert_eq!(act["name"], "");
    assert_eq!(act["song_file"], Value::Null);
    // The file wasn't written either.
    assert_eq!(std::fs::read_dir(app.data_path()).unwrap().count(), 0);

    // Unknown acts.
    let unknown = Uuid::now_v7();
    let response = app
        .post(
            "/api/command/edit_club_act",
            json!({ "id": unknown, "name": "X", "description": null }),
            Some(&admin),
        )
        .await;
    assert_eq!(response.status, StatusCode::NOT_FOUND);
    let response = app
        .post_file(
            &format!("/api/command/save_act_song?act_id={unknown}"),
            "x.mp3",
            b"x",
            Some(&admin),
        )
        .await;
    assert_eq!(response.status, StatusCode::NOT_FOUND);

    // Admins can edit every act.
    let response = app
        .post(
            "/api/command/edit_club_act",
            json!({ "id": single, "name": "Vom Admin", "description": null }),
            Some(&admin),
        )
        .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    let response = app
        .post_file(&song_uri, "admin.mp3", common::FAKE_MP3, Some(&admin))
        .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    let act = get_act(&app, single).await;
    assert_eq!(act["name"], "Vom Admin");
    assert_eq!(act["song_file_name"], "admin.mp3");
}

#[tokio::test]
async fn ages_are_only_shown_to_admins() {
    let db = common::in_memory_migrated().await;
    let app = TestApp::new(db).await;
    let (owner, single, pair) = club_with_acts(&app).await;
    let admin = app.create_admin().await;

    // The exact age would give away the rider's birthdate.
    for cookie in [None, Some(owner.as_str())] {
        let response = app.get("/api/query/list_acts", cookie).await;
        assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
        for act in response.body.as_array().unwrap() {
            assert_eq!(act["max_age"], Value::Null, "{act}");
        }
        for act_id in [single, pair] {
            assert_eq!(
                get_act_as(&app, cookie, act_id).await["max_age"],
                Value::Null
            );
        }
    }
    let response = app.get("/api/query/startlist", None).await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    for act in response.body.as_array().unwrap() {
        assert!(act.get("max_age").is_none(), "{act}");
        for participant in act["participants"].as_array().unwrap() {
            assert!(participant.get("club_id").is_none(), "{participant}");
        }
    }

    let response = app.get("/api/query/list_acts", Some(&admin)).await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    for act in response.body.as_array().unwrap() {
        assert!(act["max_age"].as_f64().unwrap() > 12.0, "{act}");
    }
}

#[tokio::test]
async fn save_act_song_rejects_file_without_extension() {
    let db = common::in_memory_migrated().await;
    let app = TestApp::new(db).await;
    let (cookie, single, _) = club_with_acts(&app).await;

    let response = app
        .post_file(
            &format!("/api/command/save_act_song?act_id={single}"),
            "song",
            b"data",
            Some(&cookie),
        )
        .await;

    assert_eq!(response.status, StatusCode::BAD_REQUEST);
    assert_eq!(std::fs::read_dir(app.data_path()).unwrap().count(), 0);
}

#[tokio::test]
async fn save_act_song_accepts_only_mp3() {
    let db = common::in_memory_migrated().await;
    let app = TestApp::new(db).await;
    let (cookie, single, _) = club_with_acts(&app).await;
    let uri = format!("/api/command/save_act_song?act_id={single}");

    let wav = app
        .post_file(&uri, "song.wav", b"data", Some(&cookie))
        .await;
    assert_eq!(wav.status, StatusCode::BAD_REQUEST);
    assert_eq!(std::fs::read_dir(app.data_path()).unwrap().count(), 0);

    let upper = app
        .post_file(&uri, "Song.MP3", common::FAKE_MP3, Some(&cookie))
        .await;
    assert_eq!(upper.status, StatusCode::OK, "{:?}", upper.body);
    assert!(
        app.data_path()
            .join("songs/uploaded")
            .join(format!("{single}.mp3"))
            .exists()
    );
}

/// The upload check is a cheap look at the header (no ffmpeg), so an empty or
/// garbage file is refused at once with a message instead of showing up green.
#[tokio::test]
async fn save_act_song_rejects_empty_and_garbage_files() {
    let db = common::in_memory_migrated().await;
    let app = TestApp::new(db).await;
    let (cookie, single, _) = club_with_acts(&app).await;
    let uri = format!("/api/command/save_act_song?act_id={single}");

    let garbage = vec![b'x'; 8192];
    let text_file = b"RIFF....WAVEfmt this is not an mp3 at all".as_slice();
    for (name, contents) in [
        ("leer.mp3", &[][..]),
        ("kaputt.mp3", &garbage[..]),
        ("wav.mp3", text_file),
    ] {
        let response = app.post_file(&uri, name, contents, Some(&cookie)).await;
        assert_eq!(response.status, StatusCode::BAD_REQUEST, "{name}");
        assert_eq!(response.body["type"], "BadRequestMessage", "{name}");
        assert!(
            response.body["message"]
                .as_str()
                .unwrap()
                .contains("keine gültige MP3"),
            "{name}: {:?}",
            response.body
        );
    }
    assert_eq!(std::fs::read_dir(app.data_path()).unwrap().count(), 0);
    assert_eq!(get_act(&app, single).await["song_file"], Value::Null);
}

#[tokio::test]
async fn save_act_song_accepts_mp3_with_id3_tag_and_raw_frames() {
    let db = common::in_memory_migrated().await;
    let app = TestApp::new(db).await;
    let (cookie, single, _) = club_with_acts(&app).await;
    let uri = format!("/api/command/save_act_song?act_id={single}");

    // An ID3v2 tag of 20000 bytes, larger than the bytes the check looks at,
    // so it has to be skipped.
    let tag_size = 20_000usize;
    let mut tagged = b"ID3\x03\x00\x00".to_vec();
    tagged.extend_from_slice(&[
        ((tag_size >> 21) & 0x7F) as u8,
        ((tag_size >> 14) & 0x7F) as u8,
        ((tag_size >> 7) & 0x7F) as u8,
        (tag_size & 0x7F) as u8,
    ]);
    tagged.extend(vec![0u8; tag_size]);
    tagged.extend_from_slice(common::FAKE_MP3);
    let response = app
        .post_file(&uri, "getaggt.mp3", &tagged, Some(&cookie))
        .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);

    let response = app
        .post_file(&uri, "roh.mp3", common::FAKE_MP3, Some(&cookie))
        .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);

    // Real files from the demo songs, if downloaded (they aren't committed,
    // so CI doesn't have them).
    let demo = std::fs::read_dir("demo-songs").ok().and_then(|entries| {
        entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .find(|path| path.extension().is_some_and(|e| e == "mp3"))
    });
    if let Some(demo) = demo {
        let response = app
            .post_file(
                &uri,
                "demo.mp3",
                &std::fs::read(demo).unwrap(),
                Some(&cookie),
            )
            .await;
        assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    }
}

/// An ID3 tag that is complete but isn't followed by audio is no mp3.
#[tokio::test]
async fn save_act_song_rejects_id3_tag_without_audio() {
    let db = common::in_memory_migrated().await;
    let app = TestApp::new(db).await;
    let (cookie, single, _) = club_with_acts(&app).await;
    let uri = format!("/api/command/save_act_song?act_id={single}");

    let mut tag_only = b"ID3\x03\x00\x00\x00\x00\x00\x10".to_vec();
    tag_only.extend(vec![0u8; 16 + 8192]);
    let response = app
        .post_file(&uri, "nur-tag.mp3", &tag_only, Some(&cookie))
        .await;
    assert_eq!(response.status, StatusCode::BAD_REQUEST);
}

/// An ID3 tag that claims to be larger than the file is truncated: no mp3.
#[tokio::test]
async fn save_act_song_rejects_truncated_id3_tag() {
    let db = common::in_memory_migrated().await;
    let app = TestApp::new(db).await;
    let (cookie, single, _) = club_with_acts(&app).await;
    let uri = format!("/api/command/save_act_song?act_id={single}");

    let response = app
        .post_file(
            &uri,
            "abgeschnitten.mp3",
            b"ID3 not really an mp3",
            Some(&cookie),
        )
        .await;
    assert_eq!(response.status, StatusCode::BAD_REQUEST);
}

/// A malformed ID3 header or a frame header with invalid fields is no mp3,
/// even when a valid-looking frame follows later.
#[tokio::test]
async fn save_act_song_rejects_malformed_headers() {
    let db = common::in_memory_migrated().await;
    let app = TestApp::new(db).await;
    let (cookie, single, _) = club_with_acts(&app).await;
    let uri = format!("/api/command/save_act_song?act_id={single}");

    // Size bytes must be 7-bit; a frame right after must not rescue the file.
    let mut bad_size = b"ID3\x03\x00\x00\xFF\xFF\xFF\xFF".to_vec();
    bad_size.extend_from_slice(common::FAKE_MP3);
    let mut bad_bitrate = vec![0u8; 8];
    bad_bitrate.extend_from_slice(&[0xFF, 0xFB, 0xF0, 0x00]);
    let mut bad_sample_rate = vec![0u8; 8];
    bad_sample_rate.extend_from_slice(&[0xFF, 0xFB, 0x9C, 0x00]);
    for (name, contents) in [
        ("id3-groesse.mp3", bad_size),
        ("id3-kurz.mp3", b"ID3\x03".to_vec()),
        ("bitrate.mp3", bad_bitrate),
        ("abtastrate.mp3", bad_sample_rate),
    ] {
        let response = app.post_file(&uri, name, &contents, Some(&cookie)).await;
        assert_eq!(response.status, StatusCode::BAD_REQUEST, "{name}");
    }
    assert_eq!(std::fs::read_dir(app.data_path()).unwrap().count(), 0);
}

#[tokio::test]
async fn save_act_song_rejects_files_over_50_mib() {
    let db = common::in_memory_migrated().await;
    let app = TestApp::new(db).await;
    let (cookie, single, _) = club_with_acts(&app).await;
    let uri = format!("/api/command/save_act_song?act_id={single}");

    let largest = common::fake_mp3_with(&vec![0u8; 50 * 1024 * 1024 - 4]);
    let response = app
        .post_file(&uri, "max.mp3", &largest, Some(&cookie))
        .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);

    let too_large = common::fake_mp3_with(&vec![0u8; 50 * 1024 * 1024 - 3]);
    let response = app
        .post_file(&uri, "big.mp3", &too_large, Some(&cookie))
        .await;
    assert_eq!(response.status, StatusCode::PAYLOAD_TOO_LARGE);

    let far_too_large = common::fake_mp3_with(&vec![0u8; 52 * 1024 * 1024]);
    let response = app
        .post_file(&uri, "huge.mp3", &far_too_large, Some(&cookie))
        .await;
    assert_eq!(response.status, StatusCode::PAYLOAD_TOO_LARGE);
}

#[tokio::test]
async fn save_act_song_requires_login() {
    let db = common::in_memory_migrated().await;
    let app = TestApp::new(db).await;
    let response = app
        .post_file(
            &format!("/api/command/save_act_song?act_id={}", Uuid::now_v7()),
            "song.mp3",
            b"data",
            None,
        )
        .await;
    assert_eq!(response.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn save_act_song_is_forbidden_after_music_deadline() {
    let db = common::in_memory_migrated().await;
    let app = TestApp::with_status(db, closed_registration()).await;
    let owner = app.cookie_for(app.create_user("Owner", false).await);

    let response = app
        .post_file(
            &format!("/api/command/save_act_song?act_id={}", Uuid::now_v7()),
            "song.mp3",
            b"data",
            Some(&owner),
        )
        .await;

    assert_eq!(response.status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn set_song_checked_is_admin_only() {
    let db = common::in_memory_migrated().await;
    let app = TestApp::new(db).await;
    let (owner, single, _) = club_with_acts(&app).await;
    let admin = app.create_admin().await;

    let forbidden = app
        .post(
            "/api/command/set_song_checked",
            json!({ "act_id": single, "checked": true }),
            Some(&owner),
        )
        .await;
    assert_eq!(forbidden.status, StatusCode::FORBIDDEN);
    assert_eq!(get_act(&app, single).await["song_checked"], false);

    for checked in [true, false] {
        let response = app
            .post(
                "/api/command/set_song_checked",
                json!({ "act_id": single, "checked": checked }),
                Some(&admin),
            )
            .await;
        assert_eq!(response.status, StatusCode::OK);
        assert_eq!(get_act(&app, single).await["song_checked"], checked);
    }
}

#[tokio::test]
async fn set_act_order_reorders_acts_within_category() {
    let db = common::in_memory_migrated().await;
    let app = TestApp::new(db).await;
    let (owner, club_id) = app.create_club_owner("Owner", "RSV").await;
    let admin = app.create_admin().await;
    let anna = app.add_single_act(&owner, club_id, "Anna").await;
    let berta = app.add_single_act(&owner, club_id, "Berta").await;

    let forbidden = app
        .post(
            "/api/command/set_act_order",
            json!({ "act_id": anna, "order": 1 }),
            Some(&owner),
        )
        .await;
    assert_eq!(forbidden.status, StatusCode::FORBIDDEN);

    for (act_id, order) in [(anna, 2), (berta, 1)] {
        let response = app
            .post(
                "/api/command/set_act_order",
                json!({ "act_id": act_id, "order": order }),
                Some(&admin),
            )
            .await;
        assert_eq!(response.status, StatusCode::OK);
    }

    let acts = list_acts(&app).await;
    let ids: Vec<_> = acts.iter().map(|a| a["id"].as_str().unwrap()).collect();
    assert_eq!(ids, [berta.to_string(), anna.to_string()]);
    assert_eq!(acts[0]["act_order"], 1);
    assert_eq!(acts[1]["act_order"], 2);
}

#[tokio::test]
async fn startlist_lists_acts_with_participants_and_clubs() {
    let db = common::in_memory_migrated().await;
    let app = TestApp::new(db).await;
    let (_, single, pair) = club_with_acts(&app).await;

    let response = app.get("/api/query/startlist", None).await;

    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    let acts = response.body.as_array().unwrap();
    assert_eq!(acts.len(), 2);
    assert_eq!(acts[0]["id"], single.to_string());
    assert_eq!(acts[0]["category"], "EWU13");
    assert_eq!(acts[0]["participants"][0]["club_name"], "RSV");
    assert_eq!(acts[1]["id"], pair.to_string());
    assert_eq!(acts[1]["participants"].as_array().unwrap().len(), 2);
    // The public startlist doesn't expose music or review details.
    assert!(acts[0].get("song_file").is_none());
    assert!(acts[0].get("song_checked").is_none());
}

#[tokio::test]
async fn startlist_csv_contains_header_sections_and_acts() {
    let db = common::in_memory_migrated().await;
    let app = TestApp::new(db).await;
    let (cookie, single, _) = club_with_acts(&app).await;
    app.post(
        "/api/command/edit_club_act",
        json!({ "id": single, "name": "Sternenstaub", "description": null }),
        Some(&cookie),
    )
    .await;

    let response = app.get("/api/query/get_startlist_csv", None).await;

    assert_eq!(response.status, StatusCode::OK);
    let csv = response.body.as_str().unwrap();
    let lines: Vec<_> = csv.lines().collect();
    assert_eq!(
        lines[0],
        "Wettbewerb;Anzahl Fahrer;Startnummer/PK;Land;Kürtitel;Name;Verein;Startzeit"
    );

    // Only categories with acts get a section header.
    let headers: Vec<_> = lines.iter().filter(|l| l.starts_with("# ")).collect();
    assert!(
        headers.iter().any(|l| l.ends_with(" Einzel Weiblich U13")),
        "{headers:?}"
    );
    assert!(
        !headers.iter().any(|l| l.ends_with(" Einzel Männlich U13")),
        "{headers:?}"
    );

    let single_line = lines
        .iter()
        .find(|l| l.contains("Anna Muster"))
        .expect("single act in CSV");
    let fields: Vec<_> = single_line.split(';').collect();
    assert_eq!(
        fields[..7],
        [
            "Einzel Weiblich U13",
            "1",
            "1",
            "Deutschland",
            "Sternenstaub",
            "Anna Muster",
            "RSV",
        ]
    );

    let pair_line = lines
        .iter()
        .find(|l| l.contains("Berta Muster"))
        .expect("pair act in CSV");
    let fields: Vec<_> = pair_line.split(';').collect();
    assert_eq!(fields[1], "2");
    assert_eq!(fields[2], "2");
    assert!(
        fields[5] == "Berta Muster & Carla Muster" || fields[5] == "Carla Muster & Berta Muster"
    );
    assert_eq!(fields[6], "RSV");

    // Every timeplan entry gets a section line, except empty categories.
    let timeplan_rows: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM timeplan WHERE category_id IS NULL OR category_id IN (SELECT category_id FROM view_act)",
    )
    .fetch_one(&app.db)
    .await
    .unwrap();
    let sections = lines.iter().filter(|l| l.starts_with("# ")).count();
    assert_eq!(sections as i64, timeplan_rows);
    assert!(
        lines
            .iter()
            .any(|l| l.starts_with("# ") && l.ends_with(" Mittagspause"))
    );
}

#[tokio::test]
async fn withdrawn_act_leaves_the_startlist_and_keeps_its_fee() {
    let db = common::in_memory_migrated().await;
    let app = TestApp::new(db).await;
    let (owner, single, _) = club_with_acts(&app).await;
    let admin = app.create_admin().await;
    let withdraw = |withdrawn: bool| json!({ "act_id": single, "withdrawn": withdrawn });

    let forbidden = app
        .post(
            "/api/command/set_act_withdrawn",
            withdraw(true),
            Some(&owner),
        )
        .await;
    assert_eq!(forbidden.status, StatusCode::FORBIDDEN);

    let response = app
        .post(
            "/api/command/set_act_withdrawn",
            withdraw(true),
            Some(&admin),
        )
        .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    let act = get_act(&app, single).await;
    assert_eq!(act["withdrawn"], true);
    assert_eq!(act["fee_waived"], false);
    assert_eq!(act["category"], Value::Null);
    let startlist = app.get("/api/query/startlist", None).await;
    assert!(!startlist.body.to_string().contains(&single.to_string()));
    let club = app.get("/api/query/get_club", Some(&owner)).await;
    // Anna's single, still charged, and the pair of Berta and Carla.
    assert_eq!(club.body["amount_due"]["start_fees"], 45.0);

    let response = app
        .post(
            "/api/command/set_act_withdrawn",
            withdraw(false),
            Some(&admin),
        )
        .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    let act = get_act(&app, single).await;
    assert_eq!(act["withdrawn"], false);
    assert_eq!(act["category"], "EWU13");

    let unknown = app
        .post(
            "/api/command/set_act_withdrawn",
            json!({ "act_id": Uuid::now_v7(), "withdrawn": true }),
            Some(&admin),
        )
        .await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn uploaded_song_gets_a_normalized_copy() {
    let db = common::in_memory_migrated().await;
    // A short tone as mp3; without ffmpeg there is nothing to test.
    let dir = std::env::temp_dir().join(format!("song-{}", Uuid::now_v7()));
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("tone.mp3");
    let generated = std::process::Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i"])
        .arg("sine=frequency=440:duration=3")
        .arg(&source)
        .status();
    if !generated.is_ok_and(|status| status.success()) {
        eprintln!("Skipped: ffmpeg is not installed");
        return;
    }
    let song = std::fs::read(&source).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();

    let app = TestApp::new(db).await;
    let (cookie, single, _) = club_with_acts(&app).await;
    let admin = app.create_admin().await;
    let uri = format!("/api/command/save_act_song?act_id={single}");
    let response = app.post_file(&uri, "tone.mp3", &song, Some(&cookie)).await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);

    let mut act = get_act_as(&app, Some(&admin), single).await;
    for _ in 0..100 {
        if act["normalization_status"] != "pending" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        act = get_act_as(&app, Some(&admin), single).await;
    }
    assert_eq!(act["normalization_status"], "done", "{act}");
    let normalized = act["song_file_normalized"].as_str().unwrap();
    assert!(
        app.data_path()
            .join("songs/normalized")
            .join(normalized)
            .exists()
    );
    assert!(
        app.data_path()
            .join("songs/uploaded")
            .join(format!("{single}.mp3"))
            .exists()
    );
}

#[tokio::test]
async fn club_acts_carry_their_category() {
    let db = common::in_memory_migrated().await;
    let app = TestApp::new(db).await;
    let (cookie, club_id) = app.create_club_owner("Max Müller", "RSV").await;
    let single = app.add_single_act(&cookie, club_id, "Anna").await;

    let club_acts = app
        .get(
            &format!("/api/query/list_club_acts?club_id={club_id}"),
            Some(&cookie),
        )
        .await;

    assert_eq!(club_acts.status, StatusCode::OK, "{:?}", club_acts.body);
    let act = club_acts
        .body
        .as_array()
        .unwrap()
        .iter()
        .find(|act| act["id"] == single.to_string())
        .unwrap();
    assert_eq!(
        act["category_id"],
        app.category_id("EWU13").await.to_string()
    );
}

#[tokio::test]
async fn song_commands_answer_404_for_an_unknown_act() {
    let app = TestApp::new(common::in_memory_migrated().await).await;
    let checker_id = app
        .create_user_with_roles("Checker", &["music_check"])
        .await;
    let checker = app.cookie_for(checker_id);
    let unknown = einrad_server::ids::ActId::new();

    let response = app
        .post(
            "/api/command/set_original_song",
            json!({ "act_id": unknown, "use_original_song": true }),
            Some(&checker),
        )
        .await;
    assert_eq!(response.status, StatusCode::NOT_FOUND);
    let response = app
        .post(
            "/api/command/renormalize_song",
            json!({ "act_id": unknown }),
            Some(&checker),
        )
        .await;
    assert_eq!(response.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn renormalizing_a_song_without_its_upload_changes_nothing() {
    let db = common::in_memory_migrated().await;
    let app = TestApp::new(db.clone()).await;
    let (_, single, _) = club_with_acts(&app).await;
    let checker_id = app
        .create_user_with_roles("Max Müller", &["music_check"])
        .await;
    let checker = app.cookie_for(checker_id);
    sqlx::query(
        "UPDATE acts SET song_file = 'gone.mp3', song_file_name = 'gone.mp3', \
         song_file_normalized = 'gone.normalized.mp3', normalization_status = 'done' \
         WHERE id = ?",
    )
    .bind(single)
    .execute(&db)
    .await
    .unwrap();

    let response = app
        .post(
            "/api/command/renormalize_song",
            json!({ "act_id": single }),
            Some(&checker),
        )
        .await;
    assert_eq!(response.status, StatusCode::NOT_FOUND);
    let (file, status): (String, String) =
        sqlx::query_as("SELECT song_file_normalized, normalization_status FROM acts WHERE id = ?")
            .bind(single)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(
        (file.as_str(), status.as_str()),
        ("gone.normalized.mp3", "done")
    );
}

async fn normalized_file_of(db: &sqlx::SqlitePool, act: ActId) -> Option<String> {
    sqlx::query_scalar("SELECT song_file_normalized FROM acts WHERE id = ?")
        .bind(act)
        .fetch_one(db)
        .await
        .unwrap()
}
